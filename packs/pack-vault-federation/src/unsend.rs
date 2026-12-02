// PORTED FROM crates/oneiron/src/deletion/coop_delivery.rs @ fc850abbb26
// with crates/oneiron/src/deletion/coop_delivery/answer.rs, setting_answer.rs, reply_setting.rs,
// crates/oneiron-store/src/deletion/coop_request.rs, coop_reply.rs and
// crates/oneiron-verb-wire/src/deletion/coop_delivery/types.rs, crates/oneiron/src/deletion/coop_delivery/leave.rs
// and the status rule of crates/oneiron-server/src/server/courtesy_delete.rs, all @ fc850abbb26.
//! The ask to delete (`fed.unsend`, FED-I8): an ask is a request and the receiver decides. After a
//! pact ended, an Owner may ask the former peer to drop what it was delivered up to an epoch in the
//! named places. Receiving an ask deletes nothing under any setting; the receiver's Owner picks one
//! of six answers and may send back a one-line reply (acknowledged or declined) that says nothing of
//! what was kept. Here: the seven states of delivery and their moves, the six answers and the shape
//! each must have, the standing reply Setting, what a try's result moves the state to, the replay
//! fence on arrival, and the two signed bodies. The rows, the tries and the signing are the spine's.

use serde::{Deserialize, Serialize};

/// A reason code is a short token, never free text (old `MAX_REASON_CODE_LEN`).
pub const REASON_CODE_MAX_BYTES: usize = 48;
/// `fed.unsend.retry_until_s`'s default: seven days of trying, then `unreachable`
/// (old `COOP_DELETION_GIVE_UP_SECS`, `D/setting_keys.rs:24-35`).
pub const RETRY_UNTIL_S_DEFAULT: u64 = 7 * 24 * 60 * 60;
/// The bound on one signed body read whole: an ask or a reply (old `COOP_DELETION_BODY_MAX_BYTES`).
pub const BODY_MAX_BYTES: usize = 32_768;
/// The reason code of a decline under the standing Setting.
pub const SETTING_DECLINE_CODE: &str = "owner_setting_decline";
/// The reason code of an honour under the standing Setting; the Owner's own delete choice has none.
pub const SETTING_HONOUR_CODE: &str = "owner_setting_honour";
/// A decline under the standing Setting comes up for review a year on.
pub const SETTING_DECLINE_REVIEW_S: u64 = 365 * 24 * 60 * 60;
/// The purpose an ask's body is signed for; the signature covers this prefix and the body.
pub const ASK_SIGNING_DOMAIN: &[u8] = b"oneiron/deletion/coop-request/v1";
/// The purpose a reply's body is signed for.
pub const REPLY_SIGNING_DOMAIN: &[u8] = b"oneiron/deletion/coop-reply/v1";
/// The one version of the two bodies this build reads.
pub const BODY_VERSION: u8 = 1;

/// The seven states of an ask's delivery, or of a reply's (BIZ-LEGAL-0004 A7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeliveryState {
    /// Staged; no try has started.
    Queued,
    /// A try started; retries keep this state.
    Sent,
    /// The peer's host answered 2xx: the ask is filed there.
    Delivered,
    /// The receiver's Owner chose from the menu.
    Acknowledged,
    /// The receiver's Owner declined.
    Declined,
    /// Retries ran out without an answer.
    Unreachable,
    /// The peer's host answered but did not file the ask; what it holds is unknown.
    Unknown,
}

impl DeliveryState {
    /// The word of the state, as the pack's words name it (`unsend_acknowledged` and so on).
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Queued => "unsend_queued",
            Self::Sent => "unsend_sent",
            Self::Delivered => "unsend_delivered",
            Self::Acknowledged => "unsend_acknowledged",
            Self::Declined => "unsend_declined",
            Self::Unreachable => "unsend_unreachable",
            Self::Unknown => "unsend_unknown",
        }
    }

    /// The state `next` leaves this one in, or `None` when the move is not one the ledger makes:
    /// an answer is final, nothing goes back to `queued`, a try starts only from `queued` or
    /// `sent`, and a try's result lands only on `sent`.
    #[must_use]
    pub const fn advance(self, next: Self) -> Option<Self> {
        match (self, next) {
            (Self::Acknowledged | Self::Declined, _) | (_, Self::Queued) => None,
            (Self::Queued | Self::Sent, Self::Sent)
            | (Self::Sent, Self::Delivered | Self::Unknown | Self::Unreachable)
            | (_, Self::Acknowledged | Self::Declined) => Some(next),
            _ => None,
        }
    }
}

