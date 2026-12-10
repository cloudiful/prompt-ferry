//! Worker registry lifecycle: admit the process before it serves, keep the
//! Valkey lease current while it is live, and release it after shutdown.
//!
//! Admission is a gate: the identity is claimed before any service starts,
//! and a collision is rejected immediately instead of being retried while the
//! worker serves. A worker that loses its fencing stops serving instead of
//! continuing with a dead identity.
//!
//! The lease is bounded from the admission instant: the heartbeat task and
//! the watchdog both measure the remaining lease against the last successful
//! heartbeat, so a stalled or failing Valkey operation stops the worker before
//! another process can claim the identity.

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tracing::{info, warn};

use super::lifecycle::RuntimeControl;
use crate::config::WorkerConfig;
use crate::node_registry::{Admission, HEARTBEAT, LEASE, NodeRegistry, Ownership};

/// How long a failed heartbeat may be retried while the registry row is
/// still proven to be live.
///
/// The row expires `WORKER_OFFLINE_AFTER_SECONDS` after the last successful
/// heartbeat, so a retry is only allowed while the remaining lease covers it.
const HEARTBEAT_RETRY_GRACE_SECONDS: u64 = 5;

/// Upper bound for one complete Valkey connection/script operation.
///
/// A stalled operation must not keep the worker alive past its lease.
const REGISTRY_OPERATION_TIMEOUT: Duration = crate::node_registry::OPERATION_TIMEOUT;

/// Upper bound for one whole heartbeat attempt.
///
/// The conservative whole-attempt safety budget is retained independently of
/// the shorter Valkey operation deadline.
const REGISTRY_HEARTBEAT_BUDGET: Duration = Duration::from_secs(10);

/// How often the lease watchdog checks the remaining lease.
const LEASE_WATCHDOG_CHECK_INTERVAL: Duration = Duration::from_secs(1);

/// Whether a failed heartbeat may still be retried.
///
/// The registry row expires `lease` after the last successful heartbeat, so a
/// retry is only safe while the remaining lease covers the attempt that is
/// about to start. The budget covers the whole attempt, so a retry that
/// starts inside the remaining lease cannot outlive it.
pub(super) fn may_retry_heartbeat(elapsed_since_success: Duration, lease: Duration) -> bool {
    lease_covers_heartbeat(
        elapsed_since_success,
        lease,
        REGISTRY_HEARTBEAT_BUDGET,
        LEASE_WATCHDOG_CHECK_INTERVAL,
    )
}

/// Whether the remaining lease still covers a heartbeat that is in flight.
///
/// The renewal timestamp is taken before the Valkey operation, so the local
/// estimate of the remaining lease is never longer than the lease the
/// Valkey grants. The budget also covers the operation deadline of the
/// heartbeat and the interval of the watchdog, so the worker stops before
/// the recorded lease can expire.
pub(super) fn lease_covers_heartbeat(
    elapsed_since_success: Duration,
    lease: Duration,
    operation_timeout: Duration,
    check_interval: Duration,
) -> bool {
    elapsed_since_success
        + operation_timeout
        + check_interval
        + Duration::from_secs(HEARTBEAT_RETRY_GRACE_SECONDS)
        < lease
}

/// The delay before the next heartbeat attempt.
///
/// A failed heartbeat is retried promptly while the remaining lease still
/// covers it. The retry does not wait for the next heartbeat interval: a
/// failure in the last interval before the expiry would otherwise reach the
/// expiry before the next attempt. `None` means the worker must stop
/// instead of retrying.
pub(super) fn heartbeat_retry_delay(
    elapsed_since_success: Duration,
    lease: Duration,
) -> Option<Duration> {
    if may_retry_heartbeat(elapsed_since_success, lease) {
        Some(Duration::from_secs(1))
    } else {
        None
    }
}

/// The lease state of this incarnation.
///
/// The tracker measures the time since the last successful heartbeat, which
/// starts at the admission instant: the admission itself writes the first
/// heartbeat, so the lease is never renewed from a later task start.
#[derive(Clone)]
pub(super) struct LeaseTracker {
    elapsed_millis: Arc<AtomicU64>,
}

impl LeaseTracker {
    pub(super) fn new() -> Self {
        Self {
            elapsed_millis: Arc::new(AtomicU64::new(0)),
        }
    }

