variable "namespace" { type = string, default = "ghost-system" }
variable "chart_version" { type = string, default = "0.4.2" }
variable "repository" { type = string, default = "oci://ghcr.io/ghost-tools/charts" }
variable "replicas" { type = number, default = 3 }