/// What the receiver's Owner did with an ask, as the asker learns it. It is no proof of a delete.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReplyOutcome {
    /// The Owner chose from the menu: delete, redact, restrict, retain or hold.
    Acknowledged,
    /// The Owner declined, with a reason code and a review date kept on their side.
    Declined,
}

impl ReplyOutcome {
    /// The state the asker's row moves to when this reply lands.
    #[must_use]
    pub const fn delivery_state(self) -> DeliveryState {
        match self {
            Self::Acknowledged => DeliveryState::Acknowledged,
            Self::Declined => DeliveryState::Declined,
        }
    }
}

/// The six answers of the receiver's Owner (BIZ-LEGAL-0004 B2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Choice {
    Delete,
    Redact,
    RestrictPendingReview,
    RetainUnderBasis,
    LegalHold,
    Decline,
}

impl Choice {
    /// What the asker learns of this choice.
    #[must_use]
    pub const fn reply_outcome(self) -> ReplyOutcome {
        match self {
            Self::Decline => ReplyOutcome::Declined,
            _ => ReplyOutcome::Acknowledged,
        }
    }

    /// Whether the copies the ask covers stay here under this answer: every answer but a delete
    /// keeps them, and they are then left out of shared reads (Docs Q09, FIX 1322).
    #[must_use]
    pub const fn keeps_copies(self) -> bool {
        !matches!(self, Self::Delete)
    }
}

/// A retain choice's recorded basis and retention class, over the records it retains.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Retention<R> {
    pub records: Vec<R>,
    pub basis_code: String,
    pub retention_class: String,
}

/// A redact choice's exact value fields on one covered claim copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldRedaction<R> {
    pub record: R,
    pub value_fields: Vec<String>,
}

/// The Owner's answer to one filed ask; `R` names a record of this vault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer<R> {
    pub choice: Choice,
    pub reason_code: Option<String>,
    /// The moment the answer comes up for review again.
    pub review_at: Option<u64>,
    /// Under a delete choice, the records to delete (each once, in the order first named).
    pub delete: Vec<R>,
    /// Under a legal hold choice, the records to hold, each once.
    pub hold: Vec<R>,
    /// Under a retain choice, its basis.
    pub retention: Option<Retention<R>>,
    /// Under a restrict choice, the copies to restrict.
    pub restrict: Vec<R>,
    /// Under a redact choice, the fields to redact.
    pub redact: Vec<FieldRedaction<R>>,
}

impl<R> Answer<R> {
    /// An answer of `choice` that names no record.
    #[must_use]
    pub const fn bare(choice: Choice, reason_code: Option<String>, review_at: Option<u64>) -> Self {
        Self {
            choice,
            reason_code,
            review_at,
            delete: Vec::new(),
            hold: Vec::new(),
            retention: None,
            restrict: Vec::new(),
            redact: Vec::new(),
        }
    }
}

/// Whether `code` is a reason code: 1 to 48 bytes of `a-z`, `0-9` and `_`.
#[must_use]
pub fn is_reason_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= REASON_CODE_MAX_BYTES
        && code.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// `records` each once, in the order first named (FIX 2925).
#[must_use]
pub fn first_occurrences<R: Ord + Clone>(records: &[R]) -> Vec<R> {
    let mut seen = std::collections::BTreeSet::new();
    records.iter().filter(|r| seen.insert(*r)).cloned().collect()
}

