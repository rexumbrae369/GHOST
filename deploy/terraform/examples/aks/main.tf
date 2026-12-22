variable "resource_group" { type = string }
variable "cluster_name" { type = string }

provider "azurerm" {
  features {}
}

data "azurerm_kubernetes_cluster" "this" {
  resource_group_name = var.resource_group
  name                = var.cluster_name
}

locals {
  kube = data.azurerm_kubernetes_cluster.this.kube_config[0]
}

provider "kubernetes" {
  host                   = local.kube.host
  client_certificate     = base64decode(local.kube.client_certificate)
  client_key             = base64decode(local.kube.client_key)
  cluster_ca_certificate = base64decode(local.kube.cluster_ca_certificate)
}

provider "helm" {
  kubernetes {
    host                   = local.kube.host
    client_certificate     = base64decode(local.kube.client_certificate)
    client_key             = base64decode(local.kube.client_key)
    cluster_ca_certificate = base64decode(local.kube.cluster_ca_certificate)
  }
}

module "ghost" {
  source = "../../modules/ghost"

  persistence = {
    enabled       = true
    size          = "20Gi"
    storage_class = "managed-csi-premium"
  }
}
