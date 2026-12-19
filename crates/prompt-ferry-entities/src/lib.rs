//! Native SeaORM entities for migrated configuration and authentication tables.
//!
//! The batch covers the PostgreSQL configuration, user and client-key tables
//! tables. Each
//! entity module carries its own native schema declaration: the entity model is
//! the column contract, and the colocated `sea_query` statements add the checks
//! and indexes that entity attributes cannot express. No entity declares a
//! `Relation`, so no foreign key is ever generated; the applied foreign keys stay
//! owned by the existing migration contract.

pub mod postgres;

#[cfg(test)]
mod tests {
    use sea_orm::sea_query::PostgresQueryBuilder;

    use super::postgres::client_keys;
    use super::postgres::config_archive_audit;
    use super::postgres::endpoint_api_keys;
    use super::postgres::mcp_servers;
    use super::postgres::model_endpoint_rules;
    use super::postgres::model_route_targets;
    use super::postgres::provider_endpoints;
    use super::postgres::users;

    #[test]
    fn postgres_conversation_override_declaration_matches_applied_table() {
        let table = super::postgres::conversation_endpoint_overrides::create_table_statement()
            .to_string(PostgresQueryBuilder);
        for expected in [
            "\"conversation_id\" uuid NOT NULL PRIMARY KEY",
            "\"endpoint_id\" uuid NOT NULL",
            "\"created_by_user_id\" bigint",
            "\"created_at\" timestamp with time zone NOT NULL DEFAULT CURRENT_TIMESTAMP",
            "\"updated_at\" timestamp with time zone NOT NULL DEFAULT CURRENT_TIMESTAMP",
            "\"endpoint_key_id\" uuid",
        ] {
            assert!(table.contains(expected), "missing {expected}: {table}");
        }
        for absent in ["FOREIGN KEY", "CHECK", "UNIQUE"] {
            assert!(!table.contains(absent), "{table}");
        }
        let indexes = super::postgres::conversation_endpoint_overrides::create_index_statements();
        assert_eq!(indexes.len(), 2);
        assert!(
            indexes[0]
                .to_string(PostgresQueryBuilder)
                .contains("idx_conversation_endpoint_overrides_endpoint_id")
        );
        assert!(
            indexes[1]
                .to_string(PostgresQueryBuilder)
                .contains("idx_conversation_endpoint_overrides_endpoint_key_id")
        );
    }

    #[test]
    fn postgres_user_redaction_declaration_matches_applied_table() {
        let sql = super::postgres::user_redaction_configs::create_table_statement()
            .to_string(PostgresQueryBuilder);
        for expected in [
            "\"user_id\" bigint NOT NULL PRIMARY KEY",
            "\"config\" jsonb NOT NULL",
            "\"updated_at\" timestamp with time zone NOT NULL DEFAULT CURRENT_TIMESTAMP",
        ] {
            assert!(sql.contains(expected), "missing {expected}: {sql}");
        }
        for absent in ["FOREIGN KEY", "CHECK", "UNIQUE", "serial"] {
            assert!(!sql.contains(absent), "unexpected {absent}: {sql}");
        }
    }

    #[test]
    fn credential_and_user_setting_postgres_declarations_preserve_nullability_and_defaults() {
        use super::postgres::{endpoint_oauth_tokens, user_endpoint_settings};
        let token = endpoint_oauth_tokens::create_table_statement().to_string(PostgresQueryBuilder);
        for expected in [
            "\"endpoint_id\" uuid NOT NULL",
            "\"access_token\" text,",
            "\"refresh_token\" text,",
            "\"expires_at\" timestamp with time zone,",
            "\"invalidated_at\" timestamp with time zone,",
            "\"created_at\" timestamp with time zone NOT NULL DEFAULT CURRENT_TIMESTAMP",
            "\"updated_at\" timestamp with time zone NOT NULL DEFAULT CURRENT_TIMESTAMP",
            "PRIMARY KEY",
        ] {
            assert!(token.contains(expected), "missing {expected}: {token}");
        }
        assert!(!token.contains("FOREIGN KEY"));
        let setting =
            user_endpoint_settings::create_table_statement().to_string(PostgresQueryBuilder);
        for expected in [
            "\"user_id\" bigint NOT NULL",
            "\"endpoint_id\" uuid,",
            "\"updated_at\" timestamp with time zone NOT NULL DEFAULT CURRENT_TIMESTAMP",
            "PRIMARY KEY",
        ] {
            assert!(setting.contains(expected), "missing {expected}: {setting}");
        }
        assert!(!setting.contains("FOREIGN KEY"));
    }

