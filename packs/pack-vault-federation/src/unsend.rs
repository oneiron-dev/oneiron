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
/// The most places one ask may name: a ceiling in code.
pub const ASK_PLACES_MAX: usize = 256;
/// Default initial delay (in seconds) before retrying a failed delivery try.
pub const RETRY_BASE_DELAY_S: u64 = 30;
/// Default maximum delay (in seconds) between retry tries.
pub const RETRY_MAX_DELAY_S: u64 = 6 * 60 * 60;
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
    /// Whether this leg's delivery tries have settled: no retry may start on or regress a leg in
    /// `Delivered`, `Acknowledged`, `Declined`, `Unreachable`, or `Unknown`.
    #[must_use]
    pub const fn is_settled(self) -> bool {
        matches!(
            self,
            Self::Delivered
                | Self::Acknowledged
                | Self::Declined
                | Self::Unreachable
                | Self::Unknown
        )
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

/// The answer's own shape, at the moment `now`: a delete carries no review date and carries no
/// reason code unless it is the standing Setting's honour ([`is_setting_honour`]);
/// every other choice has a reason code, a review date after `now` and deletes nothing; only a
/// legal hold holds, and it names each record once; only a redact selects fields, each selection
/// at least one; only a restrict restricts, and it names at least one copy; only a retain carries
/// a retention, which names records and two codes. The refusal says which rule.
///
/// # Errors
/// The rule the answer breaks, in plain words.
pub fn check_answer<R: Ord>(answer: &Answer<R>, now: u64) -> Result<(), &'static str> {
    if answer.choice == Choice::Delete {
        if answer.review_at.is_some() {
            return Err("a delete choice carries no review date");
        }
        if answer.reason_code.is_some() && !is_setting_honour(answer) {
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

/// A fencing lease for one in-flight delivery try of a leg.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TryLease {
    /// Monotonic fencing token identifying this try; a stale worker never matches a newer lease.
    pub token: u64,
    /// The moment (in seconds) when the lease was claimed.
    pub claimed_at_s: u64,
    /// The moment (in seconds) at or after which another worker may reclaim the leg.
    pub expires_at_s: u64,
}

/// Claims a fencing lease for one try on a leg, advancing `Queued | Sent` to `Sent`. Refuses if
/// the leg is already settled (`Delivered | Acknowledged | Declined | Unreachable | Unknown`), if
/// an unexpired lease is currently held, if `lease_ttl_s == 0`, or if the fencing token overflows.
///
/// # Errors
/// The rule that refuses the claim.
pub fn claim_try_lease(
    current: DeliveryState,
    active_lease: Option<TryLease>,
    last_token: u64,
    now_s: u64,
    lease_ttl_s: u64,
) -> Result<(DeliveryState, TryLease), &'static str> {
    if current.is_settled() {
        return Err("a settled delivery leg cannot be tried again");
    }
    if lease_ttl_s == 0 {
        return Err("a try lease needs a positive duration");
    }
    if active_lease.is_some_and(|held| now_s < held.expires_at_s) {
        return Err("a delivery leg already holds an active try lease");
    }
    let next_state = current
        .advance(DeliveryState::Sent)
        .ok_or("a delivery leg cannot start a try from this state")?;
    let floor = active_lease.map_or(last_token, |held| last_token.max(held.token));
    let token = floor
        .checked_add(1)
        .ok_or("try lease fencing token overflowed")?;
    let expires_at_s = now_s.saturating_add(lease_ttl_s);
    Ok((
        next_state,
        TryLease {
            token,
            claimed_at_s: now_s,
            expires_at_s,
        },
    ))
}

/// Settles an in-flight try under a fencing lease. Refuses to re-try or regress an already settled
/// leg (`Delivered | Acknowledged | Declined | Unreachable | Unknown`), a leg not in `Sent`, or a
/// try whose `lease` does not match `active_lease`.
///
/// # Errors
/// The rule that refuses settlement.
pub fn settle_try_fenced(
    current: DeliveryState,
    active_lease: Option<TryLease>,
    lease: TryLease,
    result: PeerTry,
    leg_age_s: u64,
    retry_until_s: u64,
) -> Result<DeliveryState, &'static str> {
    if current.is_settled() {
        return Err("a settled delivery leg cannot be settled again or regressed");
    }
    if current != DeliveryState::Sent {
        return Err("a try settles only a leg in the sent state");
    }
    if active_lease != Some(lease) {
        return Err("try lease does not match the active lease");
    }
    let next = state_after_try(result, leg_age_s, retry_until_s);
    current
        .advance(next)
        .ok_or("try settlement is not a valid delivery transition")
}

