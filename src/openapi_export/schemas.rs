use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct ErrorEnvelope {
    pub error: ErrorBody,
}

#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct ErrorBody {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct EndpointSettingResponse {
    pub endpoint_id: Option<uuid::Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RedactionInputKindSchema {
    Text,
    GitDiff,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub(crate) struct RedactionRulesSchema {
    pub secret: bool,
    pub domain: bool,
    pub url: bool,
    pub email: bool,
    pub ip: bool,
    pub cidr: bool,
    pub phone: bool,
    pub person: bool,
    pub organization: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CustomStringMatchSchema {
    Exact,
    Contains,
    Regex,
    Word,
    WholeLine,
    Wildcard,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CustomStringScopeSchema {
    Text,
    Line,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub(crate) struct CustomStringRuleSchema {
    pub id: Option<String>,
    pub pattern: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub disabled: bool,
    pub match_type: CustomStringMatchSchema,
    pub scope: CustomStringScopeSchema,
    pub created_at: Option<chrono::DateTime<chrono::Utc>>,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub(crate) struct RedactionConfigSchema {
    pub enabled: bool,
    pub rules: RedactionRulesSchema,
    pub custom_strings: Vec<CustomStringRuleSchema>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RedactionScopeSchema {
    Global,
    User,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub(crate) struct RedactionSettingResponseSchema {
    pub scope: RedactionScopeSchema,
    pub user_id: Option<i64>,
    pub config: RedactionConfigSchema,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub(crate) struct RedactionCustomStringRuleRowSchema {
    pub array_index: i64,
    pub pattern: String,
    pub match_type: String,
    pub scope: String,
    pub created_at: Option<chrono::DateTime<chrono::Utc>>,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub(crate) struct RedactionCustomStringRulePageResponseSchema {
    pub items: Vec<RedactionCustomStringRuleRowSchema>,
    pub total: i64,
    pub first: i64,
    pub rows: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub(crate) struct RedactionPreviewRequestSchema {
    pub effective_user_id: Option<i64>,
    pub text: String,
    pub input_kind: RedactionInputKindSchema,
    pub enabled: bool,
    pub rules: RedactionRulesSchema,
    pub custom_strings: Vec<CustomStringRuleSchema>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub(crate) struct RedactionFindingSchema {
    pub kind: String,
    pub source: String,
    pub match_text: String,
    pub normalized_key: String,
    pub confidence: f64,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub(crate) struct AppliedReplacementSchema {
    pub kind: String,
    pub replacement: String,
    pub strategy: String,
    pub display_value: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub(crate) struct RedactionStatsSchema {
    pub total_findings: usize,
    pub applied_replacements: usize,
    pub dropped_findings: usize,
    pub llm_configured: bool,
    pub llm_request_failed: bool,
    pub llm_candidates_accepted: usize,
    pub llm_candidates_rejected: usize,
    pub llm_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub(crate) struct RedactionPreviewSchema {
    pub redacted_text: String,
    pub findings: Vec<RedactionFindingSchema>,
    pub applied_replacements: Vec<AppliedReplacementSchema>,
    pub stats: RedactionStatsSchema,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub(crate) struct RedactionPreviewResponseSchema {
    pub preview: RedactionPreviewSchema,
}
