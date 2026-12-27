use super::*;
use crate::db::StreamDeltaBatchingSettings;
use crate::openapi_export::schemas::{
    EndpointSettingResponse, RedactionConfigSchema, RedactionCustomStringRulePageResponseSchema,
    RedactionPreviewRequestSchema, RedactionPreviewResponseSchema, RedactionScopeSchema,
    RedactionSettingResponseSchema,
};

#[utoipa::path(
    get,
    path = "/api/v1/admin/model-catalog-overrides",
    responses((status = 200, body = ModelCatalogSettings, description = "Model catalog settings")),
    tag = "settings"
)]
pub(super) async fn get_model_catalog(
    State(state): State<AdminState>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Settings).await {
        return response.into_response();
    }
    match state
        .config_repository
        .get_json_setting::<ModelCatalogSettings>(ModelCatalogSettings::KEY)
        .await
    {
        Ok(value) => Json(value.unwrap_or_default()).into_response(),
        Err(err) => internal(&state, err),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/openrouter-models",
    responses((status = 200, body = OpenRouterCatalogResponse, description = "OpenRouter model catalog")),
    tag = "settings"
)]
pub(super) async fn list_openrouter_models(
    State(state): State<AdminState>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Endpoint).await {
        return response.into_response();
    }
    match crate::worker::openrouter_catalog(&state.config_repository, &state.openrouter_catalog)
        .await
    {
        Ok(catalog) => Json(catalog).into_response(),
        Err(err) => internal(&state, err),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/openrouter-models/refresh",
    responses(
        (status = 200, body = OpenRouterCatalogResponse, description = "Refreshed OpenRouter model catalog"),
        (status = 429, description = "OpenRouter model catalog refresh is rate limited")
    ),
    tag = "settings"
)]
pub(super) async fn refresh_openrouter_models(
    State(state): State<AdminState>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Settings).await {
        return response.into_response();
    }
    match crate::worker::openrouter_refresh(&state.config_repository, &state.openrouter_catalog)
        .await
    {
        Ok(crate::worker::OpenRouterRefreshOutcome::Updated(catalog)) => {
            Json(catalog).into_response()
        }
        Ok(crate::worker::OpenRouterRefreshOutcome::RateLimited { retry_at }) => {
            let retry_after = (retry_at - chrono::Utc::now()).num_seconds().max(1);
            let mut response = error(
                StatusCode::TOO_MANY_REQUESTS,
                "openrouter_catalog_refresh_rate_limited",
                "catalog refresh is rate limited",
            );
            if let Ok(value) = axum::http::HeaderValue::from_str(&retry_after.to_string()) {
                response
                    .headers_mut()
                    .insert(axum::http::header::RETRY_AFTER, value);
            }
            response
        }
        Err(err) => internal(&state, err),
    }
}

