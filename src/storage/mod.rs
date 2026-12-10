//! Contracts shared by the worker's durable and coordination backends.
//!
//! The contract describes what a backend can safely provide today. It is
//! intentionally independent from the domain repositories, which can adopt
//! it incrementally.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageBackend {
    Postgres,
}

impl StorageBackend {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Postgres => "postgres",
        }
    }

    pub const fn is_postgres(self) -> bool {
        matches!(self, Self::Postgres)
    }

    pub const fn capabilities(self) -> StorageCapabilities {
        match self {
            Self::Postgres => StorageCapabilities {
                backend: self,
                durable_configuration: true,
                encrypted_secrets: true,
                users: true,
                client_keys: true,
                endpoints: true,
                routes: true,
                settings: true,
                request_usage: true,
                raw_payload_retention: true,
                mcp: true,
                durable_replay: true,
                shared_workers: true,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoordinatorBackend {
    Valkey,
    Postgres,
    InMemory,
}

impl CoordinatorBackend {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Valkey => "valkey",
            Self::Postgres => "postgres",
            Self::InMemory => "memory",
        }
    }

    /// Shared-worker coordination is supported when the coordinator can
    /// safely arbitrate between processes on different hosts. Valkey and
    /// PostgreSQL do that natively.
    pub const fn supports_shared_workers(self) -> bool {
        matches!(self, Self::Valkey | Self::Postgres)
    }

    pub const fn is_process_local(self) -> bool {
        matches!(self, Self::InMemory)
    }

    /// True when the deployment cannot coordinate several workers and
    /// therefore runs in the degraded single-worker mode.
    ///
    /// Only PostgreSQL is in that state: it keeps its durable state in the
    /// database but has no cross-process coordinator for the shared caches,
    /// the request leases and the sessions.
    pub const fn is_degraded_single_worker(self) -> bool {
        matches!(self, Self::Postgres)
    }

    /// True when the coordinator backend survives process restart. Valkey,
    /// and PostgreSQL qualify; the in-memory fallback does
    /// not.
    pub const fn is_durable(self) -> bool {
        matches!(self, Self::Valkey | Self::Postgres)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateBackend {
    Valkey,
    Postgres,
    Memory,
    Unavailable,
}

impl StateBackend {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Valkey => "valkey",
            Self::Postgres => "postgres",
            Self::Memory => "memory",
            Self::Unavailable => "unavailable",
        }
    }

    pub const fn is_process_local(self) -> bool {
        matches!(self, Self::Memory)
    }

    /// True when the state backend is durable across process restart.
    /// Unavailable is not considered durable because no data is held.
    pub const fn is_durable(self) -> bool {
        matches!(self, Self::Valkey | Self::Postgres)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageCapabilities {
    pub backend: StorageBackend,
    pub durable_configuration: bool,
    pub encrypted_secrets: bool,
    pub users: bool,
    pub client_keys: bool,
    pub endpoints: bool,
    pub routes: bool,
    pub settings: bool,
    pub request_usage: bool,
    pub raw_payload_retention: bool,
    pub mcp: bool,
    pub durable_replay: bool,
    pub shared_workers: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageContract {
    pub backend: StorageBackend,
    pub coordinator: CoordinatorBackend,
    pub capabilities: StorageCapabilities,
    pub replay: StateBackend,
    pub sessions: StateBackend,
    pub response_affinity: StateBackend,
    pub mcp_catalog_cache: StateBackend,
    pub mcp_session_cache: StateBackend,
    pub quota_ledger: StateBackend,
    pub maintenance: StateBackend,
}

impl StorageContract {
    pub fn for_backend(backend: StorageBackend, valkey_url: &str) -> Self {
        let coordinator = if !valkey_url.trim().is_empty() {
            CoordinatorBackend::Valkey
        } else {
            CoordinatorBackend::Postgres
        };
        let cache_backend = match coordinator {
            CoordinatorBackend::Valkey => StateBackend::Valkey,
            CoordinatorBackend::Postgres => StateBackend::Memory,
            CoordinatorBackend::InMemory => StateBackend::Memory,
        };
        let mut capabilities = backend.capabilities();
        // Shared workers need a coordinator that arbitrates between
        // processes. Without a shared Valkey the PostgreSQL deployment runs
        // in the degraded single-worker mode and must not advertise the
        // shared-worker capability.
        capabilities.shared_workers =
            capabilities.shared_workers && !coordinator.is_degraded_single_worker();
        Self {
            backend,
            coordinator,
            capabilities,
            replay: match coordinator {
                CoordinatorBackend::Postgres => StateBackend::Postgres,
                _ => cache_backend,
            },
            sessions: match coordinator {
                CoordinatorBackend::Postgres => StateBackend::Unavailable,
                _ => cache_backend,
            },
            response_affinity: cache_backend,
            mcp_catalog_cache: cache_backend,
            mcp_session_cache: cache_backend,
            quota_ledger: if backend.is_postgres() {
                StateBackend::Postgres
            } else {
                StateBackend::Unavailable
            },
            maintenance: match coordinator {
                CoordinatorBackend::Valkey => StateBackend::Valkey,
                CoordinatorBackend::Postgres => StateBackend::Postgres,
                CoordinatorBackend::InMemory => StateBackend::Unavailable,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CoordinatorBackend, StateBackend, StorageBackend, StorageContract};

    fn assert_contract_invariants(contract: &StorageContract) {
        // PostgreSQL always owns the quota ledger.

        assert_eq!(contract.quota_ledger, StateBackend::Postgres);

        // Maintenance is unavailable only when the coordinator falls back to
        // the in-memory variant. All non-process-local coordinators own a
        // durable maintenance backend.
        if contract.coordinator == CoordinatorBackend::InMemory {
            assert_eq!(contract.maintenance, StateBackend::Unavailable);
        } else {
            assert!(
                contract.maintenance.is_durable(),
                "durable coordinator must own a durable maintenance backend",
            );
        }
        // Process-local state caches must never appear in slots that the
        // durable coordinator is expected to own. The PostgreSQL sessions
        // slot is the documented exception because Postgres has its own
        // session state and the contract marks it Unavailable rather than
        // memory-backed.
        if contract.coordinator != CoordinatorBackend::InMemory
            && !(contract.backend.is_postgres()
                && contract.coordinator == CoordinatorBackend::Postgres)
        {
            for state in [
                contract.replay,
                contract.sessions,
                contract.response_affinity,
                contract.mcp_catalog_cache,
                contract.mcp_session_cache,
            ] {
                assert!(
                    state.is_durable(),
                    "state slot must be durable when coordinator is non-process-local",
                );
            }
        }
    }

    #[test]
    fn postgres_without_valkey_keeps_durable_state_on_postgres() {
        let contract = StorageContract::for_backend(StorageBackend::Postgres, "");

        assert_eq!(contract.backend, StorageBackend::Postgres);
        assert_eq!(contract.coordinator, CoordinatorBackend::Postgres);
        assert!(contract.coordinator.is_durable());
        assert!(contract.coordinator.supports_shared_workers());

        assert_eq!(contract.replay, StateBackend::Postgres);
        assert_eq!(contract.sessions, StateBackend::Unavailable);
        assert_eq!(contract.response_affinity, StateBackend::Memory);
        assert_eq!(contract.mcp_catalog_cache, StateBackend::Memory);
        assert_eq!(contract.mcp_session_cache, StateBackend::Memory);
        assert_eq!(contract.quota_ledger, StateBackend::Postgres);
        assert_eq!(contract.maintenance, StateBackend::Postgres);

        assert!(contract.capabilities.request_usage);
        assert!(contract.capabilities.raw_payload_retention);
        assert!(contract.capabilities.durable_replay);
        // Without a shared coordinator the deployment runs in the degraded
        // single-worker mode: only one live worker may serve, so the
        // shared-worker capability must not be advertised.
        assert!(!contract.capabilities.shared_workers);
        assert!(contract.coordinator.is_degraded_single_worker());

        assert_contract_invariants(&contract);
    }

    #[test]
    fn postgres_with_valkey_routes_caches_through_valkey_and_keeps_postgres_for_durable_state() {
        let contract = StorageContract::for_backend(StorageBackend::Postgres, "redis://valkey");

        assert_eq!(contract.backend, StorageBackend::Postgres);
        assert_eq!(contract.coordinator, CoordinatorBackend::Valkey);
        assert!(contract.coordinator.is_durable());
        assert!(contract.coordinator.supports_shared_workers());

        assert_eq!(contract.replay, StateBackend::Valkey);
        assert_eq!(contract.sessions, StateBackend::Valkey);
        assert_eq!(contract.response_affinity, StateBackend::Valkey);
        assert_eq!(contract.mcp_catalog_cache, StateBackend::Valkey);
        assert_eq!(contract.mcp_session_cache, StateBackend::Valkey);
        assert_eq!(contract.quota_ledger, StateBackend::Postgres);
        assert_eq!(contract.maintenance, StateBackend::Valkey);

        assert!(contract.capabilities.shared_workers);
        assert!(contract.capabilities.request_usage);

        // A shared Valkey removes the degraded single-worker mode.
        assert!(!contract.coordinator.is_degraded_single_worker());

        assert_contract_invariants(&contract);
    }
}