/// The answer's own shape, at the moment `now`: a delete carries no reason code or review date;
/// every other choice has a reason code, a review date after `now` and deletes nothing; only a
/// legal hold holds, and it names each record once; only a redact selects fields, each selection
/// at least one; only a restrict restricts, and it names at least one copy; only a retain carries
/// a retention, which names records and two codes. The refusal says which rule.
///
/// # Errors
/// The rule the answer breaks, in plain words.
pub fn check_answer<R: Ord>(answer: &Answer<R>, now: u64) -> Result<(), &'static str> {
    if answer.choice == Choice::Delete {
        if answer.reason_code.is_some() || answer.review_at.is_some() {
            return Err("a delete choice carries no reason code or review date");
        }
    } else {
        let code = answer.reason_code.as_deref().ok_or("this choice needs a reason code")?;
        if !is_reason_code(code) {
            return Err("a reason code is a short snake_case token");
        }
        if answer.review_at.is_none_or(|at| at <= now) {
            return Err("this choice needs a future review date");
        }
        if !answer.delete.is_empty() {
            return Err("only a delete choice deletes records");
        }
    }
    if answer.choice == Choice::LegalHold {
        if answer.hold.is_empty() {
            return Err("a legal hold choice names the records it holds");
        }
        let mut seen = std::collections::BTreeSet::new();
        if !answer.hold.iter().all(|r| seen.insert(r)) {
            return Err("a legal hold choice names each record once");
        }
    } else if !answer.hold.is_empty() {
        return Err("only a legal hold choice holds records");
    }
    if answer.choice != Choice::Redact && !answer.redact.is_empty() {
        return Err("only a redact choice selects value fields");
    }
    if answer.redact.iter().any(|s| s.value_fields.is_empty()) {
        return Err("a field redaction selects at least one exact value key");
    }
    if answer.choice == Choice::RestrictPendingReview {
        if answer.restrict.is_empty() {
            return Err("a restrict choice names the copies to restrict");
        }
    } else if !answer.restrict.is_empty() {
        return Err("only a restrict choice places restrictions");
    }
    match (answer.choice, &answer.retention) {
        (Choice::RetainUnderBasis, Some(kept)) => {
            if kept.records.is_empty() {
                return Err("a retain choice names the records to retain");
            }
            if !is_reason_code(&kept.basis_code) || !is_reason_code(&kept.retention_class) {
                return Err("basis and retention class are short snake_case codes");
            }
        }
        (Choice::RetainUnderBasis, None) => {
            return Err("a retain choice needs a recorded basis and retention class");
        }
        (_, Some(_)) => return Err("only a retain choice carries retention"),
        (_, None) => {}
    }
    Ok(())
}

/// The Setting `fed.unsend.reply`: how this vault answers a filed ask by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplySetting {
    /// The ask waits for the Owner's pick.
    Ask,
    /// The ask is answered with one delete choice over every copy it covers that is still here and
    /// that no hold or restriction keeps; each delete still goes through the core's delete or erase.
    Honour,
    /// The ask is declined; nothing is erased.
    Decline,
}

impl ReplySetting {
    /// The Setting's value read as a reply; any other value reads `ask`, the value that acts on
    /// nothing by itself.
    #[must_use]
    pub fn from_value(value: &str) -> Self {
        match value {
            "honour" => Self::Honour,
            "decline" => Self::Decline,
            _ => Self::Ask,
        }
    }

    /// The answer this Setting records for an ask with no answer yet, at the moment `now`; `None`
    /// under `ask`. An honour names no record here: the spine names the covered copies still present.
    #[must_use]
    pub fn standing_answer<R>(self, now: u64) -> Option<Answer<R>> {
        match self {
            Self::Ask => None,
            Self::Decline => Some(Answer::bare(
                Choice::Decline,
                Some(SETTING_DECLINE_CODE.to_owned()),
                Some(now.saturating_add(SETTING_DECLINE_REVIEW_S)),
            )),
            Self::Honour => Some(Answer::bare(Choice::Delete, Some(SETTING_HONOUR_CODE.to_owned()), None)),
        }
    }
}

/// Whether `answer` is the standing Setting's honour (and so may be run again while the Setting
/// still says `honour`); the Owner's own delete choice carries no reason code and is never one.
#[must_use]
pub fn is_setting_honour<R>(answer: &Answer<R>) -> bool {
    answer.choice == Choice::Delete && answer.reason_code.as_deref() == Some(SETTING_HONOUR_CODE)
}

