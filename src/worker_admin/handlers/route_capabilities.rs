use super::*;
use crate::endpoint_models::EndpointModelSnapshot;
use crate::worker::{Metadata, preview_capabilities};
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RoutePreviewRequest {
    routes: Vec<RoutePreviewDraft>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RoutePreviewDraft {
    model_pattern: String,
    targets: Vec<RoutePreviewTarget>,
    #[serde(default)]
    openrouter_model: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RoutePreviewTarget {
    endpoint_id: Uuid,
    upstream_model: Option<String>,
    #[serde(default)]
    active_windows: Vec<db::ActiveWindow>,
}

#[derive(Serialize, ToSchema)]
pub struct RoutePreviewResponse {
    routes: Vec<RoutePreviewResult>,
}

#[derive(Serialize, ToSchema, Default)]
pub struct RoutePreviewResult {
    inherited: db::RouteCapabilities,
    incomplete: bool,
    openrouter_model: Option<String>,
    openrouter_status: Option<RouteOpenRouterStatus>,
}

struct Source {
    windows: Vec<db::ActiveWindow>,
    enabled: bool,
    catalog: Option<EndpointModelSnapshot>,
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/model-routes/preview",
    request_body = RoutePreviewRequest,
    responses((status = 200, body = RoutePreviewResponse, description = "Inherited route capabilities in request order")),
    tag = "model-routes"
)]
pub(super) async fn preview_model_routes(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Json(mut body): Json<RoutePreviewRequest>,
) -> Response {
    for action in [ControlAction::ModelRoute, ControlAction::Endpoint] {
        if let Err(response) = ensure_admin(&state, &headers, action).await {
            return response.into_response();
        }
    }
    let invalid = || {
        error(
            StatusCode::BAD_REQUEST,
            "invalid_preview",
            "invalid route preview or batch exceeds limits",
        )
    };
    if body.routes.len() > 100 || body.routes.iter().map(|r| r.targets.len()).sum::<usize>() > 512 {
        return invalid();
    }
    let now = db::worker_local_minutes_now();
    let mut ids = HashMap::<Uuid, bool>::new();
    for route in &mut body.routes {
        if route.model_pattern.len() > 512 {
            return invalid();
        }
        if let Some(model) = route.openrouter_model.as_deref()
            && db::RouteCapabilities::validate_openrouter_model(model).is_err()
        {
            return invalid();
        }
        for target in &mut route.targets {
            if target
                .upstream_model
                .as_ref()
                .is_some_and(|s| s.len() > 512)
            {
                return invalid();
            }
            let Ok(windows) = db::normalize_request_windows(&target.active_windows) else {
                return invalid();
            };
            target.active_windows = windows;
            if !route.model_pattern.contains('*')
                && !route.model_pattern.trim().is_empty()
                && db::is_active_at(&target.active_windows, now)
            {
                *ids.entry(target.endpoint_id).or_default() |= !target.active_windows.is_empty();
            }
        }
    }
    if ids.len() > 100 {
        return invalid();
    }
    if ids.is_empty() {
        return Json(RoutePreviewResponse {
            routes: body.routes.iter().map(|_| Default::default()).collect(),
        })
        .into_response();
    }
    let load = async {
        let state = &state;
        let mut sources = HashMap::new();
        let mut requests = futures::stream::iter(ids)
            .map(|(id, active_override)| async move {
                let probe = state.config_repository.endpoint_probe(id).await.ok()??;
                let endpoint = &probe.endpoint;
                let catalog = if endpoint.enabled
                    && (active_override || db::is_active_at(&endpoint.active_windows, now))
                {
                    tokio::time::timeout(
                        Duration::from_secs(4),
                        endpoints::endpoint_catalog(state, &probe, endpoint.native_api),
                    )
                    .await
                    .ok()
                    .and_then(Result::ok)
                } else {
                    None
                };
                Some((
                    endpoint.endpoint_id,
                    Source {
                        enabled: endpoint.enabled,
                        windows: probe.endpoint.active_windows,
                        catalog,
                    },
                ))
            })
            .buffer_unordered(6);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
        while let Ok(Some(result)) = tokio::time::timeout_at(deadline, requests.next()).await {
            if let Some((id, source)) = result {
                sources.insert(id, source);
            }
        }
        sources
    };
    let (sources, metadata) = tokio::join!(
        load,
        tokio::time::timeout(
            Duration::from_secs(6),
            Metadata::load(&state.config_repository, &state.openrouter_catalog,)
        )
    );
    let metadata = metadata.ok().flatten();
    let routes = body
        .routes
        .iter()
        .map(|route| route.preview(&sources, metadata.as_ref(), now))
        .collect();
    Json(RoutePreviewResponse { routes }).into_response()
}

impl RoutePreviewDraft {
    fn preview(
        &self,
        sources: &HashMap<Uuid, Source>,
        metadata: Option<&Metadata>,
        now: u16,
    ) -> RoutePreviewResult {
        let id = self.model_pattern.trim();
        if id.is_empty() || id.contains('*') {
            return Default::default();
        }
        let mut result = RoutePreviewResult::default();
        let mut active = Vec::new();
        for target in &self.targets {
            if !db::is_active_at(&target.active_windows, now) {
                continue;
            }
            let Some(source) = sources.get(&target.endpoint_id) else {
                result.incomplete = true;
                return result;
            };
            let windows = if target.active_windows.is_empty() {
                &source.windows
            } else {
                &target.active_windows
            };
            if !source.enabled || !db::is_active_at(windows, now) {
                continue;
            }
            let name = target
                .upstream_model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(id);
            if name.contains('*') {
                return Default::default();
            }
            result.incomplete |= source.catalog.is_none() || metadata.is_none();
            active.push((
                name,
                source
                    .catalog
                    .as_ref()
                    .and_then(|c| c.capabilities.get(name)),
            ));
        }
        let outcome = preview_capabilities(id, active, metadata, self.openrouter_model.as_deref());
        result.inherited = outcome.capabilities;
        result.openrouter_model = outcome.openrouter_model;
        result.openrouter_status = outcome.openrouter_status;
        result
    }
}
