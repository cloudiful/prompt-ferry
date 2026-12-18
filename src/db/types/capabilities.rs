use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RouteCapabilities {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(minimum = 1, maximum = 100000000)]
    pub context_length: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(minimum = 1, maximum = 100000000)]
    pub max_completion_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_modalities: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_modalities: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion: Option<String>,
}

impl RouteCapabilities {
    pub(crate) fn from_patch(patch: &serde_json::Map<String, Value>) -> anyhow::Result<Self> {
        let fields: Self = serde_json::from_value(Value::Object(patch.clone()))?;
        fields.validate().map_err(anyhow::Error::msg)?;
        Ok(fields)
    }

    pub(crate) fn extract(item: &Value) -> Self {
        use crate::worker_admin_types::{catalog_modality, catalog_price};
        let tokens = |v: &Value| {
            v.as_u64()
                .filter(|n| (1..=100_000_000).contains(n))
                .map(|n| n as u32)
        };
        let supported = |key: &str| {
            item["supported_parameters"]
                .as_array()
                .map(|list| list.iter().any(|v| v == key))
        };
        let modalities = |field: &str, input| {
            let mut values = Vec::new();
            for s in item["architecture"][field]
                .as_array()?
                .iter()
                .filter_map(Value::as_str)
            {
                if catalog_modality(s, input) && !values.iter().any(|x| x == s) {
                    values.push(s.to_owned());
                }
            }
            (!values.is_empty()).then_some(values)
        };
        let price = |field: &str| {
            item["pricing"][field]
                .as_str()
                .filter(|s| catalog_price(s))
                .map(str::to_owned)
        };
        Self {
            name: item["name"]
                .as_str()
                .filter(|s| {
                    !s.is_empty()
                        && s.trim() == *s
                        && s.len() <= 256
                        && !s.contains(char::is_control)
                })
                .map(str::to_owned),
            context_length: tokens(&item["context_length"])
                .or_else(|| tokens(&item["top_provider"]["context_length"])),
            max_completion_tokens: tokens(&item["top_provider"]["max_completion_tokens"]),
            tools: supported("tools"),
            reasoning: supported("reasoning"),
            input_modalities: modalities("input_modalities", true),
            output_modalities: modalities("output_modalities", false),
            prompt: price("prompt"),
            completion: price("completion"),
        }
    }
    pub fn storage(&self) -> anyhow::Result<Option<Value>> {
        if self == &Self::default() {
            return Ok(None);
        }
        self.validate().map_err(anyhow::Error::msg)?;
        Ok(Some(serde_json::to_value(self)?))
    }
}
