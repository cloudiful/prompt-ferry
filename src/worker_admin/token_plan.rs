use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use anyhow::{Result, anyhow};
use futures::{StreamExt, stream};
use reqwest::{Client, Proxy};
use serde_json::Value;
use uuid::Uuid;

use super::command_code_usage::{COMMAND_CODE_BASE, fetch_command_code_key_usage};
use super::deepseek_usage::fetch_deepseek_key_usage;
use super::glm_usage::fetch_glm_key_usage;
use super::json_scalars::{
    epoch_millis, failed_key, truncate_message, value_as_f64, value_as_i64, value_as_string,
};
use super::opencode_go_usage::{OPENCODE_GO_BASE, fetch_opencode_go_key_usage};
use super::openrouter_usage::fetch_openrouter_key_usage;
use super::quota_canonical::populate_response_observations;
use crate::{
    db::{self, EndpointProvider, EndpointRegion, ProviderEndpoint},
    worker_admin_types::{
        TokenPlanKeyUsage, TokenPlanModelUsage, TokenPlanUsageResponse, TokenPlanWindowUsage,
    },
};

// Issue #375 Phase G: per-`(proxy_url, host)` client pool for token-plan
// balance fetches. Direct endpoints build the same 8s-timeout client as
// before; proxy endpoints reuse a pooled 8s client keyed by trimmed proxy
// plus the lowercased upstream host. Errors are redacted; invalid proxy
// fails closed without falling back to direct.
static TOKEN_PLAN_POOL: OnceLock<Mutex<HashMap<(String, String), Client>>> = OnceLock::new();

fn pool() -> &'static Mutex<HashMap<(String, String), Client>> {
    TOKEN_PLAN_POOL.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock_pool() -> std::sync::MutexGuard<'static, HashMap<(String, String), Client>> {
    pool()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn build_pooled_client(validated_proxy: &str) -> Result<Client, String> {
    let redacted = db::redact_proxy_url_for_log(validated_proxy);
    let proxy = Proxy::all(validated_proxy)
        .map_err(|_| format!("invalid proxy {redacted}: unsupported proxy URL"))?;
    Client::builder()
        .timeout(Duration::from_secs(8))
        .proxy(proxy)
        .build()
        .map_err(|_| format!("invalid proxy {redacted}: failed to build proxy client"))
}

fn direct_client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|err| format!("failed to build token plan client: {err}"))
}

/// Pooled client for an endpoint's token-plan host. `host_url` is the actual
/// upstream being contacted (usage URL or derived base) so the pool key uses
/// the real host. Empty proxy means direct with the same 8s timeout.
fn client_for_endpoint_proxy(proxy_url: Option<&str>, host_url: &str) -> Result<Client, String> {
    let Some(raw) = proxy_url.map(str::trim).filter(|value| !value.is_empty()) else {
        return direct_client();
    };
    let validated = db::validate_outbound_proxy_url(raw).map_err(|message| message.to_string())?;
    let key = (validated.clone(), db::proxy_base_host(host_url));
    {
        let guard = lock_pool();
        if let Some(client) = guard.get(&key) {
            return Ok(client.clone());
        }
    }
    let client = build_pooled_client(&validated)?;
    lock_pool().insert(key, client.clone());
    Ok(client)
}

const MINIMAX_CN_USAGE_URL: &str = "https://www.minimaxi.com/v1/token_plan/remains";
const MINIMAX_GLOBAL_USAGE_URL: &str = "https://www.minimax.io/v1/token_plan/remains";
const MAX_CONCURRENT_KEY_REQUESTS: usize = 4;

/// Fetch each enabled key once with the shared concurrency cap while keeping
/// the endpoint's configured key order regardless of completion order.
async fn collect_key_usage<F, Fut>(
    keys: Vec<(Uuid, String, String)>,
    fetch: F,
) -> Vec<TokenPlanKeyUsage>
where
    F: FnMut((Uuid, String, String)) -> Fut,
    Fut: std::future::Future<Output = TokenPlanKeyUsage>,
{
    stream::iter(keys.into_iter().map(fetch))
        .buffered(MAX_CONCURRENT_KEY_REQUESTS)
        .collect()
        .await
}

