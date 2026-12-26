use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, bail, ensure};
use peerweave::serial;
use tokio::sync::{OwnedSemaphorePermit, watch};
use tokio::time::{Instant, sleep, timeout};

use crate::config::{SerialPeerConfig, SerialPeerRole};

use super::auth::{self, MAX_AUTH_BYTES, SERIAL_DOMAIN};
use super::security::Key;
use super::stream::Stream;
use super::transport::{PeerFrame, PeerReader, PeerWriter, peer_max_message_bytes};
use super::{Hello, PeerLinkContext, dial, run_serial_link, socket};

#[derive(Default)]
struct Progress {
    received: u64,
    acknowledged: u64,
    read: Option<Instant>,
    write: Option<Instant>,
}

tokio::task_local! {
    static PROGRESS: Arc<std::sync::Mutex<Progress>>;
}

pub(super) fn is_active() -> bool {
    PROGRESS.try_with(|_| ()).is_ok()
}

pub(super) fn record_packet(packet: &[u8]) {
    let ack = u64::from_be_bytes(packet[..8].try_into().unwrap());
    let start = u64::from_be_bytes(packet[8..16].try_into().unwrap());
    let end = start + (packet.len() - 16) as u64;
    let _ = PROGRESS.try_with(|progress| {
        let mut progress = progress.lock().unwrap_or_else(|e| e.into_inner());
        if ack > progress.acknowledged {
            progress.acknowledged = ack;
            progress.write = Some(Instant::now());
        }
        if packet.len() > 16 && end > progress.received {
            progress.received = end;
            progress.read = Some(Instant::now());
        }
    });
}

pub(super) fn deadline(timeout: Duration, writing: bool) -> Option<Instant> {
    PROGRESS
        .try_with(|progress| {
            let progress = progress.lock().unwrap_or_else(|e| e.into_inner());
            if writing {
                progress.write
            } else {
                progress.read
            }
        })
        .ok()
        .flatten()
        .map(|at| at + timeout)
        .filter(|at| *at > Instant::now())
}

pub(super) fn spawn_writer(
    writer: impl Future<Output = Result<()>> + Send + 'static,
) -> tokio::task::JoinHandle<Result<()>> {
    if let Ok(progress) = PROGRESS.try_with(Arc::clone) {
        tokio::spawn(PROGRESS.scope(progress, writer))
    } else {
        tokio::spawn(writer)
    }
}

async fn send(writer: &mut impl PeerWriter, bytes: Vec<u8>) -> Result<()> {
    ensure!(bytes.len() <= MAX_AUTH_BYTES, "oversized serial handshake");
    writer.send_binary(bytes).await?;
    writer.flush().await
}

async fn receive(reader: &mut impl PeerReader) -> Result<Vec<u8>> {
    let Some(PeerFrame::Binary(bytes)) = reader.recv().await? else {
        bail!("missing serial handshake frame");
    };
    ensure!(bytes.len() <= MAX_AUTH_BYTES, "oversized serial handshake");
    Ok(bytes)
}

async fn authenticate(
    context: &PeerLinkContext,
    reader: &mut impl PeerReader,
    writer: &mut impl PeerWriter,
    outbound: bool,
) -> Result<(Hello, Key, OwnedSemaphorePermit)> {
    if !outbound {
        ensure!(
            receive(reader).await? == SERIAL_DOMAIN.as_bytes(),
            "invalid serial greeting"
        );
    }
    timeout(
        auth::CHALLENGE_TTL,
        exchange(context, reader, writer, outbound),
    )
    .await?
}

