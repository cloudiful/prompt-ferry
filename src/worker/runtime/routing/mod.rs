pub(in crate::worker::runtime) fn quota_identity(
    endpoint: uuid::Uuid,
    keys: &[crate::db::EndpointApiKey],
    key_id: Option<uuid::Uuid>,
) -> uuid::Uuid {
    key_id
        .and_then(|id| {
            keys.iter()
                .find(|key| {
                    key.endpoint_id == endpoint
                        && key.key_id == id
                        && key.contributor_user_id.is_some()
                })
                .map(|key| key.credential_revision.unwrap_or(id))
        })
        .unwrap_or(endpoint)
}

use crate::db::wallet::settlement::Contributor;

fn selected_contributor(
    endpoint: uuid::Uuid,
    keys: &[crate::db::EndpointApiKey],
    key_id: Option<uuid::Uuid>,
) -> Option<Contributor> {
    let account_id = key_id?;
    let key = keys
        .iter()
        .find(|key| key.endpoint_id == endpoint && key.key_id == account_id)?;
    Some(Contributor {
        account_id,
        owner_user_id: key.contributor_user_id?,
    })
}

impl crate::db::RouteConfig {
    pub(in crate::worker::runtime) fn quota_identity(&self) -> uuid::Uuid {
        quota_identity(self.route_id, &self.api_keys, self.endpoint_key_id)
    }

    pub(in crate::worker::runtime) fn credential(
        &self,
    ) -> crate::worker_admin::chatgpt_backend::Credential {
        use crate::worker_admin::chatgpt_backend::Credential;
        match self.contributor() {
            Some(contributor) => {
                let legacy = self.api_keys.iter().any(|key| {
                    key.endpoint_id == self.route_id
                        && Some(key.key_id) == self.endpoint_key_id
                        && crate::db::public_accounts::legacy::is_legacy_credential(
                            key,
                            self.route_id,
                        )
                });
                let user = (self.user_id > 0).then_some(self.user_id);
                if legacy {
                    Credential::LegacyContribution {
                        endpoint_id: self.route_id,
                        account_id: contributor.account_id,
                        owner_user_id: contributor.owner_user_id,
                    }
                } else {
                    Credential::Contribution {
                        user,
                        endpoint_id: self.route_id,
                        account_id: contributor.account_id,
                        owner_user_id: contributor.owner_user_id,
                        revision: self.quota_identity(),
                    }
                }
            }
            None => Credential::Endpoint(self.route_id),
        }
    }

    pub(in crate::worker::runtime) async fn ensure_credential_available(
        &self,
        services: &super::context::RuntimeServices,
    ) -> anyhow::Result<()> {
        if self.contributor().is_some() {
            let state = services
                .admin_state()
                .ok_or_else(|| anyhow::anyhow!("upstream credential unavailable"))?;
            anyhow::ensure!(
                self.credential().available(&state.config_repository).await,
                "upstream credential unavailable"
            );
        }
        Ok(())
    }

    pub(in crate::worker::runtime) fn contributor(&self) -> Option<Contributor> {
        selected_contributor(self.route_id, &self.api_keys, self.endpoint_key_id)
    }
}

mod candidate_quota_selection;
mod key_pool;
mod quota_eligibility;
#[cfg(test)]
mod quota_eligibility_tests;
mod quota_probe;
mod quota_unavailable;
mod route_key_eligibility;
mod session_quota_selection;
#[cfg(test)]
mod test_support;
pub(in crate::worker::runtime) use quota_probe::QuotaProbePermit;
pub(in crate::worker::runtime) use quota_unavailable::QuotaUnavailableError;
#[cfg(test)]
mod quota_deepseek_tests;
#[cfg(test)]
mod quota_opencode_go_tests;
#[cfg(test)]
mod quota_openrouter_tests;
mod quota_selection;
#[cfg(test)]
mod quota_selection_tests;
mod selection;
mod session_affinity;
mod session_affinity_quota;
#[cfg(test)]
mod session_affinity_quota_tests;
#[cfg(test)]
mod unified_pool_fixtures;

#[cfg(test)]
pub(in crate::worker::runtime) use selection::materialize_route_api_key_selection;
pub(in crate::worker::runtime) use selection::{
    clear_invalid_conversation_endpoint_key_override, discover_dynamic_model_route,
    materialize_route_api_key_selection_with_quota, reserve_route, select_candidate_with_affinity,
    select_route_for_candidate,
};
pub(in crate::worker::runtime) use session_affinity::RouteAffinityError;

/// Plain base+path join used by tests and the legacy plain-JSON callers.
/// The runtime HTTP path goes through `worker::runtime::ai::upstream::
/// upstream_url_for_route` (and the P4 minimum-field sibling
/// `upstream_url_for_route_parts`), which apply the GLM `/v1` strip and
/// the MiniMax `/anthropic` prefix remap. This helper remains for tests
/// that only need to assert the joiner behavior in isolation.
#[cfg(test)]
pub(in crate::worker::runtime) fn upstream_url(base: &str, path: &str) -> String {
    format!("{}{}", base.trim_end_matches('/'), path)
}
