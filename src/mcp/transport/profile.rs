use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use rmcp::{
    RoleClient,
    model::{ClientJsonRpcMessage, ClientNotification, ClientRequest, ServerJsonRpcMessage},
    transport::Transport,
};
use serde_json::Value;
use uuid::Uuid;

use crate::db::McpServer;

static ACTIVE: LazyLock<Mutex<HashMap<Uuid, usize>>> = LazyLock::new(Default::default);
tokio::task_local! {
    static CURRENT: RefCell<Profile>;
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Prepare,
    Connect,
    Discover,
    Initialize,
    Initialized,
    Dispatch,
    Close,
    InitWait,
}

struct Profile {
    server: Uuid,
    method: &'static str,
    active: usize,
    started: Instant,
    since: Instant,
    phase: Phase,
    times: [Duration; 8],
    reused: Option<bool>,
    attempts: usize,
    dispatch_failed: bool,
    outcome: &'static str,
    status: Option<u16>,
}

impl Profile {
    fn advance(&mut self, phase: Phase) {
        let now = Instant::now();
        self.times[self.phase as usize] += now - self.since;
        self.since = now;
        self.phase = phase;
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        {
            let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(count) = active.get_mut(&self.server) {
                *count -= 1;
                if *count == 0 {
                    active.remove(&self.server);
                }
            }
        }
        self.advance(self.phase);
        let ms = |phase: Phase| self.times[phase as usize].as_micros() as f64 / 1000.0;
        tracing::info!(
            server_id = %self.server,
            method = self.method,
            inflight_at_start = self.active,
            attempts = self.attempts,
            session_reused = self.reused,
            init_wait_ms = ms(Phase::InitWait),
            dispatch_failed = self.dispatch_failed,
            last_phase = ?self.phase,
            outcome = self.outcome,
            upstream_status = self.status,
            prepare_ms = ms(Phase::Prepare),
            connect_ms = ms(Phase::Connect),
            discover_ms = ms(Phase::Discover),
            initialize_ms = ms(Phase::Initialize),
            initialized_ms = ms(Phase::Initialized),
            dispatch_ms = ms(Phase::Dispatch),
            close_ms = ms(Phase::Close),
            total_ms = (self.since - self.started).as_micros() as f64 / 1000.0,
            "mcp_upstream_profile"
        );
    }
}

pub(super) async fn measure(
    server: &McpServer,
    request: &Value,
    timeout: Duration,
    call: impl Future<Output = anyhow::Result<Value>>,
) -> anyhow::Result<Value> {
    let active = {
        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        let count = active.entry(server.server_id).or_default();
        *count += 1;
        *count
    };
    let started = Instant::now();
    let profile = Profile {
        server: server.server_id,
        method: match request["method"].as_str() {
            Some("tools/call") => "tools/call",
            Some("resources/read") => "resources/read",
            Some("prompts/get") => "prompts/get",
            Some("completion/complete") => "completion/complete",
            _ => "other",
        },
        active,
        started,
        since: started,
        phase: Phase::Prepare,
        times: [Duration::ZERO; 8],
        reused: None,
        attempts: 0,
        dispatch_failed: false,
        outcome: "cancelled",
        status: None,
    };
    CURRENT
        .scope(RefCell::new(profile), async {
            let result = tokio::time::timeout(timeout, call).await;
            update(|p| {
                p.outcome = match &result {
                    Err(_) => "timeout",
                    Ok(Err(err)) => {
                        p.status = super::transport_status(err).map(|s| s.as_u16());
                        "error"
                    }
                    Ok(Ok(v)) if v.get("error").is_some() => "rpc_error",
                    Ok(Ok(v)) if v["result"]["isError"] == true => "tool_error",
                    Ok(Ok(_)) => "ok",
                };
            });
            result?
        })
        .await
}

fn update(f: impl FnOnce(&mut Profile)) {
    let _ = CURRENT.try_with(|p| f(&mut p.borrow_mut()));
}

pub(super) fn attempt() {
    update(|p| {
        p.attempts += 1;
        p.reused = None;
        p.advance(Phase::Connect);
    });
}

pub(super) fn waiting() {
    update(|p| p.advance(Phase::InitWait));
}

pub(super) fn connecting() {
    update(|p| p.advance(Phase::Connect));
}

pub(super) fn session(reused: bool) {
    update(|p| p.reused = Some(reused));
}

pub(super) fn dispatch() {
    update(|p| p.advance(Phase::Dispatch));
}

pub(super) fn closing(dispatch_failed: bool) {
    update(|p| {
        p.dispatch_failed |= dispatch_failed;
        p.advance(Phase::Close);
    });
}

pub(super) struct TimedTransport<T>(pub(super) T);

impl<T: Transport<RoleClient>> Transport<RoleClient> for TimedTransport<T> {
    type Error = T::Error;

    fn name() -> std::borrow::Cow<'static, str> {
        T::name()
    }

    fn send(
        &mut self,
        item: ClientJsonRpcMessage,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
        let phase = match &item {
            ClientJsonRpcMessage::Request(r) => match &r.request {
                ClientRequest::DiscoverRequest(_) => Some(Phase::Discover),
                ClientRequest::InitializeRequest(_) => Some(Phase::Initialize),
                _ => None,
            },
            ClientJsonRpcMessage::Notification(n)
                if matches!(
                    n.notification,
                    ClientNotification::InitializedNotification(_)
                ) =>
            {
                Some(Phase::Initialized)
            }
            _ => None,
        };
        if let Some(phase) = phase {
            update(|p| p.advance(phase));
        }
        let send = self.0.send(item);
        async move {
            let result = send.await;
            if phase == Some(Phase::Initialized) && result.is_ok() {
                update(|p| p.advance(Phase::Connect));
            }
            result
        }
    }

    async fn receive(&mut self) -> Option<ServerJsonRpcMessage> {
        let msg = self.0.receive().await;
        if matches!(
            msg,
            Some(ServerJsonRpcMessage::Response(_) | ServerJsonRpcMessage::Error(_))
        ) {
            update(|p| {
                if matches!(p.phase, Phase::Discover | Phase::Initialize) {
                    p.advance(Phase::Connect);
                }
            });
        }
        msg
    }

    async fn close(&mut self) -> Result<(), Self::Error> {
        self.0.close().await
    }
}