pub async fn fetch_endpoint_usage(endpoint: &ProviderEndpoint) -> Result<TokenPlanUsageResponse> {
    match endpoint.provider {
        EndpointProvider::Minimax => fetch_minimax_endpoint_usage(endpoint).await,
        EndpointProvider::CommandCode => fetch_command_code_endpoint_usage(endpoint).await,
        // OpencodeGo (issue #193 P3) has its own Zen usage fetcher;
        // CommandCode has its own balance fetcher. Generic still has no
        // token plan API.
        EndpointProvider::OpencodeGo => fetch_opencode_go_endpoint_usage(endpoint).await,
        // OpenRouter (issue #203 P3) has its own balance fetcher; generic
        // still has no token plan API.
        EndpointProvider::OpenRouter => fetch_openrouter_endpoint_usage(endpoint).await,
        // GLM (issue #230 P2) has its own Coding Plan quota fetcher
        // (`/api/monitor/usage/quota/limit` against the configured base).
        // The region stays NULL for GLM, matching the P1 contract.
        EndpointProvider::Glm => fetch_glm_endpoint_usage(endpoint).await,
        // DeepSeek (issue #287 P0) has its own account-balance fetcher
        // (`/user/balance`); the flag alone drives routing weight.
        EndpointProvider::DeepSeek => fetch_deepseek_endpoint_usage(endpoint).await,
        // OpenAI (issue #589 P1) has no token-plan fetcher yet; the
        // organization-level usage endpoint is a P2 concern.
        EndpointProvider::Generic | EndpointProvider::OpenAi => {
            Err(anyhow!("endpoint provider has no token plan API"))
        }
    }
}

fn enabled_keys(endpoint: &ProviderEndpoint) -> Vec<(Uuid, String, String)> {
    let keys = endpoint
        .api_keys
        .iter()
        .filter(|key| key.enabled && !key.api_key.trim().is_empty())
        .map(|key| (key.key_id, key.key_label.clone(), key.api_key.clone()))
        .collect::<Vec<_>>();
    if keys.is_empty() && !endpoint.api_key.trim().is_empty() {
        vec![(Uuid::nil(), endpoint.name.clone(), endpoint.api_key.clone())]
    } else {
        keys
    }
}

/// Whether the endpoint has anything to read quota from. The admin handler
/// gates its response on the same predicate, so the enabled-key rule lives here
/// once instead of being restated per caller.
pub(crate) fn has_enabled_key(endpoint: &ProviderEndpoint) -> bool {
    !enabled_keys(endpoint).is_empty()
}

/// Enabled keys for one provider fetch, or the shared rejection every provider
/// uses when the endpoint has none.
fn require_enabled_keys(endpoint: &ProviderEndpoint) -> Result<Vec<(Uuid, String, String)>> {
    let keys = enabled_keys(endpoint);
    if keys.is_empty() {
        return Err(anyhow!("endpoint has no enabled API key"));
    }
    Ok(keys)
}

/// Pooled client for the endpoint's proxy against the host that provider is
/// actually contacted on. Proxy/timeout/pooling behavior is unchanged; only the
/// error wrapper is shared.
fn proxy_client(endpoint: &ProviderEndpoint, host_url: &str) -> Result<Client> {
    client_for_endpoint_proxy(endpoint.proxy_url.as_deref(), host_url)
        .map_err(|message| anyhow!("{message}"))
}

/// The shared response envelope for a provider fetch: no local token rollup
/// (the handler attaches it for the balance providers) plus the provider and
/// region the fetch was made for. Key payloads stay provider-specific.
fn provider_usage_response(
    provider: EndpointProvider,
    provider_region: Option<EndpointRegion>,
    keys: Vec<TokenPlanKeyUsage>,
) -> TokenPlanUsageResponse {
    let mut response = TokenPlanUsageResponse {
        local_today_tokens: None,
        provider,
        provider_region,
        keys,
    };
    // Same central projection as the cache/decorate path: successful keys
    // without a parser-captured vector get additive observations here, so
    // fetch, cache, and direct entry points stay consistent.
    populate_response_observations(provider, &mut response);
    response
}

