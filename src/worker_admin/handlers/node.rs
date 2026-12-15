use super::*;
use crate::openapi_export::schemas::ErrorEnvelope;

#[utoipa::path(
    get,
    path = "/api/v1/node",
    responses(
        (status = 200, body = NodeStatusResponse, description = "Processing node and authenticated peers"),
        (status = 401, body = ErrorEnvelope, description = "Unauthorized"),
        (status = 403, body = ErrorEnvelope, description = "Administrator required"),
        (status = 503, body = ErrorEnvelope, description = "Node status unavailable")
    ),
    tag = "node"
)]
pub(super) async fn node_status(State(state): State<AdminState>, headers: HeaderMap) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Node).await {
        return response.into_response();
    }
    let Some(status) = &state.node_status else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "service_unavailable",
            "node status unavailable",
        );
    };
    let status = status.lock().unwrap_or_else(|e| e.into_inner());
    let mut response = status.own.clone();
    let active = status.peers.values().cloned().collect::<Vec<_>>();
    let inactive = status.inactive.clone();
    drop(status);
    response.peers = active
        .into_iter()
        .map(|(_, peer, metrics)| metrics.snapshot(peer))
        .collect();
    response.disconnected_peers = inactive
        .into_iter()
        .map(|(ended, mut peer)| {
            if let Some(age) = &mut peer.health.last_received_age_ms {
                *age += ended.elapsed().as_millis() as u64;
            }
            peer
        })
        .collect();
    response.peers.sort_by_key(|peer| peer.node_id);
    Json(response).into_response()
}
