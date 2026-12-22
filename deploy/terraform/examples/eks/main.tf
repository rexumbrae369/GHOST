variable "cluster_name" { type = string }
variable "region" {
  type    = string
  default = "us-east-1"
}

provider "aws" {
  region = var.region
}

data "aws_eks_cluster" "this" { name = var.cluster_name }
data "aws_eks_cluster_auth" "this" { name = var.cluster_name }

locals {
  host  = data.aws_eks_cluster.this.endpoint
  ca    = base64decode(data.aws_eks_cluster.this.certificate_authority[0].data)
  token = data.aws_eks_cluster_auth.this.token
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
    storage_class = "gp3"
  }
}
