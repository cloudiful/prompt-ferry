use super::*;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::db::config_repository::client_keys::parse_client_key_identifier;
use crate::openapi_export::schemas::ErrorEnvelope;

#[utoipa::path(
    get,
    path = "/api/v1/me/client-keys",
    operation_id = "me_list_client_keys",
    params(TablePageQuery),
    responses(
        (status = 200, body = ClientKeyPageResponse, description = "Current user client keys"),
        (status = 401, body = ErrorEnvelope, description = "Unauthorized")
    ),
    tag = "me"
)]
pub(super) async fn list_client_keys(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Query(query): Query<TablePageQuery>,
) -> Response {
    let user = match ensure_user(&state, &headers, UserAction::ClientKeyManage).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };
    let first = query.first.unwrap_or(0).max(0);
    let rows = query.rows.unwrap_or(20).clamp(1, 200);
    match state
        .config_repository
        .list_client_keys_page(user.user_id, first, rows)
        .await
    {
        Ok((total, keys)) => Json(ClientKeyPageResponse {
            keys: keys.into_iter().map(Into::into).collect(),
            total,
            first,
            rows,
        })
        .into_response(),
        Err(err) => internal(&state, err),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/me/client-keys",
    operation_id = "me_create_client_key",
    request_body = CreateClientKeyRequest,
    responses(
        (status = 200, body = CreateClientKeyResponse, description = "Created current user client key"),
        (status = 400, body = ErrorEnvelope, description = "Client key limit exceeded"),
        (status = 401, body = ErrorEnvelope, description = "Unauthorized")
    ),
    tag = "me"
)]
pub(super) async fn create_client_key(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Json(body): Json<CreateClientKeyRequest>,
) -> Response {
    let user = match ensure_user(&state, &headers, UserAction::ClientKeyManage).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };
    let label = body.label.as_deref();
    match state
        .config_repository
        .create_client_key(user.user_id, label, true)
        .await
    {
        Ok(created) => {
            let _ = publish_snapshot(&state).await;
            Json(CreateClientKeyResponse::from(created)).into_response()
        }
        Err(err) => internal(&state, err),
    }
}

#[utoipa::path(
    patch,
    path = "/api/v1/me/client-keys/{key_id}",
    operation_id = "me_update_client_key",
    params(("key_id" = String, Path, description = "Client key UUID; legacy numeric identifiers are also accepted")),
    request_body = UpdateClientKeyRequest,
    responses(
        (status = 200, body = ClientKey, description = "Updated current user client key"),
        (status = 401, body = ErrorEnvelope, description = "Unauthorized"),
        (status = 404, body = ErrorEnvelope, description = "Key not found")
    ),
    tag = "me"
)]
pub(super) async fn update_client_key(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(key_id): Path<String>,
    Json(body): Json<UpdateClientKeyRequest>,
) -> Response {
    let user = match ensure_user(&state, &headers, UserAction::ClientKeyManage).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };
    let identifier = match parse_client_key_identifier(&key_id) {
        Ok(identifier) => identifier,
        Err(_) => return bad_request("invalid client key identifier"),
    };
    let uuid_key_id = match state
        .config_repository
        .resolve_client_key_identifier(user.user_id, identifier)
        .await
    {
        Ok(Some(uuid)) => uuid,
        Ok(None) => return error(StatusCode::NOT_FOUND, "not_found", "key not found"),
        Err(err) => return internal(&state, err),
    };
    match state
        .config_repository
        .update_client_key(user.user_id, uuid_key_id, body.label, body.enabled)
        .await
    {
        Ok(Some(key)) => {
            let _ = publish_snapshot(&state).await;
            Json(ClientKey::from(key)).into_response()
        }
        Ok(None) => error(StatusCode::NOT_FOUND, "not_found", "key not found"),
        Err(err) => internal(&state, err),
    }
}

