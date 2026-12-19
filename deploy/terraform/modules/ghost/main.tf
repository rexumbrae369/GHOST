terraform {
  required_providers {
    helm = { source = "hashicorp/helm", version = "2.14.0" }
  }
}

resource "helm_release" "ghost" {
  name             = "ghost"
  namespace        = var.namespace
  create_namespace = true
  repository       = var.repository
  chart            = "ghost"
  version          = var.chart_version
  set { name = "replicaCount", value = var.replicas }
}