/// One try's result, as the host's transport saw it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerTry {
    /// The peer answered 2xx.
    Delivered,
    /// The peer answered and refused the bytes (a 4xx other than 408 or 429).
    Refused(u16),
    /// No answer, a timeout or a server error: try again later.
    Failed,
}

impl PeerTry {
    /// The try's result from the status the peer's host answered with.
    #[must_use]
    pub const fn from_status(status: u16) -> Self {
        match status {
            200..=299 => Self::Delivered,
            408 | 429 => Self::Failed,
            400..=499 => Self::Refused(status),
            _ => Self::Failed,
        }
    }
}

/// The state a settled try leaves its leg in: 2xx is `delivered`; a refusal is `unknown`; a
/// failure is `sent` again (tried later) while the leg's age is under `retry_until_s`
/// (`fed.unsend.retry_until_s`), and `unreachable` from then on.
#[must_use]
pub const fn state_after_try(result: PeerTry, leg_age_s: u64, retry_until_s: u64) -> DeliveryState {
    match result {
        PeerTry::Delivered => DeliveryState::Delivered,
        PeerTry::Refused(_) => DeliveryState::Unknown,
        PeerTry::Failed if leg_age_s < retry_until_s => DeliveryState::Sent,
        PeerTry::Failed => DeliveryState::Unreachable,
    }
}

/// Where an arriving ask or reply landed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrival {
    /// Recorded; nothing was deleted.
    Filed,
    /// The same body was already recorded (also when signed again after a change of keys, FIX 5088).
    AlreadyFiled,
    /// The parties do not match the pact, or the reply names no ask of this vault.
    Unauthenticated,
    /// The nonce already names a different ask, or the reply's move is not one the ledger makes.
    Conflict,
}

/// An arriving ask against what is filed under its pact and nonce (the replay fence): a second ask
/// under one nonce never replaces the first; the same body again stays filed once, its answer as it
/// was. Compared by the signed body, so an envelope signed again over the same body is the same ask.
#[must_use]
pub fn file_arriving_ask(filed_body: Option<&[u8]>, arriving_body: &[u8]) -> Arrival {
    match filed_body {
        Some(filed) if filed == arriving_body => Arrival::AlreadyFiled,
        Some(_) => Arrival::Conflict,
        None => Arrival::Filed,
    }
}

/// An arriving reply against the asker's row: no row is `Unauthenticated`; the state it already
/// holds is `AlreadyFiled`; a move the ledger does not make is `Conflict`; else `Filed` with the
/// new state.
#[must_use]
pub fn land_reply(current: Option<DeliveryState>, outcome: ReplyOutcome) -> (Arrival, Option<DeliveryState>) {
    let Some(current) = current else { return (Arrival::Unauthenticated, None) };
    let next = outcome.delivery_state();
    if current == next {
        return (Arrival::AlreadyFiled, None);
    }
    match current.advance(next) {
        Some(state) => (Arrival::Filed, Some(state)),
        None => (Arrival::Conflict, None),
    }
}

/// Who queues an ask: the Owner's hand-picked ask, or the leave action's one whole-pact ask per ended
/// pact (whose nonce the spine derives from the pact and its last epoch).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskOrigin {
    HandPicked,
    LeaveAction,
}

/// What queuing an ask does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueStep {
    /// Stage it, `queued`.
    Stage,
    /// The leave action's ask is already queued: answer it as it stands, queue nothing again.
    AnswerQueued,
}

/// Whether an ask is the leave action's shape: it names no place and is cut off at the pact's last
/// epoch.
#[must_use]
pub fn is_whole_pact_ask(body: &AskBody, last_epoch: u64) -> bool {
    body.places.is_empty() && body.epoch_cutoff == last_epoch
}

