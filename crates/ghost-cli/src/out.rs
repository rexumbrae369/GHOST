//! Stdout that survives a closed pipe.

use std::io::Write;

/// Writes one line to stdout. A closed pipe means the reader is done, so exit 0 without a panic;
/// any other write error is reported and exits 1.
pub fn line(args: std::fmt::Arguments<'_>) {
    let mut out = std::io::stdout().lock();
    if let Err(e) = out.write_fmt(args).and_then(|()| out.write_all(b"\n")) {
        if e.kind() == std::io::ErrorKind::BrokenPipe {
            std::process::exit(0);
        }
        eprintln!("ghost: can't write to stdout: {e}");
        std::process::exit(1);
    }
}
