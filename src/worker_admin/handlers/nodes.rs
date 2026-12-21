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

fn parse_routing_node_id(node_id: &str) -> Result<String, Response> {
    if node_id.len() == 36
        && uuid::Uuid::parse_str(node_id).is_ok_and(|parsed| parsed.to_string() == node_id)
    {
        Ok(node_id.to_string())
    } else {
        Err(error(
            StatusCode::BAD_REQUEST,
            "invalid_node_id",
            "node id is invalid",
        ))
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/nodes/{node_id}/routing-policy",
    params(("node_id" = String, Path)),
    responses(
        (status = 200, body = NodeRoutingPolicyResponse, description = "Routing policy of the node"),
        (status = 400, description = "Invalid node id"),
        (status = 401, description = "Not authenticated"),
        (status = 403, description = "Administrator access required"),
    ),
    tag = "nodes"
)]
pub(super) async fn get_node_routing_policy(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(node_id): Path<String>,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Node).await {
        return response.into_response();
    }
    let node_id = match parse_routing_node_id(&node_id) {
        Ok(node_id) => node_id,
        Err(response) => return response,
    };
    match db::get_node_routing_policy(&state.pool, &node_id).await {
        Ok(Some(policy)) => Json(NodeRoutingPolicyResponse::from(policy)).into_response(),
        Ok(None) => Json(NodeRoutingPolicyResponse::unconfigured(node_id)).into_response(),
        Err(err) => internal(&state, err),
    }
}

#[utoipa::path(
    put,
    path = "/api/v1/admin/nodes/{node_id}/routing-policy",
    params(("node_id" = String, Path)),
    request_body = NodeRoutingPolicyRequest,
    responses(
        (status = 200, body = NodeRoutingPolicyResponse, description = "Updated routing policy of the node"),
        (status = 400, description = "Invalid node id or policy"),
        (status = 401, description = "Not authenticated"),
        (status = 403, description = "Administrator access required"),
    ),
    tag = "nodes"
)]
pub(super) async fn set_node_routing_policy(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(node_id): Path<String>,
    Json(body): Json<NodeRoutingPolicyRequest>,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Node).await {
        return response.into_response();
    }
    let node_id = match parse_routing_node_id(&node_id) {
        Ok(node_id) => node_id,
        Err(response) => return response,
    };
    let policy = crate::protocol::NodeRoutingPolicy {
        source_node_id: node_id,
        mode: body.mode,
        priority: body.priority,
        weights: body.weights,
    };
    if let Err(message) = db::validate_node_routing_policy(&policy) {
        return error(
            StatusCode::BAD_REQUEST,
            "invalid_node_routing_policy",
            &message,
        );
    }
    if let Err(err) = db::set_node_routing_policy(&state.pool, &policy).await {
        if err
            .to_string()
            .contains(db::NODE_ROUTING_POLICY_TOTAL_TOO_LARGE)
        {
            return error(
                StatusCode::BAD_REQUEST,
                "invalid_node_routing_policy",
                "total routing policy size exceeds the limit",
            );
        }
        return internal(&state, err);
    }
    if let Err(err) = publish_snapshot(&state).await {
        return internal(&state, err);
    }
    Json(NodeRoutingPolicyResponse::from(policy)).into_response()
}

#[utoipa::path(
    delete,
    path = "/api/v1/admin/nodes/{node_id}/routing-policy",
    params(("node_id" = String, Path)),
    responses(
        (status = 200, body = NodeRoutingPolicyResponse, description = "Routing policy cleared"),
        (status = 400, description = "Invalid node id"),
        (status = 401, description = "Not authenticated"),
        (status = 403, description = "Administrator access required"),
    ),
    tag = "nodes"
)]
pub(super) async fn delete_node_routing_policy(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(node_id): Path<String>,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Node).await {
        return response.into_response();
    }
    let node_id = match parse_routing_node_id(&node_id) {
        Ok(node_id) => node_id,
        Err(response) => return response,
    };
    if let Err(err) = db::delete_node_routing_policy(&state.pool, &node_id).await {
        return internal(&state, err);
    }
    if let Err(err) = publish_snapshot(&state).await {
        return internal(&state, err);
    }
    Json(NodeRoutingPolicyResponse::unconfigured(node_id)).into_response()
}
