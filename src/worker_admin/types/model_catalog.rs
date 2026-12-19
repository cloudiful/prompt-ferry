use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use utoipa::ToSchema;

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ModelCatalogSettings {
    pub version: u32,
    pub automatic: bool,
    pub overrides: Vec<ModelCatalogOverride>,
}

#[derive(Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ModelCatalogOverride {
    pub id: String,
    pub name: Option<String>,
    pub context_length: Option<u32>,
    pub max_completion_tokens: Option<u32>,
    pub input_modalities: Option<Vec<String>>,
    pub output_modalities: Option<Vec<String>>,
    pub tools: Option<bool>,
    pub reasoning: Option<bool>,
    pub prompt: Option<String>,
    pub completion: Option<String>,
}

pub(crate) fn catalog_price(value: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    value.len() <= 48
        && value
            .split_once('.')
            .map_or_else(|| digits(value), |(a, b)| digits(a) && digits(b))
}

pub(crate) fn catalog_modality(value: &str, input: bool) -> bool {
    matches!(value, "text" | "image" | "audio" | "video") || (input && value == "file")
}

impl Default for ModelCatalogSettings {
    fn default() -> Self {
        Self {
            version: 0,
            automatic: true,
            overrides: Vec::new(),
        }
    }
}

impl ModelCatalogSettings {
    pub(crate) const KEY: &str = "model_catalog_overrides_v1";

    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        if self.overrides.len() > 512 || serde_json::to_vec(self).map_or(true, |v| v.len() > 262144)
        {
            return Err("catalog exceeds 512 entries or 256 KiB");
        }
        let mut ids = HashSet::new();
        for item in &self.overrides {
            let valid = |v: &str| {
                !v.is_empty() && v.len() <= 256 && v.trim() == v && !v.contains(char::is_control)
            };
            if !valid(&item.id)
                || item.id.contains('*')
                || !ids.insert(&item.id)
                || item.name.as_deref().is_some_and(|s| !valid(s))
            {
                return Err("invalid or duplicate model ID or invalid name");
            }
            if item.prompt.is_some() != item.completion.is_some() {
                return Err("both USD token prices must be unsigned decimals");
            }
            crate::db::RouteCapabilities::from(item.clone()).validate()?;
        }
        Ok(())
    }
}

impl crate::db::RouteCapabilities {
    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        if self.name.as_deref().is_some_and(|s| {
            s.is_empty() || s.len() > 256 || s.trim() != s || s.contains(char::is_control)
        }) {
            return Err("invalid name");
        }
        if [self.context_length, self.max_completion_tokens]
            .into_iter()
            .flatten()
            .any(|n| !(1..=100_000_000).contains(&n))
        {
            return Err("token limits must be between 1 and 100000000");
        }
        for (list, input) in [
            (&self.input_modalities, true),
            (&self.output_modalities, false),
        ] {
            if let Some(list) = list
                && (list.is_empty()
                    || list.iter().collect::<HashSet<_>>().len() != list.len()
                    || list.iter().any(|s| !catalog_modality(s, input)))
            {
                return Err("invalid or duplicate modalities");
            }
        }
        if [self.prompt.as_deref(), self.completion.as_deref()]
            .into_iter()
            .flatten()
            .any(|s| !catalog_price(s))
        {
            return Err("both USD token prices must be unsigned decimals");
        }
        if let Some(model) = &self.openrouter_model {
            Self::validate_openrouter_model(model)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OpenRouterCatalogModel {
    pub id: String,
    pub name: String,
    pub context_length: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OpenRouterCatalogStatus {
    Disabled,
    Refreshing,
    Ready,
    Stale,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct OpenRouterCatalogError {
    pub category: String,
    pub status: Option<u16>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OpenRouterCatalogResponse {
    pub automatic: bool,
    pub available: bool,
    pub models: Vec<OpenRouterCatalogModel>,
    pub status: OpenRouterCatalogStatus,
    pub updated_at: Option<DateTime<Utc>>,
    pub error: Option<OpenRouterCatalogError>,
    pub retry_at: Option<DateTime<Utc>>,
}