#[utoipa::path(
    delete,
    path = "/api/v1/me/client-keys/{key_id}",
    operation_id = "me_delete_client_key",
    params(("key_id" = String, Path, description = "Client key UUID; legacy numeric identifiers are also accepted")),
    responses(
        (status = 204, description = "Deleted current user client key"),
        (status = 401, body = ErrorEnvelope, description = "Unauthorized"),
        (status = 404, body = ErrorEnvelope, description = "Key not found")
    ),
    tag = "me"
)]
pub(super) async fn delete_client_key(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(key_id): Path<String>,
) -> Response {
    let user = match ensure_user(&state, &headers, UserAction::ClientKeyManage).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };
    let identifier = match parse_client_key_identifier(&key_id) {
        Ok(identifier) => identifier,
        Err(_) => return bad_request("invalid client key identifier"),
    };
    let uuid_key_id = match state
        .config_repository
        .resolve_client_key_identifier(user.user_id, identifier)
        .await
    {
        Ok(Some(uuid)) => uuid,
        Ok(None) => return error(StatusCode::NOT_FOUND, "not_found", "key not found"),
        Err(err) => return internal(&state, err),
    };
    match state
        .config_repository
        .delete_client_key(user.user_id, uuid_key_id)
        .await
    {
        Ok(true) => {
            let _ = publish_snapshot(&state).await;
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(false) => error(StatusCode::NOT_FOUND, "not_found", "key not found"),
        Err(err) => internal(&state, err),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/me/models",
    operation_id = "me_list_models",
    params(AvailableModelsQuery),
    responses(
        (status = 200, body = AvailableModelsResponse, description = "Available models for current user"),
        (status = 401, body = ErrorEnvelope, description = "Unauthorized")
    ),
    tag = "me"
)]
pub(super) async fn list_available_models(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Query(query): Query<AvailableModelsQuery>,
) -> Response {
    let user = match ensure_user(&state, &headers, UserAction::ModelRead).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };

    let first = query.first.unwrap_or(0).max(0);
    let rows = query.rows.unwrap_or(20).clamp(1, 200);
    match available_models(&state, user.user_id, &query).await {
        Ok(models) => {
            let total = i64::try_from(models.len()).unwrap_or(i64::MAX);
            let mut models: Vec<_> = models
                .into_iter()
                .skip(usize::try_from(first).unwrap_or(usize::MAX))
                .take(usize::try_from(rows).unwrap_or(usize::MAX))
                .collect();
            let ids: Vec<_> = models.iter().map(|m| m.id.clone()).collect();
            let prices = match db::pricing::current_many(&state.pool, &ids).await {
                Ok(prices) => prices,
                Err(err) => return internal(&state, err),
            };
            let mut rates: HashMap<_, _> = prices
                .into_iter()
                .map(|p| (p.model.clone(), ModelRate::from(p)))
                .collect();
            for model in &mut models {
                model.rate = rates.remove(&model.id);
            }
            Json(AvailableModelsResponse {
                models,
                total,
                first,
                rows,
            })
            .into_response()
        }
        Err(err) => internal(&state, err),
    }
}

