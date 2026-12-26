use super::*;
use crate::db::{
    pricing::{self, Rates},
    wallet,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::{IntoParams, ToSchema};

fn decimal(value: impl Into<i128>, digits: usize) -> String {
    let value = value.into();
    let unit = 10u128.pow(digits as u32);
    let n = value.unsigned_abs();
    let sign = if value < 0 { "-" } else { "" };
    format!("{sign}{}.{:0digits$}", n / unit, n % unit)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}
fn rmb(n: i64) -> String {
    decimal(n, 9)
}
fn million(n: i64) -> String {
    decimal(n, 3)
}

impl ModelRate {
    fn parse(&self) -> anyhow::Result<Rates> {
        use pricing::parse_per_million as parse;
        match (
            self.mode.as_str(),
            self.per_call.as_deref(),
            self.input.as_deref(),
            self.output.as_deref(),
            self.per_hour.as_deref(),
        ) {
            ("per_hour", None, None, None, Some(n))
                if self.cache_read.is_none() && self.cache_write.is_none() =>
            {
                Ok(Rates::PerHour {
                    per_hour: pricing::parse_rmb(n)?,
                })
            }
            ("per_call", Some(n), None, None, None)
                if self.cache_read.is_none() && self.cache_write.is_none() =>
            {
                Ok(Rates::PerCall {
                    per_call: pricing::parse_rmb(n)?,
                })
            }
            ("tokens", None, Some(i), o, None) => Ok(Rates::Tokens {
                input: parse(i)?,
                output: parse(o.unwrap_or("0"))?,
                cache_read: self.cache_read.as_deref().map(parse).transpose()?,
                cache_write: self.cache_write.as_deref().map(parse).transpose()?,
            }),
            _ => anyhow::bail!("invalid rates"),
        }
    }
}
#[derive(Serialize, ToSchema)]
pub struct PriceVersion {
    version: String,
    time: String,
    rate: ModelRate,
}
impl From<pricing::Price> for ModelRate {
    fn from(p: pricing::Price) -> Self {
        let mut rate = ModelRate {
            model: p.model,
            mode: "per_call".into(),
            per_call: None,
            per_hour: None,
            input: None,
            output: None,
            cache_read: None,
            cache_write: None,
        };
        match p.rates {
            Rates::PerHour { per_hour } => {
                rate.mode = "per_hour".into();
                rate.per_hour = Some(rmb(per_hour));
            }
            Rates::PerCall { per_call } => rate.per_call = Some(rmb(per_call)),
            Rates::Tokens {
                input,
                output,
                cache_read,
                cache_write,
            } => {
                rate.mode = "tokens".into();
                rate.input = Some(million(input));
                rate.output = Some(million(output));
                rate.cache_read = cache_read.map(million);
                rate.cache_write = cache_write.map(million);
            }
        }
        rate
    }
}
impl From<pricing::Price> for PriceVersion {
    fn from(p: pricing::Price) -> Self {
        Self {
            version: p.version_id.to_string(),
            time: p.created_at.to_rfc3339(),
            rate: p.into(),
        }
    }
}
#[derive(Serialize, ToSchema)]
pub struct CostDetail {
    price: PriceVersion,
    amount: Option<String>,
    shortfall: Option<String>,
    collected: Option<String>,
    reason: Option<String>,
    audio_seconds: Option<String>,
    ordinary_input: Option<i64>,
    output: Option<i64>,
    cache_read: Option<i64>,
    cache_write: Option<i64>,
}
fn cost(price: &Value, d: &Value) -> anyhow::Result<CostDetail> {
    let price: pricing::Price = serde_json::from_value(price.clone())?;
    let m = &d["charge"]["meters"];
    Ok(CostDetail {
        price: price.into(),
        amount: d["charge"]["amount"].as_i64().map(rmb),
        shortfall: d["shortfall"].as_i64().map(rmb),
        collected: d["collected"].as_i64().map(rmb),
        reason: d["reason"].as_str().map(str::to_owned),
        audio_seconds: d["audio_seconds"].as_str().map(str::to_owned),
        ordinary_input: m["ordinary_input"].as_i64(),
        output: m["output"].as_i64(),
        cache_read: m["cache_read"].as_i64(),
        cache_write: m["cache_write"].as_i64(),
    })
}
#[derive(Serialize, ToSchema)]
pub struct WalletLine {
    id: String,
    kind: String,
    time: String,
    delta: String,
    before: String,
    after: String,
    reason: String,
    actor: Option<String>,
    request: Option<String>,
    account_id: Option<Uuid>,
    cost: Option<CostDetail>,
}
fn line(e: wallet::Entry) -> anyhow::Result<WalletLine> {
    Ok(WalletLine {
        id: e.entry_id.to_string(),
        kind: e.kind,
        time: e.created_at.to_rfc3339(),
        delta: rmb(e.delta),
        before: rmb(e.balance_before),
        after: rmb(e.balance_after),
        reason: e.reason,
        actor: e.actor_id.map(|n| n.to_string()),
        request: e.request_id.map(|n| n.to_string()),
        account_id: e.account_id,
        cost: e
            .breakdown
            .as_ref()
            .map(|d| cost(&d["price"], d))
            .transpose()?,
    })
}
#[derive(Serialize, ToSchema)]
pub struct WalletView {
    balance: String,
    reserved: String,
    credits: String,
    contribution_income: String,
    manual_debits: String,
    consumption: String,
    today: String,
    month: String,
    lines: Vec<WalletLine>,
}
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in=Query)]
pub struct Cursor {
    before: Option<i64>,
}
pub(super) fn aggregate_rmb(s: &AdminState, n: &str) -> Result<String, ApiError> {
    n.parse::<i128>()
        .map(|n| decimal(n, 9))
        .map_err(|e| ApiError::internal(s, e))
}
async fn view(s: &AdminState, id: i64, q: Cursor) -> Result<Json<WalletView>, ApiError> {
    let (t, entries) = tokio::try_join!(
        wallet::totals(&s.pool, id),
        wallet::page(&s.pool, id, q.before, 20)
    )
    .map_err(|e| ApiError::internal(s, e))?;
    let lines = entries
        .into_iter()
        .map(line)
        .collect::<anyhow::Result<_>>()
        .map_err(|e| ApiError::internal(s, e))?;
    Ok(Json(WalletView {
        balance: rmb(t.balance),
        reserved: rmb(t.reserved),
        credits: aggregate_rmb(s, &t.credits)?,
        contribution_income: aggregate_rmb(s, &t.contribution_income)?,
        manual_debits: aggregate_rmb(s, &t.manual_debits)?,
        consumption: aggregate_rmb(s, &t.consumption)?,
        today: aggregate_rmb(s, &t.consumption_today)?,
        month: aggregate_rmb(s, &t.consumption_month)?,
        lines,
    }))
}
#[utoipa::path(get,path="/api/v1/me/wallet",params(Cursor),responses((status=200,description="Wallet totals and statement in RMB",body=WalletView)),tag="me")]
pub(super) async fn my_wallet(
    State(s): State<AdminState>,
    h: HeaderMap,
    Query(q): Query<Cursor>,
) -> Result<Json<WalletView>, ApiError> {
    let u = ensure_user(&s, &h, UserAction::UsageRead).await?;
    view(&s, u.user_id, q).await
}
#[utoipa::path(get,path="/api/v1/admin/billing/users/{id}",params(("id"=i64,Path),Cursor),responses((status=200,description="Wallet totals and statement in RMB",body=WalletView)),tag="billing")]
pub(super) async fn user_wallet(
    State(s): State<AdminState>,
    h: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<Cursor>,
) -> Result<Json<WalletView>, ApiError> {
    ensure_admin(&s, &h, ControlAction::Billing).await?;
    view(&s, id, q).await
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct WalletChange {
    operation_id: String,
    direction: String,
    amount: String,
    reason: String,
}
#[utoipa::path(post,path="/api/v1/admin/billing/users/{id}",params(("id"=i64,Path)),request_body=WalletChange,responses((status=200,description="Recorded adjustment",body=WalletLine)),tag="billing")]
pub(super) async fn adjust_wallet(
    State(s): State<AdminState>,
    h: HeaderMap,
    Path(id): Path<i64>,
    Json(b): Json<WalletChange>,
) -> Result<Json<WalletLine>, ApiError> {
    let actor = ensure_admin(&s, &h, ControlAction::Billing).await?;
    let direction = match b.direction.as_str() {
        "credit" => wallet::Direction::Credit,
        "debit" => wallet::Direction::Debit,
        _ => return Err(ApiError::bad_request("invalid direction")),
    };
    let input = wallet::Adjustment {
        user_id: id,
        actor_id: actor.user_id,
        amount: pricing::parse_rmb(&b.amount)
            .map_err(|_| ApiError::bad_request("invalid amount"))?,
        reason: b.reason,
        direction,
        operation_id: b
            .operation_id
            .parse()
            .map_err(|_| ApiError::bad_request("invalid operation id"))?,
    };
    wallet::adjust(&s.pool, &input)
        .await
        .and_then(line)
        .map(Json)
        .map_err(|e| match e.to_string().as_str() {
            "insufficient available balance"
            | "wallet operation conflict"
            | "invalid wallet adjustment" => {
                ApiError::new(StatusCode::CONFLICT, "adjustment_rejected", e.to_string())
            }
            _ if matches!(
                e.downcast_ref::<sqlx::Error>(),
                Some(sqlx::Error::RowNotFound)
            ) =>
            {
                ApiError::bad_request("unknown user")
            }
            _ => ApiError::internal(&s, e),
        })
}
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in=Query)]
pub struct PriceQuery {
    model: String,
    before: Option<i64>,
}
#[utoipa::path(get,path="/api/v1/admin/billing/prices",params(PriceQuery),responses((status=200,description="Model prices, newest first",body=[PriceVersion])),tag="billing")]
pub(super) async fn price_history(
    State(s): State<AdminState>,
    h: HeaderMap,
    Query(q): Query<PriceQuery>,
) -> Result<Json<Vec<PriceVersion>>, ApiError> {
    ensure_admin(&s, &h, ControlAction::Billing).await?;
    let rows = pricing::history(&s.pool, &q.model, q.before, 20)
        .await
        .map_err(|e| ApiError::internal(&s, e))?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}
