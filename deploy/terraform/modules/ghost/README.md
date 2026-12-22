# ghost Terraform module

Installs the GHOST Helm chart into an existing Kubernetes cluster. It doesn't create the cluster
and doesn't configure the `helm` and `kubernetes` providers; do that in the root module, as in
`examples/eks`, `examples/gke` and `examples/aks`.

```hcl
module "ghost" {
  source        = "github.com/ghost-tools/ghost//deploy/terraform/modules/ghost?ref=v0.4.2"
  chart_version = "0.4.2"
}
```

The release uses `atomic = true`, so a failed upgrade rolls back. Persistence is on by default
because the audit log is the record of what the sandbox let through; turn it off only for
throwaway clusters.
