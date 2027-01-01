use super::*;
use crate::{
    config::NativeApi,
    db::{self, EndpointProvider},
    openai_compat::CompatError,
    response_affinity::api_key_fingerprint as hash,
    upstream_adapter::PreparedRequestBody,
};
use std::collections::BTreeSet;

pub(in crate::worker::runtime::ai) fn denied() -> CompatError {
    CompatError::new(
        StatusCode::BAD_REQUEST,
        "invalid_file_reference",
        "File reference is unavailable for this request",
    )
}

pub(super) fn safe_id(id: &str) -> bool {
    id.starts_with("file-")
        && (6..=256).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub(super) async fn owner(
    services: &RuntimeServices,
    request: &BufferedBridgeRequest,
    ctx: &RequestExecutionContext,
    route: Option<&str>,
) -> Option<String> {
    let user = ctx.user_id.filter(|v| *v > 0)?;
    let key = ctx.client_key_id?;
    let fingerprint = request
        .client_key_hash
        .as_deref()
        .filter(|s| !s.is_empty())?;
    let route = uuid::Uuid::parse_str(route?).ok()?;
    if route.is_nil()
        || !db::client_key_active_by_hash(&services.admin_state()?.pool, user, fingerprint)
            .await
            .ok()?
    {
        return None;
    }
    Some(hash(&format!("{user}:{key}:{route}:{fingerprint}")))
}

pub(super) fn cache_key(owner: &str, id: &str) -> String {
    format!("pfy:files:{}", hash(&format!("{owner}:{id}")))
}

#[derive(Default, PartialEq, Eq)]
struct References {
    ids: BTreeSet<String>,
    tool: bool,
    video: bool,
    invalid: bool,
}

impl References {
    fn add(&mut self, value: &Value) {
        match value.as_str().filter(|s| safe_id(s)) {
            Some(id) if self.ids.len() < 128 => {
                self.ids.insert(id.to_owned());
            }
            _ => self.invalid = true,
        }
    }

    fn scan(&mut self, value: &Value) {
        if let Some(items) = value.as_array() {
            for item in items {
                self.scan(item)
            }
            return;
        }
        let Some(obj) = value.as_object() else { return };
        let kind = value["type"].as_str().unwrap_or_default();
        if matches!(kind, "video_read" | "input_video_reference") {
            match value["execution"].as_str() {
                Some("client") => {}
                Some("server") if kind == "video_read" => self.tool = true,
                Some("server") => {
                    self.video = true;
                    self.invalid |= !value["file_id"].as_str().is_some_and(safe_id);
                }
                _ => self.invalid = true,
            }
        }
        if let Some(id) = obj.get("file_id").filter(|v| !v.is_null()) {
            self.add(id)
        }
        if let Some(ids) = obj.get("file_ids").filter(|v| !v.is_null()) {
            if let Some(ids) = ids.as_array() {
                for id in ids {
                    self.add(id)
                }
            } else {
                self.invalid = true
            }
        }
        if matches!(
            kind,
            "item_reference" | "file" | "input_file" | "input_image"
        ) && value["id"]
            .as_str()
            .is_some_and(|id| id.starts_with("file-"))
        {
            self.add(&value["id"])
        }
        for (key, child) in obj {
            match key.as_str() {
                "input" | "content" | "messages" | "file" | "image" | "image_url" | "tools"
                | "container" | "attachments" | "item" | "items" | "response" | "session"
                | "prompt" | "output" | "source" | "files" | "tool_resources"
                | "code_interpreter" | "mask" | "input_image_mask" | "video" | "image_file"
                | "frames" | "audio" | "tool_outputs" | "input_audio" => self.scan(child),
                "variables" => {
                    if let Some(vars) = child.as_object() {
                        for variable in vars.values() {
                            self.scan(variable)
                        }
                    }
                }
                _ => {}
            }
        }
    }
    fn parse(body: &[u8]) -> Self {
        let mut refs = Self::default();
        if !body.contains(&b'\\')
            && !body
                .windows(5)
                .any(|s| s == b"file_" || s == b"video" || s == b"file-")
        {
            return refs;
        }
        match serde_json::from_slice::<Value>(body) {
            Ok(v) => refs.scan(&v),
            Err(_) => refs.invalid = true,
        }
        refs
    }
}

#[derive(Default)]
pub(in crate::worker::runtime::ai) struct Policy {
    references: References,
    pub(super) binding: Option<Binding>,
    pub(super) operation: bool,
}

fn official(provider: EndpointProvider, base: &str) -> bool {
    provider == EndpointProvider::OpenAi
        && crate::upstream_presets::derive_route_base(
            provider.into(),
            base,
            NativeApi::Responses.into(),
        )
        .is_some()
}

pub(in crate::worker::runtime::ai) fn platform(route: &db::RouteConfig) -> bool {
    route.provider == EndpointProvider::OpenAi
        || reqwest::Url::parse(&route.base_url)
            .is_ok_and(|url| url.host_str() == Some("api.openai.com"))
}

pub(super) fn destination(route: &db::RouteConfig) -> Destination {
    Destination {
        endpoint: route.route_id,
        base: hash(&route.base_url),
        key: route.endpoint_key_id,
        fingerprint: hash(&route.api_key),
        model: MODEL.to_owned(),
    }
}

impl Policy {
    pub(in crate::worker::runtime::ai) async fn inspect(
        request: &BufferedBridgeRequest,
        ctx: &RequestExecutionContext,
        route: Option<&str>,
        services: &RuntimeServices,
    ) -> Self {
        if crate::audio_transcriptions::is_path(&request.path) {
            return Self::default();
        }
        let mut references = References::parse(&request.body);
        if references.video || references.tool {
            let compact = request.path == "/v1/responses/compact";
            references.invalid |= (!compact && request.path != "/v1/responses")
                || ctx.request_model.as_deref() != Some(MODEL)
                || !references.video
                || (!compact && !references.tool)
                || references.ids.is_empty();
        }
        let mut binding: Option<Binding> = None;
        if !references.ids.is_empty() && !references.invalid {
            if let (Some(owner), Some(cache)) =
                (owner(services, request, ctx, route).await, store(services))
            {
                for id in &references.ids {
                    let Ok(next) = cache.file_binding(&cache_key(&owner, id)).await else {
                        references.invalid = true;
                        break;
                    };
                    if let Some(current) = &mut binding {
                        if current.destination != next.destination {
                            references.invalid = true;
                            break;
                        }
                        current.expires_at = current.expires_at.min(next.expires_at);
                    } else {
                        binding = Some(next)
                    }
                }
            } else {
                references.invalid = true
            }
        }
        if references.invalid {
            binding = None
        }
        Self {
            references,
            binding,
            operation: false,
        }
    }

    pub(in crate::worker::runtime::ai) fn pinned(&self) -> bool {
        self.operation || self.binding.is_some()
    }

    fn filter_keys(
        &self,
        endpoint: uuid::Uuid,
        base: &str,
        keys: &mut Vec<db::EndpointApiKey>,
        secret: &str,
    ) -> bool {
        let had_keys = !keys.is_empty();
        keys.retain(|k| {
            k.enabled
                && k.endpoint_id == endpoint
                && !k.api_key.trim().is_empty()
                && k.contributor_user_id.is_none()
        });
        if let Some(b) = &self.binding {
            let dest = &b.destination;
            if dest.endpoint != endpoint || dest.base != hash(base) || dest.model != MODEL {
                return false;
            }
            keys.retain(|k| {
                (!k.key_id.is_nil()).then_some(k.key_id) == dest.key
                    && hash(&k.api_key) == dest.fingerprint
            });
            if had_keys {
                return !keys.is_empty();
            }
            return dest.key.is_none() && hash(secret) == dest.fingerprint;
        }
        !had_keys || !keys.is_empty()
    }

    pub(in crate::worker::runtime::ai) fn filter_targets(
        &self,
        candidate: &mut db::ModelRouteCandidate,
    ) {
        if !self.pinned() {
            return;
        }
        candidate.targets.retain_mut(|t| {
            official(t.provider, &t.base_url)
                && !t.has_oauth_token
                && (!(self.operation || self.references.video)
                    || (matches!(t.native_api, NativeApi::Responses | NativeApi::Auto)
                        && t.upstream_model.as_deref().unwrap_or(MODEL) == MODEL))
                && self.filter_keys(t.endpoint_id, &t.base_url, &mut t.api_keys, &t.api_key)
        });
    }

    pub(in crate::worker::runtime::ai) fn eligible_route(&self, route: &db::RouteConfig) -> bool {
        !self.pinned()
            || (official(route.provider, &route.base_url)
                && !route.has_oauth_token
                && (!(self.operation || self.references.video)
                    || (matches!(route.native_api, NativeApi::Responses | NativeApi::Auto)
                        && route.upstream_model.as_deref().unwrap_or(MODEL) == MODEL))
                && self.binding.as_ref().is_none_or(|b| {
                    b.destination.endpoint == route.route_id
                        && b.destination.base == hash(&route.base_url)
                }))
    }

    pub(in crate::worker::runtime::ai) fn filter_route(
        &self,
        route: &mut db::RouteConfig,
    ) -> anyhow::Result<()> {
        if self.pinned() {
            anyhow::ensure!(
                self.filter_keys(
                    route.route_id,
                    &route.base_url,
                    &mut route.api_keys,
                    &route.api_key
                ),
                "file route unavailable"
            );
        }
        Ok(())
    }

    pub(in crate::worker::runtime::ai) fn allows(&self, route: &db::RouteConfig) -> bool {
        if self.references.invalid {
            return !platform(route) && !self.references.video && !self.references.tool;
        }
        if !self.pinned() {
            return true;
        }
        official(route.provider, &route.base_url)
            && !route.has_oauth_token
            && route.contributor().is_none()
            && !route.api_key.trim().is_empty()
            && (!(self.operation || self.references.video)
                || (route.native_api == NativeApi::Responses
                    && route.upstream_model.as_deref().unwrap_or(MODEL) == MODEL))
            && self
                .binding
                .as_ref()
                .is_none_or(|b| b.expires_at > now() && b.destination == destination(route))
    }

    pub(in crate::worker::runtime::ai) fn check_body(
        &self,
        route: &db::RouteConfig,
        path: &str,
        body: &PreparedRequestBody,
        oauth: bool,
    ) -> bool {
        if !platform(route) || crate::audio_transcriptions::is_path(path) {
            return true;
        }
        let (PreparedRequestBody::BufferedBytes(bytes)
        | PreparedRequestBody::PassthroughStream(bytes)) = body;
        let actual = References::parse(bytes);
        self.allows(route)
            && (!self.pinned() || !oauth)
            && !actual.invalid
            && actual == self.references
    }

    pub(in crate::worker::runtime::ai) fn realtime_allowed(body: &str) -> bool {
        References::parse(body.as_bytes()) == References::default()
    }
}
