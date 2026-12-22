use std::collections::BTreeSet;
use uuid::Uuid;

#[derive(Clone, Debug)]
pub(super) struct Candidate {
    pub key_id: Option<Uuid>,
    pub label: String,
    pub secret: String,
    pub position: i32,
}

pub(super) fn candidates(endpoint: &crate::db::ProviderEndpoint) -> Vec<Candidate> {
    let mut candidates = endpoint
        .api_keys
        .iter()
        .filter(|key| key.enabled && !key.api_key.trim().is_empty())
        .map(|key| Candidate {
            key_id: Some(key.key_id),
            label: key.key_label.clone(),
            secret: key.api_key.clone(),
            position: key.position,
        })
        .collect::<Vec<_>>();
    candidates.sort_by(|left, right| {
        left.position
            .cmp(&right.position)
            .then_with(|| left.label.cmp(&right.label))
            .then_with(|| left.key_id.cmp(&right.key_id))
    });
    if candidates.is_empty() && endpoint.api_keys.is_empty() && !endpoint.api_key.trim().is_empty()
    {
        candidates.push(Candidate {
            key_id: None,
            label: "inline".to_string(),
            secret: endpoint.api_key.clone(),
            position: 0,
        });
    }
    candidates
}

pub(super) fn draw(
    candidates: &[Candidate],
    attempted: &BTreeSet<usize>,
    stable_key: &str,
) -> Option<usize> {
    let mut indexes = Vec::new();
    let mut entries = Vec::new();
    for (index, candidate) in candidates.iter().enumerate() {
        if attempted.contains(&index) {
            continue;
        }
        indexes.push(index);
        entries.push((candidate.key_id.unwrap_or(Uuid::nil()), 1.0));
    }
    if entries.is_empty() {
        return None;
    }
    let drawn = crate::routing::unified_pool_draw(&entries, stable_key)?;
    indexes.get(drawn).copied()
}

pub(super) fn draw_key(conversation_id: Option<&str>, nonce: u64) -> String {
    match conversation_id {
        Some(conversation) => format!("deepseek-mcp:{nonce}:{conversation}"),
        None => format!("deepseek-mcp:{nonce}"),
    }
}

pub(super) fn nonce() -> u64 {
    use rand::RngExt as _;
    rand::rng().random::<u64>()
}
