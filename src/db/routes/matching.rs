use super::*;

pub fn model_pattern_matches(pattern: &str, model: &str) -> bool {
    model_pattern_specificity(pattern, model).is_some()
}

pub async fn get_route(pool: &PgPool, route_id: uuid::Uuid) -> Result<Option<RouteConfig>> {
    let mut tx = crate::db::endpoints::route_snapshot(pool).await?;
    let route = sqlx::query_file!("src/sql/routes/get_route.sql", route_id,)
        .fetch_optional(&mut *tx)
        .await?
        .map(|row| RouteConfig {
            embedding_dimensions_override: None,
            route_id: row.route_id,
            user_id: row.user_id,
            model_route_rule_id: None,
            base_url: row.base_url,
            api_key: row.api_key,
            endpoint_key_id: None,
            endpoint_key_label: None,
            api_keys: Vec::new(),
            key_lb_enabled: row.key_lb_enabled,
            native_api: parse_native_api(&row.native_api),
            upstream_model: None,
            route_selection_reason: crate::db::RouteSelectionReason::Default,
            provider: crate::db::EndpointProvider::from_str_or_default(&row.provider),
            service_tier: crate::db::normalize_service_tier(row.service_tier.as_deref()),
            proxy_url: row.proxy_url,
            // Issue #392 Phase K: direct lookup never normalizes.
            dev_system_normalize: false,
            // Issue #566: direct lookup never enables the thinking adaption.
            thinking_downgrade_enabled: false,
            // Issue #464: direct lookup follows the caller.
            thinking_effort_override: None,
            compact_mode: crate::db::CompactMode::Passthrough,
            // Issue #1004 P1: stamped from the token-id existence query.
            has_oauth_token: false,
        });
    match route {
        Some(route) => Ok(
            crate::db::endpoints::attach_route_config_credentials(tx, vec![route])
                .await?
                .into_iter()
                .next(),
        ),
        None => Ok(None),
    }
}

pub async fn cleanup_orphan_model_routes(pool: &PgPool) -> Result<u64> {
    use sea_orm::ConnectionTrait;

    let statement = cleanup_statement();
    let db = crate::db::seaorm::postgres_connection(pool);
    let result = db
        .execute(&statement)
        .await
        .map_err(crate::db::seaorm::native_error)?;
    Ok(result.rows_affected())
}

fn cleanup_statement() -> sea_orm::sea_query::DeleteStatement {
    use sea_orm::sea_query::{Expr, ExprTrait, Query};
    let targets = crate::db::entities::postgres::model_route_targets::Entity;
    let rules = crate::db::entities::postgres::model_endpoint_rules::Entity;
    Query::delete()
        .from_table(rules)
        .and_where(Expr::not_exists(
            Query::select()
                .expr(Expr::val(1))
                .from(targets)
                .and_where(
                    Expr::col((
                        crate::db::entities::postgres::model_route_targets::Entity,
                        crate::db::entities::postgres::model_route_targets::Column::RuleId,
                    ))
                    .eq(Expr::col((
                        crate::db::entities::postgres::model_endpoint_rules::Entity,
                        crate::db::entities::postgres::model_endpoint_rules::Column::RuleId,
                    ))),
                )
                .to_owned(),
        ))
        .to_owned()
}

pub(super) fn model_pattern_specificity(pattern: &str, model: &str) -> Option<(u8, usize)> {
    let pattern = pattern.trim();
    if pattern == "*" {
        return Some((0, 0));
    }
    if let Some(prefix) = pattern.strip_suffix('*') {
        return model.starts_with(prefix).then_some((1, prefix.len()));
    }
    (pattern == model).then_some((2, pattern.len()))
}

pub(super) fn route_precedence_key(
    candidate: &ModelRouteCandidate,
    specificity: (u8, usize),
) -> (u8, u8, usize, DateTime<Utc>) {
    (
        if candidate.scope == "user" { 1 } else { 0 },
        specificity.0,
        specificity.1,
        candidate.updated_at,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn model_pattern_supports_exact_prefix_and_wildcard() {
        assert_eq!(
            model_pattern_specificity("gpt-5.5", "gpt-5.5"),
            Some((2, 7))
        );
        assert_eq!(
            model_pattern_specificity("gpt-5.4-*", "gpt-5.4-mini"),
            Some((1, 8))
        );
        assert_eq!(model_pattern_specificity("*", "anything"), Some((0, 0)));
        assert_eq!(model_pattern_specificity("gpt-5.4-*", "gpt-5.5"), None);
    }

    #[test]
    fn route_precedence_prefers_user_scope_before_admin() {
        let user_candidate = ModelRouteCandidate {
            capability_overrides: None,
            rule_id: uuid::Uuid::new_v4(),
            scope: "user".to_string(),
            owner_user_id: Some(1),
            model_pattern: "gpt-*".to_string(),
            routing_strategy: crate::db::ModelRouteRoutingStrategy::ResponsesSessionAffinity,
            updated_at: Utc::now(),
            targets: Vec::new(),
        };
        let admin_candidate = ModelRouteCandidate {
            scope: "admin".to_string(),
            owner_user_id: None,
            ..user_candidate.clone()
        };

        let user_key = route_precedence_key(&user_candidate, (1, 4));
        let admin_key = route_precedence_key(&admin_candidate, (2, 5));
        assert!(user_key > admin_key);
    }

    #[test]
    fn route_precedence_prefers_exact_then_longer_prefix() {
        let candidate = ModelRouteCandidate {
            capability_overrides: None,
            rule_id: uuid::Uuid::new_v4(),
            scope: "admin".to_string(),
            owner_user_id: None,
            model_pattern: String::new(),
            routing_strategy: crate::db::ModelRouteRoutingStrategy::ResponsesSessionAffinity,
            updated_at: Utc::now(),
            targets: Vec::new(),
        };

        assert!(
            route_precedence_key(&candidate, (2, 7)) > route_precedence_key(&candidate, (1, 10))
        );
        assert!(
            route_precedence_key(&candidate, (1, 10)) > route_precedence_key(&candidate, (1, 5))
        );
        assert!(
            route_precedence_key(&candidate, (1, 5)) > route_precedence_key(&candidate, (0, 0))
        );
    }
}
