//! Unix-socket transport. The socket is 0600 and every connection is checked against the
//! server's effective uid via `SO_PEERCRED`, so filesystem permissions aren't the only gate.

use std::future::Future;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::{Path, PathBuf};

use hyper_util::rt::TokioIo;
use tokio::net::{UnixListener, UnixStream};
use tokio_stream::wrappers::UnixListenerStream;
use tonic::service::Interceptor;
use tonic::transport::server::UdsConnectInfo;
use tonic::transport::{Channel, Endpoint, Server, Uri};
use tonic::{Request, Status};
use tower::service_fn;

use crate::pb::audit_service_server::AuditServiceServer;
use crate::pb::run_service_server::RunServiceServer;
use crate::server::{AuditServer, RunServer};

#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    #[error("socket path {0} exists and isn't a socket; refusing to remove it")]
    NotASocket(PathBuf),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("transport: {0}")]
    Transport(#[from] tonic::transport::Error),
}

/// Rejects peers whose uid differs from ours. Root peers are rejected too, deliberately.
#[derive(Debug, Clone, Copy)]
pub struct PeerUid(pub u32);

impl PeerUid {
    #[must_use]
    pub fn current() -> Self {
        // SAFETY: geteuid has no preconditions and can't fail.
        Self(unsafe { libc::geteuid() })
    }
}

impl Interceptor for PeerUid {
    fn call(&mut self, req: Request<()>) -> Result<Request<()>, Status> {
        let uid = req.extensions().get::<UdsConnectInfo>().and_then(|i| i.peer_cred).map(|c| c.uid());
        match uid {
            Some(u) if u == self.0 => Ok(req),
            Some(_) => Err(Status::permission_denied("peer uid doesn't match the server's")),
            None => Err(Status::unauthenticated("no peer credentials on this connection")),
        }
    }
}

/// Binds `path` as a 0600 socket. A stale socket file is replaced; anything else at that path is an error.
pub fn bind_uds(path: &Path) -> Result<UnixListener, ServeError> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::symlink_metadata(path) {
        Ok(md) if md.file_type().is_socket() => std::fs::remove_file(path)?,
        Ok(_) => return Err(ServeError::NotASocket(path.to_path_buf())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

/// Serves until `shutdown` resolves.
pub async fn serve_uds(
    path: impl AsRef<Path>,
    run: RunServer,
    audit: Option<AuditServer>,
    shutdown: impl Future<Output = ()>,
) -> Result<(), ServeError> {
    let path = path.as_ref();
    let listener = bind_uds(path)?;
    let guard = PeerUid::current();
    let result = Server::builder()
        .add_service(RunServiceServer::with_interceptor(run, guard))
        .add_optional_service(audit.map(|a| AuditServiceServer::with_interceptor(a, guard)))
        .serve_with_incoming_shutdown(UnixListenerStream::new(listener), shutdown)
        .await;
    let _ = std::fs::remove_file(path);
    result.map_err(ServeError::from)
}

/// Connects a gRPC channel to a Unix socket.
pub async fn connect_uds(path: impl AsRef<Path>) -> Result<Channel, tonic::transport::Error> {
    let path = path.as_ref().to_path_buf();
    // The authority is ignored; the connector dials the socket.
    Endpoint::try_from("http://ghost.local")?
        .connect_with_connector(service_fn(move |_: Uri| {
            let p = path.clone();
            async move { Ok::<_, std::io::Error>(TokioIo::new(UnixStream::connect(p).await?)) }
        }))
        .await
}
