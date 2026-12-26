use std::collections::VecDeque;
use std::time::Instant;

use axum::http::{HeaderMap, StatusCode};
use tokio::sync::oneshot;
use tokio::time::{sleep, timeout};
use tokio_tungstenite::tungstenite::Error as WsError;

use super::*;

pub(super) type Socket = (
    TungstenitePeerReader<MaybeTlsStream<TcpStream>>,
    TungstenitePeerWriter<MaybeTlsStream<TcpStream>>,
);

use super::super::security::{ACTION, RESUME, SESSION};
const WINDOW: Duration = Duration::from_secs(120);
const STABLE: Duration = Duration::from_secs(60);
const COOLDOWN: [u64; 4] = [300, 900, 1800, 3600];

#[derive(Default)]
pub(super) struct Policy {
    failures: VecDeque<Instant>,
    polling: bool,
    retried_http: bool,
    pause: Option<Instant>,
}

struct Connection<'a> {
    target: &'a PeerTarget,
    tls: Option<&'a Arc<rustls::ClientConfig>>,
    client: reqwest::Client,
    key: Key,
}

pub(super) fn check_rate(status: StatusCode, headers: &HeaderMap) -> anyhow::Result<()> {
    let delay = headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(poll::retry_after);
    if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() && delay.is_some() {
        return Err(poll::RateLimited {
            retry_after: poll::with_jitter(delay.unwrap_or(Duration::from_secs(30))),
        }
        .into());
    }
    Ok(())
}

fn recoverable(error: &anyhow::Error) -> bool {
    if error.is::<poll::RateLimited>() || error.chain().any(|cause| cause.is::<rustls::Error>()) {
        return false;
    }
    if let Some(WsError::Http(response)) = error.downcast_ref::<WsError>() {
        return !matches!(response.status().as_u16(), 401 | 403 | 407 | 410 | 429);
    }
    error.is::<WsError>()
        || error.is::<std::io::Error>()
        || error.is::<tokio::time::error::Elapsed>()
}

impl Policy {
    pub(super) fn remaining_pause(&self) -> Duration {
        self.pause.map_or(Duration::ZERO, |until| {
            until.saturating_duration_since(Instant::now())
        })
    }

    fn failed(&mut self, target: &PeerTarget, active: Duration) {
        let now = Instant::now();
        if active >= STABLE {
            self.failures.clear();
            return;
        }
        self.failures
            .retain(|when| now.duration_since(*when) < WINDOW);
        self.failures.push_back(now);
        if self.failures.len() > 5 {
            self.failures.pop_front();
        }
        if target.transport == PeerTransport::Auto && self.failures.len() >= 3 {
            self.failures.clear();
            self.polling = true;
            warn!(peer_index = target.index, host = %target.host, port = target.port, "unstable peer websocket; switching to HTTP polling");
        }
    }

    fn polling_failed(&mut self, active: Option<Duration>) {
        self.polling = active.is_some_and(|age| !self.retried_http || age >= STABLE);
        self.retried_http = self.polling;
    }

    pub(super) async fn run(
        &mut self,
        context: &Arc<PeerLinkContext>,
        target: &PeerTarget,
        tls: Option<&Arc<rustls::ClientConfig>>,
        since: Instant,
        shutdown: &mut watch::Receiver<bool>,
    ) -> anyhow::Result<SessionEnd> {
        let polling = target.transport == PeerTransport::HttpPolling || self.polling;
        let (stream, reader, writer) = Stream::new();
        let (ready, opened) = oneshot::channel();
        let establishment = async move {
            let client = http_client(tls)?;
            let proof = prepare_peer(context, target, &client).await?;
            let connection = Connection {
                target,
                tls,
                client,
                key: Key::new(&proof.ticket, &proof.local_hello),
            };
            let initial = connection.open(context, &proof, polling).await?;
            let _ = ready.send((connection, initial));
            Ok(EstablishedPeer {
                reader,
                writer,
                remote_hello: Hello {
                    transport: target.transport,
                    ..proof.ticket.server_hello
                },
            })
        };
        let link = establish_and_run_peer(
            context,
            establishment,
            DIAL_ATTEMPT_TIMEOUT,
            Some((target, since)),
            shutdown,
        );
        tokio::pin!(link);
        let result = tokio::select! {
            biased;
            result = &mut link => result,
            Ok((connection, initial)) = opened => {
                tokio::select! {
                    biased;
                    result = &mut link => result,
                    failure = self.drive(&connection,&stream, initial) => {
                        stream.close();
                        let mut end = link.await?;
                        end.result = failure;
                        Ok(end)
                    }
                }
            }
        };
        let error = match &result {
            Ok(end) => end.result.as_ref().err(),
            Err(error) => Some(error),
        };
        if let Some(error) = error {
            if let Some(limited) = error.downcast_ref::<poll::RateLimited>() {
                self.pause = Instant::now().checked_add(limited.retry_after);
                if self.polling && result.as_ref().is_ok_and(|end| end.active >= STABLE) {
                    self.retried_http = false;
                }
            } else if self.polling {
                self.polling_failed(result.as_ref().ok().map(|end| end.active));
            } else if result.is_err() && recoverable(error) && !error.is::<reqwest::Error>() {
                self.failed(target, Duration::ZERO);
            }
        }
        result
    }