#[utoipa::path(
    put,
    path = "/api/v1/admin/model-catalog-overrides",
    request_body = ModelCatalogSettings,
    responses((status = 200, body = ModelCatalogSettings, description = "Updated model catalog settings"), (status = 409, description = "Version conflict")),
    tag = "settings"
)]
pub(super) async fn set_model_catalog(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Json(mut body): Json<ModelCatalogSettings>,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Settings).await {
        return response.into_response();
    }
    let expected = body.version;
    let Some(version) = expected.checked_add(1) else {
        return error(
            StatusCode::CONFLICT,
            "model_catalog_conflict",
            "invalid version",
        );
    };
    body.version = version;
    let old = match state
        .config_repository
        .get_json_setting::<serde_json::Value>(ModelCatalogSettings::KEY)
        .await
    {
        Ok(value) => value,
        Err(err) => return internal(&state, err),
    };
    let conflict = || {
        error(
            StatusCode::CONFLICT,
            "model_catalog_conflict",
            "catalog changed; reload and retry",
        )
    };
    if old.as_ref().map_or(expected != 0, |v| {
        expected == 0 || v["version"].as_u64() != Some(expected.into())
    }) {
        return conflict();
    }
    if body.display_groups.is_none()
        && let Some(groups) = old.as_ref().and_then(|v| v.get("display_groups"))
    {
        body.display_groups = match serde_json::from_value(groups.clone()) {
            Ok(groups) => Some(groups),
            Err(err) => return internal(&state, err),
        };
    }
    body.display_groups = body.display_groups.filter(|groups| !groups.is_empty());
    for group in body.display_groups.iter_mut().flatten() {
        group.name = group.name.trim().to_owned();
        for id in &mut group.model_ids {
            *id = id.trim().to_owned();
        }
    }
    if let Err(msg) = body.validate() {
        return bad_request(msg);
    }
    let next = match serde_json::to_value(&body) {
        Ok(v) => v,
        Err(err) => return internal(&state, err),
    };
    match state
        .config_repository
        .replace_model_catalog(old, next)
        .await
    {
        Ok(true) => Json(body).into_response(),
        Ok(false) => conflict(),
        Err(err) => internal(&state, err),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/settings/redaction",
    params(
        ("scope" = Option<RedactionScopeSchema>, Query, description = "Redaction rule scope"),
        ("user_id" = Option<i64>, Query, description = "Target user id for user-scoped rules")
    ),
    responses(
        (status = 200, body = RedactionSettingResponseSchema, description = "Redaction settings")
    ),
    tag = "settings"
)]
pub(super) async fn get_redaction_setting(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Query(query): Query<RedactionSettingQuery>,
) -> Response {
    let user = match ensure_user(&state, &headers, UserAction::SettingsRead).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };
    let (scope, user_id) =
        match resolve_redaction_scope(&state, &user, query, UserAction::SettingsRead) {
            Ok(target) => target,
            Err(response) => return response.into_response(),
        };
    let config = match scope {
        RedactionScope::Global => match db::get_redaction_config(&state.pool).await {
            Ok(config) => config,
            Err(err) => return internal(&state, err),
        },
        RedactionScope::User => match db::get_user_redaction_config(
            &state.pool,
            user_id.expect("user redaction scope requires user id"),
        )
        .await
        {
            Ok(config) => config,
            Err(err) => return internal(&state, err),
        },
    };
    let config = config.normalized();
    Json(RedactionSettingResponse {
        scope,
        user_id,
        config,
    })
    .into_response()
}

