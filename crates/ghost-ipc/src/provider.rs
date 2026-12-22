//! `ModelProvider` backed by the Go provider service over gRPC.

use async_trait::async_trait;
use ghost_core::error::ProviderError;
use ghost_core::provider::{Completion, CompletionRequest, ModelProvider, Role, Usage};
use tonic::transport::Channel;
use tonic::Code;

use crate::convert::privacy_to_pb;
use crate::pb;
use crate::pb::provider_service_client::ProviderServiceClient;

#[derive(Debug, Clone)]
pub struct GrpcProvider {
    client: ProviderServiceClient<Channel>,
    name: String,
    tenant: String,
    run_id: String,
    max_cost_micros: u64,
}

impl GrpcProvider {
    #[must_use]
    pub fn new(channel: Channel, name: impl Into<String>) -> Self {
        Self {
            client: ProviderServiceClient::new(channel),
            name: name.into(),
            tenant: String::new(),
            run_id: String::new(),
            max_cost_micros: 0,
        }
    }

    #[must_use]
    pub fn with_tenant(mut self, tenant: impl Into<String>) -> Self {
        self.tenant = tenant.into();
        self
    }

    #[must_use]
    pub fn with_cost_ceiling_micros(mut self, micros: u64) -> Self {
        self.max_cost_micros = micros;
        self
    }
}

fn role_str(r: Role) -> &'static str {
    match r {
        Role::System => "system",
        Role::User => "user",
        Role::Assistant => "assistant",
    }
}

fn map_status(provider: &str, s: &tonic::Status) -> ProviderError {
    match s.code() {
        Code::DeadlineExceeded => ProviderError::Timeout { provider: provider.to_owned() },
        Code::Unavailable | Code::ResourceExhausted | Code::Unknown | Code::Internal => {
            ProviderError::Unavailable { provider: provider.to_owned(), message: s.message().to_owned() }
        }
        Code::PermissionDenied => ProviderError::PrivacyViolation(s.message().to_owned()),
        _ => ProviderError::Rejected(s.message().to_owned()),
    }
}

#[async_trait]
impl ModelProvider for GrpcProvider {
    fn name(&self) -> &str {
        &self.name
    }

    async fn complete(&self, req: &CompletionRequest) -> Result<Completion, ProviderError> {
        let msg = pb::CompleteRequest {
            messages: req
                .messages
                .iter()
                .map(|m| pb::ChatMessage { role: role_str(m.role).into(), content: m.content.clone() })
                .collect(),
            seed: req.seed,
            max_tokens: req.max_tokens,
            privacy: privacy_to_pb(req.privacy),
            response_schema_json: req.response_schema.as_ref().map(ToString::to_string).unwrap_or_default(),
            run_id: self.run_id.clone(),
            tenant: self.tenant.clone(),
            max_cost_micros: self.max_cost_micros,
        };
        let resp = self.client.clone().complete(msg).await.map_err(|s| map_status(&self.name, &s))?.into_inner();
        Ok(Completion {
            text: resp.text,
            usage: Usage { prompt_tokens: resp.prompt_tokens, completion_tokens: resp.completion_tokens },
            provider: resp.provider,
            model: resp.model,
        })
    }
}