    async fn drive(
        &mut self,
        connection: &Connection<'_>,
        stream: &Stream,
        initial: Option<Socket>,
    ) -> anyhow::Result<()> {
        let target = connection.target;
        if target.transport == PeerTransport::HttpPolling {
            info!(peer_index = target.index, host = %target.host, "using configured HTTP polling");
            return poll::run(
                &connection.client,
                target.http_url.as_str(),
                &connection.key,
                stream,
            )
            .await;
        }
        let mut current = initial.map(|socket| (socket, connection.key.socket(b"initial")));
        loop {
            if let Some(((reader, writer), key)) = current.take() {
                let started = Instant::now();
                let result = socket::drive(reader, writer, stream, &key, true, false, None).await;
                warn!(peer_index = target.index, host = %target.host, port=target.port, duration_ms=started.elapsed().as_millis() as u64, category=result.as_ref().err().map(peer_error_category), "peer websocket interrupted");
                self.failed(target, started.elapsed());
            }
            if self.polling {
                let mut http = Box::pin(poll::run(
                    &connection.client,
                    target.http_url.as_str(),
                    &connection.key,
                    stream,
                ));
                let mut attempt = 0;
                let mut pause = Duration::ZERO;
                loop {
                    let (tx, rx) = oneshot::channel();
                    let probe = async move {
                        sleep(Duration::from_secs(COOLDOWN[attempt]).max(pause)).await;
                        let ((reader, writer), key) = connection.resume(true).await?;
                        socket::drive(reader, writer, stream, &key, true, true, Some(tx)).await
                    };
                    tokio::pin!(probe);
                    tokio::select! {
                        biased;
                        result = &mut http => return result,
                        result = &mut probe => {
                            pause = result.as_ref().err().and_then(|e| e.downcast_ref::<poll::RateLimited>()).map_or(Duration::ZERO, |limit| limit.retry_after);
                            warn!(peer_index = target.index, host = %target.host, category=result.as_ref().err().map(peer_error_category), "peer websocket probe failed");
                        }
                        promoted = rx => if promoted.is_ok() {
                            drop(http);
                            self.polling = false;
                            self.retried_http = false;
                            info!(peer_index = target.index, host = %target.host, "peer websocket restored");
                            let started = Instant::now();
                            let _ = probe.await;
                            self.failed(target,started.elapsed());
                            break;
                        }
                    }
                    attempt = (attempt + 1).min(COOLDOWN.len() - 1);
                }
            } else {
                sleep(if self.failures.is_empty() {
                    Duration::from_millis(250)
                } else {
                    reconnect_delay(self.failures.len() as u32 - 1)
                })
                .await;
                match connection.resume(false).await {
                    Ok(socket) => current = Some(socket),
                    Err(error) if recoverable(&error) => self.failed(target, Duration::ZERO),
                    Err(error) => return Err(error),
                }
            }
        }
    }
}

impl Connection<'_> {
    async fn open(
        &self,
        context: &PeerLinkContext,
        proof: &PeerProof,
        polling: bool,
    ) -> anyhow::Result<Option<Socket>> {
        let verify = |headers: &HeaderMap| {
            verify_upgrade_confirmation(
                headers,
                &context.identity.manager,
                &proof.local_hello,
                &proof.ticket,
            )
        };
        if polling {
            let response = self
                .client
                .post(self.target.http_url.clone())
                .header(auth::TICKET_HEADER, &proof.sealed_ticket)
                .header(auth::PROOF_HEADER, &proof.proof)
                .header(ACTION, "open")
                .send()
                .await?;
            check_rate(response.status(), response.headers())?;
            anyhow::ensure!(
                response.status() == StatusCode::OK,
                "peer refused HTTP open"
            );
            verify(response.headers())?;
            Ok(None)
        } else {
            let request = upgrade_request(self.target, &proof.sealed_ticket, &proof.proof)?;
            Ok(Some(
                upgrade_and_verify(self.target, self.tls, request, verify).await?,
            ))
        }
    }

    async fn resume(&self, probe: bool) -> anyhow::Result<(Socket, Key)> {
        let challenge = self.key.wrap(7, &[probe as u8]);
        let mut request = self.target.url.clone().into_client_request()?;
        request
            .headers_mut()
            .insert(SESSION, self.key.id().parse()?);
        request
            .headers_mut()
            .insert(RESUME, STANDARD.encode(&challenge).parse()?);
        let socket = timeout(
            Duration::from_secs(8),
            upgrade_and_verify(self.target, self.tls, request, |headers| {
                let confirmation = headers
                    .get(RESUME)
                    .context("missing peer resume confirmation")?;
                anyhow::ensure!(
                    self.key
                        .open(8, &STANDARD.decode(confirmation.as_bytes())?)?
                        == challenge,
                    "invalid peer resume confirmation"
                );
                Ok(())
            }),
        )
        .await??;
        Ok((socket, self.key.socket(&challenge)))
    }
}
