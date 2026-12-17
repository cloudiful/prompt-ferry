use crate::{db, routing::normalize_upstream_model};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use uuid::Uuid;

pub(super) struct Catalog {
    endpoints: HashMap<Uuid, HashMap<String, (usize, Value)>>,
}

impl Catalog {
    pub(super) fn new(routes: &[db::RouteConfig]) -> Self {
        Self {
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
        ids.into_iter()
            .filter_map(|id| {
                let Some(rule) = db::winning_model_route(candidates, id) else {
                    return originals
                        .get(id)
                        .filter(|_| !whitelist)
                        .map(|item| item.1.clone());
                };
                let mut sources = Vec::new();
                let mut target_count = 0;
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
                    target_count += 1;
                    advertised |= models.contains_key(id);
                    if let Some((_, item)) = models.get(name) {
                        sources.push(item);
                    }
                }
                if target_count == 0 || (rule.model_pattern.contains('*') && !advertised) {
                    return None;
                }
                if !rewritten
                    && target_count == 1
                    && let [item] = sources.as_slice()
                {
                    return Some((*item).clone());
                }
                let mut model =
                    json!({"id": id, "name": id, "object": "model", "owned_by": "prompt-ferry"});
                if sources.len() == target_count {
                    inherit(&mut model, &sources);
                }
                Some(model)
            })
            .collect()
    }
}

fn inherit(model: &mut Value, sources: &[&Value]) {
    for (parent, field) in [
        (None, "context_length"),
        (Some("top_provider"), "max_completion_tokens"),
        (Some("top_provider"), "context_length"),
    ] {
        let minimum = sources.iter().try_fold(u64::MAX, |limit, source| {
            let object = parent.map_or(*source, |key| &source[key]);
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
                .filter(|v| v.is_string() && lists.iter().skip(1).all(|list| list.contains(v)))
                .cloned()
                .collect();
            if field == "supported_parameters" {
                model[field] = Value::Array(common);
            } else {
                model["architecture"][field] = Value::Array(common);
            }
        }
    }
    let price = &sources[0]["pricing"];
    if price.is_object() && sources.iter().all(|item| &item["pricing"] == price) {
        model["pricing"] = price.clone();
    }
}
