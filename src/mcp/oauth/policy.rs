use rmcp::transport::auth::AuthorizationMetadata;

use crate::db::{
    MCP_PROVIDER_CONTEXT7, MCP_PROVIDER_FIRECRAWL, MCP_PROVIDER_GENERIC, MCP_PROVIDER_PARALLEL,
    McpProviderInfo, McpServer, is_mcp_parallel_legacy_url, mcp_provider_info,
};

use super::MCP_OAUTH_SCOPE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OAuthEndpointProfile {
    pub issuer: &'static str,
    pub authorization_endpoint: &'static str,
    pub token_endpoint: &'static str,
    pub registration_endpoint: &'static str,
    pub revocation_endpoint: Option<&'static str>,
}

const PARALLEL_DISCOVERY_CHALLENGE: &str = r#"Bearer resource_metadata="https://mcp.parallel.ai/.well-known/oauth-protected-resource/mcp?login&tools=web_search""#;
const PARALLEL_FULL_DISCOVERY_CHALLENGE: &str = r#"Bearer resource_metadata="https://mcp.parallel.ai/.well-known/oauth-protected-resource/mcp?login""#;

const PARALLEL_PROFILES: &[OAuthEndpointProfile] = &[OAuthEndpointProfile {
    issuer: "https://platform.parallel.ai/getServiceKeys",
    authorization_endpoint: "https://platform.parallel.ai/getServiceKeys/authorize",
    token_endpoint: "https://platform.parallel.ai/getServiceKeys/token",
    registration_endpoint: "https://platform.parallel.ai/getServiceKeys/register",
    revocation_endpoint: None,
}];

const CONTEXT7_PROFILES: &[OAuthEndpointProfile] = &[
    OAuthEndpointProfile {
        issuer: "https://clerk.context7.com",
        authorization_endpoint: "https://clerk.context7.com/oauth/authorize",
        token_endpoint: "https://clerk.context7.com/oauth/token",
        registration_endpoint: "https://clerk.context7.com/oauth/register",
        revocation_endpoint: Some("https://clerk.context7.com/oauth/token/revoke"),
    },
    OAuthEndpointProfile {
        issuer: "https://context7.com",
        authorization_endpoint: "https://context7.com/api/oauth/authorize",
        token_endpoint: "https://context7.com/api/oauth/token",
        registration_endpoint: "https://context7.com/api/oauth/register",
        revocation_endpoint: Some("https://clerk.context7.com/oauth/token/revoke"),
    },
];

const FIRECRAWL_PROFILES: &[OAuthEndpointProfile] = &[OAuthEndpointProfile {
    issuer: "https://www.firecrawl.dev",
    authorization_endpoint: "https://www.firecrawl.dev/api/oauth/authorize",
    token_endpoint: "https://www.firecrawl.dev/api/oauth/token",
    registration_endpoint: "https://www.firecrawl.dev/api/oauth/register",
    revocation_endpoint: Some("https://www.firecrawl.dev/api/oauth/revoke"),
}];

const GENERIC_SCOPES: &[&str] = &[MCP_OAUTH_SCOPE];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct McpOAuthPolicy {
    provider: &'static McpProviderInfo,
    preset: bool,
    profiles: &'static [OAuthEndpointProfile],
    expected_resource: Option<String>,
    parallel_legacy: bool,
}

impl McpOAuthPolicy {
    pub(crate) fn for_server(server: &McpServer) -> Result<Self, String> {
        Self::for_provider_kind_and_url(server.effective_provider_kind(), server.url.as_deref())
    }