async fn fetch_minimax_endpoint_usage(
    endpoint: &ProviderEndpoint,
) -> Result<TokenPlanUsageResponse> {
    let region = endpoint
        .provider_region
        .ok_or_else(|| anyhow!("MiniMax endpoint has no provider region"))?;
    let keys = require_enabled_keys(endpoint)?;

    let url = usage_url(region);
    let client = proxy_client(endpoint, url)?;
    let key_results = collect_key_usage(keys, |(key_id, key_label, secret)| {
        fetch_minimax_key_usage(client.clone(), url, key_id, key_label, secret)
    })
    .await;

    Ok(provider_usage_response(
        endpoint.provider,
        Some(region),
        key_results,
    ))
}

async fn fetch_command_code_endpoint_usage(
    endpoint: &ProviderEndpoint,
) -> Result<TokenPlanUsageResponse> {
    let keys = require_enabled_keys(endpoint)?;

    let client = proxy_client(endpoint, COMMAND_CODE_BASE)?;
    let key_results = collect_key_usage(keys, |(key_id, key_label, secret)| {
        fetch_command_code_key_usage(client.clone(), COMMAND_CODE_BASE, key_id, key_label, secret)
    })
    .await;

    Ok(provider_usage_response(
        endpoint.provider,
        endpoint.provider_region,
        key_results,
    ))
}

async fn fetch_opencode_go_endpoint_usage(
    endpoint: &ProviderEndpoint,
) -> Result<TokenPlanUsageResponse> {
    let keys = require_enabled_keys(endpoint)?;

    let client = proxy_client(endpoint, OPENCODE_GO_BASE)?;
    let key_results = collect_key_usage(keys, |(key_id, key_label, secret)| {
        fetch_opencode_go_key_usage(client.clone(), OPENCODE_GO_BASE, key_id, key_label, secret)
    })
    .await;

    Ok(provider_usage_response(
        endpoint.provider,
        endpoint.provider_region,
        key_results,
    ))
}

async fn fetch_openrouter_endpoint_usage(
    endpoint: &ProviderEndpoint,
) -> Result<TokenPlanUsageResponse> {
    let keys = require_enabled_keys(endpoint)?;

    // Issue #248: preset providers derive their official base; the stored
    // base is only a fallback for a legacy/custom host.
    let base = crate::upstream_presets::route_base_or_stored(
        EndpointProvider::OpenRouter.into(),
        &endpoint.base_url,
        crate::config::NativeApi::Chat.into(),
    );
    let client = proxy_client(endpoint, &base)?;
    let key_results = collect_key_usage(keys, |(key_id, key_label, secret)| {
        fetch_openrouter_key_usage(client.clone(), base.clone(), key_id, key_label, secret)
    })
    .await;

    Ok(provider_usage_response(
        endpoint.provider,
        endpoint.provider_region,
        key_results,
    ))
}

async fn fetch_glm_endpoint_usage(endpoint: &ProviderEndpoint) -> Result<TokenPlanUsageResponse> {
    let keys = require_enabled_keys(endpoint)?;

    // Issue #248: derive the GLM origin from the official Chat family root
    // instead of trusting a stored base that may carry a stale path.
    let base = crate::upstream_presets::route_base_or_stored(
        EndpointProvider::Glm.into(),
        &endpoint.base_url,
        crate::config::NativeApi::Chat.into(),
    );
    let client = proxy_client(endpoint, &base)?;
    let key_results = collect_key_usage(keys, |(key_id, key_label, secret)| {
        fetch_glm_key_usage(client.clone(), base.clone(), key_id, key_label, secret)
    })
    .await;

    Ok(provider_usage_response(
        endpoint.provider,
        endpoint.provider_region,
        key_results,
    ))
}

