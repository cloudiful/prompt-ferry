use super::lifecycle::RuntimeControl;
use crate::mcp::oauth::McpOAuthService;
use std::{sync::Arc, time::Duration};
use tokio::task::JoinHandle;
use uuid::Uuid;

pub(super) fn spawn(service: Arc<McpOAuthService>, control: RuntimeControl) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut cursor = Uuid::nil();
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                biased;
                _ = control.wait_for_shutdown() => break,
                _ = interval.tick() => {}
            }
            let shutdown = control.mcp_shutdown_signal();
            let pass = service.renew_due(cursor, &shutdown);
            tokio::pin!(pass);
            tokio::select! {
                biased;
                _ = control.wait_for_shutdown() => {
                    let _ = tokio::time::timeout(Duration::from_secs(8),pass).await;
                    break;
                },
                result = &mut pass => match result {
                    Ok(next) => cursor = next,
                    Err(_) => tracing::warn!(category="mcp_oauth", "MCP OAuth renewal scan failed"),
                }
            }
        }
    })
}
