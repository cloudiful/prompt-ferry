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

impl RuntimeServices {
    pub(super) async fn admit_payment(
        &self,
        ctx: &RequestExecutionContext,
        model: &str,
    ) -> anyhow::Result<bool> {
        let state = self
            .admin_state()
            .ok_or_else(|| anyhow::anyhow!("pricing unavailable"))?;
        match settlement::admit(&state.pool, ctx.request_id, ctx.user_id, model).await? {
            Admission::Free => Ok(true),
            Admission::Denied => Ok(false),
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
                Ok(true)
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
        let (Some(reservation), Some(state)) = (self.billing.0.get(), self.admin_state()) else {
            return;
        };
        let Some(result) = reservation.outcome.lock().unwrap().clone() else {
            return;
        };
        match settlement::finish(
            &state.pool,
            reservation.request,
            reservation.user,
            Some(&result),
        )
        .await
        {
            Ok(()) => *reservation.outcome.lock().unwrap() = None,
            Err(error) => {
                tracing::error!(%error,request_id=%reservation.request,"wallet settlement unresolved")
            }
        }
    }
}