async fn fetch_deepseek_endpoint_usage(
    endpoint: &ProviderEndpoint,
) -> Result<TokenPlanUsageResponse> {
    let keys = require_enabled_keys(endpoint)?;

    // Issue #248: preset providers derive their official base; the stored
    // base is only a fallback for a legacy/custom host.
    let base = crate::upstream_presets::route_base_or_stored(
        EndpointProvider::DeepSeek.into(),
        &endpoint.base_url,
        crate::config::NativeApi::Chat.into(),
    );
    let client = proxy_client(endpoint, &base)?;
    let key_results = collect_key_usage(keys, |(key_id, key_label, secret)| {
        fetch_deepseek_key_usage(client.clone(), base.clone(), key_id, key_label, secret)
    })
    .await;

    Ok(provider_usage_response(
        endpoint.provider,
        endpoint.provider_region,
        key_results,
    ))
}

pub(super) async fn fetch_contribution(
    client: Client,
    provider: EndpointProvider,
    base: &str,
    key: db::EndpointApiKey,
) -> Option<TokenPlanUsageResponse> {
    use crate::upstream_presets as preset;
    let id = key.key_id;
    let label = key.key_label;
    let secret = key.api_key;
    let mut region = None;
    let usage = match provider {
        EndpointProvider::Minimax => {
            let location = match base {
                preset::MINIMAX_CN_BASE_URL => EndpointRegion::Cn,
                preset::MINIMAX_GLOBAL_BASE_URL => EndpointRegion::Global,
                _ => return None,
            };
            region = Some(location);
            fetch_minimax_key_usage(client, usage_url(location), id, label, secret).await
        }
        EndpointProvider::CommandCode => {
            fetch_command_code_key_usage(client, COMMAND_CODE_BASE, id, label, secret).await
        }
        EndpointProvider::OpencodeGo => {
            fetch_opencode_go_key_usage(client, OPENCODE_GO_BASE, id, label, secret).await
        }
        EndpointProvider::OpenRouter => {
            fetch_openrouter_key_usage(
                client,
                preset::OPENROUTER_BASE_URL.to_owned(),
                id,
                label,
                secret,
            )
            .await
        }
        EndpointProvider::Glm => {
            fetch_glm_key_usage(
                client,
                preset::GLM_CHAT_BASE_URL.to_owned(),
                id,
                label,
                secret,
            )
            .await
        }
        EndpointProvider::DeepSeek => {
            fetch_deepseek_key_usage(
                client,
                preset::DEEPSEEK_BASE_URL.to_owned(),
                id,
                label,
                secret,
            )
            .await
        }
        EndpointProvider::OpenAi | EndpointProvider::Generic => return None,
    };
    Some(provider_usage_response(provider, region, vec![usage]))
}

fn usage_url(region: EndpointRegion) -> &'static str {
    match region {
        EndpointRegion::Cn => MINIMAX_CN_USAGE_URL,
        EndpointRegion::Global => MINIMAX_GLOBAL_USAGE_URL,
    }
}

async fn fetch_minimax_key_usage(
    client: Client,
    url: &'static str,
    key_id: Uuid,
    key_label: String,
    secret: String,
) -> TokenPlanKeyUsage {
    let response = client
        .get(url)
        .bearer_auth(secret)
        .header("Content-Type", "application/json")
        .send()
        .await;

    let response = match response {
        Ok(response) => response,
        Err(error) => {
            return failed_key(
                key_id,
                key_label,
                None,
                None,
                truncate_message(error.to_string()),
            );
        }
    };
    let status = response.status().as_u16();
    let body = match response.json::<Value>().await {
        Ok(body) => body,
        Err(error) => {
            return failed_key(
                key_id,
                key_label,
                Some(status),
                None,
                truncate_message(error.to_string()),
            );
        }
    };

    if !((200..300).contains(&status)) {
        let (error_code, error_message) = response_error(&body);
        return failed_key(
            key_id,
            key_label,
            Some(status),
            error_code,
            error_message.unwrap_or_else(|| format!("MiniMax returned HTTP {status}")),
        );
    }

    match parse_usage_body(&body) {
        Ok(model_remains) => TokenPlanKeyUsage {
            key_id,
            key_label,
            ok: true,
            status: Some(status),
            error_code: None,
            error_message: None,
            quota_status: None,
            model_remains,
            balances: None,
            five_hour: None,
            weekly: None,
            opencodego_rolling: None,
            opencodego_weekly: None,
            opencodego_monthly: None,
            openrouter_balance: None,
            openrouter_spend: None,
            glm_five_hour: None,
            glm_weekly: None,
            deepseek_balance: None,
            quota_windows: None,
        },
        Err((error_code, error_message)) => {
            failed_key(key_id, key_label, Some(status), error_code, error_message)
        }
    }
}

