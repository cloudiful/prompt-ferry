use crate::{
    db::ConfigRepository,
    worker_admin_types::{
        ModelCatalogOverride, ModelCatalogSettings, catalog_modality, catalog_price,
    },
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

#[derive(Default)]
struct Directory {
    full: HashMap<String, Value>,
    short: HashMap<String, Option<String>>,
}

impl Directory {
    fn parse(bytes: &[u8]) -> Option<Self> {
        let mut body: Value = serde_json::from_slice(bytes).ok()?;
        let rows = body.get_mut("data")?.as_array_mut()?;
        if rows.is_empty() || rows.len() > 8192 {
            return None;
        }
        let mut directory = Self::default();
        for row in rows.drain(..) {
            let id = row["id"].as_str()?.to_owned();
            if id.is_empty() || id.len() > 512 {
                return None;
            }
            let segment = id.split_once('/').map_or(id.as_str(), |(_, s)| s);
            directory
                .short
                .entry(segment.to_owned())
                .and_modify(|v| *v = None)
                .or_insert(Some(id.clone()));
            if directory.full.insert(id, row).is_some() {
                return None;
            }
        }
        Some(directory)
    }

    fn find(&self, id: &str) -> Option<&Value> {
        self.full.get(if id.contains('/') {
            id
        } else {
            self.short.get(id)?.as_deref()?
        })
    }

    async fn fetch() -> Option<Self> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(3))
            .build()
            .ok()?;
        let mut response = client
            .get("https://openrouter.ai/api/v1/models")
            .send()
            .await
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.ok()? {
            if bytes.len() + chunk.len() > 8 * 1024 * 1024 {
                return None;
            }
            bytes.extend_from_slice(&chunk);
        }
        Self::parse(&bytes)
    }

    async fn cached() -> Option<Arc<Self>> {
        static CACHE: Mutex<Option<(Instant, Option<Arc<Directory>>)>> = Mutex::const_new(None);
        let mut cache = CACHE.lock().await;
        if let Some((until, data)) = &*cache
            && *until > Instant::now()
        {
            return data.clone();
        }
        let (ttl, data) = match Self::fetch().await {
            Some(fresh) => (21600, Some(Arc::new(fresh))),
            None => (300, cache.take().and_then(|(_, old)| old)),
        };
        *cache = Some((Instant::now() + Duration::from_secs(ttl), data.clone()));
        data
    }
}

pub(super) fn safe_field(field: &str, s: &str) -> bool {
    if field == "supported_parameters" {
        matches!(
            s,
            "tools"
                | "tool_choice"
                | "reasoning"
                | "include_reasoning"
                | "temperature"
                | "top_p"
                | "top_k"
                | "max_tokens"
                | "frequency_penalty"
                | "presence_penalty"
                | "repetition_penalty"
                | "min_p"
                | "top_a"
                | "seed"
                | "stop"
                | "logit_bias"
                | "logprobs"
                | "top_logprobs"
                | "response_format"
                | "structured_outputs"
                | "parallel_tool_calls"
                | "verbosity"
        )
    } else {
        catalog_modality(s, field == "input_modalities")
    }
}

pub(super) fn price(v: &Value) -> Option<(&str, &str)> {
    let p = &v["pricing"];
    let a = p["prompt"].as_str()?;
    let b = p["completion"].as_str()?;
    (catalog_price(a) && catalog_price(b)).then_some((a, b))
}

pub(super) struct Metadata {
    directory: Option<Arc<Directory>>,
    overrides: HashMap<String, ModelCatalogOverride>,
}

impl Metadata {
    pub(super) async fn load(repo: &ConfigRepository) -> Option<Self> {
        let config = repo
            .get_json_setting::<ModelCatalogSettings>(ModelCatalogSettings::KEY)
            .await
            .ok()?
            .unwrap_or_default();
        config.validate().ok()?;
        Some(Self::new(config).await)
    }

    async fn new(config: ModelCatalogSettings) -> Self {
        Self {
            directory: if config.automatic {
                Directory::cached().await
            } else {
                None
            },
            overrides: config
                .overrides
                .into_iter()
                .map(|v| (v.id.clone(), v))
                .collect(),
        }
    }

