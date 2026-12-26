use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Result, bail, ensure};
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

    let offered = AtomicU64::new(0);
    let read = async {
        loop {
            let packet = receive(&mut reader, key, rx).await?;
            if packet_limit < MAX_PACKET {
                let ack = packet.first_chunk().copied().map(u64::from_be_bytes);
                ensure!(
                    ack.is_some_and(|ack| ack <= offered.load(Ordering::Relaxed)),
                    "invalid serial peer acknowledgement"
                );
            }
            stream.ingest(&packet).await?;
            #[cfg(feature = "serial-peers")]
            if packet_limit < MAX_PACKET {
                super::serial::record_packet(&packet);
            }
        }
    };
    let write = async {
        let mut offset = None;
        loop {
            let (packet, next) = stream.packet(offset, INTERVAL).await?;
            let sent = packet.len().min(packet_limit);
            let end = next - (packet.len() - sent) as u64;
            if packet_limit < MAX_PACKET {
                offered.store(end, Ordering::Relaxed);
            }
            send(&mut writer, key, tx, &packet[..sent]).await?;
            offset = Some(end);
        }
    };
    tokio::select! {
        result = read => result,
        result = write => result,
    }
}
