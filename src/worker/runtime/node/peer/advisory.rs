use super::{PeerLinkContext, auth, forwarding::EnvelopeSender};
use crate::relay_secrets::RelaySecretManager;
use crate::worker_admin_state::PeerMetrics;
use crate::worker_admin_types::{NodeMachine, NodePeerTransport};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

pub(super) const PREFIX: &[u8] = b"\xffpf64-advisory-v1\0";
const LIMIT: usize = 16 * 1024;

#[derive(Serialize, Deserialize)]
struct Neighbor {
    id: Uuid,
    transport: Option<NodePeerTransport>,
    #[serde(deserialize_with = "super::super::machine::deserialize")]
    machine: Option<NodeMachine>,
}

#[derive(Serialize, Deserialize)]
enum Report {
    #[serde(rename = "pf64-peer-advisory-v1")]
    Snapshot {
        session: String,
        sequence: u64,
        neighbors: Vec<Neighbor>,
    },
}

pub(crate) struct Sender {
    context: Arc<PeerLinkContext>,
    session: String,
    sequence: u64,
    sent: Vec<(u64, Option<NodePeerTransport>)>,
}

impl Sender {
    pub(super) fn new(context: Arc<PeerLinkContext>, session: String) -> Self {
        Self {
            context,
            session,
            sequence: 0,
            sent: Vec::new(),
        }
    }

    pub(super) fn tick(&mut self, tx: &EnvelopeSender) {
        let Ok(links) = self.context.links.try_lock() else {
            return;
        };
        let mut live: Vec<_> = links
            .iter()
            .filter_map(|(id, slot)| {
                let machine = slot.neighbor.as_ref()?;
                slot.token.is_live().then(|| {
                    (
                        slot.generation,
                        id.as_uuid(),
                        machine,
                        slot.transport.as_ref().map(|t| *t.borrow()),
                    )
                })
            })
            .collect();
        live.sort_unstable_by_key(|v| std::cmp::Reverse(v.0));
        live.truncate(16);
        let generations: Vec<_> = live.iter().map(|v| (v.0, v.3)).collect();
        if generations == self.sent {
            return;
        }
        let neighbors = live
            .into_iter()
            .map(|(_, id, machine, transport)| Neighbor {
                id,
                transport,
                machine: Some(machine.clone()),
            })
            .collect();
        drop(links);
        let Some(sequence) = self.sequence.checked_add(1) else {
            return;
        };
        let mut report = Report::Snapshot {
            session: self.session.clone(),
            sequence,
            neighbors,
        };
        let encoded = loop {
            if let Ok(encoded) = auth::seal(&self.context.identity.manager, &report)
                && PREFIX.len() + encoded.len() <= LIMIT
            {
                break encoded;
            }
            let Report::Snapshot { neighbors, .. } = &mut report;
            if neighbors.len() <= 1 {
                return;
            }
            neighbors.pop();
        };
        let frame = [PREFIX, encoded.as_bytes()].concat();
        if tx.try_send_bytes(frame).is_ok() {
            self.sequence = sequence;
            self.sent = generations;
        }
    }
}

pub(crate) struct Receiver {
    manager: RelaySecretManager,
    session: String,
    sequence: u64,
}

impl Receiver {
    pub(super) fn new(manager: RelaySecretManager, session: String) -> Self {
        Self {
            manager,
            session,
            sequence: 0,
        }
    }

    pub(super) fn receive(&mut self, frame: &[u8], metrics: &PeerMetrics) -> Option<()> {
        if frame.len() > LIMIT {
            return None;
        }
        let encoded = std::str::from_utf8(frame.strip_prefix(PREFIX)?).ok()?;
        let (
            Report::Snapshot {
                session,
                sequence,
                neighbors,
            },
            _,
        ) = auth::open(&self.manager, encoded).ok()?;
        if session != self.session || sequence <= self.sequence || neighbors.len() > 16 {
            return None;
        }
        let mut labels = std::collections::HashMap::new();
        for neighbor in neighbors {
            if labels
                .insert(neighbor.id, (neighbor.machine?, neighbor.transport))
                .is_some()
            {
                return None;
            }
        }
        metrics.replace_labels(labels);
        self.sequence = sequence;
        Some(())
    }
}
