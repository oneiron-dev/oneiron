//! Read-only view of this local device's owner confirmation method and
//! 15-minute presence window.
//!
//! Reads this process's local [`PresenceGate`] only: never prompts, never
//! calls `confirm`, never opens or extends the window, and never reads or
//! writes profiles, PIN bytes, disk keystore files, or replicated state.

use super::Keystore;
use leaf_keystore::{PRESENCE_WINDOW_SECS, PresenceCapability, PresenceGate};
use std::sync::Arc;

/// How long one local owner confirmation window lasts, in seconds (15 minutes).
pub const LOCAL_CONFIRM_WINDOW_SECS: u64 = PRESENCE_WINDOW_SECS;

/// How long one local owner confirmation window lasts, in minutes.
pub const LOCAL_CONFIRM_WINDOW_MINUTES: u64 = LOCAL_CONFIRM_WINDOW_SECS / 60;

/// How this local device asks its owner to confirm an owner-key act.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalConfirmMethod {
    /// The operating system shows its own unlock prompt.
    OsPrompt,
    /// No OS prompt; uses a local device PIN/passphrase fallback.
    LocalFallback { set: bool },
    /// This device cannot confirm locally, with the static reason.
    Unavailable { reason: &'static str },
}

/// Read-only snapshot of this local device's confirmation method and 15-minute window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalConfirmStatus {
    pub method: LocalConfirmMethod,
    pub window_open: bool,
    pub window_secs: u64,
}

/// Reads this local device's confirmation method and whether this process's
/// 15-minute presence window is currently open. Never prompts, opens, or
/// extends the window.
#[must_use]
pub fn read_local_confirm_status(gate: &PresenceGate) -> LocalConfirmStatus {
    let method = match gate.capability() {
        PresenceCapability::DevicePrompt => LocalConfirmMethod::OsPrompt,
        PresenceCapability::DevicePin { set } => LocalConfirmMethod::LocalFallback { set },
        PresenceCapability::NoPrompt(reason) => LocalConfirmMethod::Unavailable { reason },
    };
    LocalConfirmStatus {
        method,
        window_open: gate.window_is_open(),
        window_secs: LOCAL_CONFIRM_WINDOW_SECS,
    }
}

impl Keystore {
    /// Replaces this keystore's process-local presence gate (never serialized).
    #[must_use]
    pub fn with_presence_gate(mut self, gate: Arc<PresenceGate>) -> Self {
        self.presence = gate;
        self
    }

    /// This keystore's process-local presence gate.
    #[must_use]
    pub fn presence_gate(&self) -> &PresenceGate {
        &self.presence
    }

    /// Read-only snapshot of this local device's confirmation method and
    /// 15-minute presence window. Never prompts, opens, or extends the window.
    #[must_use]
    pub fn local_confirm_status(&self) -> LocalConfirmStatus {
        read_local_confirm_status(&self.presence)
    }
}