    pub(crate) fn for_provider_kind_and_url(
        provider_kind: &str,
        url: Option<&str>,
    ) -> Result<Self, String> {
        let normalized = provider_kind.trim();
        if normalized == MCP_PROVIDER_GENERIC {
            let provider = mcp_provider_info(Some(MCP_PROVIDER_GENERIC))
                .ok_or_else(|| "generic MCP provider metadata is unavailable".to_string())?;
            return Ok(Self {
                provider,
                preset: false,
                profiles: &[],
                expected_resource: None,
                parallel_legacy: false,
            });
        }
        if !matches!(
            normalized,
            MCP_PROVIDER_PARALLEL | MCP_PROVIDER_CONTEXT7 | MCP_PROVIDER_FIRECRAWL
        ) {
            return Err(format!(
                "personal MCP OAuth does not support provider preset {normalized}"
            ));
        }
        let provider = mcp_provider_info(Some(normalized))
            .ok_or_else(|| format!("unknown MCP provider preset {normalized}"))?;
        let profiles = match normalized {
            MCP_PROVIDER_PARALLEL => PARALLEL_PROFILES,
            MCP_PROVIDER_CONTEXT7 => CONTEXT7_PROFILES,
            MCP_PROVIDER_FIRECRAWL => FIRECRAWL_PROFILES,
            _ => return Err("unsupported MCP OAuth preset".to_string()),
        };
        let Some(oauth_url) = provider.oauth_url else {
            return Err(format!(
                "personal MCP OAuth does not support provider preset {normalized}"
            ));
        };
        let actual_url = url
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| format!("{normalized} OAuth requires its official endpoint"))?;
        let parallel_legacy =
            normalized == MCP_PROVIDER_PARALLEL && is_mcp_parallel_legacy_url(Some(actual_url));
        if normalized == MCP_PROVIDER_PARALLEL {
            if actual_url != crate::db::MCP_PROVIDER_PARALLEL_FULL_URL && !parallel_legacy {
                return Err(
                    "parallel OAuth requires the official full or legacy endpoint".to_string(),
                );
            }
        } else if actual_url != oauth_url {
            return Err(format!("{normalized} OAuth requires its official endpoint"));
        }
        Ok(Self {
            provider,
            preset: true,
            profiles,
            expected_resource: Some(actual_url.to_string()),
            parallel_legacy,
        })
    }

    pub(crate) fn allows_public_client(&self) -> bool {
        self.preset
    }

    pub(crate) fn prefers_public_client_none(&self, metadata: &AuthorizationMetadata) -> bool {
        self.preset
            && self.provider.id == MCP_PROVIDER_PARALLEL
            && metadata
                .code_challenge_methods_supported
                .as_deref()
                .is_some_and(|methods| methods.iter().any(|method| method == "S256"))
            && metadata
                .additional_fields
                .get("token_endpoint_auth_methods_supported")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|methods| methods.iter().any(|method| method.as_str() == Some("none")))
    }

    pub(crate) fn requested_scopes(&self) -> &'static [&'static str] {
        if self.preset {
            self.provider.oauth_scopes
        } else {
            GENERIC_SCOPES
        }
    }

    pub(crate) fn requested_scope_string(&self) -> String {
        self.requested_scopes().join(" ")
    }

    pub(crate) fn requested_scope_owned(&self) -> Vec<String> {
        self.requested_scopes()
            .iter()
            .map(|scope| (*scope).to_string())
            .collect()
    }

    pub(crate) fn expected_resource(&self) -> Option<&str> {
        self.expected_resource.as_deref()
    }

    pub(crate) fn discovery_challenge(&self) -> Option<&'static str> {
        (self.provider.id == MCP_PROVIDER_PARALLEL).then_some(if self.parallel_legacy {
            PARALLEL_DISCOVERY_CHALLENGE
        } else {
            PARALLEL_FULL_DISCOVERY_CHALLENGE
        })
    }

    pub(crate) fn resolve_resource(
        &self,
        authorization_resource: Option<String>,
        server_url: &str,
    ) -> Result<String, String> {
        match self.expected_resource() {
            Some(expected) => match authorization_resource {
                Some(resource) if resource == expected => Ok(resource),
                Some(_) => Err(format!(
                    "{} OAuth resource does not match the official endpoint",
                    self.provider.id
                )),
                None => Err(format!(
                    "{} OAuth authorization request is missing its resource indicator",
                    self.provider.id
                )),
            },
            None => Ok(authorization_resource.unwrap_or_else(|| server_url.to_string())),
        }
    }

    pub(crate) fn validate_registration(
        &self,
        resource: &str,
        metadata: &AuthorizationMetadata,
    ) -> Result<(), String> {
        if !self.preset {
            return Ok(());
        }
        let expected = self
            .expected_resource()
            .ok_or_else(|| "preset OAuth resource is unavailable".to_string())?;
        if resource != expected {
            return Err(format!(
                "{} OAuth resource does not match the official endpoint",
                self.provider.id
            ));
        }
        self.validate_metadata(metadata)
    }

    pub(crate) fn validate_metadata(&self, metadata: &AuthorizationMetadata) -> Result<(), String> {
        if !self.preset {
            return Ok(());
        }
        let issuer = metadata.issuer.as_deref().ok_or_else(|| {
            format!(
                "{} authorization server metadata is missing its issuer",
                self.provider.id
            )
        })?;
        let profile = self
            .profiles
            .iter()
            .find(|profile| profile.issuer == issuer)
            .ok_or_else(|| {
                format!(
                    "{} authorization server issuer is not in the pinned allowlist",
                    self.provider.id
                )
            })?;
        if metadata.authorization_endpoint != profile.authorization_endpoint
            || metadata.token_endpoint != profile.token_endpoint
            || metadata.registration_endpoint.as_deref() != Some(profile.registration_endpoint)
        {
            return Err(format!(
                "{} authorization server endpoints do not match the pinned profile",
                self.provider.id
            ));
        }
        if let Some(value) = metadata.additional_fields.get("revocation_endpoint") {
            let revocation = value.as_str().ok_or_else(|| {
                format!(
                    "{} authorization server revocation endpoint is invalid",
                    self.provider.id
                )
            })?;
            if profile.revocation_endpoint != Some(revocation) {
                return Err(format!(
                    "{} authorization server revocation endpoint is not pinned",
                    self.provider.id
                ));
            }
        }
        let required = self.requested_scopes();
        let supported = metadata.scopes_supported.as_deref().ok_or_else(|| {
            format!(
                "{} authorization server does not publish supported scopes",
                self.provider.id
            )
        })?;
        if required
            .iter()
            .any(|scope| !supported.iter().any(|candidate| candidate == scope))
        {
            return Err(format!(
                "{} authorization server does not support the exact preset scopes",
                self.provider.id
            ));
        }
        Ok(())
    }

    pub(crate) fn validate_granted_scopes(&self, scopes: &[String]) -> Result<(), String> {
        let allowed = self.requested_scopes();
        if scopes
            .iter()
            .any(|scope| !allowed.iter().any(|candidate| *candidate == scope.as_str()))
        {
            return Err(if self.preset {
                format!(
                    "the authorization server granted scopes beyond the {} preset scopes",
                    self.provider.id
                )
            } else {
                "the authorization server granted scopes beyond the requested scope policy"
                    .to_string()
            });
        }
        Ok(())
    }
}