fn parse_usage_body(
    body: &Value,
) -> std::result::Result<Vec<TokenPlanModelUsage>, (Option<String>, String)> {
    let base_resp = body
        .get("base_resp")
        .or_else(|| body.get("data").and_then(|data| data.get("base_resp")));
    if let Some(base_resp) = base_resp
        && let Some(status_code) = base_resp.get("status_code").and_then(value_as_i64)
        && status_code != 0
    {
        let message = base_resp
            .get("status_msg")
            .and_then(value_as_string)
            .unwrap_or_else(|| "MiniMax rejected the credential".to_string());
        return Err((Some(status_code.to_string()), truncate_message(message)));
    }

    let remains = body
        .get("model_remains")
        .or_else(|| body.get("data").and_then(|data| data.get("model_remains")))
        .and_then(Value::as_array)
        .ok_or_else(|| (None, "MiniMax response has no model_remains".to_string()))?;
    if remains.is_empty() {
        return Err((None, "MiniMax response has no model_remains".to_string()));
    }

    let models = remains
        .iter()
        .filter_map(parse_model_usage)
        .collect::<Vec<_>>();
    if models.is_empty() {
        return Err((
            None,
            "MiniMax response has no valid model remains".to_string(),
        ));
    }
    Ok(models)
}

fn parse_model_usage(value: &Value) -> Option<TokenPlanModelUsage> {
    let object = value.as_object()?;
    let model_name = object
        .get("model_name")
        .and_then(value_as_string)
        .unwrap_or_else(|| "unknown".to_string());
    Some(TokenPlanModelUsage {
        model_name,
        interval: parse_window(object, WindowKind::Interval),
        weekly: parse_window(object, WindowKind::Weekly),
        windows: None,
        observation: None,
    })
}

#[derive(Clone, Copy)]
enum WindowKind {
    Interval,
    Weekly,
}

fn parse_window(
    object: &serde_json::Map<String, Value>,
    kind: WindowKind,
) -> Option<TokenPlanWindowUsage> {
    let (
        status_key,
        remaining_key,
        total_key,
        usage_key,
        start_key,
        end_key,
        remains_key,
        boost_keys,
    ) = match kind {
        WindowKind::Interval => (
            "current_interval_status",
            "current_interval_remaining_percent",
            "current_interval_total_count",
            "current_interval_usage_count",
            "start_time",
            "end_time",
            "remains_time",
            [
                "current_interval_boost_permille",
                "interval_boost_permille",
                "interval_boost_permill",
            ],
        ),
        WindowKind::Weekly => (
            "current_weekly_status",
            "current_weekly_remaining_percent",
            "current_weekly_total_count",
            "current_weekly_usage_count",
            "weekly_start_time",
            "weekly_end_time",
            "weekly_remains_time",
            [
                "current_weekly_boost_permille",
                "weekly_boost_permille",
                "weekly_boost_permill",
            ],
        ),
    };

    let has_value = [
        status_key,
        remaining_key,
        total_key,
        usage_key,
        start_key,
        end_key,
        remains_key,
    ]
    .into_iter()
    .any(|key| object.contains_key(key));
    if !has_value {
        return None;
    }

    Some(TokenPlanWindowUsage {
        status: object
            .get(status_key)
            .and_then(value_as_i64)
            .and_then(|value| i32::try_from(value).ok()),
        remaining_percent: object.get(remaining_key).and_then(value_as_f64),
        total_count: object.get(total_key).and_then(value_as_i64),
        usage_count: object.get(usage_key).and_then(value_as_i64),
        boost_permille: boost_keys
            .into_iter()
            .find_map(|key| object.get(key).and_then(value_as_i64)),
        start_at: object
            .get(start_key)
            .and_then(value_as_i64)
            .and_then(epoch_millis),
        end_at: object
            .get(end_key)
            .and_then(value_as_i64)
            .and_then(epoch_millis),
        remains_time_ms: object.get(remains_key).and_then(value_as_i64),
    })
}