async fn exchange(
    context: &PeerLinkContext,
    reader: &mut impl PeerReader,
    writer: &mut impl PeerWriter,
    outbound: bool,
) -> Result<(Hello, Key, OwnedSemaphorePermit)> {
    let permit = context.preauth.clone().try_acquire_owned()?;
    let manager = &context.identity.manager;
    let mut local = context.identity.hello();
    local.challenge.insert_str(0, SERIAL_DOMAIN);
    if outbound {
        send(writer, SERIAL_DOMAIN.as_bytes().to_vec()).await?;
        let challenge = serde_json::from_slice(&receive(reader).await?)?;
        let (proof, ticket) = auth::build_proof(manager, &local, &challenge, auth::now_ms())?;
        send(writer, proof.into_bytes()).await?;
        let confirmation = receive(reader).await?;
        auth::verify_confirmation(
            manager,
            &local,
            &ticket,
            std::str::from_utf8(&confirmation)?,
        )?;
        ensure!(
            auth::now_ms() < ticket.expires_at_ms,
            "expired serial challenge"
        );
        let key = Key::new(&ticket, &local);
        Ok((ticket.server_hello, key, permit))
    } else {
        let epoch = format!("{SERIAL_DOMAIN}{}", context.epoch);
        let challenge = auth::issue_challenge(manager, local.clone(), &epoch, auth::now_ms())?;
        send(writer, serde_json::to_vec(&challenge)?).await?;
        let proof = receive(reader).await?;
        let peer = auth::verify_peer(
            manager,
            &local,
            &epoch,
            &challenge.ticket,
            std::str::from_utf8(&proof)?,
            auth::now_ms(),
            &context.replay,
        )?;
        let confirmation = auth::seal_confirmation(manager, &peer.hello, &peer.ticket)?;
        send(writer, confirmation.into_bytes()).await?;
        let key = Key::new(&peer.ticket, &peer.hello);
        Ok((peer.hello, key, permit))
    }
}

async fn stopped(shutdown: &mut watch::Receiver<bool>) {
    let _ = shutdown.wait_for(|stop| *stop).await;
}

async fn attempt(
    context: &Arc<PeerLinkContext>,
    config: &SerialPeerConfig,
    shutdown: &mut watch::Receiver<bool>,
    active: &mut Option<Instant>,
) -> Result<()> {
    let outbound = config.role == SerialPeerRole::Dial;
    let (mut reader, mut writer) = serial::open(&config.device, config.baud, MAX_AUTH_BYTES)?;
    let (hello, key, permit) = tokio::select! {
        _ = stopped(shutdown) => return Ok(()),
        result = authenticate(context, &mut reader, &mut writer, outbound) => result?,
    };
    let (stream, rx, tx) = Stream::new(peer_max_message_bytes());
    let limit = (config.baud as usize / 4).clamp(256, 8 * 1024);
    let driver = socket::drive_bounded(
        reader,
        writer,
        &stream,
        &key,
        outbound,
        (false, None),
        limit,
    );
    tokio::pin!(driver);
    if !outbound {
        tokio::select! {
            biased;
            _ = stopped(shutdown) => return Ok(()),
            result = &mut driver => return result,
            result = timeout(Duration::from_secs(12), stream.confirmed()) => result??,
        }
    }
    *active = Some(Instant::now());
    let link = run_serial_link(context, rx, tx, hello, outbound, Some(permit));
    tokio::pin!(link);
    let outcome = tokio::select! {
        result = &mut link => return result,
        _ = stopped(shutdown) => Ok(()),
        result = &mut driver => result,
    };
    stream.close();
    let ended = link.await;
    outcome.and(ended)
}

pub(crate) async fn run_serial_peer(
    context: Arc<PeerLinkContext>,
    config: SerialPeerConfig,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut retries = 0;
    while !context.is_stopping() && !*shutdown.borrow() && shutdown.has_changed().is_ok() {
        let mut active = None;
        let result = PROGRESS
            .scope(
                Default::default(),
                attempt(&context, &config, &mut shutdown, &mut active),
            )
            .await;
        if context.is_stopping() || *shutdown.borrow() || shutdown.has_changed().is_err() {
            break;
        }
        let (next, delay) = dial::next_retry(
            retries,
            active.map_or(Duration::ZERO, |start| start.elapsed()),
        );
        retries = next;
        if let Err(error) = result {
            tracing::warn!(
                category = dial::peer_error_category(&error),
                retry_ms = delay.as_millis(),
                "serial peer link failed"
            );
        }
        tokio::select! {
            _ = stopped(&mut shutdown) => break,
            _ = sleep(delay) => (),
        }
    }
}
