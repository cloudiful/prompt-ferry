use anyhow::Result;
use sqlx::PgPool;
use uuid::Uuid;

#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct DownstreamGrant {
    pub id: Uuid,
    pub client_id: String,
    pub client_name: String,
    pub redirect_uri: String,
    pub resource: String,
    pub expires_at: chrono::DateTime<chrono::Utc>,
}

async fn admission(pool: &PgPool) -> Result<sqlx::Transaction<'_, sqlx::Postgres>> {
    let mut tx = pool.begin().await?;
    sqlx::query_file!("src/sql/downstream/lock.sql")
        .execute(&mut *tx)
        .await?;
    sqlx::query_file!("src/sql/downstream/cleanup.sql")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

pub async fn register(
    pool: &PgPool,
    id: &str,
    issuer: &str,
    name: &str,
    callbacks: &[String],
) -> Result<bool> {
    let mut tx = admission(pool).await?;
    let inserted = sqlx::query_file!(
        "src/sql/downstream/register.sql",
        id,
        issuer,
        name,
        callbacks
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(inserted == 1)
}

pub struct Request<'a> {
    pub issuer: &'a str,
    pub client: &'a str,
    pub redirect: &'a str,
    pub resource: &'a str,
    pub state: Option<&'a str>,
    pub challenge: &'a str,
    pub hash: &'a str,
}
pub async fn start(pool: &PgPool, r: Request<'_>) -> Result<bool> {
    let mut tx = admission(pool).await?;
    let inserted = sqlx::query_file!(
        "src/sql/downstream/request.sql",
        Uuid::new_v4(),
        r.issuer,
        r.client,
        r.redirect,
        r.resource,
        r.state,
        r.challenge,
        r.hash
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(inserted == 1)
}

pub struct CimdRequest<'a> {
    pub issuer: &'a str,
    pub client: &'a str,
    pub name: &'a str,
    pub redirect: &'a str,
    pub resource: &'a str,
    pub state: Option<&'a str>,
    pub challenge: &'a str,
    pub hash: &'a str,
}
pub async fn start_cimd(pool: &PgPool, r: CimdRequest<'_>) -> Result<bool> {
    let mut tx = admission(pool).await?;
    let inserted = sqlx::query_file!(
        "src/sql/downstream/request_cimd.sql",
        Uuid::new_v4(),
        r.issuer,
        r.client,
        r.name,
        r.redirect,
        r.resource,
        r.state,
        r.challenge,
        r.hash
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(inserted == 1)
}

pub async fn bind(
    pool: &PgPool,
    user: i64,
    session: &str,
    issuer: &str,
    hash: &str,
) -> Result<Option<DownstreamGrant>> {
    Ok(sqlx::query_file_as!(
        DownstreamGrant,
        "src/sql/downstream/bind.sql",
        user,
        session,
        issuer,
        hash
    )
    .fetch_optional(pool)
    .await?)
}

pub struct Callback {
    pub redirect_uri: String,
    pub state: Option<String>,
    pub resource: String,
}
pub async fn decide(
    pool: &PgPool,
    issuer: &str,
    hash: &str,
    session: &str,
    user: i64,
    code: Option<&str>,
) -> Result<Option<Callback>> {
    Ok(sqlx::query_file_as!(
        Callback,
        "src/sql/downstream/decide.sql",
        issuer,
        hash,
        session,
        user,
        code
    )
    .fetch_optional(pool)
    .await?)
}
pub async fn list(pool: &PgPool, issuer: &str, user: i64) -> Result<Vec<DownstreamGrant>> {
    Ok(
        sqlx::query_file_as!(DownstreamGrant, "src/sql/downstream/list.sql", issuer, user)
            .fetch_all(pool)
            .await?,
    )
}
pub async fn remove(pool: &PgPool, issuer: &str, user: i64, ids: &[Uuid]) -> Result<()> {
    sqlx::query_file!("src/sql/downstream/remove.sql", issuer, user, ids)
        .execute(pool)
        .await?;
    Ok(())
}
pub async fn revoke(pool: &PgPool, issuer: &str, client: &str, hash: &str) -> Result<()> {
    sqlx::query_file!("src/sql/downstream/revoke.sql", issuer, client, hash)
        .execute(pool)
        .await?;
    Ok(())
}
pub struct Exchange<'a> {
    pub issuer: &'a str,
    pub client: &'a str,
    pub hash: &'a str,
    pub code: bool,
    pub redirect: Option<&'a str>,
    pub challenge: Option<&'a str>,
    pub access: &'a str,
    pub refresh: &'a str,
    pub resource: Option<&'a str>,
}
pub async fn exchange(pool: &PgPool, e: Exchange<'_>) -> Result<bool> {
    Ok(sqlx::query_file!(
        "src/sql/downstream/exchange.sql",
        e.issuer,
        e.client,
        e.hash,
        e.code,
        e.redirect,
        e.challenge,
        e.access,
        e.refresh,
        e.resource
    )
    .fetch_optional(pool)
    .await?
    .is_some_and(|r| r.valid))
}
pub async fn access_user(pool: &PgPool, hash: &str, resource: &str) -> Result<Option<super::User>> {
    let Some(row) = sqlx::query_file!("src/sql/downstream/identity.sql", hash, resource)
        .fetch_optional(pool)
        .await?
    else {
        return Ok(None);
    };
    super::get_active_user(pool, row.user_id).await
}