fn response_error(body: &Value) -> (Option<String>, Option<String>) {
    let base_resp = body
        .get("base_resp")
        .or_else(|| body.get("data").and_then(|data| data.get("base_resp")));
    let error_code = base_resp
        .and_then(|value| value.get("status_code"))
        .and_then(value_as_string);
    let message = base_resp
        .and_then(|value| value.get("status_msg"))
        .and_then(value_as_string)
        .or_else(|| body.get("message").and_then(value_as_string))
        .or_else(|| body.get("error").and_then(value_as_string));
    (error_code, message.map(truncate_message))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint_with(
        provider: EndpointProvider,
        api_keys: Vec<(Uuid, bool, &str)>,
        single_key: &str,
    ) -> ProviderEndpoint {
        let now = chrono::Utc::now();
        ProviderEndpoint {
            endpoint_id: Uuid::new_v4(),
            scope: "admin".to_string(),
            owner_user_id: None,
            name: "guarded endpoint".to_string(),
            provider,
            provider_region: None,
            plan: db::EndpointPlan::PlatformApiKey,
            service_tier: None,
            base_url: "https://token-plan-guard.example.test".to_string(),
            native_api: "chat".to_string(),
            native_api_source: "manual".to_string(),
            api_key: single_key.to_string(),
            proxy_url: None,
            has_oauth_token: false,
            has_proxy_url: false,
            has_admin_api_key: false,
            active_windows: Vec::new(),
            key_lb_enabled: false,
            enabled: true,
            mcp_enabled: false,
            created_at: now,
            updated_at: now,
            api_keys: api_keys
                .into_iter()
                .enumerate()
                .map(|(position, (key_id, enabled, secret))| db::EndpointApiKey {
                    contributor_user_id: None,
                    credential_revision: None,
                    key_id,
                    endpoint_id: Uuid::nil(),
                    key_label: format!("key-{position}"),
                    api_key: secret.to_string(),
                    position: position as i32,
                    enabled,
                    created_at: now,
                    updated_at: now,
                })
                .collect(),
        }
    }

    // The provider fetchers and the admin handler must never disagree about
    // whether an endpoint has a usable key: one shared predicate backs both, so
    // a rejected response and a rejected fetch stay the same decision.
    #[tokio::test]
    async fn key_fetch_keeps_configured_order_under_reverse_completion() {
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        let third = Uuid::new_v4();
        let ids = [first, second, third];

        let results = collect_key_usage(
            ids.iter()
                .enumerate()
                .map(|(position, key_id)| {
                    (
                        *key_id,
                        format!("key-{position}"),
                        format!("secret-{position}"),
                    )
                })
                .collect(),
            |(key_id, key_label, _)| async move {
                let position = ids
                    .iter()
                    .position(|candidate| *candidate == key_id)
                    .expect("known key");
                tokio::time::sleep(Duration::from_millis(((ids.len() - position) * 10) as u64))
                    .await;
                failed_key(key_id, key_label, Some(502), None, "upstream".into())
            },
        )
        .await;

        assert_eq!(
            results.iter().map(|key| key.key_id).collect::<Vec<_>>(),
            ids
        );
    }

    #[tokio::test]
    async fn key_fetch_skips_disabled_keys_and_keeps_enabled_config_order() {
        let disabled = Uuid::new_v4();
        let first_enabled = Uuid::new_v4();
        let second_enabled = Uuid::new_v4();
        let endpoint = endpoint_with(
            EndpointProvider::Glm,
            vec![
                (disabled, false, "secret-disabled"),
                (first_enabled, true, "secret-first"),
                (second_enabled, true, "secret-second"),
            ],
            "",
        );

        let keys = require_enabled_keys(&endpoint).expect("two enabled keys");
        let results = collect_key_usage(keys, |(key_id, key_label, _)| async move {
            failed_key(key_id, key_label, Some(502), None, "upstream".into())
        })
        .await;

        assert_eq!(
            results.iter().map(|key| key.key_id).collect::<Vec<_>>(),
            vec![first_enabled, second_enabled]
        );
    }

    #[test]
    fn the_enabled_key_gate_is_shared_by_fetchers_and_the_admin_handler() {
        let key_id = Uuid::new_v4();
        let other_key_id = Uuid::new_v4();
        let endpoint_with_keys = |api_keys: Vec<(Uuid, bool, &str)>, single: &str| {
            endpoint_with(EndpointProvider::Glm, api_keys, single)
        };
        let cases = [
            (endpoint_with_keys(vec![], ""), false),
            (
                endpoint_with_keys(vec![(key_id, false, "secret")], ""),
                false,
            ),
            // A blank stored secret is as unusable as a disabled key.
            (endpoint_with_keys(vec![(key_id, true, "   ")], ""), false),
            (endpoint_with_keys(vec![(key_id, true, "secret")], ""), true),
            // With no usable stored key the endpoint-level secret stays the
            // fallback: one entry under the endpoint's own name and a nil id.
            (
                endpoint_with_keys(vec![(key_id, false, "secret")], "legacy"),
                true,
            ),
        ];

        for (endpoint, usable) in cases {
            assert_eq!(
                has_enabled_key(&endpoint),
                usable,
                "handler gate disagrees for {:?}",
                endpoint.api_keys
            );
            match require_enabled_keys(&endpoint) {
                Ok(keys) => {
                    assert!(usable, "fetch guard must reject {:?}", endpoint.api_keys);
                    assert_eq!(keys.len(), 1, "only the usable key is fetched");
                    if endpoint.api_key.trim().is_empty() {
                        assert_eq!(keys[0].0, key_id);
                    } else {
                        assert_eq!(keys[0].0, Uuid::nil());
                        assert_eq!(keys[0].1, "guarded endpoint");
                        assert_eq!(keys[0].2, "legacy");
                    }
                }
                Err(err) => {
                    assert!(!usable, "fetch guard must accept {:?}", endpoint.api_keys);
                    assert_eq!(err.to_string(), "endpoint has no enabled API key");
                }
            }
        }

        // A list with exactly one enabled key contributes only that key.
        let listed = require_enabled_keys(&endpoint_with_keys(
            vec![(key_id, false, "secret"), (other_key_id, true, "secret")],
            "",
        ))
        .expect("one enabled key");
        assert_eq!(
            listed,
            vec![(other_key_id, "key-1".to_string(), "secret".to_string())]
        );
    }

    #[test]
    fn provider_usage_response_keeps_the_shared_envelope_and_the_key_payload() {
        let key_id = Uuid::new_v4();
        let key = failed_key(
            key_id,
            "key-0".to_string(),
            Some(502),
            None,
            "upstream".into(),
        );
        let response = provider_usage_response(
            EndpointProvider::DeepSeek,
            Some(EndpointRegion::Cn),
            vec![key],
        );

        assert_eq!(response.provider, EndpointProvider::DeepSeek);
        assert_eq!(response.provider_region, Some(EndpointRegion::Cn));
        // The local rollup stays empty: the handler attaches it for the balance
        // providers, so the fetch envelope must not invent one.
        assert_eq!(response.local_today_tokens, None);
        assert_eq!(response.keys.len(), 1);
        assert_eq!(response.keys[0].key_id, key_id);
        assert_eq!(response.keys[0].status, Some(502));
    }

    #[tokio::test]
    async fn providers_without_a_token_plan_api_still_reject_before_any_request() {
        for provider in [EndpointProvider::Generic, EndpointProvider::OpenAi] {
            let endpoint = endpoint_with(provider, vec![(Uuid::new_v4(), true, "secret")], "");
            let err = fetch_endpoint_usage(&endpoint)
                .await
                .expect_err("provider has no token plan API");
            assert_eq!(err.to_string(), "endpoint provider has no token plan API");
        }
    }

    #[test]
    fn parses_minimax_percent_and_epoch_fields() {
        let body = serde_json::json!({
            "base_resp": { "status_code": "0" },
            "model_remains": [{
                "model_name": "general",
                "current_interval_status": 1,
                "current_interval_remaining_percent": "96",
                "current_interval_total_count": 0,
                "current_interval_usage_count": 0,
                "start_time": 1780279200000_i64,
                "end_time": 1780297200000_i64,
                "current_weekly_status": 1,
                "current_weekly_remaining_percent": 99,
                "weekly_start_time": 1780243200000_i64,
                "weekly_end_time": 1780848000000_i64,
                "weekly_boost_permill": 1500
            }]
        });

        let models = parse_usage_body(&body).expect("valid response");
        assert_eq!(models[0].model_name, "general");
        assert_eq!(
            models[0].interval.as_ref().unwrap().remaining_percent,
            Some(96.0)
        );
        assert_eq!(
            models[0].weekly.as_ref().unwrap().boost_permille,
            Some(1500)
        );
        assert!(models[0].interval.as_ref().unwrap().end_at.is_some());
    }

    #[test]
    fn rejects_minimax_business_error_even_on_http_200() {
        let body = serde_json::json!({
            "base_resp": { "status_code": 1004, "status_msg": "invalid api key" },
            "model_remains": []
        });

        let error = parse_usage_body(&body).expect_err("business error");
        assert_eq!(error.0.as_deref(), Some("1004"));
        assert_eq!(error.1, "invalid api key");
    }

    #[test]
    fn maps_regions_to_fixed_minimax_hosts() {
        assert_eq!(usage_url(EndpointRegion::Cn), MINIMAX_CN_USAGE_URL);
        assert_eq!(usage_url(EndpointRegion::Global), MINIMAX_GLOBAL_USAGE_URL);
    }

    #[test]
    fn empty_proxy_means_direct_token_plan_client() {
        for proxy in [None, Some(""), Some("   ")] {
            client_for_endpoint_proxy(proxy, "https://token-plan-direct.example.test")
                .expect("direct must succeed");
        }
        assert!(db::proxy_pool_key("", "https://token-plan-direct.example.test").is_none());
    }

    #[test]
    fn proxy_selection_reuses_pooled_token_plan_client() {
        let proxy = "http://proxy-token-plan-reuse.test:8080";
        let host_a = "https://a-token-plan-reuse.example.test";
        let host_b = "https://b-token-plan-reuse.example.test";
        let via_a = client_for_endpoint_proxy(Some(proxy), host_a).expect("proxy a");
        let via_a_again = client_for_endpoint_proxy(Some(proxy), host_a).expect("proxy a again");
        let via_b = client_for_endpoint_proxy(Some(proxy), host_b).expect("proxy b");
        let _ = (via_a, via_a_again, via_b);
        let key_a = db::proxy_pool_key(proxy, host_a).unwrap();
        let key_b = db::proxy_pool_key(proxy, host_b).unwrap();
        assert_eq!(key_a.0, key_b.0);
        assert_ne!(key_a.1, key_b.1);
        let guard = lock_pool();
        assert!(guard.contains_key(&key_a));
        assert!(guard.contains_key(&key_b));
    }

    #[test]
    fn invalid_token_plan_proxy_is_rejected_without_userinfo_leak() {
        let err = client_for_endpoint_proxy(
            Some("ftp://user:secret@proxy-token-plan-invalid.test:21"),
            "https://token-plan-invalid.example.test",
        )
        .expect_err("ftp must be rejected");
        assert!(err.contains("scheme"));
        assert!(!err.contains("secret"));
        assert!(!err.contains("user"));
    }
}
