use super::transport::{PeerFrame, PeerReader, PeerWriter, peer_max_message_bytes};
use anyhow::{Result, ensure};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::Notify;

pub(super) const MAX_PACKET: usize = 512 * 1024;
const HEADER: usize = 16;
const PREFIX: usize = 4;
const WINDOW: usize = 8 * 1024 * 1024;

fn trim(queue: &mut VecDeque<u8>) {
    if queue.capacity() > WINDOW && queue.len() < WINDOW / 2 {
        queue.shrink_to(WINDOW);
    }
}

fn frame_len(bytes: &VecDeque<u8>) -> usize {
    if bytes.len() < PREFIX {
        return 0;
    }
    u32::from_be_bytes(std::array::from_fn(|i| bytes[i])) as usize
}

pub(super) fn has_data(packet: &[u8]) -> bool {
    packet.len() > HEADER
}

#[derive(Default)]
struct State {
    closed: bool,
    confirmed: bool,
    outbound: VecDeque<u8>,
    acknowledged: u64,
    offered: u64,
    inbound: VecDeque<u8>,
    received: u64,
    ack_due: bool,
}

impl State {
    fn header(&mut self, start: u64, size: usize) -> Vec<u8> {
        let mut packet = Vec::with_capacity(HEADER + size);
        packet.extend_from_slice(&self.received.to_be_bytes());
        packet.extend_from_slice(&start.to_be_bytes());
        self.ack_due = false;
        packet
    }

    fn packet(&mut self, offset: Option<u64>, expired: bool) -> Result<Option<(Vec<u8>, u64)>> {
        let start = offset.unwrap_or(self.acknowledged).max(self.acknowledged);
        ensure!(start <= self.offered, "peer send cursor skipped data");
        let index = (start - self.acknowledged) as usize;
        let size = (self.outbound.len() - index).min(MAX_PACKET - HEADER);
        if size == 0 && !self.ack_due && !expired {
            return Ok(None);
        }
        let end = start
            .checked_add(size as u64)
            .ok_or_else(|| anyhow::anyhow!("peer send offset overflow"))?;
        let mut packet = self.header(start, size);
        packet.extend(self.outbound.range(index..index + size));
        self.offered = self.offered.max(end);
        Ok(Some((packet, end)))
    }
}

#[derive(Default)]
pub(super) struct Stream {
    pub(super) transport: Arc<Transport>,
    state: Mutex<State>,
    changed: Notify,
}

#[derive(Default)]
pub(crate) struct Transport(Mutex<Activity>);

#[derive(Default)]
struct Activity {
    generation: u64,
    websocket: bool,
    poll: Option<std::time::Instant>,
}

pub(super) struct ActiveSocket<'a>(&'a Transport, u64);

impl Drop for ActiveSocket<'_> {
    fn drop(&mut self) {
        let mut state = self.0.0.lock().unwrap();
        if state.generation == self.1 {
            state.websocket = false;
        }
    }
}

impl Transport {
    pub(super) fn activate(&self) -> ActiveSocket<'_> {
        let mut state = self.0.lock().unwrap();
        state.generation += 1;
        state.websocket = true;
        state.poll = None;
        ActiveSocket(self, state.generation)
    }

    pub(super) fn polled(&self) {
        let mut state = self.0.lock().unwrap();
        if !state.websocket {
            state.poll = Some(std::time::Instant::now());
        }
    }

    pub(super) fn poll_dead(&self) -> bool {
        let state = self.0.lock().unwrap();
        state
            .poll
            .is_some_and(|at| at.elapsed() >= Duration::from_secs(30))
    }

    pub(super) fn poll_recent(&self, within: Duration) -> bool {
        let state = self.0.lock().unwrap();
        state.poll.is_some_and(|at| at.elapsed() < within)
    }

    pub(super) fn snapshot(&self) -> Option<&'static str> {
        let state = self.0.lock().unwrap();
        if state.websocket {
            Some("websocket")
        } else if state
            .poll
            .is_some_and(|at| at.elapsed() < Duration::from_secs(30))
        {
            Some("http_polling")
        } else if state.generation != 0 || state.poll.is_some() {
            Some("reconnecting")
        } else {
            None
        }
    }
}

pub(super) struct Reader(Arc<Stream>);
pub(super) struct Writer(Arc<Stream>);

impl Stream {
    pub(super) fn new() -> (Arc<Self>, Reader, Writer) {
        let stream = Arc::new(Self::default());
        (stream.clone(), Reader(stream.clone()), Writer(stream))
    }

