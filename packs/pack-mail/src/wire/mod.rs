//! The mail services' wires: for each service, the pure shapes of its requests and the reading of its answers.
//! Values in, values out: no client, no socket, no credential. A request leaves through the pack's one port
//! (`mail.service`); the broker places the login; the base host performs it.
//!
//! One wire is built: [`gmail`]. IMAP and SMTP are not carried: they need an account-bound session, which the seams
//! do not have (`mail.wire_not_carried`).

pub mod gmail;