    #[test]
    fn postgres_provider_endpoint_declaration_matches_the_applied_table() {
        let table = provider_endpoints::create_table_statement().to_owned();
        let sql = table.to_string(PostgresQueryBuilder);
        for expected in [
            "\"endpoint_id\" uuid NOT NULL DEFAULT ((md5(random()::text || clock_timestamp()::text)::uuid))",
            "\"scope\" text NOT NULL",
            "\"owner_user_id\" bigint",
            "\"name\" text NOT NULL",
            "\"base_url\" text NOT NULL",
            "\"native_api\" text NOT NULL DEFAULT ('chat')",
            "\"native_api_source\" text NOT NULL DEFAULT ('manual')",
            "\"api_key\" text NOT NULL",
            "\"enabled\" bool NOT NULL DEFAULT (TRUE)",
            "\"created_at\" timestamp with time zone NOT NULL DEFAULT CURRENT_TIMESTAMP",
            "\"updated_at\" timestamp with time zone NOT NULL DEFAULT CURRENT_TIMESTAMP",
            "\"key_lb_enabled\" bool NOT NULL DEFAULT (FALSE)",
            "\"provider\" text NOT NULL DEFAULT ('generic')",
            "\"provider_region\" text",
            "\"mcp_enabled\" bool NOT NULL DEFAULT (FALSE)",
            "\"service_tier\" text",
            "\"proxy_url\" text",
            "\"active_windows\" text",
            "\"admin_api_key\" text",
        ] {
            assert!(sql.contains(expected), "missing {expected}: {sql}");
        }
        // The applied table declares no name uniqueness and no service tier
        // default or check.
        assert!(
            !sql.contains("UNIQUE"),
            "no unique constraint allowed: {sql}"
        );
        assert!(
            !sql.contains("service_tier\" text NOT NULL"),
            "service tier must stay nullable: {sql}"
        );
        for expected in [
            "provider_endpoints_scope_check",
            "ck_provider_endpoint_owner",
            "ck_provider_endpoints_native_api",
            "ck_provider_endpoints_native_api_source",
            "ck_provider_endpoints_provider",
            "ck_provider_endpoints_provider_region",
        ] {
            assert!(sql.contains(expected), "missing {expected}: {sql}");
        }
        assert!(
            !sql.contains("FOREIGN KEY"),
            "the applied foreign key stays owned by the migration: {sql}"
        );

        let rendered = provider_endpoints::create_index_statements()
            .iter()
            .map(|index| index.to_string(PostgresQueryBuilder))
            .collect::<Vec<_>>();
        assert!(
            rendered.iter().any(|sql| {
                sql.contains("idx_provider_endpoints_scope_user")
                    && sql.contains("(\"scope\", \"owner_user_id\", \"enabled\")")
            }),
            "applied scope, owner and enabled index missing: {rendered:?}"
        );
    }

    #[test]
    fn postgres_endpoint_keys_declaration_keeps_position_uniqueness_only() {
        let table = endpoint_api_keys::create_table_statement().to_string(PostgresQueryBuilder);
        assert!(!table.contains("FOREIGN KEY"));
        assert!(!table.contains("UNIQUE"));
        assert!(table.contains("clock_timestamp()"));
        let indexes = endpoint_api_keys::create_index_statements();
        assert_eq!(indexes.len(), 1);
        let index = indexes[0].to_string(PostgresQueryBuilder);
        assert!(index.contains("UNIQUE"));
        assert!(index.contains("(\"endpoint_id\", \"position\")"));
    }

