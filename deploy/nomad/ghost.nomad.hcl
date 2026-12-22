job "ghost" {
  datacenters = ["dc1"]
  type        = "service"

  group "ghost" {
    count = 1

    network {
      port "metrics" { to = 9464 }
    }

    volume "state" {
      type      = "host"
      source    = "ghost-state"
      read_only = false
    }

    service {
      name     = "ghost-metrics"
      port     = "metrics"
      provider = "nomad"

      check {
        type     = "http"
        path     = "/healthz"
        interval = "10s"
        timeout  = "2s"
      }
    }

    task "core" {
      driver = "docker"
      user   = "65532:65532"

      config {
        image      = "ghcr.io/ghost-tools/ghost:0.4.2"
        args       = ["serve", "--socket", "/run/ghost/ghost.sock", "--metrics-addr", "0.0.0.0:9464"]
        ports      = ["metrics"]
        readonly_rootfs = true
        cap_drop   = ["ALL"]
        security_opt = ["no-new-privileges"]
        mount {
          type   = "tmpfs"
          target = "/run/ghost"
          tmpfs_options {
            size = 1048576
          }
        }
      }

      env {
        GHOST_HOME = "/var/lib/ghost"
      }

      volume_mount {
        volume      = "state"
        destination = "/var/lib/ghost"
      }

      kill_timeout = "15s"

      resources {
        cpu    = 200
        memory = 512
      }
    }
  }
}
