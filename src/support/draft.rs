//! What a [`NewRequest`] stores (the PHP `RequestDraft`): the status, details, meta, the declared
//! approvers' keys (each approver once), the expiry (explicit, else `REQUESTS_DEFAULT_TTL`) and the
//! author. The create action writes it and opens its approval round.

use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use crate::config::RequestsConfig;
use crate::data::NewRequest;
use crate::error::RequestsError;
use crate::keys::{self, HostKey};
use crate::support::time;

/// The checked columns of a new request.
#[derive(Debug, Clone)]
pub(crate) struct Draft {
    pub(crate) author: Option<(String, HostKey)>,
    pub(crate) require_approvals_from: Option<Value>,
    pub(crate) expires_at: Option<Timestamp>,
}

/// Checks `input` and works out its columns. Nothing is written yet, so a refusal leaves nothing
/// behind.
pub(crate) fn from(input: &NewRequest) -> Result<Draft, RequestsError> {
    if input.workflow.is_none() && !input.stages.is_empty() && !input.approvers.is_empty() {
        return Err(RequestsError::MixedApprovers);
    }
    let named = input
        .approvers
        .iter()
        .chain(input.stage_approvers.iter().flatten())
        .chain(input.stages.iter().flat_map(|stage| stage.approvers.iter()));
    for approver in named {
        keys::approver_key(approver)?;
    }
    let author = input
        .author
        .as_ref()
        .map(|author| Ok::<_, RequestsError>((author.kind.clone(), keys::author_key(author)?)))
        .transpose()?;
    Ok(Draft {
        author,
        require_approvals_from: approver_keys(&input.approvers),
        expires_at: input
            .expires_at
            .map(second)
            .or_else(|| default_expiry(&RequestsConfig::current())),
    })
}

/// The declared approvers' keys, each approver once (by morph name and key, in its stored
/// form); `None` without approvers. Every key was checked by [`from`] first.
fn approver_keys(approvers: &[ModelRef]) -> Option<Value> {
    let mut unique: Vec<(&str, keys::ApproverKey)> = Vec::new();
    for approver in approvers {
        let Ok(id) = keys::approver_key(approver) else {
            continue;
        };
        if !unique.contains(&(approver.kind.as_str(), id)) {
            unique.push((approver.kind.as_str(), id));
        }
    }
    if unique.is_empty() {
        return None;
    }
    Some(Value::Array(
        unique.into_iter().map(|(_, id)| keys::approver_json(id)).collect(),
    ))
}

/// `REQUESTS_DEFAULT_TTL` from now, when set.
pub(crate) fn default_expiry(config: &RequestsConfig) -> Option<Timestamp> {
    config
        .default_ttl
        .0
        .map(|minutes| time::plus_minutes(time::now(), minutes))
}

/// `instant` truncated to the whole second (the `timestamp` column).
fn second(instant: Timestamp) -> Timestamp {
    Timestamp::from_second(instant.as_second()).unwrap_or(instant)
}

impl Draft {
    /// The request `input` would store, unsaved (key `0`, no timestamps): what the fake returns.
    pub(crate) fn unsaved(self, input: NewRequest) -> crate::models::Request {
        let (author_type, author_id) = self.author.map_or((None, None), |(kind, id)| (Some(kind), Some(id)));
        crate::models::Request {
            id: keys::RequestId::default(),
            status: input.status,
            author_type,
            author_id,
            r#type: input.kind,
            title: input.title,
            description: input.description,
            meta: input.meta,
            require_approvals_from: self.require_approvals_from,
            expires_at: self.expires_at,
            ..crate::models::Request::default()
        }
    }
}