/// Deterministic jittered exponential retry delay (in seconds) for `attempt` and `seed`.
/// Doubles from `base_delay_s` up to `max_delay_s` and applies deterministic equal jitter in
/// `[cap / 2, cap]` (at least `1` when both bounds are positive), avoiding synchronized retries
/// while remaining reproducible across restarts.
#[must_use]
pub fn next_retry_delay_s(
    attempt: u32,
    seed: &[u8],
    base_delay_s: u64,
    max_delay_s: u64,
) -> u64 {
    if base_delay_s == 0 || max_delay_s == 0 {
        return 0;
    }
    let base = base_delay_s.min(max_delay_s);
    let shift = attempt.min(63);
    let ceiling = base.saturating_mul(1u64 << shift).min(max_delay_s);
    let low = (ceiling / 2).max(1);
    let span = ceiling - low;
    if span == 0 {
        return low;
    }
    let mix = deterministic_retry_mix(attempt, seed);
    low + (mix % (span + 1))
}

fn deterministic_retry_mix(attempt: u32, seed: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in attempt.to_le_bytes().into_iter().chain(seed.iter().copied()) {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^ (h >> 31)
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

fn check_ask_places(places: &[String]) -> Result<(), &'static str> {
    if places.len() > ASK_PLACES_MAX {
        return Err("an ask names more than 256 places");
    }
    if places.iter().any(String::is_empty) {
        return Err("an ask names no empty place");
    }
    if places.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err("an ask's places are strictly ascending and unique");
    }
    Ok(())
}

/// The canonical bytes of an ask's body. A zero id or nonce, an empty place, more than
/// [`ASK_PLACES_MAX`] places, or non-strictly-ascending places are refused.
///
/// # Errors
/// A zero id, invalid places, or a body over [`BODY_MAX_BYTES`].
pub fn encode_ask(body: &AskBody) -> Result<Vec<u8>, &'static str> {
    if body.pact == [0; 32] || body.asker_vault == [0; 32] || body.peer_vault == [0; 32] || body.nonce == [0; 16] {
        return Err("an ask names no zero id or nonce");
    }
    check_ask_places(&body.places)?;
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