#[utoipa::path(
    patch,
    path = "/api/v1/settings/redaction",
    params(
        ("scope" = Option<RedactionScopeSchema>, Query, description = "Redaction rule scope"),
        ("user_id" = Option<i64>, Query, description = "Target user id for user-scoped rules")
    ),
    request_body = RedactionConfigSchema,
    responses(
        (status = 200, body = RedactionSettingResponseSchema, description = "Updated redaction settings")
    ),
    tag = "settings"
)]
pub(super) async fn set_redaction_setting(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Query(query): Query<RedactionSettingQuery>,
    Json(body): Json<RedactionSettingRequest>,
) -> Response {
    let user = match ensure_user(&state, &headers, UserAction::SettingsManage).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };
    let (scope, user_id) =
        match resolve_redaction_scope(&state, &user, query, UserAction::SettingsManage) {
            Ok(target) => target,
            Err(response) => return response.into_response(),
        };
    let previous = match scope {
        RedactionScope::Global => db::get_redaction_config(&state.pool).await,
        RedactionScope::User => {
            db::get_user_redaction_config(
                &state.pool,
                user_id.expect("user redaction scope requires user id"),
            )
            .await
        }
    };
    let previous = match previous {
        Ok(config) => config,
        Err(err) => return internal(&state, err),
    };
    let previous_blob_updated_at = match db::get_redaction_config_updated_at(
        &state.pool,
        matches!(scope, RedactionScope::Global),
        user_id,
    )
    .await
    {
        Ok(value) => value,
        Err(err) => return internal(&state, err),
    };

    if let Err(err) = body.0.validate() {
        return bad_request(&err.to_string());
    }
    let mut config = body.0.normalized();
    stamp_custom_string_timestamps(
        &previous.normalized().custom_strings,
        previous_blob_updated_at,
        &mut config.custom_strings,
        Utc::now(),
    );
    let result = match scope {
        RedactionScope::Global => db::set_redaction_config(&state.pool, &config).await,
        RedactionScope::User => {
            db::set_user_redaction_config(
                &state.pool,
                user_id.expect("user redaction scope requires user id"),
                &config,
            )
            .await
        }
    };
    match result {
        Ok(()) => {
            let apply_result = match scope {
                RedactionScope::Global => redact::apply_config(&config),
                RedactionScope::User => redact::apply_user_config(
                    user_id.expect("user redaction scope requires user id"),
                    &config,
                ),
            };
            if let Err(err) = apply_result {
                return bad_request(&err.to_string());
            }
            state
                .redaction_enabled
                .store(redact::has_any_enabled(), Ordering::SeqCst);
            Json(RedactionSettingResponse {
                scope,
                user_id,
                config,
            })
            .into_response()
        }
        Err(err) => internal(&state, err),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/settings/redaction/preview",
    request_body = RedactionPreviewRequestSchema,
    responses(
        (status = 200, body = RedactionPreviewResponseSchema, description = "Redaction preview")
    ),
    tag = "settings"
)]
pub(super) async fn preview_redaction(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Json(body): Json<RedactionPreviewRequestBody>,
) -> Response {
    let user = match ensure_user(&state, &headers, UserAction::SettingsRead).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };
    let mut request = body.request;
    if let Some(user_id) = body.effective_user_id {
        for scope in [RedactionScope::Global, RedactionScope::User] {
            let query = RedactionSettingQuery {
                scope: Some(scope),
                user_id: Some(user_id),
            };
            if let Err(response) =
                resolve_redaction_scope(&state, &user, query, UserAction::SettingsRead)
            {
                return response.into_response();
            }
        }
        let Ok((global, private)) = tokio::try_join!(
            db::get_redaction_config(&state.pool),
            db::get_user_redaction_config(&state.pool, user_id)
        ) else {
            return bad_request("saved preview unavailable");
        };
        let effective = global.effective_with(&private);
        request.enabled = effective.enabled;
        request.rules = effective.rules;
        request.custom_strings = effective.custom_strings;
        for rule in &mut request.custom_strings {
            rule.id = None;
        }
    }
    match redact::preview(&request) {
        Ok(mut preview) => {
            if body.effective_user_id.is_some() {
                for finding in &mut preview.findings {
                    finding.normalized_key.clear();
                }
            }
            Json(RedactionPreviewResponseBody { preview }).into_response()
        }
        Err(_) if body.effective_user_id.is_some() => bad_request("saved preview unavailable"),
        Err(err) => bad_request(&err.to_string()),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/settings/redaction/custom-strings",
    params(
        ("scope" = Option<RedactionScopeSchema>, Query, description = "Redaction rule scope"),
        ("user_id" = Option<i64>, Query, description = "Target user id for user-scoped rules"),
        ("first" = Option<i64>, Query, description = "Zero-based offset"),
        ("rows" = Option<i64>, Query, description = "Page size, default 10"),
        ("search" = Option<String>, Query, description = "Pattern substring search")
    ),
    responses(
        (status = 200, body = RedactionCustomStringRulePageResponseSchema, description = "Paged custom string rules")
    ),
    tag = "settings"
)]
pub(super) async fn list_redaction_custom_strings(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Query(query): Query<RedactionRulePageQuery>,
) -> Response {
    let user = match ensure_user(&state, &headers, UserAction::SettingsRead).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };
    let (scope, user_id) = match resolve_redaction_scope(
        &state,
        &user,
        RedactionSettingQuery {
            scope: query.scope,
            user_id: query.user_id,
        },
        UserAction::SettingsRead,
    ) {
        Ok(target) => target,
        Err(response) => return response.into_response(),
    };
    let (first, rows) = normalize_redaction_page(query.first, query.rows);
    match db::list_redaction_custom_string_rules(
        &state.pool,
        matches!(scope, RedactionScope::Global),
        user_id,
        first,
        rows,
        query.search.as_deref(),
    )
    .await
    {
        Ok((items, total)) => Json(RedactionCustomStringRulePageResponse {
            items: items
                .into_iter()
                .map(|item| RedactionCustomStringRuleRow {
                    array_index: item.array_index,
                    pattern: item.pattern,
                    match_type: item.match_type,
                    scope: item.scope,
                    created_at: item.created_at,
                    updated_at: item.updated_at,
                })
                .collect(),
            total,
            first,
            rows,
        })
        .into_response(),
        Err(err) => internal(&state, err),
    }
}