    pub(super) fn is_usable(&self, admitted_at: Instant) -> bool {
        may_retry_heartbeat(self.elapsed_since_success(admitted_at), LEASE)
    }

    /// Record a successful heartbeat.
    ///
    /// The instant is the one taken before the Valkey operation, so the measured
    /// lease is never longer than the lease the Valkey granted.
    fn record_success(&self, admitted_at: Instant, renewal_instant: Instant) {
        let elapsed = renewal_instant
            .saturating_duration_since(admitted_at)
            .as_millis()
            .min(u128::from(u64::MAX)) as u64;
        self.elapsed_millis.store(elapsed, Ordering::SeqCst);
    }

    /// The time that passed since the last successful heartbeat.
    fn elapsed_since_success(&self, admitted_at: Instant) -> Duration {
        let now = admitted_at.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        let last = self.elapsed_millis.load(Ordering::SeqCst);
        Duration::from_millis(now.saturating_sub(last))
    }
}

/// Admit this process to the worker registry.
///
/// The identity is claimed atomically in Valkey. Recovery quarantine waits
/// without serving; a live identity collision is rejected immediately.
/// The ownership carries the operation-start instant for conservative local validity.
pub(super) async fn admit_worker(
    registry: &NodeRegistry,
    config: &WorkerConfig,
    control: &RuntimeControl,
) -> anyhow::Result<Ownership> {
    let worker_id = config.resolved_worker_identity();
    loop {
        if control.is_fail_closed() {
            anyhow::bail!("node admission cancelled");
        }
        let result = tokio::select! {
            result = registry.admit(&worker_id, control.worker_instance_id()) => result?,
            _ = control.wait_for_shutdown() => anyhow::bail!("node admission cancelled"),
        };
        match result {
            Admission::Granted(owner) => {
                if control.is_fail_closed()
                    || !may_retry_heartbeat(owner.operation_started.elapsed(), owner.granted)
                {
                    anyhow::bail!("node admission no longer usable");
                }
                info!(%worker_id, "node admitted to Valkey registry");
                return Ok(owner);
            }
            Admission::Warming(remaining) => {
                info!(
                    remaining_seconds = remaining.as_secs(),
                    "node registry recovery quarantine"
                );
                tokio::select! {
                    _ = tokio::time::sleep(remaining.min(Duration::from_secs(5))) => {},
                    _ = control.wait_for_shutdown() => anyhow::bail!("node admission cancelled"),
                }
            }
            Admission::Collision => {
                anyhow::bail!("another live node owns the identity '{worker_id}'")
            }
            Admission::Fenced => {
                anyhow::bail!("node registry rejected stale configuration or ownership")
            }
        }
    }
}

/// Release the registry row of this incarnation.
pub(super) async fn release_worker(registry: &NodeRegistry, owner: &Ownership) {
    match registry.release(owner).await {
        Ok(true) => info!(worker_id = %owner.identity, "node registry entry released"),
        Ok(false) => {}
        Err(err) => warn!(error = %err, "failed to release node registry entry; relying on expiry"),
    }
}

/// Outcome of one bounded heartbeat attempt.
enum HeartbeatOutcome {
    /// The registry row was refreshed.
    Renewed,
    /// The registry row belongs to a newer incarnation.
    FencingLost,
}

