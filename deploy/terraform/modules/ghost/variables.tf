variable "namespace" {
  description = "Namespace to install into."
  type        = string
  default     = "ghost"
}

variable "create_namespace" {
  description = "Create the namespace with the restricted Pod Security level enforced."
  type        = bool
  default     = true
}

variable "release_name" {
  description = "Helm release name."
  type        = string
  default     = "ghost"
}

variable "chart_repository" {
  description = "OCI registry or Helm repository holding the chart."
  type        = string
  default     = "oci://ghcr.io/ghost-tools/charts"
}

variable "chart_version" {
  description = "Chart version. Chart and app versions move together."
  type        = string
  default     = "0.4.2"
}

variable "image_tag" {
  description = "Image tag or tag@digest. Empty uses the chart's appVersion."
  type        = string
  default     = ""
}

variable "provider_spec" {
  description = "Model provider for the core: `mock` or `grpc:/run/ghost/providers.sock`."
  type        = string
  default     = "mock"
}

variable "persistence" {
  description = "Keep the audit log and workspace on a PersistentVolumeClaim."
  type = object({
    enabled       = bool
    size          = string
    storage_class = string
  })
  default = {
    enabled       = true
    size          = "20Gi"
    storage_class = ""
  }
}

variable "service_monitor_enabled" {
  description = "Create a ServiceMonitor. Needs the Prometheus Operator CRDs in the cluster."
  type        = bool
  default     = false
}

variable "gateway" {
  description = "Run the Go gateway as a sidecar."
  type = object({
    enabled         = bool
    ollama_url      = string
    existing_secret = string
  })
  default = {
    enabled         = false
    ollama_url      = "http://ollama.ollama.svc:11434"
    existing_secret = ""
  }
}

variable "extra_values" {
  description = "Additional values, merged last. Pass YAML strings."
  type        = list(string)
  default     = []
}

variable "timeout_seconds" {
  description = "How long Helm waits for the release to become ready."
  type        = number
  default     = 300
}
