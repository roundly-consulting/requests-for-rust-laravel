//! The request lifecycle, with the PHP twin's stored values.

use enums_for_rust_laravel::Helpers;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

/// Where a request is in its lifecycle. Stored as `New`, `Approved`, `Rejected`, `Cancelled` and
/// `Expired`; labels come from `enums-for-rust-laravel`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize, Enum, Helpers)]
pub enum Status {
    /// Open, awaiting a decision.
    #[default]
    New,
    /// Approved.
    Approved,
    /// Rejected.
    Rejected,
    /// Cancelled: final.
    Cancelled,
    /// Past its deadline: only a reopen moves it again.
    Expired,
}

impl Status {
    /// Every status, in declaration order.
    pub const ALL: [Self; 5] = [
        Self::New,
        Self::Approved,
        Self::Rejected,
        Self::Cancelled,
        Self::Expired,
    ];

    /// The stored value (`New`, `Approved`, …).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::New => "New",
            Self::Approved => "Approved",
            Self::Rejected => "Rejected",
            Self::Cancelled => "Cancelled",
            Self::Expired => "Expired",
        }
    }

    /// Whether the request reached an end state and no longer moves on its own.
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        !self.is_open()
    }

    /// Whether the request is still open and awaiting a decision.
    #[must_use]
    pub const fn is_open(self) -> bool {
        matches!(self, Self::New)
    }

    /// The statuses the lifecycle graph lets this one move to, in the PHP twin's order.
    #[must_use]
    pub const fn allowed_transitions(self) -> &'static [Self] {
        match self {
            Self::New => &[Self::Approved, Self::Rejected, Self::Cancelled, Self::Expired],
            Self::Approved => &[Self::Rejected, Self::New, Self::Cancelled],
            Self::Rejected | Self::Expired => &[Self::New],
            Self::Cancelled => &[],
        }
    }

    /// Whether the lifecycle graph allows a move from this status to `to`.
    #[must_use]
    pub fn can_transition_to(self, to: Self) -> bool {
        self.allowed_transitions().contains(&to)
    }
}

impl std::fmt::Display for Status {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}
