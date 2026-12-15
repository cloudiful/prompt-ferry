use std::time::Duration;

use anyhow::{Result, bail, ensure};
use rand::RngExt;
use reqwest::{Client, StatusCode, header};
use tokio::sync::watch;
use tokio::time::{Instant, sleep_until, timeout_at};
use tracing::{debug, info, warn};

use super::security::{ACTION, Key, SESSION, WIRE_LIMIT};
use super::stream::Stream;

const STALL: Duration = Duration::from_secs(45);
const INITIAL_BACKOFF: Duration = Duration::from_millis(250);

pub(super) fn with_jitter(delay: Duration) -> Duration {
    let max_ms = (delay.as_millis() / 5).min(200) as u64;
    delay
        .saturating_add(Duration::from_millis(rand::rng().random_range(0..=max_ms)))
        .min(Duration::from_secs(86_400))
}

fn request_timeout(action: &str) -> Duration {
    Duration::from_secs(if action == "poll" { 17 } else { 12 })
}

fn retry_deadline(deadline: Instant, resume: Instant, action: &str) -> Option<Instant> {
    let end = resume + request_timeout(action);
    (resume <= deadline && end > deadline).then_some(end)
}

fn packet_pace(packet: &[u8]) -> Duration {
    if packet.len() >= 32 * 1024 {
        Duration::from_millis(40)
    } else if super::stream::has_data(packet) {
        Duration::from_millis(100)
    } else {
        with_jitter(Duration::from_secs(1))
    }
}

#[derive(Debug)]
pub(super) struct RateLimited {
    pub(super) retry_after: Duration,
}

impl std::fmt::Display for RateLimited {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "peer HTTP rate limited for {:?}", self.retry_after)
    }
}

impl std::error::Error for RateLimited {}

struct Session<'a> {
    client: &'a Client,
    url: &'a str,
    key: &'a Key,
    stream: &'a Stream,
    resume: watch::Sender<Instant>,
}

pub(super) async fn run(client: &Client, url: &str, key: &Key, stream: &Stream) -> Result<()> {
    let session = Session {
        client,
        url,
        key,
        stream,
        resume: watch::channel(Instant::now()).0,
    };
    debug!("peer HTTP polling started");
    let result = tokio::try_join!(session.drive(false), session.drive(true));
    let remaining = session
        .resume
        .borrow()
        .saturating_duration_since(Instant::now());
    if !remaining.is_zero() && !matches!(&result, Err(error) if error.is::<RateLimited>()) {
        return Err(RateLimited {
            retry_after: remaining,
        }
        .into());
    }
    result.map(|_| ())
}

enum Reply {
    Packet(Vec<u8>),
    Retry(StatusCode, Option<Duration>),
}

impl Session<'_> {
    async fn drive(&self, push: bool) -> Result<()> {
        let action = if push { "push" } else { "poll" };
        loop {
            if push {
                self.stream.pending().await?;
            }
            let deadline = Instant::now() + STALL;
            let exchange = self.exchange(action, push);
            tokio::pin!(exchange);
            let mut result = timeout_at(deadline, &mut exchange).await;
            if result.is_err() {
                let resume = *self.resume.borrow();
                if let Some(end) = retry_deadline(deadline, resume, action) {
                    result = timeout_at(end, exchange).await;
                }
            }
            match result {
                Ok(Ok(())) => (),
                Ok(Err(error)) => {
                    warn!(action, "peer HTTP exchange failed");
                    return Err(error);
                }
                Err(_) => bail!("peer HTTP {action} stalled"),
            }
        }
    }

    async fn exchange(&self, action: &str, push: bool) -> Result<()> {
        let mut backoff = INITIAL_BACKOFF;
        loop {
            let (payload, end) = if push {
                let (packet, end) = self.stream.packet(None, Duration::ZERO).await?;
                if !super::stream::has_data(&packet) {
                    return Ok(());
                }
                (packet, end)
            } else {
                (self.stream.ack().await, 0)
            };
            loop {
                let resume = *self.resume.borrow();
                if resume <= Instant::now() {
                    break;
                }
                sleep_until(resume).await;
            }
            let start = Instant::now();
            let kind = if push { 2 } else { 1 };
            let body = self.key.wrap(kind, &payload);
            ensure!(body.len() <= WIRE_LIMIT, "oversized peer HTTP request");
            let (delay, shared) = match self.request(action, body).await {
                Ok(Reply::Packet(bytes)) => {
                    let packet = self.key.open(kind + 2, &bytes)?;
                    self.stream.ingest(&packet).await?;
                    self.stream.transport.polled();
                    if push && packet[..8] < end.to_be_bytes()[..] {
                        let delay = with_jitter(backoff);
                        warn!(action, ?delay, "peer HTTP push not acknowledged");
                        (delay, false)
                    } else {
                        if backoff != INITIAL_BACKOFF {
                            info!(action, "peer HTTP exchange recovered");
                        }
                        let pace = packet_pace(if push { &payload } else { &packet });
                        sleep_until(start + pace).await;
                        return Ok(());
                    }
                }
                Ok(Reply::Retry(status, after)) => {
                    let delay = backoff.max(after.unwrap_or_else(|| {
                        if status == StatusCode::TOO_MANY_REQUESTS {
                            Duration::from_secs(5)
                        } else {
                            Duration::ZERO
                        }
                    }));
                    let delay = with_jitter(delay);
                    warn!(
                        action,
                        status = status.as_u16(),
                        ?delay,
                        "retrying peer HTTP request"
                    );
                    (
                        delay,
                        after.is_some() || status == StatusCode::TOO_MANY_REQUESTS,
                    )
                }
                Err(error) if error.is::<reqwest::Error>() => {
                    let delay = with_jitter(backoff);
                    warn!(action, ?delay, "retrying peer HTTP transport failure");
                    (delay, false)
                }
                Err(error) => return Err(error),
            };
            if shared {
                if delay >= STALL {
                    return Err(RateLimited { retry_after: delay }.into());
                }
                let until = Instant::now() + delay;
                self.resume
                    .send_modify(|resume| *resume = (*resume).max(until));
            } else {
                sleep_until(Instant::now() + delay).await;
            }
            backoff = (backoff * 2).min(Duration::from_secs(5));
        }
    }

    async fn request(&self, action: &str, body: Vec<u8>) -> Result<Reply> {
        let mut response = self
            .client
            .post(self.url)
            .header(SESSION, self.key.id())
            .header(ACTION, action)
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .timeout(request_timeout(action))
            .body(body)
            .send()
            .await?;
        let status = response.status();
        if status.is_server_error()
            || matches!(
                status,
                StatusCode::TOO_MANY_REQUESTS | StatusCode::REQUEST_TIMEOUT
            )
        {
            let after = response
                .headers()
                .get(header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(retry_after);
            return Ok(Reply::Retry(status, after));
        }
        ensure!(
            status == StatusCode::OK,
            "peer HTTP {action} rejected: {status}"
        );
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            ensure!(
                chunk.len() <= WIRE_LIMIT - bytes.len(),
                "oversized peer HTTP response"
            );
            bytes.extend_from_slice(&chunk);
        }
        Ok(Reply::Packet(bytes))
    }
}

pub(super) fn retry_after(value: &str) -> Option<Duration> {
    if let Ok(seconds) = value.trim().parse() {
        return Some(Duration::from_secs(seconds));
    }
    let date = chrono::DateTime::parse_from_rfc2822(value).ok()?;
    (date.to_utc() - chrono::Utc::now()).to_std().ok()
}