async fn available_models(
    state: &AdminState,
    user_id: i64,
    query: &AvailableModelsQuery,
) -> anyhow::Result<Vec<AvailableModel>> {
    let whitelist_enabled = state
        .model_route_whitelist_enabled
        .load(std::sync::atomic::Ordering::SeqCst);
    // Issue #375 Phase G: per-route endpoint proxy pool for model listing.
    // `direct` is reused unchanged for direct routes; proxy routes resolve a
    // pooled client via `endpoint_models::client_for_route`. Invalid proxy
    // fails closed (no silent direct fallback) with userinfo already scrubbed.
    let direct = reqwest::Client::new();
    let routes = db::list_visible_endpoints(&state.pool, user_id).await?;
    let visible: HashMap<_, _> = routes
        .iter()
        .map(|route| (route.route_id, route.provider))
        .collect();
    let candidates = db::model_route_candidates(&state.pool, user_id).await?;
    let mut ids = BTreeMap::<String, BTreeSet<_>>::new();
    for candidate in &candidates {
        let mut targets = candidate
            .targets
            .iter()
            .filter(|target| visible.contains_key(&target.endpoint_id));
        if !candidate.model_pattern.contains('*') {
            if targets.next().is_some() {
                ids.entry(candidate.model_pattern.clone()).or_default();
            }
        } else if whitelist_enabled {
            for target in targets.cloned() {
                let route = db::RouteConfig {
                    // Issue #1032: model listing carries the target dimension
                    // override; `None` inherits the caller's dimensions.
                    embedding_dimensions_override: target.embedding_dimensions_override,
                    route_id: target.endpoint_id,
                    user_id,
                    model_route_rule_id: Some(candidate.rule_id),
                    base_url: target.base_url,
                    api_key: target.api_key,
                    endpoint_key_id: None,
                    endpoint_key_label: None,
                    api_keys: target.api_keys,
                    key_lb_enabled: target.key_lb_enabled,
                    native_api: target.native_api,
                    upstream_model: target.upstream_model,
                    route_selection_reason: db::RouteSelectionReason::Default,
                    provider: target.provider,
                    service_tier: target.service_tier,
                    proxy_url: target
                        .proxy_url_override
                        .clone()
                        .or_else(|| target.proxy_url.clone()),
                    // Issue #392 Phase K: model listing never normalizes.
                    dev_system_normalize: false,
                    // Issue #464: model listing follows the caller.
                    thinking_effort_override: None,
                    compact_mode: crate::db::CompactMode::Passthrough,
                    thinking_downgrade_enabled: false,
                    // Issue #1004 P1: carry the non-secret subscription
                    // eligibility of the target.
                    has_oauth_token: target.has_oauth_token,
                };
                let snapshot = state
                    .endpoint_model_cache
                    .load_or_fetch(&route, &|route| {
                        let direct = direct.clone();
                        let route = route.clone();
                        async move {
                            let client = crate::endpoint_models::client_for_route(&route, &direct)
                                .map_err(|message| anyhow::anyhow!("{message}"))?;
                            crate::endpoint_models::fetch_endpoint_model_ids(&client, &route).await
                        }
                    })
                    .await?
                    .unwrap_or_default();
                for model_id in snapshot.model_ids().filter(|model_id| {
                    db::model_pattern_matches(&candidate.model_pattern, model_id)
                }) {
                    ids.entry(model_id.to_string()).or_default();
                }
            }
        }
    }
    if !whitelist_enabled {
        for route in routes {
            let snapshot = state
                .endpoint_model_cache
                .load_or_fetch(&route, &|route| {
                    let direct = direct.clone();
                    let route = route.clone();
                    async move {
                        let client = crate::endpoint_models::client_for_route(&route, &direct)
                            .map_err(|message| anyhow::anyhow!("{message}"))?;
                        crate::endpoint_models::fetch_endpoint_model_ids(&client, &route).await
                    }
                })
                .await?
                .unwrap_or_default();
            for model_id in snapshot.model_ids() {
                ids.entry(model_id.to_owned())
                    .or_default()
                    .insert(route.route_id);
            }
        }
    }
    let catalog = state
        .config_repository
        .get_json_setting::<ModelCatalogSettings>(ModelCatalogSettings::KEY)
        .await?
        .unwrap_or_default();
    let groups: HashMap<_, _> = catalog
        .display_groups
        .iter()
        .flatten()
        .flat_map(|group| group.model_ids.iter().map(|id| (id, &group.name)))
        .enumerate()
        .map(|(rank, (id, name))| (id, (rank, name)))
        .collect();
    let overrides: HashMap<_, _> = catalog
        .overrides
        .iter()
        .map(|entry| (&entry.id, entry))
        .collect();
    let mut models = Vec::new();
    for (id, mut endpoint_ids) in ids.into_iter().filter(|(id, _)| !id.contains('*')) {
        let mut upstream_models = Vec::new();
        let mut tuning = Vec::new();
        let winner = db::winning_model_route(&candidates, &id);
        if let Some(rule) = winner {
            endpoint_ids.clear();
            let mut seen = HashSet::new();
            let mut variants = HashSet::new();
            for target in &rule.targets {
                if visible.contains_key(&target.endpoint_id) {
                    endpoint_ids.insert(target.endpoint_id);
                    let name = target.upstream_model.as_deref().unwrap_or(&id);
                    if seen.insert(name) {
                        upstream_models.push(name.to_string());
                    }
                    if variants.insert((
                        name,
                        &target.thinking_effort_override,
                        target.embedding_dimensions_override,
                    )) {
                        tuning.push(AvailableModelTuning {
                            upstream_model: name.to_owned(),
                            thinking_effort_override: target.thinking_effort_override.clone(),
                            embedding_dimensions_override: target.embedding_dimensions_override,
                        });
                    }
                }
            }
        } else if !whitelist_enabled {
            upstream_models.push(id.clone());
        }
        if !upstream_models.is_empty() {
            let route = winner.and_then(|rule| rule.capability_overrides.as_ref());
            let configured = overrides
                .get(&id)
                .filter(|_| upstream_models == [id.as_str()]);
            models.push(AvailableModel {
                name: id.clone(),
                winning_route_id: winner.map(|rule| rule.rule_id),
                model_pattern: winner.map(|rule| rule.model_pattern.clone()),
                endpoint_ids: endpoint_ids.into_iter().collect(),
                context_length: route
                    .and_then(|c| c.context_length)
                    .or_else(|| configured.and_then(|c| c.context_length)),
                max_completion_tokens: route
                    .and_then(|c| c.max_completion_tokens)
                    .or_else(|| configured.and_then(|c| c.max_completion_tokens)),
                input_modalities: route
                    .and_then(|c| c.input_modalities.clone())
                    .or_else(|| configured.and_then(|c| c.input_modalities.clone())),
                output_modalities: route
                    .and_then(|c| c.output_modalities.clone())
                    .or_else(|| configured.and_then(|c| c.output_modalities.clone())),
                tools: route
                    .and_then(|c| c.tools)
                    .or_else(|| configured.and_then(|c| c.tools)),
                reasoning: route
                    .and_then(|c| c.reasoning)
                    .or_else(|| configured.and_then(|c| c.reasoning)),
                display_group: groups.get(&id).map(|(_, name)| (*name).clone()),
                id,
                upstream_models,
                tuning,
                rate: None,
            });
        }
    }
    if let Some(id) = &query.model_id {
        models.retain(|model| &model.id == id);
    }
    if let Some(provider) = &query.provider {
        models.retain(|model| {
            model
                .endpoint_ids
                .iter()
                .any(|id| visible.get(id) == Some(provider))
        });
    }
    if let Some(keyword) = query
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        let keyword = keyword.to_lowercase();
        models.retain(|model| {
            model.id.to_lowercase().contains(&keyword)
                || model
                    .upstream_models
                    .iter()
                    .any(|name| name.to_lowercase().contains(&keyword))
        });
    }
    models.sort_by_key(|model| groups.get(&model.id).map_or(usize::MAX, |(rank, _)| *rank));
    Ok(models)
}