/// The step of queuing `body` from `origin`: the leave action's nonce is its alone, so a hand-picked
/// ask under it refuses even in the leave ask's shape, and so does any ask under it not of that
/// shape (REVIEW L7-09 P2); a second ask under a nonce already queued refuses when hand-picked (it
/// takes a fresh nonce) and answers the queued one from the leave action.
///
/// # Errors
/// The rule that refuses.
pub fn queue_step(
    origin: AskOrigin,
    body: &AskBody,
    last_epoch: u64,
    nonce_is_leave_nonce: bool,
    already_queued: bool,
) -> Result<QueueStep, &'static str> {
    if nonce_is_leave_nonce && (origin == AskOrigin::HandPicked || !is_whole_pact_ask(body, last_epoch)) {
        return Err("this nonce is the leave action's whole-pact ask");
    }
    match (already_queued, origin) {
        (false, _) => Ok(QueueStep::Stage),
        (true, AskOrigin::HandPicked) => Err("an ask under this nonce is already queued"),
        (true, AskOrigin::LeaveAction) => Ok(QueueStep::AnswerQueued),
    }
}

/// The signed body of an ask to delete. An empty list of places asks about everything the pact
/// delivered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskBody {
    pub version: u8,
    pub pact: [u8; 32],
    pub asker_vault: [u8; 32],
    pub peer_vault: [u8; 32],
    pub places: Vec<String>,
    /// What was delivered up to this epoch of the pact; never a time.
    pub epoch_cutoff: u64,
    /// The asker's moment when it signed (a label, not an order).
    pub asked_at: u64,
    pub nonce: [u8; 16],
}

/// The signed body of a reply to an ask, named by the pact and the ask's nonce.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyBody {
    pub version: u8,
    pub pact: [u8; 32],
    pub asker_vault: [u8; 32],
    pub replier_vault: [u8; 32],
    pub nonce: [u8; 16],
    pub outcome: ReplyOutcome,
    pub replied_at: u64,
}

/// Whether an ask may be signed: only about a pact that ended (disconnected or dissolved), and only
/// up to its last epoch.
///
/// # Errors
/// The rule that refuses.
pub const fn check_ask_may_be_signed(pact_ended: bool, epoch_cutoff: u64, last_epoch: u64) -> Result<(), &'static str> {
    if !pact_ended {
        return Err("an ask to delete is signed only after the pact ended");
    }
    if epoch_cutoff > last_epoch {
        return Err("an ask covers no epoch after the pact's last");
    }
    Ok(())
}

/// Whether an arriving ask names the parties of the pact it came under: that pact, its peer as the
/// asker, and this vault as the one asked. Anything else is `Unauthenticated`.
#[must_use]
pub fn ask_names_the_pact(body: &AskBody, pact: &[u8; 32], peer_vault: &[u8; 32], this_vault: &[u8; 32]) -> bool {
    body.pact == *pact && body.asker_vault == *peer_vault && body.peer_vault == *this_vault
}

/// Whether an arriving reply names the parties of the pact: that pact, its peer as the replier and
/// this vault as the asker.
#[must_use]
pub fn reply_names_the_pact(body: &ReplyBody, pact: &[u8; 32], peer_vault: &[u8; 32], this_vault: &[u8; 32]) -> bool {
    body.pact == *pact && body.replier_vault == *peer_vault && body.asker_vault == *this_vault
}

/// The bytes a signature covers: the purpose's domain, then the body.
#[must_use]
pub fn signing_transcript(domain: &[u8], body: &[u8]) -> Vec<u8> {
    [domain, body].concat()
}

/// The canonical bytes of an ask's body. A zero id or nonce is refused.
///
/// # Errors
/// A zero id, a wrong version, or a body over [`BODY_MAX_BYTES`].
pub fn encode_ask(body: &AskBody) -> Result<Vec<u8>, &'static str> {
    if body.pact == [0; 32] || body.asker_vault == [0; 32] || body.peer_vault == [0; 32] || body.nonce == [0; 16] {
        return Err("an ask names no zero id or nonce");
    }
    encode_bounded(body)
}

/// The canonical bytes of a reply's body. A zero id or nonce is refused.
///
/// # Errors
/// A zero id, a wrong version, or a body over [`BODY_MAX_BYTES`].
pub fn encode_reply(body: &ReplyBody) -> Result<Vec<u8>, &'static str> {
    if body.pact == [0; 32] || body.asker_vault == [0; 32] || body.replier_vault == [0; 32] || body.nonce == [0; 16] {
        return Err("a reply names no zero id or nonce");
    }
    encode_bounded(body)
}