/// Keep the registry row of the admitted worker current until the worker
/// stops serving.
///
/// The heartbeat keeps running while the worker drains its accepted work: the
/// row is released by the caller only after every service and every in-flight
/// execution stopped, so a replacement worker never serves next to a worker
/// that still executes accepted requests.
pub(super) fn spawn_worker_registry(
    registry: Arc<NodeRegistry>,
    owner: Ownership,
    control: &RuntimeControl,
    admitted_at: Instant,
    tracker: LeaseTracker,
    stop: watch::Receiver<bool>,
) -> JoinHandle<()> {
    let worker_id = owner.identity.clone();
    let control = control.clone();
    tokio::spawn(async move {
        let lease = LEASE;
        let heartbeat_interval = HEARTBEAT;
        let mut next_heartbeat = admitted_at + heartbeat_interval;
        loop {
            let wait = tokio::time::sleep_until(tokio::time::Instant::from_std(next_heartbeat));
            tokio::pin!(wait);
            tokio::select! {
                _ = wait_for_registry_stop(stop.clone()) => break,
                _ = &mut wait => {}
            }

            // The renewal timestamp precedes the complete Valkey operation,
            // so response latency never extends the local lease.
            let renewal_instant = Instant::now();
            if control.is_fail_closed()
                || !may_retry_heartbeat(tracker.elapsed_since_success(admitted_at), lease)
            {
                control.begin_fail_closed_shutdown();
                break;
            }
            match heartbeat_once(&registry, &owner).await {
                Ok(HeartbeatOutcome::Renewed) => {
                    if control.is_fail_closed()
                        || !may_retry_heartbeat(tracker.elapsed_since_success(admitted_at), lease)
                    {
                        control.begin_fail_closed_shutdown();
                        break;
                    }
                    tracker.record_success(admitted_at, renewal_instant);
                    next_heartbeat = Instant::now() + heartbeat_interval;
                }
                Ok(HeartbeatOutcome::FencingLost) => {
                    // The registry row belongs to a newer incarnation:
                    // this process lost its fencing and must not keep
                    // serving requests under a dead identity.
                    warn!(
                        %worker_id,
                        "worker registry entry belongs to a newer incarnation; stopping the worker service"
                    );
                    control.begin_fail_closed_shutdown();
                    break;
                }
                Err(err) => {
                    // The heartbeat failed. The row expires after the offline
                    // window, so the worker may only retry while the remaining
                    // lease still covers it.
                    let elapsed = tracker.elapsed_since_success(admitted_at);
                    match heartbeat_retry_delay(elapsed, lease) {
                        Some(retry_delay) => {
                            warn!(
                                error = %err,
                                remaining_lease_seconds = lease.saturating_sub(elapsed).as_secs(),
                                "worker registry heartbeat failed; retrying inside the remaining lease"
                            );
                            next_heartbeat = Instant::now() + retry_delay;
                        }
                        None => {
                            warn!(
                                error = %err,
                                "worker registry heartbeat failed and the registry lease is about to expire; \
                                 stopping the worker service"
                            );
                            control.begin_fail_closed_shutdown();
                            break;
                        }
                    }
                }
            }
        }
    })
}

/// Stop the worker service when the registry lease is about to expire.
///
/// The watchdog runs next to the heartbeat task, so a heartbeat that hangs
/// inside Valkey cannot keep the worker alive past its lease. It stops
/// the worker conservatively: the identity may already be claimed by another
/// process, so the work is cancelled instead of drained.
pub(super) fn spawn_lease_watchdog(
    control: &RuntimeControl,
    admitted_at: Instant,
    tracker: LeaseTracker,
    stop: watch::Receiver<bool>,
) -> JoinHandle<()> {
    let control = control.clone();
    tokio::spawn(async move {
        let lease = LEASE;
        loop {
            tokio::select! {
                _ = wait_for_registry_stop(stop.clone()) => break,
                _ = tokio::time::sleep(LEASE_WATCHDOG_CHECK_INTERVAL) => {}
            }
            let elapsed = tracker.elapsed_since_success(admitted_at);
            if !lease_covers_heartbeat(
                elapsed,
                lease,
                REGISTRY_HEARTBEAT_BUDGET,
                LEASE_WATCHDOG_CHECK_INTERVAL,
            ) {
                warn!(
                    remaining_lease_seconds = lease.saturating_sub(elapsed).as_secs(),
                    "the worker registry lease is about to expire; stopping the worker service"
                );
                control.begin_fail_closed_shutdown();
                break;
            }
        }
    })
}

/// Resolve when the worker asked the registry tasks to stop.
async fn wait_for_registry_stop(mut stop: watch::Receiver<bool>) {
    if *stop.borrow() {
        return;
    }
    let _ = stop.changed().await;
}

/// Run one bounded heartbeat attempt.
///
/// The complete Valkey connection/script invocation is bounded; PostgreSQL
/// gate/configuration reads run only in the separate control watcher.
async fn heartbeat_once(
    registry: &NodeRegistry,
    owner: &Ownership,
) -> anyhow::Result<HeartbeatOutcome> {
    let started = Instant::now();
    let renewed = registry.renew(owner).await?;
    if remaining_operation_budget(started.elapsed(), REGISTRY_OPERATION_TIMEOUT).is_none() {
        anyhow::bail!("node registry heartbeat exhausted its operation budget");
    }
    Ok(if renewed {
        HeartbeatOutcome::Renewed
    } else {
        HeartbeatOutcome::FencingLost
    })
}