fn resolve_redaction_scope(
    state: &AdminState,
    user: &SessionUser,
    query: RedactionSettingQuery,
    action: UserAction,
) -> Result<(RedactionScope, Option<i64>), ApiError> {
    let can_control = crate::authz::check(
        &state.authorizer,
        user.user_id,
        user.is_admin,
        crate::authz::Operation::Control(ControlAction::Settings),
    )
    .is_allowed();
    if !crate::authz::check(
        &state.authorizer,
        user.user_id,
        user.is_admin,
        crate::authz::Operation::User(action),
    )
    .is_allowed()
    {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "forbidden",
        ));
    }
    let scope = query.scope.unwrap_or(if can_control {
        RedactionScope::Global
    } else {
        RedactionScope::User
    });
    match scope {
        RedactionScope::Global if !can_control => Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "admin required for global redaction rules",
        )),
        RedactionScope::Global => Ok((scope, None)),
        RedactionScope::User => {
            let target_user_id = query.user_id.unwrap_or(user.user_id);
            if !can_control && target_user_id != user.user_id {
                return Err(ApiError::new(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    "cannot access another user's redaction rules",
                ));
            }
            Ok((scope, Some(target_user_id)))
        }
    }
}

fn normalize_redaction_page(first: Option<i64>, rows: Option<i64>) -> (i64, i64) {
    (first.unwrap_or(0).max(0), rows.unwrap_or(10).clamp(1, 100))
}

#[utoipa::path(
    get,
    path = "/api/v1/settings/request-content-logging",
    responses((status = 200, body = RequestContentLoggingResponse, description = "Request content logging")),
    tag = "settings"
)]
pub(super) async fn get_request_content_logging(
    State(state): State<AdminState>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Settings).await {
        return response.into_response();
    }
    Json(state.request_content_logging.read().await.clone()).into_response()
}

#[utoipa::path(
    patch,
    path = "/api/v1/settings/request-content-logging",
    request_body = RequestContentLoggingRequest,
    responses((status = 200, body = RequestContentLoggingResponse, description = "Updated request content logging")),
    tag = "settings"
)]
pub(super) async fn set_request_content_logging(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Json(body): Json<RequestContentLoggingRequest>,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Settings).await {
        return response.into_response();
    }
    let normalized = RequestContentLoggingResponse {
        mode: body.mode,
        raw_retention_days: body.raw_retention_days,
    };

    let pool = state.config_repository.pool();
    match db::set_request_content_logging(pool, &normalized).await {
        Ok(config) => {
            *state.request_content_logging.write().await = config.clone();
            if let Ok(retention) = db::get_usage_retention(pool).await {
                *state.usage_retention.write().await = retention;
            }
            return Json(config).into_response();
        }
        Err(err) => return internal(&state, err),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/settings/usage-retention",
    responses((status = 200, body = UsageRetentionSettings, description = "Usage content retention")),
    tag = "settings"
)]
pub(super) async fn get_usage_retention(
    State(state): State<AdminState>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Settings).await {
        return response.into_response();
    }
    Json(state.usage_retention.read().await.clone()).into_response()
}

#[utoipa::path(
    patch,
    path = "/api/v1/settings/usage-retention",
    request_body = UsageRetentionSettings,
    responses((status = 200, body = UsageRetentionSettings, description = "Updated usage content retention")),
    tag = "settings"
)]
pub(super) async fn set_usage_retention(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Json(body): Json<UsageRetentionSettings>,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Settings).await {
        return response.into_response();
    }

    let pool = state.config_repository.pool();
    match db::set_usage_retention(pool, &body).await {
        Ok(config) => {
            *state.usage_retention.write().await = config.clone();
            state
                .request_content_logging
                .write()
                .await
                .raw_retention_days = config.raw_retention_days;
            return Json(config).into_response();
        }
        Err(err) => return internal(&state, err),
    }
}

fn normalize_stream_delta_batching_settings(
    mut value: db::StreamDeltaBatchingSettings,
) -> db::StreamDeltaBatchingSettings {
    value.flush_window_ms = value.flush_window_ms.clamp(1, 1_000);
    value.max_buffer_chars = value.max_buffer_chars.clamp(1, 8_192);
    value.max_buffer_bytes = value.max_buffer_bytes.clamp(1, 65_536);
    value
}

