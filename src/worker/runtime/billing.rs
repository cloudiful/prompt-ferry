use super::context::{RequestExecutionContext, RuntimeServices};
use crate::{
    db::wallet::settlement::{self, Admission, Outcome},
    usage::UsageCapture,
};
use std::sync::{Arc, Mutex, OnceLock};
use uuid::Uuid;

#[derive(Default, Clone)]
pub(super) struct Billing(Arc<OnceLock<Reservation>>);

struct Reservation {
    request: Uuid,
    user: i64,
    outcome: Mutex<Option<Outcome>>,
}

fn transient(error: &anyhow::Error) -> bool {
    match error.downcast_ref::<sqlx::Error>() {
        Some(sqlx::Error::Io(error)) => matches!(
            error.kind(),
            std::io::ErrorKind::ConnectionReset
                | std::io::ErrorKind::ConnectionAborted
                | std::io::ErrorKind::ConnectionRefused
                | std::io::ErrorKind::BrokenPipe
                | std::io::ErrorKind::UnexpectedEof
                | std::io::ErrorKind::Interrupted
                | std::io::ErrorKind::TimedOut
                | std::io::ErrorKind::WouldBlock
        ),
        Some(sqlx::Error::Database(error)) => {
            matches!(error.code().as_deref(), Some("40001" | "40P01"))
        }
        _ => false,
    }
}

pub(super) enum Payment {
    Accepted,
    Denied,
    Unsupported,
}

impl RuntimeServices {
    pub(super) async fn admit_payment(
        &self,
        ctx: &RequestExecutionContext,
        model: &str,
        json_transcription: bool,
    ) -> anyhow::Result<Payment> {
        let state = self
            .admin_state()
            .ok_or_else(|| anyhow::anyhow!("pricing unavailable"))?;
        match settlement::admit(
            &state.pool,
            ctx.request_id,
            ctx.user_id,
            model,
            json_transcription,
        )
        .await?
        {
            Admission::Free => Ok(Payment::Accepted),
            Admission::Denied => Ok(Payment::Denied),
            Admission::Unsupported => Ok(Payment::Unsupported),
            Admission::Held(user, tx) => {
                anyhow::ensure!(
                    self.billing
                        .0
                        .set(Reservation {
                            request: ctx.request_id,
                            user,
                            outcome: Mutex::new(Some(Outcome::default()))
                        })
                        .is_ok(),
                    "duplicate billing context"
                );
                tx.commit().await?;
                Ok(Payment::Accepted)
            }
        }
    }

    pub(super) fn payment_held(&self) -> bool {
        self.billing.0.get().is_some()
    }

    pub(super) fn observe_payment(&self, capture: &UsageCapture) {
        if let Some(reservation) = self.billing.0.get()
            && let Some(result) = reservation.outcome.lock().unwrap().as_mut()
        {
            result.terminal_failure |= capture.terminal_success == Some(false);
            result.invalid_meters |= capture.invalid_meters;
            result.usage = capture.usage.clone();
            if !capture.native_meters.contains_key("input_tokens")
                && !capture.native_meters.contains_key("prompt_tokens")
            {
                result.usage.input_tokens = None;
            }
            result.native = serde_json::Value::Object(capture.native_meters.clone());
        }
    }

    pub(super) fn observe_audio_duration(&self, body: &[u8]) {
        if let Some(reservation) = self.billing.0.get()
            && let Some(result) = reservation.outcome.lock().unwrap().as_mut()
        {
            result.audio = crate::db::pricing::AudioDuration::from_response(body);
        }
    }

    pub(super) fn observe_payment_body(&self, body: &[u8]) {
        if self.billing.0.get().is_none() {
            return;
        }
        let mut capture = UsageCapture::new(false, None);
        capture.observe_chunk(body);
        capture.finish();
        self.observe_payment(&capture);
    }

    pub(super) async fn payment_success(&self) {
        if let Some(reservation) = self.billing.0.get()
            && let Some(result) = reservation.outcome.lock().unwrap().as_mut()
        {
            result.success = true;
        }
        self.finish_payment().await;
    }

    pub(super) async fn finish_payment(&self) {
        self.settle_payment(false).await;
    }

    pub(super) async fn finalize_payment(&self) {
        self.settle_payment(true).await;
    }

    async fn settle_payment(&self, retry: bool) {
        let (Some(reservation), Some(state)) = (self.billing.0.get(), self.admin_state()) else {
            return;
        };
        let Some(result) = reservation.outcome.lock().unwrap().clone() else {
            return;
        };
        let finish = || {
            settlement::finish(
                &state.pool,
                reservation.request,
                reservation.user,
                Some(&result),
            )
        };
        let mut settled = finish().await;
        if retry && settled.as_ref().is_err_and(|error| transient(error)) {
            use tokio::time::{Duration, sleep, timeout};
            settled = timeout(Duration::from_secs(2), async {
                sleep(Duration::from_millis(100)).await;
                finish().await
            })
            .await
            .unwrap_or_else(|_| Err(anyhow::anyhow!("wallet settlement retry timed out")));
        }
        match settled {
            Ok(()) => *reservation.outcome.lock().unwrap() = None,
            Err(error) => {
                tracing::error!(%error,request_id=%reservation.request,"wallet settlement unresolved")
            }
        }
    }
}