/// An ask's body read back: at most [`BODY_MAX_BYTES`], nothing after it, version 1, and the bytes
/// its canonical form gives (a body that encodes otherwise is refused).
///
/// # Errors
/// The rule the bytes break.
pub fn decode_ask(bytes: &[u8]) -> Result<AskBody, &'static str> {
    let body: AskBody = decode_bounded(bytes)?;
    if body.version != BODY_VERSION || encode_ask(&body)? != bytes {
        return Err("an ask's body is not in its canonical form");
    }
    Ok(body)
}

/// A reply's body read back, under the rules of [`decode_ask`].
///
/// # Errors
/// The rule the bytes break.
pub fn decode_reply(bytes: &[u8]) -> Result<ReplyBody, &'static str> {
    let body: ReplyBody = decode_bounded(bytes)?;
    if body.version != BODY_VERSION || encode_reply(&body)? != bytes {
        return Err("a reply's body is not in its canonical form");
    }
    Ok(body)
}

fn encode_bounded<T: Serialize>(body: &T) -> Result<Vec<u8>, &'static str> {
    let bytes = postcard::to_allocvec(body).map_err(|_| "a body does not encode")?;
    if bytes.len() > BODY_MAX_BYTES {
        return Err("a body is over 32,768 bytes");
    }
    Ok(bytes)
}

