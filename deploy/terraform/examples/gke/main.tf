variable "project" { type = string }
variable "location" { type = string }
variable "cluster_name" { type = string }

data "google_client_config" "this" {}

data "google_container_cluster" "this" {
  project  = var.project
  location = var.location
  name     = var.cluster_name
}

locals {
  host  = "https://${data.google_container_cluster.this.endpoint}"
  ca    = base64decode(data.google_container_cluster.this.master_auth[0].cluster_ca_certificate)
  token = data.google_client_config.this.access_token
}

provider "kubernetes" {
  host                   = local.host
  cluster_ca_certificate = local.ca
  token                  = local.token
}

provider "helm" {
  kubernetes {
    host                   = local.host
    cluster_ca_certificate = local.ca
    token                  = local.token
  }
}

module "ghost" {
  source = "../../modules/ghost"

  persistence = {
    enabled       = true
    size          = "20Gi"
    storage_class = "premium-rwo"
  }
}
