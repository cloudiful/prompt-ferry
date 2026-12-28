use super::{MIN_ATTEMPT, REFRESH_AFTER, TokenPlanQuotaCache};
use crate::{
    db::{EndpointApiKey, EndpointProvider, RouteConfig},
    worker_admin::{chatgpt_quota_service::MAX_CONCURRENT_QUOTA_READS, token_plan},
};
use reqwest::Client;
use std::{
    collections::HashSet,
    sync::LazyLock,
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;
use uuid::Uuid;

static CLIENT: LazyLock<Option<Client>> = LazyLock::new(|| {
    Client::builder()
        .timeout(Duration::from_secs(8))
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()
});
static SLOTS: Semaphore = Semaphore::const_new(MAX_CONCURRENT_QUOTA_READS);

type Contribution<'a> = (EndpointProvider, &'a str, &'a EndpointApiKey);

fn rotate(keys: &mut [Contribution<'_>], last: Option<Uuid>) {
    if let Some(index) = last.and_then(|id| keys.iter().position(|(_, _, key)| key.key_id == id)) {
        keys.rotate_left(index + 1);
    }
}

impl TokenPlanQuotaCache {
    pub(crate) fn refresh_contributions<'a>(
        &self,
        state: &crate::worker_admin::AdminState,
        pool: Uuid,
        user: Option<i64>,
        credentials: impl Iterator<Item = Contribution<'a>>,
    ) {
        let mut seen = HashSet::new();
        let mut keys = credentials
            .filter(|(_, _, key)| {
                key.enabled && key.contributor_user_id.is_some() && seen.insert(key.key_id)
            })
            .collect::<Vec<_>>();
        if keys.is_empty() {
            return;
        }
        let mut cursors = self
            .contribution_cursors
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        rotate(&mut keys, cursors.get(&pool).copied());
        let mut scheduled = 0;
        for credential in keys {
            if scheduled == MAX_CONCURRENT_QUOTA_READS || SLOTS.available_permits() == 0 {
                break;
            }
            if self.schedule_contribution(state, user, credential, REFRESH_AFTER) {
                if cursors.len() >= 4096 && !cursors.contains_key(&pool) {
                    if let Some(oldest) = cursors.keys().next().copied() {
                        cursors.remove(&oldest);
                    }
                }
                cursors.insert(pool, credential.2.key_id);
                scheduled += 1;
            }
        }
    }

    pub(crate) fn refresh_selected_contribution(
        &self,
        state: &crate::worker_admin::AdminState,
        route: &RouteConfig,
        forced: bool,
    ) {
        if let Some(key) = route.api_keys.iter().find(|key| {
            key.enabled
                && key.endpoint_id == route.route_id
                && Some(key.key_id) == route.endpoint_key_id
                && key.contributor_user_id.is_some()
        }) {
            self.schedule_contribution(
                state,
                (route.user_id > 0).then_some(route.user_id),
                (route.provider, &route.base_url, key),
                if forced { MIN_ATTEMPT } else { REFRESH_AFTER },
            );
        }
    }

    fn schedule_contribution(
        &self,
        state: &crate::worker_admin::AdminState,
        user: Option<i64>,
        (provider, base, key): Contribution<'_>,
        throttle: Duration,
    ) -> bool {
        let service = state.chatgpt_quota_service.as_ref();
        let oauth = key.api_key.is_empty();
        if provider == EndpointProvider::Generic
            || oauth != (provider == EndpointProvider::OpenAi)
            || (oauth && service.is_none())
        {
            return false;
        }
        let (Some(revision), Some(owner_user_id)) =
            (key.credential_revision, key.contributor_user_id)
        else {
            return false;
        };
        let credential =
            if crate::db::public_accounts::legacy::is_legacy_credential(key, key.endpoint_id) {
                crate::worker_admin::chatgpt_backend::Credential::LegacyContribution {
                    endpoint_id: key.endpoint_id,
                    account_id: key.key_id,
                    owner_user_id,
                }
            } else {
                crate::worker_admin::chatgpt_backend::Credential::Contribution {
                    user,
                    endpoint_id: key.endpoint_id,
                    account_id: key.key_id,
                    owner_user_id,
                    revision,
                }
            };
        let Ok(permit) = SLOTS.try_acquire() else {
            return false;
        };
        let Some(lock) = self.claim_background(revision, throttle) else {
            return false;
        };
        let cache = self.clone();
        let service = service.cloned();
        let repository = state.config_repository.clone();
        let base = base.to_owned();
        let key = key.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let _ = cache
                .refresh_with(revision, true, Instant::now(), || async {
                    let Some(client) = CLIENT.as_ref() else {
                        return Ok(None);
                    };
                    if oauth {
                        if let Some(service) = service {
                            let result = tokio::time::timeout(
                                Duration::from_secs(20),
                                service.contributed_snapshot(credential, client),
                            )
                            .await
                            .ok()
                            .flatten();
                            cache.store_chatgpt_subscription_snapshot(revision, result);
                        }
                        Ok(None)
                    } else {
                        if !credential.available(&repository).await {
                            return Ok(None);
                        }
                        Ok(
                            token_plan::fetch_contribution(client.clone(), provider, &base, key)
                                .await,
                        )
                    }
                })
                .await;
            lock.lock().await.background_pending = false;
        });
        true
    }
}
