locals {
  values = {
    image = { tag = var.image_tag }
    core  = { provider = var.provider_spec }
    persistence = {
      enabled      = var.persistence.enabled
      size         = var.persistence.size
      storageClass = var.persistence.storage_class
    }
    serviceMonitor = { enabled = var.service_monitor_enabled }
    gateway = {
      enabled        = var.gateway.enabled
      ollamaUrl      = var.gateway.ollama_url
      existingSecret = var.gateway.existing_secret
    }
  }
}

resource "kubernetes_namespace_v1" "this" {
  count = var.create_namespace ? 1 : 0

  metadata {
    name = var.namespace
    labels = {
      "pod-security.kubernetes.io/enforce" = "restricted"
      "app.kubernetes.io/part-of"          = "ghost"
    }
  }
}

resource "helm_release" "ghost" {
  name       = var.release_name
  namespace  = var.create_namespace ? kubernetes_namespace_v1.this[0].metadata[0].name : var.namespace
  repository = startswith(var.chart_repository, "oci://") ? null : var.chart_repository
  chart      = startswith(var.chart_repository, "oci://") ? "${var.chart_repository}/ghost" : "ghost"
  version    = var.chart_version
  timeout    = var.timeout_seconds
  atomic     = true

  values = concat([yamlencode(local.values)], var.extra_values)
}
