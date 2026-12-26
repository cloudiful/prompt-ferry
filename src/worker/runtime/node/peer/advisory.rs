use super::{Hello, PeerLinkContext, auth, forwarding::EnvelopeSender};
use crate::relay_secrets::RelaySecretManager;
use crate::worker_admin_state::PeerMetrics;
use crate::worker_admin_types::{NodeLinkSample, NodeMachine, NodePeerHealth, NodeReportedLink};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(super) const PREFIX: &[u8] = b"\xffpf64-advisory-v1\0";
const LIMIT: usize = 16 * 1024;

pub(super) struct Edge {
    configured_transport: Option<crate::config::PeerTransport>,
    pub(super) metrics: Arc<PeerMetrics>,
    machine: Option<NodeMachine>,
    version: Option<String>,
    relayed: Option<RelayedSample>,
    relayed_sequence: u64,
}

struct RelayedSample {
    dispatched_requests: Option<u64>,
    routing_eligible: Option<bool>,
    last_selected_by_source: Option<bool>,
    at: Instant,
}

fn version_ok(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 64
        && v.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-+_".contains(&c))
}

impl Edge {
    pub(super) fn new(hello: &Hello, transport: &super::LinkTransport) -> Self {
        let metrics = Arc::new(PeerMetrics::new(Vec::new()));
        transport.attach(&metrics);
        Self {
            configured_transport: transport.configured(hello),
            metrics,
            machine: hello.machine.clone(),
            version: version_ok(&hello.runtime_version).then(|| hello.runtime_version.clone()),
            relayed: None,
            relayed_sequence: 0,
        }
    }
    fn relayed_fresh(&self) -> Option<&RelayedSample> {
        self.relayed
            .as_ref()
            .filter(|sample| sample.at.elapsed() < Duration::from_secs(35))
    }
    fn store_relayed(&mut self, sequence: u64, sample: RelayedSample) {
        if sequence > self.relayed_sequence {
            self.relayed_sequence = sequence;
            self.relayed = Some(sample);
        }
    }
    fn sample(&self, generation: u64) -> NodeLinkSample {
        let mut h = NodePeerHealth::default();
        self.metrics.measure(&mut h);
        NodeLinkSample {
            runtime_version: self.version.clone(),
            transport: h.transport,
            configured_transport: self.configured_transport,
            frames_in: h.frames_in,
            frames_out: h.frames_out,
            bytes_in: h.bytes_in,
            bytes_out: h.bytes_out,
            last_received_age_ms: h.last_received_age_ms,
            rtt_ms: h.rtt_ms,
            send_queue_used: h.send_queue_used,
            connected_duration_ms: h.connected_duration_ms,
            link_generation: Some(generation),
            dispatched_requests: h.dispatched_requests,
            routing_eligible: h.routing_eligible,
            last_selected_by_source: h.last_selected_by_source,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Neighbor {
    id: Uuid,
    #[serde(deserialize_with = "super::super::machine::deserialize")]
    machine: Option<NodeMachine>,
}

#[derive(Serialize, Deserialize)]
struct Observations {
    at: DateTime<Utc>,
    links: Vec<(Uuid, NodeLinkSample)>,
}

#[derive(Serialize, Deserialize)]
enum Report {
    #[serde(rename = "pf64-peer-advisory-v1")]
    Snapshot {
        session: String,
        sequence: u64,
        neighbors: Vec<Neighbor>,
        #[serde(skip_serializing_if = "Option::is_none")]
        observations: Option<Observations>,
    },
}

pub(crate) struct Sender {
    context: Arc<PeerLinkContext>,
    peer: crate::worker::runtime::node::identity::NodeId,
    session: String,
    sequence: u64,
    sent: Vec<u64>,
    last: Option<Instant>,
}

impl Sender {
    pub(super) fn receive_relayed(
        &mut self,
        frame: &[u8],
        peer: crate::worker::runtime::node::identity::NodeId,
        generation: u64,
    ) {
        if frame.len() > LIMIT {
            return;
        }
        let Some(encoded) = frame
            .strip_prefix(PREFIX)
            .and_then(|rest| std::str::from_utf8(rest).ok())
        else {
            return;
        };
        let Ok((
            Report::Snapshot {
                session,
                sequence,
                observations,
                ..
            },
            _,
        )) = auth::open(&self.context.identity.manager, encoded)
        else {
            return;
        };
        if session != self.session {
            return;
        }
        let Some(observations) = observations else {
            return;
        };
        let local = self.context.identity.node_id.as_uuid();
        if peer.as_uuid() == local {
            return;
        }
        let Some((_, sample)) = observations
            .links
            .into_iter()
            .find(|(node_id, _)| *node_id == local)
        else {
            return;
        };
        let relayed = RelayedSample {
            dispatched_requests: sample.dispatched_requests,
            routing_eligible: sample.routing_eligible,
            last_selected_by_source: sample.last_selected_by_source,
            at: Instant::now(),
        };
        let Ok(mut links) = self.context.links.try_lock() else {
            return;
        };
        let Some(slot) = links.get_mut(&peer) else {
            return;
        };
        if slot.generation != generation {
            return;
        }
        if let Some(edge) = slot.neighbor.as_mut() {
            edge.store_relayed(sequence, relayed);
        }
    }

    pub(super) fn new(
        context: Arc<PeerLinkContext>,
        session: String,
        peer: crate::worker::runtime::node::identity::NodeId,
    ) -> Self {
        Self {
            context,
            peer,
            session,
            sequence: 0,
            sent: Vec::new(),
            last: None,
        }
    }

    pub(super) fn tick(&mut self, tx: &EnvelopeSender) {
        if !tx.advisory_ready() {
            return;
        }
        let Ok(links) = self.context.links.try_lock() else {
            return;
        };
        let mut live: Vec<_> = links
            .iter()
            .filter_map(|(id, slot)| {
                let edge = slot.neighbor.as_ref()?;
                slot.token
                    .is_live()
                    .then_some((slot.generation, id.as_uuid(), edge))
            })
            .collect();
        live.sort_unstable_by_key(|v| std::cmp::Reverse(v.0));
        live.truncate(16);
        let generations: Vec<_> = live.iter().map(|v| v.0).collect();
        if generations == self.sent
            && (live.is_empty()
                || self
                    .last
                    .is_some_and(|last| last.elapsed() < Duration::from_secs(10)))
        {
            return;
        }
        let mut observations = Observations {
            at: Utc::now(),
            links: Vec::new(),
        };
        let mut neighbors = Vec::new();
        let routing_view = self.context.hub().and_then(|hub| hub.routing_view());
        for (generation, id, edge) in live {
            let mut sample = edge.sample(generation);
            let node = crate::worker::runtime::node::identity::NodeId::from_uuid(id);
            let own_view = routing_view.as_ref().is_some_and(|view| {
                view.eligible.contains(&(node, generation))
                    || view.last_chosen == Some((node, generation))
            });
            if id == self.peer.as_uuid() {
                if own_view {
                    if let Some(view) = &routing_view {
                        sample.routing_eligible = Some(view.eligible.contains(&(node, generation)));
                        sample.last_selected_by_source =
                            Some(view.last_chosen == Some((node, generation)));
                    }
                }
            } else if let Some(relayed) = edge.relayed_fresh() {
                sample.dispatched_requests = relayed.dispatched_requests;
                sample.routing_eligible = relayed.routing_eligible;
                sample.last_selected_by_source = relayed.last_selected_by_source;
            } else {
                sample.dispatched_requests = None;
                sample.routing_eligible = None;
                sample.last_selected_by_source = None;
            }
            observations.links.push((id, sample));
            if edge.machine.is_some() {
                neighbors.push(Neighbor {
                    id,
                    machine: edge.machine.clone(),
                });
            }
        }
        drop(links);
        let Some(sequence) = self.sequence.checked_add(1) else {
            return;
        };
        let mut report = Report::Snapshot {
            session: self.session.clone(),
            sequence,
            neighbors,
            observations: Some(observations),
        };
        let encoded = loop {
            if let Ok(encoded) = auth::seal(&self.context.identity.manager, &report)
                && PREFIX.len() + encoded.len() <= LIMIT
            {
                break encoded;
            }
            let Report::Snapshot { neighbors, .. } = &mut report;
            if neighbors.pop().is_none() {
                return;
            }
        };
        if tx
            .try_send_bytes([PREFIX, encoded.as_bytes()].concat())
            .is_ok()
        {
            self.sequence = sequence;
            self.sent = generations;
            self.last = Some(Instant::now());
        }
    }
}

pub(crate) struct Receiver {
    manager: RelaySecretManager,
    session: String,
    sequence: u64,
    excluded: [Uuid; 2],
}

impl Receiver {
    pub(super) fn new(
        manager: RelaySecretManager,
        session: String,
        local: Uuid,
        reporter: Uuid,
    ) -> Self {
        Self {
            manager,
            session,
            sequence: 0,
            excluded: [local, reporter],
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
                observations,
            },
            _,
        ) = auth::open(&self.manager, encoded).ok()?;
        if session != self.session || sequence <= self.sequence || neighbors.len() > 16 {
            return None;
        }
        let mut labels = HashMap::new();
        for neighbor in neighbors {
            if self.excluded.contains(&neighbor.id)
                || labels.insert(neighbor.id, neighbor.machine?).is_some()
            {
                return None;
            }
        }
        let mut links = Vec::new();
        let mut ttl = Duration::ZERO;
        if let Some(obs) = observations {
            let age = Utc::now().signed_duration_since(obs.at);
            if obs.links.len() > 16 || age < chrono::Duration::seconds(-5) {
                return None;
            }
            ttl = Duration::from_secs(35).checked_sub(age.to_std().unwrap_or_default())?;
            let mut ids = HashSet::new();
            for (node_id, mut sample) in obs.links {
                if self.excluded.contains(&node_id) || !ids.insert(node_id) {
                    return None;
                }
                sample.runtime_version = sample.runtime_version.filter(|v| version_ok(v));
                sample.transport = sample.transport.filter(|v| {
                    matches!(
                        v.as_str(),
                        "websocket" | "http_polling" | "reconnecting" | "serial"
                    )
                });
                if sample.transport.as_deref() == Some("serial") {
                    sample.configured_transport = None;
                }
                links.push(NodeReportedLink {
                    node_id,
                    machine: labels.get(&node_id).cloned(),
                    reported_at: obs.at,
                    current: true,
                    sample,
                });
            }
            if labels.keys().any(|id| !ids.contains(id)) {
                return None;
            }
        }
        metrics.replace_report(labels, links, ttl);
        self.sequence = sequence;
        Some(())
    }
}