#[utoipa::path(post,path="/api/v1/admin/billing/prices",request_body=ModelRate,responses((status=200,description="New price version",body=PriceVersion)),tag="billing")]
pub(super) async fn save_price(
    State(s): State<AdminState>,
    h: HeaderMap,
    Json(b): Json<ModelRate>,
) -> Result<Json<PriceVersion>, ApiError> {
    let actor = ensure_admin(&s, &h, ControlAction::Billing).await?;
    if b.model.trim().is_empty() {
        return Err(ApiError::bad_request("missing model"));
    }
    let rates = b
        .parse()
        .map_err(|_| ApiError::bad_request("invalid rates or precision"))?;
    pricing::save(&s.pool, &b.model, actor.user_id, rates)
        .await
        .map(|p| Json(p.into()))
        .map_err(|e| ApiError::internal(&s, e))
}
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in=Query)]
pub struct Offset {
    offset: Option<u32>,
}
#[derive(Serialize, ToSchema)]
pub struct BillingUser {
    id: i64,
    login: String,
    balance: String,
}
#[utoipa::path(get,path="/api/v1/admin/billing/users",params(Offset),responses((status=200,description="User balances in RMB",body=[BillingUser])),tag="billing")]
pub(super) async fn billing_users(
    State(s): State<AdminState>,
    h: HeaderMap,
    Query(q): Query<Offset>,
) -> Result<Json<Vec<BillingUser>>, ApiError> {
    ensure_admin(&s, &h, ControlAction::Billing).await?;
    let rows = sqlx::query_file!(
        "src/sql/wallet/users.sql",
        i64::from(q.offset.unwrap_or_default())
    )
    .fetch_all(&s.pool)
    .await
    .map_err(|e| ApiError::internal(&s, e))?;
    Ok(Json(
        rows.into_iter()
            .map(|r| BillingUser {
                id: r.user_id,
                login: r.login_name,
                balance: rmb(r.balance),
            })
            .collect(),
    ))
}
#[derive(Serialize, ToSchema)]
pub struct BillingCase {
    user: i64,
    request: String,
    state: String,
    time: String,
    hold: String,
    cost: CostDetail,
}
#[utoipa::path(get,path="/api/v1/admin/billing/cases",params(Offset),responses((status=200,description="Holds, review cases and collection shortfalls",body=[BillingCase])),tag="billing")]
pub(super) async fn billing_cases(
    State(s): State<AdminState>,
    h: HeaderMap,
    Query(q): Query<Offset>,
) -> Result<Json<Vec<BillingCase>>, ApiError> {
    ensure_admin(&s, &h, ControlAction::Billing).await?;
    let rows = sqlx::query_file!(
        "src/sql/wallet/cases.sql",
        i64::from(q.offset.unwrap_or_default())
    )
    .fetch_all(&s.pool)
    .await
    .map_err(|e| ApiError::internal(&s, e))?;
    let mut cases = Vec::new();
    for r in rows {
        cases.push(BillingCase {
            user: r.user_id,
            request: r.request_id.to_string(),
            state: r.state,
            time: r.created_at.to_rfc3339(),
            hold: rmb(r.hold),
            cost: cost(&r.price, &r.detail.unwrap_or_default())
                .map_err(|e| ApiError::internal(&s, e))?,
        });
    }
    Ok(Json(cases))
}
