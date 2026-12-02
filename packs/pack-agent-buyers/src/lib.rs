//! The **agent-buyers** pack: words and skills that help the owner make his product usable and payable by AI agents
//! that act for their own users: what an agent reads to understand the product, how it calls it, how it pays, and
//! how the product looks to an agent. It has no body: no verb, no job, no hook, no row, no Setting. What an agent
//! writes with the skills is a note of the `notes` pack at the project's place (`// CHOICE[AB-1]`).
//!
//! A host adds it with [`declaration`] alone: a pack with no body brings no code.

mod declaration;

#[cfg(test)]
mod tests;

pub use declaration::{SKILLS, VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name.
pub const PACK: Name = Name::new("agent-buyers");

/// The text for models that says what the pack is for and what the agent that uses it needs.
pub const PACK_FILE: &str = "PACK.md";
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The skills it ships, by name (`// CHOICE[AB-2]`: describe the product for agents, let an agent call it, let an
/// agent pay, check the product as an agent sees it). Each sits at `skills/<name>/SKILL.md`, the place the pack
/// `skills` reads a shipped skill from.
pub mod skills {
    /// Write one description of the product for AI agents: what it does, for whom, what it costs, how it is called.
    pub const PRODUCT_DESCRIPTION: &str = "agent-buyers-product-description";
    /// Plan how an agent calls the product: its actions, inputs, answers, errors and sign-in.
    pub const CALL_INTERFACE: &str = "agent-buyers-call-interface";
    /// Plan how an agent pays for the product for its user; sets up no payment.
    pub const PAYMENT_PLAN: &str = "agent-buyers-payment-plan";
    /// Check the product as an agent sees it, from its public pages and its description.
    pub const READINESS_CHECK: &str = "agent-buyers-readiness-check";
}
