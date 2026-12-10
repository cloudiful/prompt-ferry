use super::*;

#[utoipa::path(
    get,
    path = "/api/v1/admin/nodes",
    params(crate::worker_admin_types::TablePageQuery),
    responses(
        (status = 200, body = NodeListResponse, description = "Database processor node groups"),
        (status = 401, description = "Not authenticated"),
        (status = 403, description = "Administrator access required"),
    ),
    tag = "nodes"
)]
pub(super) async fn list_nodes(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Query(query): Query<TablePageQuery>,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Node).await {
        return response.into_response();
    }
    let first = query.first.unwrap_or(0).max(0);
    let rows = query.rows.unwrap_or(20).clamp(1, 200);
    let desired = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        db::desired_shared_valkey_revision(&state.pool),
    )
    .await;
    if !matches!(desired, Ok(Ok(Some(revision))) if revision == state.node_registry.revision()) {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let snapshot = match state.node_registry.snapshot().await {
        Ok(snapshot) => snapshot,
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let total = snapshot.len() as i64;
    let nodes = snapshot
        .into_iter()
        .skip(first as usize)
        .take(rows as usize)
        .map(NodeSummary::try_from)
        .collect::<anyhow::Result<Vec<_>>>();
    match nodes {
        Ok(nodes) => Json(NodeListResponse {
            nodes,
            total,
            first,
            rows,
            online_count: total,
            coordination: NodeCoordinationState {
                mode: "valkey".to_owned(),
                shared_valkey_configured: true,
                degraded: false,
                degraded_reason: None,
                live_node_count: total,
            },
        })
        .into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