/// An ask's body read back: at most [`BODY_MAX_BYTES`], nothing after it, version 1, canonical
/// bounded places, and its canonical wire bytes (a body that encodes otherwise is refused).
///
/// # Errors
/// The rule the bytes break.
pub fn decode_ask(bytes: &[u8]) -> Result<AskBody, &'static str> {
    let body: AskBody = decode_bounded(bytes)?;
    if body.version != BODY_VERSION {
        return Err("an ask's body is not in its canonical form");
    }
    check_ask_places(&body.places)?;
    if encode_ask(&body)? != bytes {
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

    #[test]
    fn unsend_standing_honour_passes_check_answer_and_lease_fences_settled_legs() {
        let now = 5_000;

        // 1. Live bug fix: standing honour passes check_answer; review_at on Delete fails;
        //    any other reason_code on Delete is rejected.
        let honour = ReplySetting::Honour.standing_answer::<u32>(now).expect("standing honour");
        assert!(is_setting_honour(&honour));
        assert_eq!(check_answer(&honour, now), Ok(()));

        let mut honour_with_review = honour.clone();
        honour_with_review.review_at = Some(now + 60);
        assert!(check_answer(&honour_with_review, now).is_err());

        let bare_delete = Answer::<u32>::bare(Choice::Delete, None, None);
        assert!(!is_setting_honour(&bare_delete));
        assert_eq!(check_answer(&bare_delete, now), Ok(()));
        assert!(
            check_answer(&Answer::<u32>::bare(Choice::Delete, None, Some(now + 60)), now).is_err()
        );
        assert!(
            check_answer(
                &Answer::<u32>::bare(Choice::Delete, Some("custom_reason".into()), None),
                now,
            )
            .is_err()
        );

        // 2. Canonical AskBody.places bounds and ordering in encode_ask / decode_ask.
        assert_eq!(ASK_PLACES_MAX, 256);
        assert_eq!(ASK_SIGNING_DOMAIN, b"oneiron/deletion/coop-request/v1");
        assert_eq!(REPLY_SIGNING_DOMAIN, b"oneiron/deletion/coop-reply/v1");
        assert_eq!(BODY_VERSION, 1);

        let exact_max_places: Vec<String> =
            (0..ASK_PLACES_MAX).map(|i| format!("p/{i:03}")).collect();
        let max_ask = AskBody { places: exact_max_places.clone(), ..ask() };
        let max_encoded = encode_ask(&max_ask).expect("256 sorted unique places encode");
        assert_eq!(decode_ask(&max_encoded), Ok(max_ask));
        assert_eq!(file_arriving_ask(Some(&max_encoded), &max_encoded), Arrival::AlreadyFiled);

        let mut too_many_places = exact_max_places;
        too_many_places.push("p/256".into());
        let too_many_ask = AskBody { places: too_many_places, ..ask() };
        assert!(encode_ask(&too_many_ask).is_err());
        assert!(decode_ask(&encode_bounded(&too_many_ask).unwrap()).is_err());

        let empty_place_ask = AskBody { places: vec![String::new()], ..ask() };
        assert!(encode_ask(&empty_place_ask).is_err());
        assert!(decode_ask(&encode_bounded(&empty_place_ask).unwrap()).is_err());

        let unsorted_ask = AskBody { places: vec!["shared/b".into(), "shared/a".into()], ..ask() };
        assert!(encode_ask(&unsorted_ask).is_err());
        assert!(decode_ask(&encode_bounded(&unsorted_ask).unwrap()).is_err());

        let dup_ask = AskBody { places: vec!["shared/a".into(), "shared/a".into()], ..ask() };
        assert!(encode_ask(&dup_ask).is_err());
        assert!(decode_ask(&encode_bounded(&dup_ask).unwrap()).is_err());

        let whole_pact_ask = AskBody { places: vec![], ..ask() };
        let whole_bytes =
            encode_ask(&whole_pact_ask).expect("whole-pact empty places list encodes");
        assert_eq!(decode_ask(&whole_bytes), Ok(whole_pact_ask));

        // 3. DeliveryState::is_settled and lease-fenced retry claim/settlement.
        assert!(!DeliveryState::Queued.is_settled());
        assert!(!DeliveryState::Sent.is_settled());
        let settled_states = [
            DeliveryState::Delivered,
            DeliveryState::Acknowledged,
            DeliveryState::Declined,
            DeliveryState::Unreachable,
            DeliveryState::Unknown,
        ];
        for state in settled_states {
            assert!(state.is_settled(), "{state:?} must be settled");
        }

        let (state1, lease1) = claim_try_lease(DeliveryState::Queued, None, 0, 100, 30).unwrap();
        assert_eq!(state1, DeliveryState::Sent);
        assert_eq!(lease1, TryLease { token: 1, claimed_at_s: 100, expires_at_s: 130 });

        // Active unexpired lease blocks concurrent claim; 0 TTL and token overflow are refused.
        assert!(claim_try_lease(state1, Some(lease1), lease1.token, 129, 30).is_err());
        assert!(claim_try_lease(DeliveryState::Queued, None, 0, 100, 0).is_err());
        assert!(claim_try_lease(DeliveryState::Queued, None, u64::MAX, 100, 30).is_err());

        // Expired lease may be reclaimed with a strictly higher fencing token.
        let (state2, lease2) =
            claim_try_lease(state1, Some(lease1), lease1.token, 130, 30).unwrap();
        assert_eq!(state2, DeliveryState::Sent);
        assert_eq!(lease2, TryLease { token: 2, claimed_at_s: 130, expires_at_s: 160 });

        // Stale lease1 and missing active lease are refused by settle_try_fenced.
        assert!(
            settle_try_fenced(
                state2,
                Some(lease2),
                lease1,
                PeerTry::Delivered,
                10,
                RETRY_UNTIL_S_DEFAULT,
            )
                .is_err()
        );
        assert!(
            settle_try_fenced(state2, None, lease2, PeerTry::Delivered, 10, RETRY_UNTIL_S_DEFAULT)
                .is_err()
        );
        assert!(
            settle_try_fenced(
                DeliveryState::Queued,
                Some(lease2),
                lease2,
                PeerTry::Delivered,
                10,
                RETRY_UNTIL_S_DEFAULT,
            )
            .is_err()
        );

        // Matching lease settles retryable failure -> Sent, expired budget -> Unreachable,
        // 4xx refusal -> Unknown, and 2xx -> Delivered.
        assert_eq!(
            settle_try_fenced(
                state2,
                Some(lease2),
                lease2,
                PeerTry::Failed,
                10,
                RETRY_UNTIL_S_DEFAULT,
            ),
            Ok(DeliveryState::Sent),
        );
        assert_eq!(
            settle_try_fenced(
                state2,
                Some(lease2),
                lease2,
                PeerTry::Failed,
                RETRY_UNTIL_S_DEFAULT,
                RETRY_UNTIL_S_DEFAULT,
            ),
            Ok(DeliveryState::Unreachable),
        );
        assert_eq!(
            settle_try_fenced(
                state2,
                Some(lease2),
                lease2,
                PeerTry::Refused(403),
                10,
                RETRY_UNTIL_S_DEFAULT,
            ),
            Ok(DeliveryState::Unknown),
        );
        let delivered =
            settle_try_fenced(
                state2,
                Some(lease2),
                lease2,
                PeerTry::Delivered,
                10,
                RETRY_UNTIL_S_DEFAULT,
            )
                .unwrap();
        assert_eq!(delivered, DeliveryState::Delivered);

        // No settled state may ever be re-leased or regressed by a late settlement.
        for settled in settled_states {
            assert!(claim_try_lease(settled, None, 2, 200, 30).is_err());
            for try_outcome in [PeerTry::Failed, PeerTry::Delivered, PeerTry::Refused(400)] {
                assert!(
                    settle_try_fenced(
                        settled,
                        Some(lease2),
                        lease2,
                        try_outcome,
                        1,
                        RETRY_UNTIL_S_DEFAULT,
                    )
                        .is_err(),
                    "{settled:?} must not settle/regress on {try_outcome:?}",
                );
            }
        }

        // 4. Deterministic jittered retry delay: reproducible, bounded, capped, and spread.
        let d0_a = next_retry_delay_s(0, b"nonce-a", RETRY_BASE_DELAY_S, RETRY_MAX_DELAY_S);
        let d0_a_again = next_retry_delay_s(0, b"nonce-a", RETRY_BASE_DELAY_S, RETRY_MAX_DELAY_S);
        assert_eq!(d0_a, d0_a_again);
        assert!((RETRY_BASE_DELAY_S / 2..=RETRY_BASE_DELAY_S).contains(&d0_a));

        let d_high =
            next_retry_delay_s(u32::MAX, b"nonce-a", RETRY_BASE_DELAY_S, RETRY_MAX_DELAY_S);
        assert!((RETRY_MAX_DELAY_S / 2..=RETRY_MAX_DELAY_S).contains(&d_high));
        assert_eq!(next_retry_delay_s(0, b"nonce-a", 0, RETRY_MAX_DELAY_S), 0);
        assert_eq!(next_retry_delay_s(0, b"nonce-a", RETRY_BASE_DELAY_S, 0), 0);
        assert!(next_retry_delay_s(u32::MAX, b"nonce-a", u64::MAX, u64::MAX) >= u64::MAX / 2);

        let distinct: std::collections::BTreeSet<u64> = (0u8..16)
            .map(|i| next_retry_delay_s(4, &[i; 16], RETRY_BASE_DELAY_S, RETRY_MAX_DELAY_S))
            .collect();
        assert!(distinct.len() > 1, "jitter should spread distinct seeds across the window");
    }
}