    #[test]
    fn postgres_mcp_server_declaration_declares_named_checks_only() {
        let table = mcp_servers::create_table_statement().to_owned();
        let sql = table.to_string(PostgresQueryBuilder);
        for expected in [
            "ck_mcp_server_scope",
            "ck_mcp_server_owner",
            "ck_mcp_server_transport",
            "ck_mcp_server_auth_mode",
            "ck_mcp_server_provider_kind",
            "ck_mcp_server_lifecycle_policy",
            "ck_mcp_server_lifecycle_learned_mode",
            "ck_mcp_server_tool_filter_mode",
            "ck_mcp_servers_aggregate_naming_mode",
        ] {
            assert!(sql.contains(expected), "missing {expected}: {sql}");
        }
        assert!(
            !sql.contains("FOREIGN KEY"),
            "no foreign key allowed: {sql}"
        );
    }

    #[test]
    fn postgres_audit_declaration_keeps_applied_bigserial_identity() {
        let table = config_archive_audit::create_table_statement().to_owned();
        let sql = table.to_string(PostgresQueryBuilder);
        assert!(
            sql.to_ascii_lowercase().contains("bigserial"),
            "bigserial missing: {sql}"
        );
        assert!(
            !sql.contains("GENERATED BY DEFAULT AS IDENTITY"),
            "identity drifted: {sql}"
        );
    }

    #[test]
    fn postgres_user_declaration_keeps_bigserial_and_login_uniqueness() {
        let table = users::create_table_statement().to_owned();
        let sql = table.to_string(PostgresQueryBuilder);
        assert!(
            sql.to_ascii_lowercase().contains("bigserial"),
            "bigserial missing: {sql}"
        );
        assert!(
            sql.contains("login_name") && sql.contains("UNIQUE"),
            "login uniqueness missing: {sql}"
        );
    }

    #[test]
    fn postgres_client_key_declaration_keeps_bigserial_and_user_index() {
        let table = client_keys::create_table_statement().to_owned();
        let sql = table.to_string(PostgresQueryBuilder);
        assert!(
            sql.to_ascii_lowercase().contains("bigserial"),
            "bigserial missing: {sql}"
        );
        assert!(
            sql.contains("key_hash") && sql.contains("UNIQUE"),
            "key hash uniqueness missing: {sql}"
        );

        let indexes = client_keys::create_index_statements();
        let rendered = indexes
            .iter()
            .map(|index| index.to_string(PostgresQueryBuilder))
            .collect::<Vec<_>>();
        assert!(
            rendered
                .iter()
                .any(|sql| sql.contains("idx_client_keys_user")
                    && sql.contains("created_at")
                    && sql.contains("DESC")),
            "client key user index missing: {rendered:?}"
        );
    }

    #[test]
    fn postgres_model_route_declaration_keeps_applied_checks() {
        let rules = model_endpoint_rules::create_table_statement().to_owned();
        let rules_sql = rules.to_string(PostgresQueryBuilder);
        for expected in [
            "model_endpoint_rules_scope_check",
            "ck_model_route_owner",
            "ck_model_endpoint_rules_routing_strategy",
        ] {
            assert!(
                rules_sql.contains(expected),
                "missing {expected}: {rules_sql}"
            );
        }
        assert!(
            !rules_sql.contains("FOREIGN KEY"),
            "no foreign key allowed: {rules_sql}"
        );

        let targets = model_route_targets::create_table_statement().to_owned();
        let targets_sql = targets.to_string(PostgresQueryBuilder);
        for expected in [
            "ck_model_route_targets_native_api",
            "ck_model_route_targets_compact_mode",
            "ck_model_route_targets_thinking_effort",
            "ck_model_route_targets_embedding_dimensions_override",
        ] {
            assert!(
                targets_sql.contains(expected),
                "missing {expected}: {targets_sql}"
            );
        }
        assert!(
            !targets_sql.contains("FOREIGN KEY"),
            "no foreign key allowed: {targets_sql}"
        );
    }

