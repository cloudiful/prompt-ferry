use crate::{db, routing::normalize_upstream_model};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use uuid::Uuid;

pub(super) struct Catalog {
    pub(super) metadata: Option<super::metadata::Metadata>,
    endpoints: HashMap<Uuid, HashMap<String, (usize, Value)>>,
}

impl Catalog {
    pub(super) fn new(routes: &[db::RouteConfig]) -> Self {
        Self {
            metadata: None,
            endpoints: routes
                .iter()
                .map(|r| (r.route_id, HashMap::new()))
                .collect(),
        }
    }

    pub(super) fn insert(&mut self, endpoint: Uuid, index: usize, item: Value) {
        let Some(id) = item["id"].as_str().filter(|id| !id.trim().is_empty()) else {
            return;
        };
        let Some(models) = self.endpoints.get_mut(&endpoint) else {
            return;
        };
        if models.get(id).is_none_or(|(rank, _)| index < *rank) {
            models.insert(id.to_owned(), (index, item));
        }
    }

    pub(super) fn discover(
        &self,
        candidates: &[db::ModelRouteCandidate],
        whitelist: bool,
        now: u16,
    ) -> Vec<Value> {
        let mut originals = BTreeMap::new();
        for (id, model) in self.endpoints.values().flatten() {
            let entry = originals.entry(id.as_str()).or_insert(model);
            if model.0 < entry.0 {
                *entry = model;
            }
        }
        let mut ids = originals.keys().copied().collect::<BTreeSet<_>>();
        ids.extend(
            candidates
                .iter()
                .map(|rule| rule.model_pattern.trim())
                .filter(|id| !id.is_empty() && !id.contains('*')),
        );
        let mut discovered: Vec<Value> = ids
            .into_iter()
            .filter_map(|id| {
                let Some(rule) = db::winning_model_route(candidates, id) else {
                    return originals.get(id).filter(|_| !whitelist).map(|item| {
                        self.enrich(id, Some(&item.1), super::metadata::ReferenceMode::Auto)
                    });
                };
                let mode = super::metadata::reference_mode(rule.capability_overrides.as_ref());
                let mut sources = Vec::new();
                let mut advertised = false;
                let mut rewritten = false;
                for target in &rule.targets {
                    if !db::candidate_target_is_active(target, now) {
                        continue;
                    }
                    let Some(models) = self.endpoints.get(&target.endpoint_id) else {
                        continue;
                    };
                    let upstream = normalize_upstream_model(target.upstream_model.as_deref());
                    let name = upstream.as_deref().unwrap_or(id);
                    rewritten |= name != id;
                    advertised |= models.contains_key(id);
                    sources.push(self.enrich(name, models.get(name).map(|(_, item)| item), mode));
                }
                if sources.is_empty() || (rule.model_pattern.contains('*') && !advertised) {
                    return None;
                }
                let mut model = merge(id, sources, rewritten);
                if let super::metadata::ReferenceMode::Manual(reference) = mode
                    && let Some(metadata) = &self.metadata
                {
                    metadata.apply_reference(id, reference, &mut model);
                }
                if let Some(entry) = &rule.capability_overrides {
                    super::metadata::apply_fields(id, &mut model, Some(entry), &Value::Null);
                }
                Some(model)
            })
            .collect();
        if self.metadata.is_some() || !candidates.is_empty() {
            let mut names = HashMap::new();
            for item in &discovered {
                names.insert(item["id"].as_str().unwrap_or_default().to_owned(), 1);
            }
            for item in &discovered {
                if item["name"] != item["id"]
                    && let Some(name) = item["name"].as_str()
                {
                    *names.entry(name.to_owned()).or_default() += 1;
                }
            }
            for item in &mut discovered {
                if super::metadata::price(item).is_none()
                    && let Some(p) = item.get_mut("pricing").and_then(Value::as_object_mut)
                {
                    p.remove("prompt");
                    p.remove("completion");
                }
                if item["name"].as_str().is_some_and(|s| names[s] > 1) {
                    item["name"] = item["id"].clone();
                }
            }
        }
        discovered
    }

    fn enrich(
        &self,
        id: &str,
        item: Option<&Value>,
        mode: super::metadata::ReferenceMode<'_>,
    ) -> Value {
        let mut model = item.cloned().unwrap_or_else(
            || json!({"id":id,"name":id,"object":"model","owned_by":"prompt-ferry"}),
        );
        if let Some(metadata) = &self.metadata {
            match mode {
                super::metadata::ReferenceMode::Auto => metadata.apply(id, &mut model),
                super::metadata::ReferenceMode::Off | super::metadata::ReferenceMode::Manual(_) => {
                    metadata.apply_legacy(id, &mut model)
                }
            }
        }
        model
    }
}

pub(super) fn merge(id: &str, mut sources: Vec<Value>, rewritten: bool) -> Value {
    if !rewritten && sources.len() == 1 {
        return sources.pop().unwrap();
    }
    let mut model = json!({"id": id, "name": id, "object": "model", "owned_by": "prompt-ferry"});
    if !rewritten
        && sources.iter().all(|s| s["name"] == sources[0]["name"])
        && sources[0]["name"].is_string()
    {
        model["name"] = sources[0]["name"].clone();
    }
    for (parent, field) in [
        (None, "context_length"),
        (Some("top_provider"), "max_completion_tokens"),
        (Some("top_provider"), "context_length"),
    ] {
        let minimum = sources.iter().try_fold(u64::MAX, |limit, source| {
            let object = parent.map_or(source, |key| &source[key]);
            object[field]
                .as_u64()
                .filter(|v| *v > 0)
                .map(|v| limit.min(v))
        });
        if let Some(minimum) = minimum {
            match parent {
                Some(key) => model[key][field] = minimum.into(),
                None => model[field] = minimum.into(),
            }
        }
    }
    for field in [
        "input_modalities",
        "output_modalities",
        "supported_parameters",
    ] {
        let lists = sources
            .iter()
            .map(|item| {
                if field == "supported_parameters" {
                    item[field].as_array()
                } else {
                    item["architecture"][field].as_array()
                }
            })
            .collect::<Option<Vec<_>>>();
        if let Some(lists) = lists {
            let common = lists[0]
                .iter()
                .filter(|v| {
                    v.as_str()
                        .is_some_and(|s| super::metadata::safe_field(field, s))
                        && lists.iter().skip(1).all(|list| list.contains(v))
                })
                .cloned()
                .collect();
            if field == "supported_parameters" {
                model[field] = Value::Array(common);
            } else {
                model["architecture"][field] = Value::Array(common);
            }
        }
    }
    for field in ["prompt", "completion"] {
        if let Some(price) = super::metadata::amount(&sources[0], field)
            && sources
                .iter()
                .all(|item| super::metadata::amount(item, field) == Some(price))
        {
            model["pricing"][field] = price.into();
        }
    }
    model
}
