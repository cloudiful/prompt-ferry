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
    mut reader: R,
    mut writer: W,
    stream: &Stream,
    key: &Key,
    outbound: bool,
    probe: bool,
    promoted: Option<oneshot::Sender<()>>,
) -> Result<()> {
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
    if outbound && let Some(promoted) = promoted {
        stream.set_active(crate::worker_admin_types::ActiveTransport::Websocket);
        let _ = promoted.send(());
    }

    let read = async {
        loop {
            let packet = receive(&mut reader, key, rx).await?;
            stream.ingest(&packet).await?;
            if !outbound {
                stream.set_active(crate::worker_admin_types::ActiveTransport::Websocket);
            }
        }
    };
    let write = async {
        let mut offset = None;
        loop {
            let (packet, next) = stream.packet(offset, INTERVAL).await?;
            send(&mut writer, key, tx, &packet).await?;
            offset = Some(next);
        }
    };
    tokio::select! {
        result = read => result,
        result = write => result,
    }
}