#[utoipa::path(
    get,
    path = "/api/v1/settings/stream-delta-batching",
    responses((status = 200, body = StreamDeltaBatchingSettings, description = "Stream delta batching settings")),
    tag = "settings"
)]
pub(super) async fn get_stream_delta_batching(
    State(state): State<AdminState>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Settings).await {
        return response.into_response();
    }
    Json(state.stream_delta_batching.read().await.clone()).into_response()
}

#[utoipa::path(
    patch,
    path = "/api/v1/settings/stream-delta-batching",
    request_body = StreamDeltaBatchingSettings,
    responses((status = 200, body = StreamDeltaBatchingSettings, description = "Updated stream delta batching settings")),
    tag = "settings"
)]
pub(super) async fn set_stream_delta_batching(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Json(body): Json<db::StreamDeltaBatchingSettings>,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Settings).await {
        return response.into_response();
    }
    let normalized = normalize_stream_delta_batching_settings(body);
    match state
        .config_repository
        .set_json_setting("stream_delta_batching", &normalized)
        .await
    {
        Ok(()) => {
            *state.stream_delta_batching.write().await = normalized.clone();
            Json(normalized).into_response()
        }
        Err(err) => internal(&state, err),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/settings/cross-model-replay",
    responses((status = 200, body = CrossModelReplaySetting, description = "Cross-model replay preference")),
    tag = "settings"
)]
pub(super) async fn get_cross_model_replay(
    State(state): State<AdminState>,
    headers: HeaderMap,
) -> Response {
    let user = match ensure_user(&state, &headers, UserAction::SettingsRead).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };
    match state.user_store.cross_model_replay(user.user_id).await {
        Ok(enabled) => Json(CrossModelReplaySetting { enabled }).into_response(),
        Err(err) => internal(&state, err),
    }
}

#[utoipa::path(
    patch,
    path = "/api/v1/settings/cross-model-replay",
    request_body = CrossModelReplaySetting,
    responses((status = 204, description = "Cross-model replay preference updated")),
    tag = "settings"
)]
pub(super) async fn set_cross_model_replay(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Json(body): Json<CrossModelReplaySetting>,
) -> Response {
    let user = match ensure_user(&state, &headers, UserAction::SettingsManage).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };
    match state
        .user_store
        .set_cross_model_replay(user.user_id, body.enabled)
        .await
    {
        Ok(()) => {
            let _ = publish_snapshot(&state).await;
            StatusCode::NO_CONTENT.into_response()
        }
        Err(err) => internal(&state, err),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/settings/endpoint",
    responses((status = 200, body = EndpointSettingResponse, description = "Endpoint preference")),
    tag = "settings"
)]
pub(super) async fn get_endpoint_setting(
    State(state): State<AdminState>,
    headers: HeaderMap,
) -> Response {
    let user = match ensure_user(&state, &headers, UserAction::SettingsRead).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };

    let pool = state.config_repository.pool();
    match db::get_user_endpoint_setting(pool, user.user_id).await {
        Ok(endpoint_id) => {
            return Json(serde_json::json!({ "endpoint_id": endpoint_id })).into_response();
        }
        Err(err) => return internal(&state, err),
    }
}

#[utoipa::path(
    patch,
    path = "/api/v1/settings/endpoint",
    request_body = EndpointSettingRequest,
    responses((status = 204, description = "Endpoint preference updated")),
    tag = "settings"
)]
pub(super) async fn set_endpoint_setting(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Json(body): Json<EndpointSettingRequest>,
) -> Response {
    let user = match ensure_user(&state, &headers, UserAction::SettingsManage).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };

    let pool = state.config_repository.pool();
    match db::set_user_endpoint_setting(pool, user.user_id, body.endpoint_id).await {
        Ok(()) => {
            let _ = publish_snapshot(&state).await;
            return StatusCode::NO_CONTENT.into_response();
        }
        Err(err) => return internal(&state, err),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/settings/relay-ip-whitelist",
    responses((status = 200, body = RelayIpPolicyResponse, description = "Ingress IP whitelist")),
    tag = "settings"
)]
pub(super) async fn get_relay_ip_whitelist(
    State(state): State<AdminState>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Settings).await {
        return response.into_response();
    }
    match state
        .config_repository
        .get_json_setting::<RelayIpPolicy>("relay_ip_whitelist")
        .await
    {
        Ok(policy) => Json(RelayIpPolicyResponse::from(policy.unwrap_or_default())).into_response(),
        Err(err) => internal(&state, err),
    }
}

