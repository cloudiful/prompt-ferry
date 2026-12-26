use super::*;
use accounts::Column as C;

fn active() -> sea_orm::Select<accounts::Entity> {
    accounts::Entity::find()
        .filter(C::Enabled.eq(true))
        .filter(C::AdminDisabled.eq(false))
        .filter(C::Credential.is_not_null())
        .filter(C::InvalidatedAt.is_null())
        .filter(
            C::OwnerUserId.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(users::Column::UserId)
                    .from(users::Entity)
                    .and_where(users::Column::IsActive.eq(true))
                    .to_owned(),
            ),
        )
        .filter(
            C::AccountId.not_in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(endpoints::Column::EndpointId)
                    .from(endpoints::Entity)
                    .to_owned(),
            ),
        )
}

struct AccountTarget<'a> {
    endpoint_id: Uuid,
    has_oauth_token: bool,
    provider: EndpointProvider,
    base_url: &'a str,
    api_keys: &'a mut Vec<EndpointApiKey>,
}

impl ConfigRepository {
    pub(crate) async fn attach_public_route_accounts(
        &self,
        route: &mut crate::db::RouteConfig,
    ) -> Result<()> {
        if route.model_route_rule_id.is_some() || self.account_manager.is_none() {
            return Ok(());
        }
        self.attach_account_targets(vec![AccountTarget {
            endpoint_id: route.route_id,
            has_oauth_token: route.has_oauth_token,
            provider: route.provider,
            base_url: &route.base_url,
            api_keys: &mut route.api_keys,
        }])
        .await
    }

    pub(crate) async fn attach_public_accounts(
        &self,
        candidate: &mut ModelRouteCandidate,
    ) -> Result<()> {
        if candidate.scope != "admin"
            || candidate.owner_user_id.is_some()
            || self.account_manager.is_none()
        {
            return Ok(());
        }
        self.attach_account_targets(
            candidate
                .targets
                .iter_mut()
                .map(|target| AccountTarget {
                    endpoint_id: target.endpoint_id,
                    has_oauth_token: target.has_oauth_token,
                    provider: target.provider,
                    base_url: &target.base_url,
                    api_keys: &mut target.api_keys,
                })
                .collect(),
        )
        .await
    }

    async fn attach_account_targets(&self, mut targets: Vec<AccountTarget<'_>>) -> Result<()> {
        let ids = targets.iter().map(|t| t.endpoint_id).collect::<Vec<_>>();
        let rows = active()
            .filter(C::EndpointId.is_in(ids.clone()))
            .order_by_asc(C::CreatedAt)
            .order_by_asc(C::AccountId)
            .all(&postgres_connection(self.pool()))
            .await?;
        if rows.is_empty() {
            return Ok(());
        }
        let destinations = self.public_destinations(Some(&ids)).await?;
        for row in rows {
            let Some(dest) = destinations.get(&row.endpoint_id) else {
                continue;
            };
            if !dest.enabled || !dest.open || serde_json::to_value(&dest.binding)? != row.binding {
                continue;
            }
            let subscription = dest.binding.plan == EndpointPlan::ChatgptSubscription;
            let secret = if subscription {
                String::new()
            } else {
                let Ok((key, None)) = unseal(self.account_key()?, &row) else {
                    continue;
                };
                key
            };
            for target in &mut targets {
                if target.endpoint_id != row.endpoint_id
                    || target.has_oauth_token != subscription
                    || target.provider != dest.binding.provider
                    || target.base_url != dest.binding.base_url
                    || target.api_keys.iter().any(|k| k.key_id == row.account_id)
                {
                    continue;
                }
                target.api_keys.push(EndpointApiKey {
                    contributor_user_id: Some(row.owner_user_id),
                    credential_revision: Some(row.credential_revision),
                    key_id: row.account_id,
                    endpoint_id: row.endpoint_id,
                    key_label: row.label.clone(),
                    api_key: secret.clone(),
                    position: i32::MAX,
                    enabled: true,
                    created_at: row.created_at,
                    updated_at: row.updated_at,
                });
            }
        }
        Ok(())
    }

    async fn public_oauth(
        &self,
        id: Uuid,
    ) -> Result<Option<(accounts::Model, EndpointOAuthToken)>> {
        if self.account_manager.is_none() {
            return Ok(None);
        }
        let Some(row) = active()
            .filter(C::AccountId.eq(id))
            .one(&postgres_connection(self.pool()))
            .await?
        else {
            return Ok(None);
        };
        let Some(dest) = self
            .public_destinations(Some(&[row.endpoint_id]))
            .await?
            .remove(&row.endpoint_id)
        else {
            return Ok(None);
        };
        if !dest.enabled
            || !dest.open
            || dest.binding.plan != EndpointPlan::ChatgptSubscription
            || serde_json::to_value(dest.binding)? != row.binding
        {
            return Ok(None);
        }
        let (access_token, refresh) = unseal(self.account_key()?, &row)?;
        let token = EndpointOAuthToken {
            contributed: true,
            endpoint_id: id,
            access_token,
            refresh_token: refresh.context("missing account refresh credential")?,
            expires_at: row.expires_at,
            invalidated_at: row.invalidated_at,
        };
        Ok(Some((row, token)))
    }

    pub(crate) async fn public_oauth_token_at(
        &self,
        id: Uuid,
        revision: Uuid,
    ) -> Result<Option<EndpointOAuthToken>> {
        Ok(self
            .public_oauth(id)
            .await?
            .filter(|(row, _)| row.credential_revision == revision)
            .map(|(_, token)| token))
    }

    pub(crate) async fn public_oauth_token(&self, id: Uuid) -> Result<Option<EndpointOAuthToken>> {
        Ok(self.public_oauth(id).await?.map(|(_, token)| token))
    }

    pub(crate) async fn change_public_oauth_if_current(
        &self,
        id: Uuid,
        expected: &EndpointOAuthToken,
        replacement: Result<&EndpointOAuthTokenSet, DateTime<Utc>>,
    ) -> Result<bool> {
        let Some((row, token)) = self.public_oauth(id).await? else {
            return Ok(false);
        };
        if expected.endpoint_id != id
            || expected.access_token != token.access_token
            || expected.refresh_token != token.refresh_token
        {
            return Ok(false);
        }
        let mut update = accounts::Entity::update_many()
            .filter(C::AccountId.eq(id))
            .filter(C::Credential.eq(row.credential.clone()))
            .filter(C::InvalidatedAt.is_null())
            .col_expr(C::UpdatedAt, Expr::current_timestamp());
        match replacement {
            Ok(new) => {
                let credential = seal(
                    self.account_key()?,
                    &row,
                    &new.access_token,
                    Some(&new.refresh_token),
                )?;
                update = update
                    .col_expr(C::Credential, Expr::val(credential))
                    .col_expr(C::ExpiresAt, Expr::val(new.expires_at));
            }
            Err(at) => {
                update = update.col_expr(C::InvalidatedAt, Expr::val(at));
            }
        }
        Ok(update
            .exec(&postgres_connection(self.pool()))
            .await?
            .rows_affected
            == 1)
    }
}
