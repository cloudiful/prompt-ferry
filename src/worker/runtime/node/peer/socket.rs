use std::time::Duration;

use anyhow::{Result, bail, ensure};
use peerweave::pump::{PacketCodec, PumpHooks, StreamPumpConfig, run_stream_pump};
use peerweave::{Cancel, PeerError, PeerResult};
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep_until, timeout};

use super::security::Key;
use super::stream::{MAX_PACKET, Stream};
use super::transport::{PeerFrame, PeerReader, PeerWriter};

const INTERVAL: Duration = Duration::from_secs(10);
const IDLE: Duration = Duration::from_secs(25);
const PROBATION: Duration = Duration::from_secs(120);
const PROMOTE: &[u8] = &[1];

async fn send(writer: &mut impl PeerWriter, key: &Key, kind: u8, payload: &[u8]) -> Result<()> {
    let frame = key.wrap(kind, payload);
    timeout(INTERVAL, async {
        writer.send_binary(frame).await?;
        writer.flush().await
    })
    .await??;
    Ok(())
}

async fn receive(reader: &mut impl PeerReader, key: &Key, kind: u8) -> Result<Vec<u8>> {
    let Some(PeerFrame::Binary(frame)) = timeout(IDLE, reader.recv()).await?? else {
        bail!("peer socket closed or received a non-binary frame");
    };
    let packet = key.open(kind, &frame)?;
    ensure!(packet.len() <= MAX_PACKET, "oversized peer packet");
    Ok(packet)
}

struct SocketCodec<'a> {
    key: &'a Key,
    tx: u8,
    rx: u8,
}

impl PacketCodec for SocketCodec<'_> {
    fn encode(&self, packet: &[u8]) -> PeerResult<Vec<u8>> {
        Ok(self.key.wrap(self.tx, packet))
    }

    fn decode(&self, frame: PeerFrame) -> PeerResult<Vec<u8>> {
        let PeerFrame::Binary(frame) = frame else {
            return Err(PeerError::InvalidFrame(
                "peer socket closed or received a non-binary frame".to_string(),
            ));
        };
        let packet = self
            .key
            .open(self.rx, &frame)
            .map_err(|error| PeerError::Protocol(error.to_string()))?;
        if packet.len() > MAX_PACKET {
            return Err(PeerError::Protocol("oversized peer packet".to_string()));
        }
        Ok(packet)
    }
}

struct SocketHooks {
    packet_limit: usize,
}

impl PumpHooks for SocketHooks {
    fn validate_inbound(&mut self, packet: &[u8], offered: u64) -> PeerResult<()> {
        if self.packet_limit < MAX_PACKET {
            let ack = packet.first_chunk().copied().map(u64::from_be_bytes);
            if !ack.is_some_and(|ack| ack <= offered) {
                return Err(PeerError::Protocol(
                    "invalid serial peer acknowledgement".to_string(),
                ));
            }
        }
        Ok(())
    }

    fn packet_received(&mut self, packet: &[u8]) {
        let _ = packet;
        #[cfg(feature = "serial-peers")]
        if self.packet_limit < MAX_PACKET {
            super::serial::record_packet(packet);
        }
    }
}

pub(super) async fn drive<R: PeerReader + Send, W: PeerWriter + Send>(
    reader: R,
    writer: W,
    stream: &Stream,
    key: &Key,
    outbound: bool,
    probe: bool,
    promoted: Option<oneshot::Sender<()>>,
) -> Result<()> {
    drive_bounded(
        reader,
        writer,
        stream,
        key,
        outbound,
        (probe, promoted),
        MAX_PACKET,
    )
    .await
}

pub(super) async fn drive_bounded<R: PeerReader + Send, W: PeerWriter + Send>(
    mut reader: R,
    mut writer: W,
    stream: &Stream,
    key: &Key,
    outbound: bool,
    (probe, promoted): (bool, Option<oneshot::Sender<()>>),
    packet_limit: usize,
) -> Result<()> {
    ensure!(packet_limit >= 256, "peer packet limit too small");
    let (tx, rx) = if outbound { (5, 6) } else { (6, 5) };
    if probe && outbound {
        let deadline = Instant::now() + PROBATION;
        loop {
            let start = Instant::now();
            send(&mut writer, key, tx, &[]).await?;
            ensure!(
                receive(&mut reader, key, rx).await?.is_empty(),
                "invalid peer probe response"
            );
            if start >= deadline {
                break;
            }
            sleep_until((start + INTERVAL).min(deadline)).await;
        }
        send(&mut writer, key, tx, PROMOTE).await?;
        ensure!(
            receive(&mut reader, key, rx).await? == PROMOTE,
            "peer promotion not confirmed"
        );
    } else if probe {
        let mut confirmed = false;
        loop {
            let packet = receive(&mut reader, key, rx).await?;
            if confirmed && packet == PROMOTE {
                send(&mut writer, key, tx, PROMOTE).await?;
                break;
            }
            ensure!(packet.is_empty(), "unexpected peer packet during probation");
            send(&mut writer, key, tx, &[]).await?;
            confirmed = true;
        }
    }
    if outbound && !probe {
        send(&mut writer, key, tx, &stream.ack().await).await?;
    }
    if !outbound && packet_limit < MAX_PACKET {
        let first = receive(&mut reader, key, rx).await?;
        ensure!(first == stream.ack().await, "invalid serial confirmation");
        stream.ingest(&first).await?;
    }
    let _active = stream.transport.activate();
    if outbound && let Some(promoted) = promoted {
        let _ = promoted.send(());
    }

    let codec = SocketCodec { key, tx, rx };
    let config = StreamPumpConfig {
        idle_timeout: IDLE,
        write_timeout: INTERVAL,
        packet_wait: INTERVAL,
        packet_limit,
        initial_offset: None,
    };
    run_stream_pump(
        reader,
        writer,
        stream,
        &codec,
        SocketHooks { packet_limit },
        config,
        Cancel::new(),
    )
    .await
    .map_err(anyhow::Error::from)
}