    pub(super) fn apply(&self, id: &str, v: &mut Value) {
        let entry = self.overrides.get(id);
        let public = self
            .directory
            .as_ref()
            .and_then(|d| d.find(id))
            .unwrap_or(&Value::Null);
        let name = entry
            .and_then(|e| e.name.as_deref())
            .or_else(|| {
                v["name"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty() && *s != id)
            })
            .or_else(|| {
                public["name"].as_str().filter(|s| {
                    !s.trim().is_empty() && s.len() <= 256 && !s.contains(char::is_control)
                })
            })
            .unwrap_or(id);
        v["name"] = name.to_owned().into();
        let positive = |x: &Value| x.as_u64().filter(|n| *n > 0);
        let context = entry
            .and_then(|e| e.context_length)
            .map(u64::from)
            .or_else(|| positive(&v["context_length"]))
            .or_else(|| positive(&v["top_provider"]["context_length"]))
            .or_else(|| positive(&public["context_length"]))
            .or_else(|| positive(&public["top_provider"]["context_length"]));
        if let Some(n) = context {
            v["context_length"] = n.into();
            if v["top_provider"].is_object() && entry.is_some_and(|e| e.context_length.is_some()) {
                v["top_provider"]["context_length"] = n.into();
            }
        }
        if let Some(n) = entry
            .and_then(|e| e.max_completion_tokens)
            .map(u64::from)
            .or_else(|| positive(&v["top_provider"]["max_completion_tokens"]))
            .or_else(|| positive(&public["top_provider"]["max_completion_tokens"]))
        {
            if !v["top_provider"].is_object() {
                v["top_provider"] = json!({});
            }
            v["top_provider"]["max_completion_tokens"] = n.into();
        }
        for (field, manual) in [
            (
                "input_modalities",
                entry.and_then(|e| e.input_modalities.as_ref()),
            ),
            (
                "output_modalities",
                entry.and_then(|e| e.output_modalities.as_ref()),
            ),
        ] {
            if manual.is_none() && v["architecture"][field].is_array() {
                continue;
            }
            if let Some(list) = manual
                .map(|l| json!(l))
                .or_else(|| safe_list(&public["architecture"], field))
            {
                if !v["architecture"].is_object() {
                    v["architecture"] = json!({});
                }
                v["architecture"][field] = list;
            }
        }
        let field = "supported_parameters";
        if !v[field].is_array()
            && let Some(list) = safe_list(public, field)
        {
            v[field] = list;
        }
        for (parameter, flag, related) in [
            (
                "tools",
                entry.and_then(|e| e.tools),
                &["tool_choice", "parallel_tool_calls"][..],
            ),
            (
                "reasoning",
                entry.and_then(|e| e.reasoning),
                &["include_reasoning", "reasoning_effort"][..],
            ),
        ] {
            if let Some(enabled) = flag {
                if !v[field].is_array() {
                    v[field] = json!([]);
                }
                if let Some(params) = v[field].as_array_mut() {
                    params.retain(|p| {
                        p != parameter
                            && (enabled || !related.contains(&p.as_str().unwrap_or_default()))
                    });
                    if enabled {
                        params.push(parameter.into());
                    }
                }
            }
        }
        let manual = entry.and_then(|e| e.prompt.as_deref().zip(e.completion.as_deref()));
        if let Some((a, b)) = manual.or_else(|| price(v)).or_else(|| price(public)) {
            let (a, b) = (a.to_owned(), b.to_owned());
            if !v["pricing"].is_object() {
                v["pricing"] = json!({});
            }
            v["pricing"]["prompt"] = a.into();
            v["pricing"]["completion"] = b.into();
        } else if let Some(p) = v.get_mut("pricing").and_then(Value::as_object_mut) {
            p.remove("prompt");
            p.remove("completion");
        }
    }
}

fn safe_list(v: &Value, field: &str) -> Option<Value> {
    Some(Value::Array(
        v[field]
            .as_array()?
            .iter()
            .filter(|x| x.as_str().is_some_and(|s| safe_field(field, s)))
            .cloned()
            .collect(),
    ))
}
