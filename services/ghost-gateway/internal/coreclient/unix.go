// Package coreclient dials the Rust core over a Unix-domain gRPC socket.
package coreclient

import (
 "context"
 "net"
 "google.golang.org/grpc"
 "google.golang.org/grpc/credentials/insecure"
)

func Dial(ctx context.Context, socket string) (*grpc.ClientConn, error) {
 return grpc.DialContext(ctx, "passthrough:///ghost-core", grpc.WithTransportCredentials(insecure.NewCredentials()), grpc.WithContextDialer(func(ctx context.Context, _, _ string) (net.Conn, error) { return (&net.Dialer{}).DialContext(ctx, "unix", socket) }))
}
