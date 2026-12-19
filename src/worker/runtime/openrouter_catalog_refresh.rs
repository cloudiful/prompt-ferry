use std::sync::Arc;
use std::time::Duration;

use tokio::task::JoinHandle;

use super::lifecycle::RuntimeControl;
use crate::worker::OpenRouterCatalog;

const CHECK_INTERVAL: Duration = Duration::from_secs(30);

pub(super) fn spawn(catalog: Arc<OpenRouterCatalog>, control: RuntimeControl) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            {
                let refresh = catalog.refresh_if_enabled();
                tokio::pin!(refresh);
                tokio::select! {
                    _ = control.wait_for_shutdown() => break,
                    _ = &mut refresh => {}
                }
            }
            tokio::select! {
                _ = control.wait_for_shutdown() => break,
                _ = tokio::time::sleep(CHECK_INTERVAL) => {}
            }
        }
    })
}
