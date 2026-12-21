pub mod anthropic_compat;
pub mod app;
pub mod audio_transcriptions;
pub mod auth;
pub mod authz;
pub mod bridge;
pub mod certs;
pub mod chat_replay;
pub mod cli;
pub mod config;
pub mod db;
pub mod endpoint_models;
pub mod endpoint_protocol;
pub mod ip_acl;
pub mod keys;
pub mod maintenance;
pub mod mcp;
pub use prompt_ferry_runtime_env::naming;
pub mod node_registry;
pub mod notify;
pub mod openai_compat {
    pub(crate) use prompt_ferry_ai_compat::openai_compat::*;
    pub use prompt_ferry_ai_compat::openai_compat::{
        AnthropicResponseStreamAdapter, ChatResponseStreamAdapter, CompatError,
        ResponsesChatResponseStreamAdapter, chat_request_to_responses, chat_response_to_responses,
        is_streaming_request, responses_request_to_chat, responses_response_to_chat,
        responses_stateless_request_to_chat,
    };
}
pub mod openapi_export;
pub mod realtime;
#[cfg(test)]
mod redaction_budget_tests;
pub(crate) mod redaction_timing;
#[cfg(test)]
pub(crate) mod test_support;
pub use prompt_ferry_redact as redact;
#[cfg(test)]
pub(crate) use prompt_ferry_redact::test_support as redact_test_support;
pub use prompt_ferry_redact_upstream as redact_upstream;
pub mod relay;
pub(crate) use prompt_ferry_runtime_env::relay_secrets;
pub mod relay_tls;
pub mod replay_cache;
pub mod response_affinity;
pub mod routing;
pub use prompt_ferry_runtime_env::runtime_env;
pub mod session_affinity;
pub mod storage;
pub mod storage_sanitization;
pub(crate) use prompt_ferry_ai_compat::stream_text;
pub mod tls;
pub mod upstream_adapter;
pub(crate) use prompt_ferry_ai_compat::upstream_error;
pub use prompt_ferry_upstream_presets as upstream_presets;
pub use upstream_error::{MappedInvalid, map_upstream_invalid_request};
pub mod usage;
#[cfg(feature = "embedded-frontend")]
pub use prompt_ferry_web_assets as web_assets;
pub mod web_assets_server;
pub mod worker;
pub mod worker_admin;

#[cfg(windows)]
pub mod windows_service;

pub use bridge::crypto as bridge_crypto;
pub use bridge::protocol;
pub use bridge::wire as bridge_wire;
pub use usage::logging as worker_usage;
pub use usage::prompt as usage_prompt;
pub use worker_admin::state as worker_admin_state;
pub use worker_admin::types as worker_admin_types;

// Issue #384 Phase 1: `upstream_presets` moved to the
// `prompt-ferry-upstream-presets` leaf crate with decoupled enum duplicates,
// so the root `db`/`config` types convert here. Each match is exhaustive so
// a variant drift on either side fails to compile.
impl From<db::EndpointProvider> for upstream_presets::EndpointProvider {
    fn from(value: db::EndpointProvider) -> Self {
        match value {
            db::EndpointProvider::Generic => Self::Generic,
            db::EndpointProvider::Minimax => Self::Minimax,
            db::EndpointProvider::CommandCode => Self::CommandCode,
            db::EndpointProvider::OpencodeGo => Self::OpencodeGo,
            db::EndpointProvider::OpenRouter => Self::OpenRouter,
            db::EndpointProvider::Glm => Self::Glm,
            db::EndpointProvider::DeepSeek => Self::DeepSeek,
            db::EndpointProvider::OpenAi => Self::OpenAi,
        }
    }
}

impl From<db::EndpointRegion> for upstream_presets::EndpointRegion {
    fn from(value: db::EndpointRegion) -> Self {
        match value {
            db::EndpointRegion::Cn => Self::Cn,
            db::EndpointRegion::Global => Self::Global,
        }
    }
}

impl From<config::NativeApi> for upstream_presets::NativeApi {
    fn from(value: config::NativeApi) -> Self {
        match value {
            config::NativeApi::Auto => Self::Auto,
            config::NativeApi::AnthropicMessages => Self::AnthropicMessages,
            config::NativeApi::Chat => Self::Chat,
            config::NativeApi::Embeddings => Self::Embeddings,
            config::NativeApi::Responses => Self::Responses,
            config::NativeApi::Realtime => Self::Realtime,
        }
    }
}