fn remaining_operation_budget(elapsed: Duration, budget: Duration) -> Option<Duration> {
    budget
        .checked_sub(elapsed)
        .filter(|remaining| !remaining.is_zero())
}

#[cfg(test)]
mod tests {
    use super::{
        HEARTBEAT_RETRY_GRACE_SECONDS, LeaseTracker, heartbeat_retry_delay, lease_covers_heartbeat,
        may_retry_heartbeat, remaining_operation_budget,
    };
    use std::time::{Duration, Instant};

    #[test]
    fn a_failed_heartbeat_is_only_retried_inside_the_remaining_lease() {
        let lease = Duration::from_secs(45);
        assert!(may_retry_heartbeat(Duration::from_secs(1), lease));
        // The retry budget covers the whole heartbeat attempt, so the last
        // safe moment is well before the expiry.
        assert!(!may_retry_heartbeat(
            lease - Duration::from_secs(HEARTBEAT_RETRY_GRACE_SECONDS),
            lease
        ));
        assert!(!may_retry_heartbeat(lease, lease));
    }

    #[test]
    fn a_failed_heartbeat_is_retried_promptly_and_stops_before_the_expiry() {
        let lease = Duration::from_secs(45);
        // The retry does not wait for the next heartbeat interval: a failure
        // late in the last interval would otherwise reach the expiry first.
        assert_eq!(
            heartbeat_retry_delay(Duration::from_secs(15), lease),
            Some(Duration::from_secs(1))
        );
        // The last safe moment before the expiry stops the worker.
        assert_eq!(
            heartbeat_retry_delay(
                lease - Duration::from_secs(HEARTBEAT_RETRY_GRACE_SECONDS),
                lease
            ),
            None
        );
        assert_eq!(heartbeat_retry_delay(lease, lease), None);
    }

    #[test]
    fn the_watchdog_budget_covers_the_operation_and_the_check_interval() {
        let lease = Duration::from_secs(45);
        let operation = Duration::from_secs(5);
        let check = Duration::from_secs(1);
        // The lease still covers a heartbeat that is in flight.
        assert!(lease_covers_heartbeat(
            Duration::from_secs(30),
            lease,
            operation,
            check
        ));
        // The last moment that still covers it stops the worker, before the
        // recorded lease can expire.
        assert!(!lease_covers_heartbeat(
            lease - operation - check - Duration::from_secs(HEARTBEAT_RETRY_GRACE_SECONDS),
            lease,
            operation,
            check
        ));
        assert!(!lease_covers_heartbeat(lease, lease, operation, check));
    }

    #[test]
    fn the_heartbeat_write_budget_is_shared_with_the_connection_wait() {
        let budget = Duration::from_secs(5);
        assert_eq!(
            remaining_operation_budget(Duration::ZERO, budget),
            Some(budget)
        );
        assert_eq!(
            remaining_operation_budget(Duration::from_secs(1), budget),
            Some(Duration::from_secs(4))
        );
        assert_eq!(
            remaining_operation_budget(Duration::from_millis(4_999), budget),
            Some(Duration::from_millis(1))
        );
        assert_eq!(remaining_operation_budget(budget, budget), None);
        assert_eq!(
            remaining_operation_budget(budget + Duration::from_secs(1), budget),
            None
        );

        let after_one_second =
            remaining_operation_budget(Duration::from_secs(1), budget).expect("budget remains");
        let after_two_seconds =
            remaining_operation_budget(Duration::from_secs(2), budget).expect("budget remains");
        assert_eq!(
            after_two_seconds,
            after_one_second - Duration::from_secs(1),
            "a later measurement must not hand the execution stage a fresh budget"
        );
    }

    #[test]
    fn the_lease_is_measured_from_the_admission_and_not_from_a_later_start() {
        let admitted_at = Instant::now();
        let tracker = LeaseTracker::new();
        // The admission itself is the first successful heartbeat.
        assert!(tracker.elapsed_since_success(admitted_at) < Duration::from_secs(1));

        std::thread::sleep(Duration::from_millis(20));
        tracker.record_success(admitted_at, Instant::now());
        let after_success = tracker.elapsed_since_success(admitted_at);
        assert!(after_success < Duration::from_secs(1));
    }
}
