use anyhow::{Result, bail};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;
use std::collections::{HashMap, HashSet};
use utoipa::ToSchema;
use uuid::Uuid;

pub const MCP_SCOPE: &str = "mcp";
pub const MCP_SERVER_SCOPE_PREFIX: &str = "mcp:server:";
pub const MAX_SCOPE_SERVERS: usize = 42;
pub const MAX_GRANT_SERVERS: usize = MAX_SCOPE_SERVERS - 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum GrantServerSelection {
    Service { server_id: Uuid },
    Tools { server_id: Uuid, tools: Vec<String> },
}

impl GrantServerSelection {
    pub fn server_id(&self) -> Uuid {
        match self {
            Self::Service { server_id } | Self::Tools { server_id, .. } => *server_id,
        }
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct GrantPolicy {
    pub servers: Vec<GrantServerSelection>,
    #[serde(default, skip_serializing_if = "is_false")]
    #[schema(required = false)]
    pub all_services: bool,
}

impl GrantPolicy {
    pub fn all_services() -> Self {
        Self {
            servers: Vec::new(),
            all_services: true,
        }
    }

    pub fn is_all_services(&self) -> bool {
        self.all_services
    }

    pub fn validated(mut self) -> Result<Self> {
        if self.all_services {
            if !self.servers.is_empty() {
                bail!("all-services grant cannot select individual services");
            }
            return Ok(self);
        }
        if self.servers.is_empty() {
            bail!("grant policy must select at least one service");
        }
        if self.servers.len() > MAX_GRANT_SERVERS {
            bail!("grant policy selects too many services");
        }
        let mut server_ids = HashSet::new();
        for selection in &mut self.servers {
            let server_id = selection.server_id();
            if !server_ids.insert(server_id) {
                bail!("grant policy repeats a service");
            }
            if let GrantServerSelection::Tools { tools, .. } = selection {
                if tools.is_empty() {
                    bail!("a tool grant must select at least one tool");
                }
                let mut names = HashSet::new();
                for tool in tools.iter() {
                    if tool.is_empty()
                        || tool.len() > 512
                        || tool.trim().is_empty()
                        || tool.chars().any(char::is_control)
                    {
                        bail!("invalid tool name");
                    }
                    if !names.insert(tool.clone()) {
                        bail!("a tool grant repeats a tool");
                    }
                }
                tools.sort();
            }
        }
        self.servers.sort_by_key(GrantServerSelection::server_id);
        Ok(self)
    }

    pub fn from_value(value: &Value) -> Result<Self> {
        serde_json::from_value::<Self>(value.clone())?.validated()
    }

    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).expect("grant policy serializes")
    }

    pub fn allows_server(&self, server_id: Uuid) -> bool {
        self.all_services
            || self
                .servers
                .iter()
                .any(|selection| selection.server_id() == server_id)
    }

    pub fn allows_service_items(&self, server_id: Uuid) -> bool {
        self.all_services
            || self
                .servers
                .iter()
                .any(|selection| matches!(selection, GrantServerSelection::Service { server_id: id } if *id == server_id))
    }

    pub fn allows_tool(&self, server_id: Uuid, tool: &str) -> bool {
        self.all_services
            || self.servers.iter().any(|selection| match selection {
                GrantServerSelection::Service { server_id: id } => *id == server_id,
                GrantServerSelection::Tools {
                    server_id: id,
                    tools,
                } => *id == server_id && tools.iter().any(|name| name == tool),
            })
    }

