use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::db;

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BridgeStatus {
    pub configured_relays: usize,
    pub connected_relays: usize,
    pub snapshot_version: i64,
    pub relays: Vec<RelayBridgeStatus>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RelayBridgeStatus {
    pub relay_url: String,
    pub connected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SessionUser {
    pub auth_version: Uuid,
    pub issued_at: i64,
    pub user_id: i64,
    pub login_name: String,
    pub display_name: String,
    pub is_admin: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LoginRequest {
    pub code: Option<String>,
    pub login_name: String,
    pub password: String,
}

#[derive(Deserialize, ToSchema)]
pub struct TotpStart {
    pub password: String,
}
#[derive(Deserialize, ToSchema)]
pub struct TotpConfirm {
    pub code: String,
}
#[derive(Deserialize, ToSchema)]
pub struct TotpProof {
    pub password: String,
    pub code: String,
}
#[derive(Serialize, ToSchema)]
pub struct TotpStatus {
    pub enabled: bool,
    pub remaining_codes: usize,
}
#[derive(Serialize, ToSchema)]
pub struct TotpEnrollment {
    pub secret: String,
    pub qr_data_uri: String,
}
#[derive(Serialize, ToSchema)]
pub struct TotpCodes {
    pub recovery_codes: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MeResponse {
    pub user_id: i64,
    pub login_name: String,
    pub display_name: String,
    pub is_admin: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateUserRequest {
    pub login_name: String,
    pub password: String,
    pub display_name: String,
    pub is_admin: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ResetPasswordRequest {
    pub password: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateClientKeyRequest {
    pub label: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CreateClientKeyResponse {
    pub key_id: Uuid,
    pub user_id: i64,
    pub key_prefix: String,
    pub label: String,
    pub enabled: bool,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub secret: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ClientKey {
    pub key_id: Uuid,
    pub user_id: i64,
    pub key_prefix: String,
    pub label: String,
    pub enabled: bool,
    pub last_used_at: Option<chrono::DateTime<chrono::Utc>>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub secret: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateClientKeyRequest {
    pub label: Option<String>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ModelRate {
    pub(in crate::worker_admin) model: String,
    pub(in crate::worker_admin) mode: String,
    pub(in crate::worker_admin) per_call: Option<String>,
    pub(in crate::worker_admin) per_hour: Option<String>,
    pub(in crate::worker_admin) input: Option<String>,
    pub(in crate::worker_admin) output: Option<String>,
    pub(in crate::worker_admin) cache_read: Option<String>,
    pub(in crate::worker_admin) cache_write: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AvailableModelsQuery {
    pub first: Option<i64>,
    pub rows: Option<i64>,
    pub model_id: Option<String>,
    pub keyword: Option<String>,
    pub provider: Option<db::EndpointProvider>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AvailableModel {
    pub id: String,
    pub name: String,
    pub upstream_models: Vec<String>,
    pub winning_route_id: Option<Uuid>,
    pub model_pattern: Option<String>,
    pub endpoint_ids: Vec<Uuid>,
    pub context_length: Option<u32>,
    pub max_completion_tokens: Option<u32>,
    pub input_modalities: Option<Vec<String>>,
    pub output_modalities: Option<Vec<String>>,
    pub tools: Option<bool>,
    pub reasoning: Option<bool>,
    pub display_group: Option<String>,
    pub tuning: Vec<AvailableModelTuning>,
    pub rate: Option<ModelRate>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AvailableModelTuning {
    pub upstream_model: String,
    pub thinking_effort_override: Option<String>,
    pub embedding_dimensions_override: Option<i32>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AvailableModelsResponse {
    pub models: Vec<AvailableModel>,
    pub total: i64,
    pub first: i64,
    pub rows: i64,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct UserPageResponse {
    pub users: Vec<db::User>,
    pub total: i64,
    pub first: i64,
    pub rows: i64,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ClientKeyPageResponse {
    pub keys: Vec<ClientKey>,
    pub total: i64,
    pub first: i64,
    pub rows: i64,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct UserOptionsResponse {
    pub users: Vec<db::User>,
}