    async fn until<T>(
        &self,
        mut attempt: impl FnMut(&mut State) -> Result<Option<T>>,
    ) -> Result<T> {
        loop {
            let changed = self.changed.notified();
            {
                let mut state = self.state.lock().unwrap();
                ensure!(!state.closed, "peer stream closed");
                if let Some(value) = attempt(&mut state)? {
                    return Ok(value);
                }
            }
            changed.await;
        }
    }

    pub(super) fn close(&self) {
        self.state.lock().unwrap().closed = true;
        self.changed.notify_waiters();
    }

    pub(super) fn is_closed(&self) -> bool {
        self.state.lock().unwrap().closed
    }

    pub(super) async fn confirmed(&self) -> Result<()> {
        self.until(|state| Ok(state.confirmed.then_some(()))).await
    }

    pub(super) async fn pending(&self) -> Result<()> {
        self.until(|state| Ok((!state.outbound.is_empty()).then_some(())))
            .await
    }

    pub(super) async fn packet(
        &self,
        offset: Option<u64>,
        wait: Duration,
    ) -> Result<(Vec<u8>, u64)> {
        match tokio::time::timeout(wait, self.until(|state| state.packet(offset, false))).await {
            Ok(result) => result,
            Err(_) => self.until(|state| state.packet(offset, true)).await,
        }
    }

    pub(super) async fn ack(&self) -> Vec<u8> {
        let mut state = self.state.lock().unwrap();
        let start = state.acknowledged;
        state.header(start, 0)
    }

    pub(super) async fn ingest(&self, packet: &[u8]) -> Result<()> {
        ensure!(
            (HEADER..=MAX_PACKET).contains(&packet.len()),
            "invalid peer packet size"
        );
        let ack = u64::from_be_bytes(packet[..8].try_into()?);
        let start = u64::from_be_bytes(packet[8..HEADER].try_into()?);
        let data = &packet[HEADER..];
        let end = start
            .checked_add(data.len() as u64)
            .ok_or_else(|| anyhow::anyhow!("peer receive offset overflow"))?;
        self.until(|state| {
            ensure!(ack <= state.offered, "peer acknowledged unsent bytes");
            ensure!(
                data.is_empty() || start <= state.received,
                "gap in peer stream"
            );
            if !state.confirmed {
                state.confirmed = true;
                self.changed.notify_waiters();
            }
            if ack > state.acknowledged {
                let count = (ack - state.acknowledged) as usize;
                state.outbound.drain(..count);
                trim(&mut state.outbound);
                state.acknowledged = ack;
                self.changed.notify_waiters();
            }
            if !data.is_empty() {
                let count = end.saturating_sub(state.received) as usize;
                let frame = frame_len(&state.inbound).min(peer_max_message_bytes());
                if state.inbound.len() + count > WINDOW.max(frame + PREFIX + MAX_PACKET) {
                    return Ok(None);
                }
                state.inbound.extend(&data[data.len() - count..]);
                state.received = state.received.max(end);
                state.ack_due = true;
                self.changed.notify_waiters();
            }
            Ok(Some(()))
        })
        .await
    }
}

impl PeerReader for Reader {
    fn transport(&self) -> Option<Arc<Transport>> {
        Some(self.0.transport.clone())
    }

    async fn recv(&mut self) -> Result<Option<PeerFrame>> {
        self.0
            .until(|state| {
                let bytes = &mut state.inbound;
                if bytes.len() < PREFIX {
                    return Ok(None);
                }
                let size = frame_len(bytes);
                ensure!(size <= peer_max_message_bytes(), "oversized peer frame");
                if bytes.len() < PREFIX + size {
                    return Ok(None);
                }
                let frame = bytes.drain(..PREFIX + size).skip(PREFIX).collect();
                trim(bytes);
                self.0.changed.notify_waiters();
                Ok(Some(Some(PeerFrame::Binary(frame))))
            })
            .await
    }
}

impl PeerWriter for Writer {
    async fn send_binary(&mut self, bytes: Vec<u8>) -> Result<()> {
        ensure!(
            bytes.len() <= peer_max_message_bytes(),
            "oversized peer frame"
        );
        let prefix = u32::try_from(bytes.len())?.to_be_bytes();
        self.0
            .until(|state| {
                if !state.outbound.is_empty()
                    && state.outbound.len() + bytes.len() + PREFIX > WINDOW
                {
                    return Ok(None);
                }
                state.outbound.extend(prefix);
                state.outbound.extend(&bytes);
                self.0.changed.notify_waiters();
                Ok(Some(()))
            })
            .await
    }

    async fn flush(&mut self) -> Result<()> {
        self.0
            .until(|state| Ok(state.outbound.is_empty().then_some(())))
            .await
    }
}
