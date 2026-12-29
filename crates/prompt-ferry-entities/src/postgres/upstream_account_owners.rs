use sea_orm::entity::prelude::*;
use sea_orm::sea_query::{Expr, ExprTrait, Index, IndexCreateStatement, TableCreateStatement};
use sea_orm::{DbBackend, Schema};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "upstream_account_owners")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub account_id: Uuid,
    pub endpoint_id: Uuid,
    #[sea_orm(column_type = "Text")]
    pub credential_kind: String,
    pub credential_id: Uuid,
    pub owner_user_id: Option<i64>,
    #[sea_orm(
        column_type = "TimestampWithTimeZone",
        default_expr = "Expr::current_timestamp()"
    )]
    pub created_at: DateTimeUtc,
    #[sea_orm(
        column_type = "TimestampWithTimeZone",
        default_expr = "Expr::current_timestamp()"
    )]
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

pub fn create_table_statement() -> TableCreateStatement {
    let mut statement = Schema::new(DbBackend::Postgres).create_table_from_entity(Entity);
    statement.check((
        "upstream_account_owners_kind_check",
        Expr::col(Column::CredentialKind).is_in(["api_key", "oauth", "legacy_api_key"]),
    ));
    statement.check((
        "upstream_account_owners_identity_check",
        Expr::col(Column::CredentialKind)
            .eq("api_key")
            .and(Expr::col(Column::AccountId).eq(Expr::col(Column::CredentialId)))
            .or(Expr::col(Column::CredentialKind)
                .is_in(["oauth", "legacy_api_key"])
                .and(Expr::col(Column::CredentialId).eq(Expr::col(Column::EndpointId)))
                .and(Expr::col(Column::AccountId).ne(Expr::col(Column::EndpointId)))),
    ));
    statement
}

pub fn create_index_statements() -> Vec<IndexCreateStatement> {
    vec![
        Index::create()
            .name("upstream_account_owners_endpoint")
            .table(Entity)
            .col(Column::EndpointId)
            .to_owned(),
        Index::create()
            .name("upstream_account_owners_owner")
            .table(Entity)
            .col(Column::OwnerUserId)
            .to_owned(),
        Index::create()
            .name("upstream_account_owners_credential")
            .table(Entity)
            .col(Column::CredentialKind)
            .col(Column::CredentialId)
            .unique()
            .to_owned(),
    ]
}