    #[test]
    fn postgres_model_route_indexes_keep_rule_position_and_preference() {
        let rendered = model_route_targets::create_index_statements()
            .iter()
            .map(|index| index.to_string(PostgresQueryBuilder))
            .collect::<Vec<_>>();
        assert!(
            rendered
                .iter()
                .any(|sql| sql.contains("idx_model_route_targets_rule_position")
                    && sql.contains("UNIQUE")),
            "rule position unique index missing: {rendered:?}"
        );
        assert!(
            rendered.iter().any(|sql| {
                sql.contains("ux_model_route_targets_preferred_new_session")
                    && sql.contains("UNIQUE")
                    && sql.contains("WHERE")
            }),
            "preferred new session unique index missing: {rendered:?}"
        );
    }

    #[test]
    fn postgres_model_route_declaration_matches_the_applied_migrations() {
        let rules = model_endpoint_rules::create_table_statement().to_owned();
        let rules_sql = rules.to_string(PostgresQueryBuilder);
        // The applied column keeps its original default and the narrowed check.
        assert!(
            rules_sql
                .contains("\"routing_strategy\" text NOT NULL DEFAULT 'client_key_rendezvous'"),
            "routing strategy default drifted: {rules_sql}"
        );
        assert!(
            rules_sql.contains("\"routing_strategy\" = 'responses_session_affinity'"),
            "routing strategy check drifted: {rules_sql}"
        );
        let rendered = model_endpoint_rules::create_index_statements()
            .iter()
            .map(|index| index.to_string(PostgresQueryBuilder))
            .collect::<Vec<_>>();
        assert!(
            rendered
                .iter()
                .any(|sql| sql.contains("idx_model_endpoint_rules_scope_user")
                    && sql.contains("(\"scope\", \"owner_user_id\", \"enabled\", \"priority\")")),
            "applied rule index missing: {rendered:?}"
        );

        let targets = model_route_targets::create_table_statement().to_owned();
        let targets_sql = targets.to_string(PostgresQueryBuilder);
        for expected in [
            "\"native_api\" text NOT NULL DEFAULT 'auto'",
            "\"compact_mode\" text NOT NULL DEFAULT 'passthrough'",
            "\"dev_system_normalize\" bool NOT NULL DEFAULT (FALSE)",
            "\"prefer_new_sessions\" bool NOT NULL DEFAULT (FALSE)",
            "\"embedding_dimensions_override\" integer",
        ] {
            assert!(
                targets_sql.contains(expected),
                "missing {expected}: {targets_sql}"
            );
        }
        assert!(
            targets_sql.contains(
                "\"embedding_dimensions_override\" IS NULL OR \"embedding_dimensions_override\" > 0"
            ),
            "dimension check drifted: {targets_sql}"
        );

        let rendered = model_route_targets::create_index_statements()
            .iter()
            .map(|index| index.to_string(PostgresQueryBuilder))
            .collect::<Vec<_>>();
        assert!(
            rendered
                .iter()
                .any(|sql| sql.contains("idx_model_route_targets_rule_position")
                    && sql.contains("UNIQUE")),
            "rule position unique index missing: {rendered:?}"
        );
        assert!(
            rendered
                .iter()
                .any(|sql| sql.contains("idx_model_route_targets_endpoint_enabled")),
            "endpoint enabled index missing: {rendered:?}"
        );
        assert!(
            rendered.iter().any(|sql| {
                sql.contains("ux_model_route_targets_preferred_new_session")
                    && sql.contains("UNIQUE")
                    && sql.contains("WHERE")
            }),
            "preferred new session unique index missing: {rendered:?}"
        );
    }
}