#[utoipa::path(
    patch,
    path = "/api/v1/settings/relay-ip-whitelist",
    request_body = RelayIpPolicy,
    responses((status = 200, body = RelayIpPolicyResponse, description = "Updated ingress IP whitelist")),
    tag = "settings"
)]
pub(super) async fn set_relay_ip_whitelist(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Json(body): Json<RelayIpPolicy>,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Settings).await {
        return response.into_response();
    }
    let policy = match validate_relay_ip_policy(body) {
        Ok(policy) => policy,
        Err(response) => return response.into_response(),
    };
    if let Err(err) = state
        .config_repository
        .set_json_setting("relay_ip_whitelist", &policy)
        .await
    {
        return internal(&state, err);
    }
    // The access policy is committed. A failed publication would leave the
    // relays running with the previous policy, so it is reported instead of
    // being ignored.
    if let Err(err) = publish_snapshot(&state).await {
        return internal(&state, err);
    }
    Json(RelayIpPolicyResponse::from(policy)).into_response()
}

#[utoipa::path(
    get,
    path = "/api/v1/settings/model-route-whitelist",
    responses((status = 200, body = ModelRouteWhitelistResponse, description = "Model route whitelist")),
    tag = "settings"
)]
pub(super) async fn get_model_route_whitelist(
    State(state): State<AdminState>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Settings).await {
        return response.into_response();
    }
    match state
        .config_repository
        .get_bool_setting("model_route_whitelist_enabled", true)
        .await
    {
        Ok(enabled) => Json(ModelRouteWhitelistResponse { enabled }).into_response(),
        Err(err) => internal(&state, err),
    }
}

#[utoipa::path(
    patch,
    path = "/api/v1/settings/model-route-whitelist",
    request_body = ModelRouteWhitelistRequest,
    responses((status = 200, body = ModelRouteWhitelistResponse, description = "Updated model route whitelist")),
    tag = "settings"
)]
pub(super) async fn set_model_route_whitelist(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Json(body): Json<ModelRouteWhitelistRequest>,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Settings).await {
        return response.into_response();
    }
    if let Err(err) = state
        .config_repository
        .set_bool_setting("model_route_whitelist_enabled", body.enabled)
        .await
    {
        return internal(&state, err);
    }
    state
        .model_route_whitelist_enabled
        .store(body.enabled, Ordering::SeqCst);
    Json(ModelRouteWhitelistResponse {
        enabled: body.enabled,
    })
    .into_response()
}

async fn shared_valkey_response(
    state: &AdminState,
    configured: bool,
    url: Option<&str>,
    ttl_seconds: u64,
    desired_revision: Option<i64>,
) -> Response {
    let applied_revision = state.shared_valkey.revision();
    let restart_required =
        desired_revision.is_some_and(|desired| Some(desired) != applied_revision);
    let workers_restart_required = match desired_revision {
        None => Some(0),
        Some(desired) if Some(desired) == applied_revision => {
            match state.node_registry.snapshot().await {
                Ok(snapshot) => Some(
                    snapshot
                        .iter()
                        .filter(|member| member.revision.parse::<i64>().ok() != Some(desired))
                        .count() as i64,
                ),
                Err(_) => None,
            }
        }
        Some(_) => None,
    };
    Json(SharedValkeySettingsResponse {
        configured,
        url_masked: url.map(db::mask_shared_valkey_url),
        ttl_seconds,
        desired_revision,
        applied_revision,
        restart_required,
        workers_restart_required,
    })
    .into_response()
}