    pub fn is_subset_of(&self, other: &Self) -> bool {
        if self.all_services {
            return other.all_services;
        }
        if other.all_services {
            return true;
        }
        self.servers.iter().all(|selection| match selection {
            GrantServerSelection::Service { server_id } => other
                .servers
                .iter()
                .any(|current| matches!(current, GrantServerSelection::Service { server_id: id } if id == server_id)),
            GrantServerSelection::Tools { server_id, tools } => {
                other.servers.iter().any(|current| match current {
                    GrantServerSelection::Service { server_id: id } => id == server_id,
                    GrantServerSelection::Tools {
                        server_id: id,
                        tools: current_tools,
                    } => id == server_id && tools.iter().all(|tool| current_tools.contains(tool)),
                })
            }
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeSpec {
    pub mcp: bool,
    pub servers: Vec<Uuid>,
}

impl ScopeSpec {
    pub fn default_mcp() -> Self {
        Self {
            mcp: true,
            servers: Vec::new(),
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let mut mcp = false;
        let mut servers = HashSet::new();
        for token in raw.split_ascii_whitespace() {
            if token == MCP_SCOPE {
                mcp = true;
            } else if let Some(raw_id) = token.strip_prefix(MCP_SERVER_SCOPE_PREFIX) {
                let id = Uuid::parse_str(raw_id).ok()?;
                servers.insert(id);
                if servers.len() > MAX_SCOPE_SERVERS {
                    return None;
                }
            } else {
                return None;
            }
        }
        if !mcp && servers.is_empty() {
            return None;
        }
        let mut servers: Vec<_> = servers.into_iter().collect();
        servers.sort();
        Some(Self { mcp, servers })
    }

    pub fn canonical(&self) -> String {
        let mut tokens = Vec::new();
        if self.mcp {
            tokens.push(MCP_SCOPE.to_string());
        }
        tokens.extend(
            self.servers
                .iter()
                .map(|id| format!("{MCP_SERVER_SCOPE_PREFIX}{id}")),
        );
        tokens.join(" ")
    }

    pub fn is_unrestricted_mcp(&self) -> bool {
        self.mcp && self.servers.is_empty()
    }

    pub fn with_server(&self, server_id: Uuid) -> Self {
        let mut servers = self.servers.clone();
        if !servers.contains(&server_id) {
            servers.push(server_id);
            servers.sort();
        }
        Self {
            mcp: self.mcp,
            servers,
        }
    }

    pub fn for_policy_with_server(policy: &GrantPolicy, server_id: Uuid) -> Self {
        let mut servers: Vec<_> = policy
            .servers
            .iter()
            .map(GrantServerSelection::server_id)
            .collect();
        if !servers.contains(&server_id) {
            servers.push(server_id);
        }
        servers.sort();
        servers.dedup();
        Self {
            mcp: false,
            servers,
        }
    }

    pub fn actual_for(&self, policy: &GrantPolicy) -> Option<String> {
        if policy.all_services {
            return self.mcp.then(|| MCP_SCOPE.to_string());
        }
        let mut tokens = Vec::new();
        if self.mcp {
            tokens.push(MCP_SCOPE.to_string());
        }
        tokens.extend(self.servers.iter().filter_map(|id| {
            policy
                .allows_server(*id)
                .then(|| format!("{MCP_SERVER_SCOPE_PREFIX}{id}"))
        }));
        (!tokens.is_empty()).then(|| tokens.join(" "))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownstreamGrantScope {
    pub grant_id: Uuid,
    pub policy: GrantPolicy,
    pub scope: String,
    pub issuer: String,
    pub access_hash: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct GrantService {
    pub server_id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DownstreamGrant {
    pub id: Uuid,
    pub client_id: String,
    pub client_name: String,
    pub redirect_uri: String,
    pub resource: String,
    pub requested_scope: String,
    pub scope: String,
    pub policy: Option<GrantPolicy>,
    pub authorized_at: Option<DateTime<Utc>>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub expires_at: DateTime<Utc>,
    #[serde(default)]
    pub services: Vec<GrantService>,
}

struct GrantRow {
    id: Uuid,
    client_id: String,
    client_name: String,
    redirect_uri: String,
    resource: String,
    requested_scope: String,
    scope: String,
    policy: Option<Value>,
    authorized_at: Option<DateTime<Utc>>,
    last_used_at: Option<DateTime<Utc>>,
    expires_at: DateTime<Utc>,
}

impl TryFrom<GrantRow> for DownstreamGrant {
    type Error = anyhow::Error;

    fn try_from(row: GrantRow) -> Result<Self> {
        let policy = row
            .policy
            .as_ref()
            .map(GrantPolicy::from_value)
            .transpose()?;
        Ok(Self {
            id: row.id,
            client_id: row.client_id,
            client_name: row.client_name,
            redirect_uri: row.redirect_uri,
            resource: row.resource,
            requested_scope: row.requested_scope,
            scope: row.scope,
            policy,
            authorized_at: row.authorized_at,
            last_used_at: row.last_used_at,
            expires_at: row.expires_at,
            services: Vec::new(),
        })
    }
}

struct ServerNameRow {
    server_id: Uuid,
    name: String,
}

pub async fn populate_services(
    pool: &PgPool,
    user_id: Option<i64>,
    grants: &mut [DownstreamGrant],
) -> Result<()> {
    let has_all_services = grants.iter().any(|grant| {
        grant
            .policy
            .as_ref()
            .is_some_and(GrantPolicy::is_all_services)
    });
    let visible = if has_all_services {
        Some(crate::db::list_visible_mcp_servers(pool, user_id).await?)
    } else {
        None
    };
    let ids: Vec<Uuid> = grants
        .iter()
        .filter_map(|grant| grant.policy.as_ref())
        .filter(|policy| !policy.is_all_services())
        .flat_map(|policy| policy.servers.iter().map(GrantServerSelection::server_id))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let names: HashMap<Uuid, String> = if ids.is_empty() {
        HashMap::new()
    } else {
        sqlx::query_file_as!(ServerNameRow, "src/sql/downstream/server_names.sql", &ids)
            .fetch_all(pool)
            .await?
            .into_iter()
            .map(|row| (row.server_id, row.name))
            .collect()
    };
    for grant in grants {
        let Some(policy) = grant.policy.as_ref() else {
            continue;
        };
        grant.services = if policy.is_all_services() {
            visible
                .iter()
                .flatten()
                .map(|server| GrantService {
                    server_id: server.server_id,
                    name: server.name.clone(),
                })
                .collect()
        } else {
            policy
                .servers
                .iter()
                .map(|selection| GrantService {
                    server_id: selection.server_id(),
                    name: names
                        .get(&selection.server_id())
                        .cloned()
                        .unwrap_or_else(|| selection.server_id().to_string()),
                })
                .collect()
        };
    }
    Ok(())
}

struct IdentityRow {
    grant_id: Uuid,
    user_id: Option<i64>,
    policy: Value,
    scope: String,
    access_hash: Option<String>,
}

pub struct AccessGrant {
    pub grant_id: Uuid,
    pub user: super::User,
    pub policy: GrantPolicy,
    pub scope: String,
    pub access_hash: String,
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
    pub requested_scope: &'a str,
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
        r.hash,
        r.requested_scope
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
    pub requested_scope: &'a str,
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
        r.hash,
        r.requested_scope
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
    let row = sqlx::query_file_as!(
        GrantRow,
        "src/sql/downstream/bind.sql",
        user,
        session,
        issuer,
        hash
    )
    .fetch_optional(pool)
    .await?;
    row.map(TryInto::try_into).transpose()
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
    policy: Option<&GrantPolicy>,
    scope: Option<&str>,
) -> Result<Option<Callback>> {
    if code.is_some() && (policy.is_none() || scope.is_none_or(|scope| scope.trim().is_empty())) {
        bail!("an approval requires an explicit grant policy and scope");
    }
    let (policy, scope) = if code.is_some() {
        (policy.map(GrantPolicy::to_value), scope)
    } else {
        (None, None)
    };
    Ok(sqlx::query_file_as!(
        Callback,
        "src/sql/downstream/decide.sql",
        issuer,
        hash,
        session,
        user,
        code,
        policy,
        scope
    )
    .fetch_optional(pool)
    .await?)
}
pub async fn list(pool: &PgPool, issuer: &str, user: i64) -> Result<Vec<DownstreamGrant>> {
    let rows = sqlx::query_file_as!(GrantRow, "src/sql/downstream/list.sql", issuer, user)
        .fetch_all(pool)
        .await?;
    rows.into_iter().map(TryInto::try_into).collect()
}
pub async fn list_existing(
    pool: &PgPool,
    issuer: &str,
    user: i64,
    client: &str,
    resource: &str,
) -> Result<Vec<DownstreamGrant>> {
    let rows = sqlx::query_file_as!(
        GrantRow,
        "src/sql/downstream/list_existing.sql",
        issuer,
        user,
        client,
        resource
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(TryInto::try_into).collect()
}
pub async fn get_active(
    pool: &PgPool,
    issuer: &str,
    user: i64,
    id: Uuid,
) -> Result<Option<DownstreamGrant>> {
    let row = sqlx::query_file_as!(GrantRow, "src/sql/downstream/get.sql", issuer, user, id)
        .fetch_optional(pool)
        .await?;
    row.map(TryInto::try_into).transpose()
}
pub async fn get_active_access(
    pool: &PgPool,
    issuer: &str,
    user: i64,
    id: Uuid,
    access_hash: &str,
) -> Result<Option<DownstreamGrant>> {
    let row = sqlx::query_file_as!(
        GrantRow,
        "src/sql/downstream/get_active_access.sql",
        issuer,
        user,
        id,
        access_hash
    )
    .fetch_optional(pool)
    .await?;
    row.map(TryInto::try_into).transpose()
}
pub async fn narrow(
    pool: &PgPool,
    issuer: &str,
    user: i64,
    id: Uuid,
    policy: &GrantPolicy,
    scope: &str,
    original_policy: &GrantPolicy,
) -> Result<Option<DownstreamGrant>> {
    let row = sqlx::query_file_as!(
        GrantRow,
        "src/sql/downstream/narrow.sql",
        issuer,
        user,
        id,
        policy.to_value(),
        scope,
        original_policy.to_value()
    )
    .fetch_optional(pool)
    .await?;
    row.map(TryInto::try_into).transpose()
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
    pub requested_scope: Option<&'a str>,
}
struct ExchangeRow {
    valid: Option<bool>,
    scope: Option<String>,
    mismatch: Option<bool>,
}
pub enum ExchangeOutcome {
    Accepted(String),
    InvalidGrant,
    ScopeMismatch,
}
pub async fn exchange(pool: &PgPool, e: Exchange<'_>) -> Result<ExchangeOutcome> {
    let row = sqlx::query_file_as!(
        ExchangeRow,
        "src/sql/downstream/exchange.sql",
        e.issuer,
        e.client,
        e.hash,
        e.code,
        e.redirect,
        e.challenge,
        e.access,
        e.refresh,
        e.resource,
        e.requested_scope
    )
    .fetch_optional(pool)
    .await?;
    Ok(match row {
        None => ExchangeOutcome::InvalidGrant,
        Some(row) if row.mismatch.unwrap_or(false) => ExchangeOutcome::ScopeMismatch,
        Some(row) if row.valid.unwrap_or(false) => row
            .scope
            .filter(|scope| !scope.is_empty())
            .map(ExchangeOutcome::Accepted)
            .unwrap_or(ExchangeOutcome::InvalidGrant),
        Some(_) => ExchangeOutcome::InvalidGrant,
    })
}
pub async fn access_grant(
    pool: &PgPool,
    hash: &str,
    resource: &str,
) -> Result<Option<AccessGrant>> {
    let Some(row) = sqlx::query_file_as!(
        IdentityRow,
        "src/sql/downstream/identity.sql",
        hash,
        resource
    )
    .fetch_optional(pool)
    .await?
    else {
        return Ok(None);
    };
    let Ok(policy) = GrantPolicy::from_value(&row.policy) else {
        return Ok(None);
    };
    let Some(user_id) = row.user_id else {
        return Ok(None);
    };
    let Some(user) = super::get_active_user(pool, user_id).await? else {
        return Ok(None);
    };
    let Some(scope) = ScopeSpec::parse(&row.scope) else {
        return Ok(None);
    };
    let Some(access_hash) = row.access_hash else {
        return Ok(None);
    };
    Ok(Some(AccessGrant {
        grant_id: row.grant_id,
        user,
        policy,
        scope: scope.canonical(),
        access_hash,
    }))
}
