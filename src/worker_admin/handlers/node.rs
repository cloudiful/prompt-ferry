use super::*;
use crate::openapi_export::schemas::ErrorEnvelope;

#[derive(serde::Deserialize)]
pub(super) struct NodeQuery {
    incarnation: Option<uuid::Uuid>,
}

#[utoipa::path(
    get,
    path = "/api/v1/node",
    params(("incarnation" = Option<uuid::Uuid>, Query)),
    responses(
        (status = 200, body = NodeStatusResponse, description = "Processing node and authenticated peers"),
        (status = 401, body = ErrorEnvelope, description = "Unauthorized"),
        (status = 403, body = ErrorEnvelope, description = "Administrator required"),
        (status = 503, body = ErrorEnvelope, description = "Node status unavailable")
    ),
    tag = "node"
)]
pub(super) async fn node_status(
    State(state): State<AdminState>,
    headers: HeaderMap,
    query: Result<Query<NodeQuery>, axum::extract::rejection::QueryRejection>,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Node).await {
        return response.into_response();
    }
    let status = match query {
        Ok(Query(NodeQuery { incarnation: None })) => state.local_node_status(),
        Ok(Query(NodeQuery {
            incarnation: Some(id),
        })) => tokio::time::timeout(
            crate::node_registry::OPERATION_TIMEOUT,
            crate::node_registry::topology::read(&state, id),
        )
        .await
        .ok()
        .flatten(),
        Err(_) => None,
    };
    match status {
        Some(status) => Json(status).into_response(),
        None => error(
            StatusCode::SERVICE_UNAVAILABLE,
            "service_unavailable",
            "node status unavailable",
        ),
    }
}
