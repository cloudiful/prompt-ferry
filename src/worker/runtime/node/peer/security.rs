use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Result, ensure};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

use super::{auth::ChallengeTicket, handshake::Hello, stream::MAX_PACKET};

type Tag = Hmac<Sha256>;

pub(super) const SESSION: &str = "x-prompt-ferry-session";
pub(super) const ACTION: &str = "x-prompt-ferry-action";
pub(super) const RESUME: &str = "x-prompt-ferry-resume";
pub(super) const WIRE_LIMIT: usize = MAX_PACKET + 40;

pub(super) struct Key {
    secret: Tag,
    id: String,
    next: AtomicU64,
    seen: [AtomicU64; 16],
}

impl Key {
    pub(super) fn new(ticket: &ChallengeTicket, dialer: &Hello) -> Self {
        let mut mac = Tag::new_from_slice(ticket.nonce.as_bytes()).expect("valid HMAC key");
        mac.update(b"prompt-ferry/peer/v4/session");
        mac.update(dialer.challenge.as_bytes());
        Self::from_mac(mac)
    }

    fn from_mac(mac: Tag) -> Self {
        let secret = Tag::new_from_slice(&mac.finalize().into_bytes()).expect("valid HMAC key");
        let mut id = secret.clone();
        id.update(b"session-id");
        Self {
            secret,
            id: URL_SAFE_NO_PAD.encode(id.finalize().into_bytes()),
            next: AtomicU64::new(1),
            seen: Default::default(),
        }
    }

    pub(super) fn id(&self) -> &str {
        &self.id
    }

    pub(super) fn socket(&self, challenge: &[u8]) -> Self {
        let mut mac = self.secret.clone();
        mac.update(b"websocket");
        mac.update(challenge);
        Self::from_mac(mac)
    }

    pub(super) fn wrap(&self, kind: u8, payload: &[u8]) -> Vec<u8> {
        let mut packet = Vec::with_capacity(40 + payload.len());
        packet.extend_from_slice(&self.next.fetch_add(1, Ordering::Relaxed).to_be_bytes());
        packet.extend_from_slice(payload);
        let mut mac = self.secret.clone();
        mac.update(&[kind]);
        mac.update(&packet);
        packet.extend_from_slice(&mac.finalize().into_bytes());
        packet
    }

    pub(super) fn open(&self, kind: u8, packet: &[u8]) -> Result<Vec<u8>> {
        ensure!(
            (40..=WIRE_LIMIT).contains(&packet.len()),
            "invalid authenticated packet length"
        );
        let (body, tag) = packet.split_at(packet.len() - 32);
        let mut mac = self.secret.clone();
        mac.update(&[kind]);
        mac.update(body);
        mac.verify_slice(tag)
            .map_err(|_| anyhow::anyhow!("invalid peer packet signature"))?;
        let nonce = u64::from_be_bytes(body[..8].try_into()?);
        let seen = self
            .seen
            .get(kind as usize)
            .ok_or_else(|| anyhow::anyhow!("unknown packet type"))?;
        ensure!(
            seen.fetch_max(nonce, Ordering::Relaxed) < nonce,
            "replayed peer packet"
        );
        Ok(body[8..].to_vec())
    }
}
