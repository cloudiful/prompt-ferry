use sea_orm::entity::prelude::*;
use sea_orm::sea_query::{Expr, Index, IndexCreateStatement, TableCreateStatement};
use sea_orm::{DbBackend, Schema};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "public_accounts")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub account_id: Uuid,
    pub endpoint_id: Uuid,
    pub owner_user_id: i64,
    #[sea_orm(column_type = "Text", default_value = "private")]
    pub sharing_scope: String,
    #[sea_orm(default_expr = "Expr::cust(\"'{}'::bigint[]\")")]
    pub member_user_ids: Vec<i64>,
    #[sea_orm(column_type = "JsonBinary")]
    pub binding: Json,
    #[sea_orm(column_type = "Text")]
    pub label: String,
    pub enabled: bool,
    pub admin_disabled: bool,
    #[sea_orm(column_type = "JsonBinary", nullable)]
    pub credential: Option<Json>,
    #[sea_orm(default_expr = "Expr::cust(\"gen_random_uuid()\")")]
    pub credential_revision: Uuid,
    pub expires_at: Option<DateTimeUtc>,
    pub invalidated_at: Option<DateTimeUtc>,
    pub created_at: DateTimeUtc,
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}
impl ActiveModelBehavior for ActiveModel {}

pub fn create_table_statement() -> TableCreateStatement {
    Schema::new(DbBackend::Postgres).create_table_from_entity(Entity)
}

pub fn create_index_statements() -> Vec<IndexCreateStatement> {
    [
        ("public_accounts_endpoint", Column::EndpointId),
        ("public_accounts_owner", Column::OwnerUserId),
    ]
    .into_iter()
    .map(|(name, column)| {
        Index::create()
            .name(name)
            .table(Entity)
            .col(column)
            .to_owned()
    })
    .collect()
}
