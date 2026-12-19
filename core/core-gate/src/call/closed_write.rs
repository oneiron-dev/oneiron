//! The shared Closed write exit (ruling 0015, points 2 and 3): a write whose family ended in its
//! Owner-only branch, closed for this caller, ends in ONE declared word, `gate.opening_required`,
//! with the plain why `An Owner opening is required for <K>.` and nothing else of the act or its
//! target. `K` is the verb's risky Setting key (`core_decls::grant::owner_open_key`).
//!
//! The family signals that end itself, after its bound Owner check ([`deny_opening`]): a probe
//! (a read-back, a masking, a fallback to a narrower answer) signals nothing, and no English of a
//! refusal is read. The Gate binds the word at the exit of the body's run ([`Exit`]), the preflight
//! run included, only where the Owner branch is decisive: an actual write, the bound check answered
//! `Closed`, the refusal is the very one the family signalled, and `K` is declared and not `true`
//! in force. Every other refusal stands as the family or the Gate gave it: an invalid frame, a
//! missing ordinary power, an independent safety, subject or route error, a family's own word and
//! every read. Nothing files a request: the caller asks for an opening with `K` as it is.

use super::owner_access::{self, BoundRun};
use crate::types::ReadState;
use crate::words::OPENING_REQUIRED;
use core_base::register::{Name, Refusal};
use core_decls::grant::{OwnerAccess, owner_open_key};
use core_pack_api::VerbDecl;

/// `K` of a refusal of the verb `called`: the key of its Owner-only branch when the refusal ends in
/// `gate.opening_required`, made by the one constructor of the key from the word and the verb the
/// caller called (never read from the why). `None` for any other word.
pub fn opening_key(refusal: &Refusal, called: &Name) -> Option<Name> {
    if refusal.word != OPENING_REQUIRED {
        return None;
    }
    owner_open_key(called.as_str())
}

/// The family's terminal signal after its bound Owner check answered `Closed`: this refusal ends
/// its missing-opening branch. The signal goes to the call-bound transport of the running act and
/// the refusal comes back as it was given, for the family to return. Where the branch is decisive
/// the Gate's exit binds it to `gate.opening_required`; anywhere else it stands as the family's.
pub fn deny_opening(family: Refusal) -> Refusal {
    owner_access::signal_denial(&family);
    family
}

/// The bound write hook, after [`deny_opening`] and before the family propagates its refusal: the
/// refusal the Gate's exit binds `denial` to, for an actual write whose bound check answered
/// `access`, so a program path can hold before its side effects instead of returning. `None` for a
/// read, an open branch, a refusal that is not the denial the running act's family signalled, and
/// a verb whose key is not declared or is `true` in force.
pub fn closed_write(verb: &VerbDecl, access: OwnerAccess, denial: &Refusal) -> Option<Refusal> {
    let standalone = owner_access::take_standalone_denial();
    if !verb.is_write() || access.is_open() {
        return None;
    }
    let bound = required(&verb.name)?;
    if !owner_access::take_denial(denial, standalone) {
        return None;
    }
    owner_access::record_bound(&verb.name, &bound);
    Some(bound)
}

/// The refusal a closed write of `verb` ends in: the word, and the why that names `K` alone.
fn required(verb: &Name) -> Option<Refusal> {
    let key = owner_open_key(verb.as_str())?;
    let why = format!("An Owner opening is required for {key}.");
    Some(Refusal::new(OPENING_REQUIRED, why))
}

/// A refused call told again (TEAM-27: the end a held act kept on its key): `gate.opening_required`
/// is told with the same word, key and why as when the act ended; any other word as `told` says.
pub(crate) fn retold(verb: &Name, told: Refusal) -> Refusal {
    owner_access::clear_standalone_denial();
    if told.word != OPENING_REQUIRED {
        return told;
    }
    required(verb).unwrap_or(told)
}

/// One run of a family's body on the call-bound transport, from before the body runs to the
/// Gate's exit of it, where its signalled denial is bound.
pub(crate) struct Exit<'v> {
    run: BoundRun,
    verb: &'v VerbDecl,
}

impl<'v> Exit<'v> {
    /// Opened before the body runs, on the state the act is judged on.
    pub(crate) fn open(read: &ReadState, verb: &'v VerbDecl) -> Exit<'v> {
        let run = BoundRun::open(owner_access::opening_would_open(read, &verb.name));
        Exit { run, verb }
    }

    /// The run's end as the Gate hands it on: a denial its family signalled is bound where the
    /// Owner branch was decisive; any other answer passes as it is, except an unbound
    /// `gate.opening_required` from an inner verb, which never leaks onto this verb.
    pub(crate) fn of<T>(self, ran: Result<T, Refusal>) -> Result<T, Refusal> {
        ran.map_err(|refusal| self.bind(refusal))
    }

    fn bind(&self, refusal: Refusal) -> Refusal {
        let bound = self
            .bound_in_body(&refusal)
            .or_else(|| self.bind_at_exit(&refusal));
        bound.unwrap_or_else(|| self.strip_unbound_opening(refusal))
    }

    fn bound_in_body(&self, refusal: &Refusal) -> Option<Refusal> {
        (self.verb.is_write() && self.run.take_bound(&self.verb.name, refusal))
            .then(|| refusal.clone())
    }

    fn bind_at_exit(&self, refusal: &Refusal) -> Option<Refusal> {
        self.run
            .checked()
            .and_then(|access| closed_write(self.verb, access, refusal))
    }

    fn strip_unbound_opening(&self, refusal: Refusal) -> Refusal {
        if refusal.word != OPENING_REQUIRED {
            return refusal;
        }
        Refusal::new(
            core_grant::words::OWNER_ONLY,
            format!(
                "an inner Owner-only branch refused {}; no Owner opening is bound to this verb",
                self.verb.name
            ),
        )
    }
}
