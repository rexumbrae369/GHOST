output "namespace" {
  description = "Namespace GHOST runs in."
  value       = helm_release.ghost.namespace
}

output "release_name" {
  value = helm_release.ghost.name
}

output "chart_version" {
  description = "Chart version Helm reports as deployed."
  value       = helm_release.ghost.metadata[0].version
}

output "metrics_service" {
  description = "In-cluster address of the metrics and health endpoint."
  value       = "${helm_release.ghost.name}.${helm_release.ghost.namespace}.svc:9464"
}