#[utoipa::path(
    get,
    path = "/api/v1/settings/shared-valkey",
    responses((status = 200, body = SharedValkeySettingsResponse, description = "Shared Valkey settings; the URL is masked and the desired/applied revisions expose restart status")),
    tag = "settings"
)]
pub(super) async fn get_shared_valkey(
    State(state): State<AdminState>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Settings).await {
        return response.into_response();
    }

    let Some(manager) = state.relay_secret_manager.as_ref() else {
        return internal(
            &state,
            anyhow::anyhow!("worker encryption key is unavailable"),
        );
    };
    let persisted = match db::get_shared_valkey_persisted(&state.pool).await {
        Ok(value) => value,
        Err(err) => return internal(&state, err),
    };
    let config = match db::SharedValkeyConfig::from_persisted(persisted, manager) {
        Ok(config) => config,
        Err(err) => return internal(&state, err),
    };
    shared_valkey_response(
        &state,
        config.is_configured(),
        config.url(),
        config.ttl_seconds(),
        config.revision(),
    )
    .await
}

#[utoipa::path(
    patch,
    path = "/api/v1/settings/shared-valkey",
    request_body = SharedValkeySettingsRequest,
    responses((status = 200, body = SharedValkeySettingsResponse, description = "Persisted shared Valkey settings; every running worker stays on its applied revision until it restarts")),
    tag = "settings"
)]
pub(super) async fn set_shared_valkey(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Json(body): Json<SharedValkeySettingsRequest>,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Settings).await {
        return response.into_response();
    }

    let Some(manager) = state.relay_secret_manager.as_ref() else {
        return internal(
            &state,
            anyhow::anyhow!("worker encryption key is unavailable"),
        );
    };
    if matches!(&body.url, Some(SharedValkeySecretPatch::Clear)) {
        return error(
            StatusCode::BAD_REQUEST,
            "shared_valkey_required",
            "shared Valkey is required for database nodes",
        );
    }
    let existing_persisted = match db::get_shared_valkey_persisted(&state.pool).await {
        Ok(value) => value,
        Err(err) => return internal(&state, err),
    };
    let existing_config = if matches!(
        &body.url,
        Some(SharedValkeySecretPatch::Replace { .. } | SharedValkeySecretPatch::Clear)
    ) {
        None
    } else {
        match db::SharedValkeyConfig::from_persisted(existing_persisted.clone(), manager) {
            Ok(config) => Some(config),
            Err(err) => return internal(&state, err),
        }
    };
    if let Err(err) = db::validate_shared_valkey_ttl(body.ttl_seconds) {
        return bad_request(&err.to_string());
    }
    if let Some(SharedValkeySecretPatch::Replace { value }) = &body.url
        && let Err(err) = db::validate_shared_valkey_url(value.trim())
    {
        return bad_request(&err.to_string());
    }
    let url_plaintext = match &body.url {
        Some(SharedValkeySecretPatch::Clear) => None,
        Some(SharedValkeySecretPatch::Replace { value }) => Some(value.trim().to_string()),
        _ => existing_config
            .as_ref()
            .and_then(|config| config.url())
            .map(str::to_string),
    };
    if url_plaintext
        .as_deref()
        .is_none_or(|url| url.trim().is_empty())
    {
        return error(
            StatusCode::BAD_REQUEST,
            "shared_valkey_required",
            "shared Valkey is required for database nodes",
        );
    }
    // The write is serialized inside the database and carries the revision
    // this request read. A concurrent writer wins the lock first and this
    // request reports a conflict instead of overwriting the newer value.
    let expected_revision = existing_persisted
        .as_ref()
        .map(|persisted| persisted.revision);
    let outcome = match db::save_shared_valkey_settings(
        &state.pool,
        manager,
        url_plaintext.as_deref(),
        body.ttl_seconds,
        expected_revision,
    )
    .await
    {
        Ok(outcome) => outcome,
        Err(err) => return internal(&state, err),
    };
    let persisted = match outcome {
        db::SharedValkeyWriteOutcome::Written(persisted) => persisted,
        db::SharedValkeyWriteOutcome::Conflict { current_revision } => {
            return error(
                StatusCode::CONFLICT,
                "shared_valkey_conflict",
                &format!(
                    "the shared Valkey settings changed concurrently (current revision {:?}); \
                     reload and retry",
                    current_revision
                ),
            );
        }
    };
    shared_valkey_response(
        &state,
        persisted.url.is_some(),
        url_plaintext.as_deref(),
        persisted.ttl_seconds,
        Some(persisted.revision),
    )
    .await
}
