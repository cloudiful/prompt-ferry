use super::context::{RequestExecutionContext, RuntimeServices};
use crate::{
    db::wallet::settlement::{self, Admission, Outcome},
    usage::UsageCapture,
};
use std::sync::{Arc, Mutex, OnceLock};
use uuid::Uuid;

#[derive(Default, Clone)]
pub(super) struct Billing(Arc<OnceLock<Option<Reservation>>>);

impl Billing {
    fn held(&self) -> Option<&Reservation> {
        self.0.get().and_then(Option::as_ref)
    }

    fn needs_admission(
        &self,
        user: Option<i64>,
        contributor: Option<settlement::Contributor>,
    ) -> bool {
        self.0.get().is_none()
            && !contributor.is_some_and(|c| c.owner_user_id > 0 && Some(c.owner_user_id) == user)
    }

    pub(super) fn bind_attempt(
        &self,
        contributor: Option<settlement::Contributor>,
    ) -> anyhow::Result<()> {
        if let Some(reservation) = self.held() {
            let mut attempt = reservation.attempt.lock().unwrap();
            anyhow::ensure!(
                !matches!(*attempt, Attempt::Settled),
                "payment already finalized"
            );
            *attempt = Attempt::Active(Outcome {
                contributor,
                ..Outcome::default()
            });
        }
        Ok(())
    }
}

struct Reservation {
    request: Uuid,
    user: i64,
    attempt: Mutex<Attempt>,
}

enum Attempt {
    Unbound,
    Active(Outcome),
    Settled,
}

impl Attempt {
    fn settlement(&self) -> Option<Outcome> {
        match self {
            Self::Unbound => Some(Outcome::default()),
            Self::Active(result) => Some(result.clone()),
            Self::Settled => None,
        }
    }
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

enum Payment {
    Accepted,
    Denied,
    Unsupported,
}

#[derive(Debug)]
pub(super) struct PaymentRejection(pub(super) super::context::FailurePayload);

impl std::fmt::Display for PaymentRejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.error_code)
    }
}

impl std::error::Error for PaymentRejection {}

impl RuntimeServices {
    pub(super) async fn authorize_payment(
        &self,
        ctx: &RequestExecutionContext,
        contributor: Option<settlement::Contributor>,
        json_transcription: bool,
    ) -> Result<(), PaymentRejection> {
        use http::StatusCode;
        let (status, code, message) = match self
            .admit_payment(ctx, contributor, json_transcription)
            .await
        {
            Ok(Payment::Accepted) => return Ok(()),
            Ok(Payment::Unsupported) => (
                StatusCode::BAD_REQUEST,
                "hourly_transcription_required",
                "Hourly pricing requires audio transcription with json or verbose_json output",
            ),
            Ok(Payment::Denied) => (
                StatusCode::PAYMENT_REQUIRED,
                "insufficient_balance",
                "Insufficient available wallet balance",
            ),
            Err(error) => {
                tracing::error!(%error,request_id=%ctx.request_id,"wallet admission failed");
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "billing_unavailable",
                    "Billing unavailable",
                )
            }
        };
        Err(PaymentRejection(super::context::FailurePayload {
            status,
            error_code: code.into(),
            error_message: message.into(),
            upstream_error_body: None,
            response_body: None,
        }))
    }

    async fn admit_payment(
        &self,
        ctx: &RequestExecutionContext,
        contributor: Option<settlement::Contributor>,
        json_transcription: bool,
    ) -> anyhow::Result<Payment> {
        let model = ctx.request_model.as_deref().unwrap_or_default().trim();
        if !self.billing.needs_admission(ctx.user_id, contributor) {
            return Ok(Payment::Accepted);
        }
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
            Admission::Free => {
                anyhow::ensure!(
                    self.billing.0.set(None).is_ok(),
                    "duplicate billing context"
                );
                Ok(Payment::Accepted)
            }
            Admission::Denied => Ok(Payment::Denied),
            Admission::Unsupported => Ok(Payment::Unsupported),
            Admission::Held(user, tx) => {
                anyhow::ensure!(
                    self.billing
                        .0
                        .set(Some(Reservation {
                            request: ctx.request_id,
                            user,
                            attempt: Mutex::new(Attempt::Unbound)
                        }))
                        .is_ok(),
                    "duplicate billing context"
                );
                tx.commit().await?;
                Ok(Payment::Accepted)
            }
        }
    }

    pub(super) fn payment_held(&self) -> bool {
        self.billing.held().is_some()
    }

    pub(super) fn observe_payment(&self, capture: &UsageCapture) {
        if let Some(reservation) = self.billing.held()
            && let Attempt::Active(result) = &mut *reservation.attempt.lock().unwrap()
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
        if let Some(reservation) = self.billing.held()
            && let Attempt::Active(result) = &mut *reservation.attempt.lock().unwrap()
        {
            result.audio = crate::db::pricing::AudioDuration::from_response(body);
        }
    }

    pub(super) fn observe_payment_body(&self, body: &[u8]) {
        if self.billing.held().is_none() {
            return;
        }
        let mut capture = UsageCapture::new(false, None);
        capture.observe_chunk(body);
        capture.finish();
        self.observe_payment(&capture);
    }

    pub(super) async fn payment_success(&self) {
        if let Some(reservation) = self.billing.held()
            && let Attempt::Active(result) = &mut *reservation.attempt.lock().unwrap()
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
        let (Some(reservation), Some(state)) = (self.billing.held(), self.admin_state()) else {
            return;
        };
        let Some(result) = reservation.attempt.lock().unwrap().settlement() else {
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
            Ok(()) => *reservation.attempt.lock().unwrap() = Attempt::Settled,
            Err(error) => {
                tracing::error!(%error,request_id=%reservation.request,"wallet settlement unresolved")
            }
        }
    }
}