fn decode_bounded<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, &'static str> {
    if bytes.len() > BODY_MAX_BYTES {
        return Err("a body is over 32,768 bytes");
    }
    match postcard::take_from_bytes(bytes) {
        Ok((body, [])) => Ok(body),
        Ok(_) => Err("a body has bytes after its end"),
        Err(_) => Err("a body does not decode"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [DeliveryState; 7] = [
        DeliveryState::Queued,
        DeliveryState::Sent,
        DeliveryState::Delivered,
        DeliveryState::Acknowledged,
        DeliveryState::Declined,
        DeliveryState::Unreachable,
        DeliveryState::Unknown,
    ];

    #[test]
    fn an_answer_is_final_and_nothing_goes_back_to_queued() {
        for from in ALL {
            for to in ALL {
                let moved = from.advance(to);
                if matches!(from, DeliveryState::Acknowledged | DeliveryState::Declined) || to == DeliveryState::Queued {
                    assert_eq!(moved, None, "{from:?} -> {to:?}");
                }
                if moved.is_some() {
                    assert_eq!(moved, Some(to));
                }
            }
        }
        // A try's result lands only on `sent`; an answer lands on any open state.
        assert_eq!(DeliveryState::Queued.advance(DeliveryState::Delivered), None);
        assert_eq!(DeliveryState::Unreachable.advance(DeliveryState::Declined), Some(DeliveryState::Declined));
        assert_eq!(DeliveryState::Delivered.advance(DeliveryState::Sent), None);
    }

    #[test]
    fn seven_days_of_trying_then_unreachable() {
        let until = RETRY_UNTIL_S_DEFAULT;
        assert_eq!(state_after_try(PeerTry::Failed, until - 1, until), DeliveryState::Sent);
        assert_eq!(state_after_try(PeerTry::Failed, until, until), DeliveryState::Unreachable);
        assert_eq!(state_after_try(PeerTry::from_status(503), 0, until), DeliveryState::Sent);
        assert_eq!(state_after_try(PeerTry::from_status(429), 0, until), DeliveryState::Sent);
        assert_eq!(state_after_try(PeerTry::from_status(408), 0, until), DeliveryState::Sent);
        assert_eq!(state_after_try(PeerTry::from_status(403), 0, until), DeliveryState::Unknown);
        assert_eq!(state_after_try(PeerTry::from_status(204), until * 9, until), DeliveryState::Delivered);
    }

    #[test]
    fn decline_alone_replies_declined_and_delete_alone_keeps_nothing() {
        let all = [Choice::Delete, Choice::Redact, Choice::RestrictPendingReview, Choice::RetainUnderBasis, Choice::LegalHold, Choice::Decline];
        for choice in all {
            assert_eq!(choice.reply_outcome() == ReplyOutcome::Declined, choice == Choice::Decline);
            assert_eq!(choice.keeps_copies(), choice != Choice::Delete);
        }
    }

    #[test]
    fn the_shape_of_each_answer_is_checked() {
        let now = 1_000;
        let code = || Some("not_ours".to_owned());
        assert!(check_answer(&Answer::<u32>::bare(Choice::Delete, None, None), now).is_ok());
        assert!(check_answer(&Answer::<u32>::bare(Choice::Delete, code(), None), now).is_err());
        assert!(check_answer(&Answer::<u32>::bare(Choice::Decline, code(), Some(now + 1)), now).is_ok());
        assert!(check_answer(&Answer::<u32>::bare(Choice::Decline, code(), Some(now)), now).is_err());
        assert!(check_answer(&Answer::<u32>::bare(Choice::Decline, Some("Free text".into()), Some(now + 1)), now).is_err());
        assert!(check_answer(&Answer::<u32>::bare(Choice::Decline, Some("a".repeat(49)), Some(now + 1)), now).is_err());
        assert!(check_answer(&Answer::<u32>::bare(Choice::Decline, None, Some(now + 1)), now).is_err());
        let mut hold = Answer::bare(Choice::LegalHold, code(), Some(now + 1));
        assert!(check_answer(&hold, now).is_err(), "a hold names its records");
        hold.hold = vec![1, 2, 1];
        assert_eq!(check_answer(&hold, now), Err("a legal hold choice names each record once"));
        hold.hold = vec![1, 2];
        assert!(check_answer(&hold, now).is_ok());
        let mut declined = Answer::bare(Choice::Decline, code(), Some(now + 1));
        declined.delete = vec![1];
        assert_eq!(check_answer(&declined, now), Err("only a delete choice deletes records"));
        let mut restrict = Answer::<u32>::bare(Choice::RestrictPendingReview, code(), Some(now + 1));
        assert!(check_answer(&restrict, now).is_err());
        restrict.restrict = vec![3];
        assert!(check_answer(&restrict, now).is_ok());
        let mut redact = Answer::bare(Choice::Redact, code(), Some(now + 1));
        redact.redact = vec![FieldRedaction { record: 4, value_fields: vec![] }];
        assert!(check_answer(&redact, now).is_err());
        let mut retain = Answer::bare(Choice::RetainUnderBasis, code(), Some(now + 1));
        assert!(check_answer(&retain, now).is_err());
        retain.retention = Some(Retention { records: vec![5], basis_code: "contract".into(), retention_class: "seven_years".into() });
        assert!(check_answer(&retain, now).is_ok());
        let mut stray = Answer::<u32>::bare(Choice::Decline, code(), Some(now + 1));
        stray.retention = retain.retention.clone();
        assert_eq!(check_answer(&stray, now), Err("only a retain choice carries retention"));
    }

    #[test]
    fn fix_2925_a_delete_names_each_record_once_in_the_order_first_named() {
        assert_eq!(first_occurrences(&[3, 1, 3, 2, 1]), vec![3, 1, 2]);
    }

    #[test]
    fn the_standing_setting_answers_by_itself_only_when_it_says_so() {
        assert_eq!(ReplySetting::from_value("ask").standing_answer::<u32>(5), None);
        assert_eq!(ReplySetting::from_value("unreadable").standing_answer::<u32>(5), None);
        let declined = ReplySetting::Decline.standing_answer::<u32>(5).unwrap();
        assert!(check_answer(&declined, 5).is_ok());
        assert_eq!(declined.review_at, Some(5 + SETTING_DECLINE_REVIEW_S));
        let honour = ReplySetting::Honour.standing_answer::<u32>(5).unwrap();
        assert!(is_setting_honour(&honour));
        assert!(!is_setting_honour(&Answer::<u32>::bare(Choice::Delete, None, None)), "the Owner's own delete is not the Setting's");
    }

    fn ask() -> AskBody {
        AskBody { version: 1, pact: [1; 32], asker_vault: [2; 32], peer_vault: [3; 32], places: vec!["shared/a".into()], epoch_cutoff: 4, asked_at: 9, nonce: [5; 16] }
    }

    #[test]
    fn fix_5088_the_same_body_again_stays_filed_once_and_another_under_its_nonce_conflicts() {
        let filed = encode_ask(&ask()).unwrap();
        assert_eq!(file_arriving_ask(None, &filed), Arrival::Filed);
        assert_eq!(file_arriving_ask(Some(&filed), &filed), Arrival::AlreadyFiled);
        let other = encode_ask(&AskBody { epoch_cutoff: 3, ..ask() }).unwrap();
        assert_eq!(file_arriving_ask(Some(&filed), &other), Arrival::Conflict);
    }

    #[test]
    fn the_leave_actions_nonce_is_its_alone_and_a_second_ask_is_not_queued() {
        let whole = AskBody { places: vec![], epoch_cutoff: 4, ..ask() };
        assert_eq!(queue_step(AskOrigin::LeaveAction, &whole, 4, true, false), Ok(QueueStep::Stage));
        assert_eq!(queue_step(AskOrigin::LeaveAction, &whole, 4, true, true), Ok(QueueStep::AnswerQueued));
        assert!(queue_step(AskOrigin::HandPicked, &whole, 4, true, false).is_err(), "a hand-picked ask in the leave shape");
        assert!(queue_step(AskOrigin::LeaveAction, &ask(), 4, true, false).is_err(), "not the whole-pact shape");
        assert_eq!(queue_step(AskOrigin::HandPicked, &ask(), 4, false, false), Ok(QueueStep::Stage));
        assert!(queue_step(AskOrigin::HandPicked, &ask(), 4, false, true).is_err());
    }

    #[test]
    fn a_reply_lands_once_and_never_moves_an_answered_ask() {
        assert_eq!(land_reply(None, ReplyOutcome::Declined), (Arrival::Unauthenticated, None));
        assert_eq!(land_reply(Some(DeliveryState::Delivered), ReplyOutcome::Declined), (Arrival::Filed, Some(DeliveryState::Declined)));
        assert_eq!(land_reply(Some(DeliveryState::Declined), ReplyOutcome::Declined), (Arrival::AlreadyFiled, None));
        assert_eq!(land_reply(Some(DeliveryState::Declined), ReplyOutcome::Acknowledged), (Arrival::Conflict, None));
    }

    #[test]
    fn an_ask_is_signed_only_after_the_pact_ended_and_up_to_its_last_epoch() {
        assert!(check_ask_may_be_signed(false, 1, 5).is_err());
        assert!(check_ask_may_be_signed(true, 6, 5).is_err());
        assert!(check_ask_may_be_signed(true, 5, 5).is_ok());
        assert!(ask_names_the_pact(&ask(), &[1; 32], &[2; 32], &[3; 32]));
        assert!(!ask_names_the_pact(&ask(), &[1; 32], &[3; 32], &[3; 32]));
    }

    #[test]
    fn the_bodies_read_back_only_in_their_canonical_bounded_form() {
        let bytes = encode_ask(&ask()).unwrap();
        assert_eq!(decode_ask(&bytes), Ok(ask()));
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(decode_ask(&trailing).is_err());
        assert!(decode_ask(&vec![0; BODY_MAX_BYTES + 1]).is_err());
        assert!(encode_ask(&AskBody { nonce: [0; 16], ..ask() }).is_err());
        assert!(encode_ask(&AskBody { places: vec!["p".repeat(BODY_MAX_BYTES)], ..ask() }).is_err());
        assert!(decode_ask(&encode_bounded(&AskBody { version: 2, ..ask() }).unwrap()).is_err());
        let reply = ReplyBody { version: 1, pact: [1; 32], asker_vault: [2; 32], replier_vault: [3; 32], nonce: [5; 16], outcome: ReplyOutcome::Declined, replied_at: 7 };
        assert_eq!(decode_reply(&encode_reply(&reply).unwrap()), Ok(reply.clone()));
        assert!(reply_names_the_pact(&reply, &[1; 32], &[3; 32], &[2; 32]));
        assert_eq!(signing_transcript(REPLY_SIGNING_DOMAIN, b"x").len(), REPLY_SIGNING_DOMAIN.len() + 1);
    }
}
