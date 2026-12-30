//! Guarded placed-wake wire codec (`seat` tag, `Claim`/`Finish`, `GuardedWake`) and pure
//! place-slot admission rules for `talk.wake.read` and `talk.wake.take`.

use crate::forms::{self, WakeArgs, WakeClock, WakeFilter, WakeLine};
use crate::kinds;
use core_pack_api::FormWalker;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::place_key;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::de::{self, DeserializeOwned, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// Fixed four-byte ASCII wire tag following `postcard(WakeArgs)` on guarded wake calls.
pub const SEAT_TAG: &[u8; 4] = b"seat";

/// Fixed four-byte ASCII wire tag of a gated lane's filter: `postcard(WakeArgs) || b"gate" || postcard(WakeFilter)`,
/// then the `seat` tag and its action where the call is guarded. A call without a filter has no such bytes, so every
/// encoding made before the filter existed decodes as it did.
pub const GATE_TAG: &[u8; 4] = b"gate";

/// The filter's bytes, when the args carry one, for after `postcard(WakeArgs)`.
fn filter_bytes(args: &WakeArgs) -> Vec<u8> {
    args.filter.as_ref().map_or_else(Vec::new, |filter| {
        [
            GATE_TAG.as_slice(),
            &postcard::to_allocvec(filter).expect("a wake filter encodes"),
        ]
        .concat()
    })
}

/// The filter after the args' own bytes, and what follows it.
fn split_filter(tail: &[u8]) -> Result<(Option<WakeFilter>, &[u8]), &'static str> {
    let Some(after) = tail.strip_prefix(GATE_TAG) else {
        return Ok((None, tail));
    };
    let (filter, rest) = postcard::take_from_bytes::<WakeFilter>(after)
        .map_err(|_| "wake filter does not decode")?;
    if filter.admit.len() > forms::WAKE_ADMIT_MAX {
        return Err("wake filter admit list exceeds limit");
    }
    Ok((Some(filter), rest))
}

/// One hour in issuer recording-clock milliseconds (`ActContext.at`).
pub const HOUR_MS: u64 = 3_600_000;

/// The `talk.wake.placement` binding in force for one exact place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    pub room: Id,
    pub lead: Id,
    pub carrier: Id,
    pub workload: Id,
    pub authority: Id,
}

/// Correlation fields bound to one winning take (not a capability).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Win {
    pub order: Id,
    pub key: Id,
    pub machine: Id,
    pub generation: Id,
    pub session: Id,
}

/// Conditional claim action on a guarded `talk.wake.take`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    pub place: Place,
    pub prior: u64,
    pub token: String,
    pub entry: Option<String>,
    pub control: String,
    pub revision: Id,
    pub win: Win,
}

/// Issuer-verified outcome carried by `Finish`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    NotSent,
    Ended {
        started_ms: u64,
        ended_ms: u64,
        empty_tree: bool,
        complete: bool,
        turn: Option<Id>,
        repo: Option<String>,
    },
    Unknown,
}

/// Close/reconcile action on a guarded `talk.wake.take`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finish {
    pub win: Win,
    pub outcome: Outcome,
}

/// Tagged action on a guarded `talk.wake.take`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    Claim(Claim),
    Finish(Finish),
}

/// Reference to a recorded outcome kept in `talk.wake.slot` and returned on guarded answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutcomeRef {
    pub win: Win,
    pub outcome: Outcome,
    pub finished_at: Moment,
}

/// Output of a done guarded `talk.wake.read` or `talk.wake.take`.
/// Wire prefix order is fixed: `line`, `binding`, `revision`, `admitted`, `active`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GuardedWake {
    pub line: WakeLine,
    pub binding: Binding,
    pub revision: Id,
    pub admitted: bool,
    pub active: Option<Win>,
    pub last_complete: Option<OutcomeRef>,
    pub last_failure: Option<OutcomeRef>,
}

/// Walked input form for `talk.wake.args`: plain `WakeArgs` or guarded `seat` form.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum WakeInput {
    Plain(WakeArgs),
    SeatRead(WakeArgs),
    SeatTake { args: WakeArgs, action: Action },
}

/// Walked output form for `talk.wake.line`: plain `WakeLine` or `GuardedWake`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum WakeOutput {
    Plain(WakeLine),
    Guarded(GuardedWake),
}

/// Encode guarded `talk.wake.read` args: `postcard(WakeArgs) [|| b"gate" || postcard(WakeFilter)] || b"seat"`.
pub fn encode_read_args(args: &WakeArgs) -> Vec<u8> {
    [
        postcard::to_allocvec(args).expect("plain wake read args"),
        filter_bytes(args),
        SEAT_TAG.to_vec(),
    ]
    .concat()
}

/// Encode guarded `talk.wake.take` args: `postcard(WakeArgs) [|| filter] || b"seat" || postcard(Action)`.
pub fn encode_take_args(args: &WakeArgs, action: &Action) -> Vec<u8> {
    [
        postcard::to_allocvec(args).expect("plain wake take args"),
        filter_bytes(args),
        SEAT_TAG.to_vec(),
        postcard::to_allocvec(action).expect("plain wake take action"),
    ]
    .concat()
}

/// Encode plain (unguarded) wake args: `postcard(WakeArgs) [|| b"gate" || postcard(WakeFilter)]`.
pub fn encode_plain_args(args: &WakeArgs) -> Vec<u8> {
    [
        postcard::to_allocvec(args).expect("plain wake args"),
        filter_bytes(args),
    ]
    .concat()
}

/// Decode `talk.wake.read` args, refusing malformed, trailing, ambiguous or future tails.
pub fn decode_read_args(bytes: &[u8]) -> Result<WakeInput, &'static str> {
    let (mut args, tail) =
        postcard::take_from_bytes::<WakeArgs>(bytes).map_err(|_| "wake args do not decode")?;
    let (filter, tail) = split_filter(tail)?;
    args.filter = filter;
    if tail.is_empty() {
        return Ok(WakeInput::Plain(args));
    }
    if tail == SEAT_TAG {
        return Ok(WakeInput::SeatRead(args));
    }
    Err("unexpected or malformed wake read extension")
}

/// Decode `talk.wake.take` args, refusing malformed, trailing, ambiguous or future tails.
pub fn decode_take_args(bytes: &[u8]) -> Result<WakeInput, &'static str> {
    let (mut args, tail) =
        postcard::take_from_bytes::<WakeArgs>(bytes).map_err(|_| "wake args do not decode")?;
    let (filter, tail) = split_filter(tail)?;
    args.filter = filter;
    if tail.is_empty() {
        return Ok(WakeInput::Plain(args));
    }
    let Some(after_tag) = tail.strip_prefix(SEAT_TAG) else {
        return Err("unknown wake take extension tag");
    };
    if after_tag.is_empty() {
        return Err("guarded wake take requires an action");
    }
    let (action, rest) = postcard::take_from_bytes::<Action>(after_tag)
        .map_err(|_| "guarded wake take action does not decode")?;
    if !rest.is_empty() {
        return Err("trailing bytes after guarded wake take action");
    }
    Ok(WakeInput::SeatTake { args, action })
}

/// Walk every form of `pack-talk` once, substituting the extended wake input/output codecs.
pub fn walk_all<W: FormWalker>(w: &mut W) {
    struct SkipWake<'a, W>(&'a mut W);
    impl<W: FormWalker> FormWalker for SkipWake<'_, W> {
        fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
            if name != forms::names::WAKE_ARGS && name != forms::names::WAKE_LINE {
                self.0.form::<T>(name);
            }
        }
        fn bytes(&mut self, name: Name) {
            self.0.bytes(name);
        }
    }
    forms::walk(&mut SkipWake(w));
    w.form::<WakeInput>(forms::names::WAKE_ARGS);
    w.form::<WakeOutput>(forms::names::WAKE_LINE);
}

/// Row key of the single `talk.wake.slot` row for a whole-world place (`Place::whole_world(world)`).
pub fn slot_key(world: Id) -> RowKey {
    RowKey::new(
        kinds::WAKE_SLOT,
        [world.to_stored().as_slice(), b"/slot"].concat(),
    )
}

/// Row key of the single `talk.wake.slot` row of one exact place: [`slot_key`] for a whole world, and
/// for a place inside it that key and the place's own after it, so no two places share a slot.
pub fn slot_key_at(place: &Place) -> RowKey {
    let mut key = slot_key(place.world);
    if *place != Place::whole_world(place.world) {
        key.key.push(b'/');
        key.key.extend_from_slice(place_key(place).as_bytes());
    }
    key
}

/// True when `rev` is an immutable lowercase hex repository commit hash (40-hex SHA-1,
/// 64-hex SHA-256, or 66-hex Engine Id).
pub fn is_immutable_repo_rev(rev: &str) -> bool {
    matches!(rev.len(), 40 | 64 | 66) && rev.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The active unclosed win stored inside `talk.wake.slot`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveWin {
    pub win: Win,
    pub claimed_at: Moment,
    pub binding: Binding,
    pub revision: Id,
}

/// Stored body of a `talk.wake.slot` row: the place-level fence, K1 start accounting,
/// and last verified complete/failure outcome references.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SlotState {
    pub active: Option<ActiveWin>,
    pub confirmed_starts: Vec<u64>,
    pub last_confirmed_start: Option<u64>,
    pub last_complete: Option<OutcomeRef>,
    pub last_failure: Option<OutcomeRef>,
}

impl SlotState {
    /// True only while no win is unclosed and both `gap_s` and `per_hour` allow a start at `now_ms`.
    pub fn allows_start(&self, gap_s: u64, per_hour: u64, now_ms: u64) -> bool {
        if self.active.is_some() {
            return false;
        }
        let Some(gap_ms) = gap_s.checked_mul(1_000) else {
            return false;
        };
        if let Some(last) = self.last_confirmed_start
            && (now_ms < last || now_ms - last < gap_ms)
        {
            return false;
        }
        let recent = self
            .confirmed_starts
            .iter()
            .filter(|&&s| now_ms.saturating_sub(s) < HOUR_MS)
            .count() as u64;
        recent < per_hour
    }

    /// Current place admission status against the in-force `WakeClock` (None when paused/manual).
    pub fn admitted(&self, clock: Option<&WakeClock>, now_ms: u64) -> bool {
        clock.is_some_and(|c| self.allows_start(c.gap_s, c.per_hour, now_ms))
    }

    /// The place's one unclosed win, if any.
    pub fn active_win(&self) -> Option<Win> {
        self.active.as_ref().map(|a| a.win)
    }

    /// Reserve the slot and one provisional start debit on a winning `Claim`.
    pub fn record_win(&mut self, win: Win, claimed_at: Moment, binding: Binding, revision: Id) {
        self.confirmed_starts
            .retain(|&s| claimed_at.0.saturating_sub(s) < HOUR_MS);
        self.active = Some(ActiveWin {
            win,
            claimed_at,
            binding,
            revision,
        });
    }

    /// Close the matching win on `Outcome::NotSent`, removing the provisional debit
    /// while preserving `last_complete` and exposing the failure.
    pub fn finish_not_sent(&mut self, win: Win, at: Moment) {
        self.active = None;
        self.last_failure = Some(OutcomeRef {
            win,
            outcome: Outcome::NotSent,
            finished_at: at,
        });
    }

    /// Apply a validated `Outcome::Ended` for the matching active win.
    pub fn finish_ended(
        &mut self,
        win: Win,
        outcome: Outcome,
        started_ms: u64,
        empty_tree: bool,
        complete: bool,
        at: Moment,
    ) {
        let record = OutcomeRef {
            win,
            outcome,
            finished_at: at,
        };
        if !empty_tree {
            self.last_failure = Some(record);
            return;
        }
        self.active = None;
        self.confirmed_starts.push(started_ms);
        self.confirmed_starts
            .retain(|&s| at.0.saturating_sub(s) < HOUR_MS);
        self.last_confirmed_start = Some(
            self.last_confirmed_start
                .map_or(started_ms, |prev| prev.max(started_ms)),
        );
        if complete {
            self.last_complete = Some(record);
            self.last_failure = None;
        } else {
            self.last_failure = Some(record);
        }
    }

    /// Record `Outcome::Unknown` for the matching active win: closes nothing and keeps the debit.
    pub fn finish_unknown(&mut self, win: Win, at: Moment) {
        self.last_failure = Some(OutcomeRef {
            win,
            outcome: Outcome::Unknown,
            finished_at: at,
        });
    }
}

// --- Serde implementations for FormWalker (both postcard binary and JSON human-readable) ---

#[derive(Serialize)]
enum SeatJsonRef<'a> {
    Read,
    Claim(&'a Claim),
    Finish(&'a Finish),
}

#[derive(Deserialize)]
enum SeatJsonOwned {
    Read,
    Claim(Claim),
    Finish(Finish),
}

#[derive(Serialize)]
struct HumanWakeInputRef<'a> {
    room: Id,
    lead: Id,
    #[serde(skip_serializing_if = "Option::is_none")]
    page: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expect_entry: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    filter: Option<&'a WakeFilter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    seat: Option<SeatJsonRef<'a>>,
}

#[derive(Deserialize)]
struct HumanWakeInputOwned {
    room: Id,
    lead: Id,
    #[serde(default)]
    page: Option<u32>,
    #[serde(default)]
    expect_entry: Option<String>,
    #[serde(default)]
    filter: Option<WakeFilter>,
    #[serde(default)]
    seat: Option<SeatJsonOwned>,
}

impl Serialize for WakeInput {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if !s.is_human_readable() {
            let (args, seat, action) = match self {
                WakeInput::Plain(args) => (args, false, None),
                WakeInput::SeatRead(args) => (args, true, None),
                WakeInput::SeatTake { args, action } => (args, true, Some(action)),
            };
            return BinaryFrame { args, seat, action }.serialize(s);
        }
        let (args, seat) = match self {
            WakeInput::Plain(args) => (args, None),
            WakeInput::SeatRead(args) => (args, Some(SeatJsonRef::Read)),
            WakeInput::SeatTake {
                args,
                action: Action::Claim(c),
            } => (args, Some(SeatJsonRef::Claim(c))),
            WakeInput::SeatTake {
                args,
                action: Action::Finish(f),
            } => (args, Some(SeatJsonRef::Finish(f))),
        };
        HumanWakeInputRef {
            room: args.room,
            lead: args.lead,
            page: args.page,
            expect_entry: args.expect_entry.as_deref(),
            filter: args.filter.as_ref(),
            seat,
        }
        .serialize(s)
    }
}

/// The binary frame of a wake call, in order: the args, the filter (tag and form) when there is one, the seat tag
/// when the call is guarded, and its action. A postcard tuple has no length of its own: the bytes are the parts'.
struct BinaryFrame<'a> {
    args: &'a WakeArgs,
    seat: bool,
    action: Option<&'a Action>,
}

impl Serialize for BinaryFrame<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeTuple;
        let parts = 1
            + 2 * usize::from(self.args.filter.is_some())
            + usize::from(self.seat)
            + usize::from(self.action.is_some());
        let mut t = s.serialize_tuple(parts)?;
        t.serialize_element(self.args)?;
        if let Some(filter) = &self.args.filter {
            t.serialize_element(GATE_TAG)?;
            t.serialize_element(filter)?;
        }
        if self.seat {
            t.serialize_element(SEAT_TAG)?;
        }
        if let Some(action) = self.action {
            t.serialize_element(action)?;
        }
        t.end()
    }
}

/// The extensions after the args: an optional filter (`gate` and its form), then an optional seat tag.
struct TagProbe(Option<WakeFilter>, bool);
impl<'de> Deserialize<'de> for TagProbe {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Probe;
        impl<'de> Visitor<'de> for Probe {
            type Value = TagProbe;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("optional wake filter and fixed seat tag")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                // Postcard's hint is `None` once fewer bytes remain than parts are left to read: at the frame's end.
                if seq.size_hint().is_none() {
                    return Ok(TagProbe(None, false));
                }
                let tag: [u8; 4] = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::custom("truncated wake tag"))?;
                if tag == *SEAT_TAG {
                    return Ok(TagProbe(None, true));
                }
                if tag != *GATE_TAG {
                    return Err(de::Error::custom("unknown wake extension tag"));
                }
                let filter: WakeFilter = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::custom("truncated wake filter"))?;
                if filter.admit.len() > forms::WAKE_ADMIT_MAX {
                    return Err(de::Error::custom("wake filter admit list exceeds limit"));
                }
                if seq.size_hint().is_none() {
                    return Ok(TagProbe(Some(filter), false));
                }
                let seat: [u8; 4] = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::custom("truncated wake tag"))?;
                if seat != *SEAT_TAG {
                    return Err(de::Error::custom("unknown wake extension tag"));
                }
                Ok(TagProbe(Some(filter), true))
            }
        }
        d.deserialize_tuple(3, Probe)
    }
}

struct ActionProbe(Option<Action>);
impl<'de> Deserialize<'de> for ActionProbe {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Probe;
        impl<'de> Visitor<'de> for Probe {
            type Value = ActionProbe;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("optional guarded wake action")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                if seq.size_hint().is_none() {
                    return Ok(ActionProbe(None));
                }
                let action: Action = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::custom("truncated wake action"))?;
                Ok(ActionProbe(Some(action)))
            }
        }
        d.deserialize_tuple(1, Probe)
    }
}

struct ExpectEof;
impl<'de> Deserialize<'de> for ExpectEof {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Probe;
        impl<'de> Visitor<'de> for Probe {
            type Value = ExpectEof;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("end of wake frame")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Self::Value, A::Error> {
                if seq.size_hint().is_some() {
                    return Err(de::Error::custom("unexpected trailing bytes"));
                }
                Ok(ExpectEof)
            }
        }
        d.deserialize_tuple(1, Probe)
    }
}

impl<'de> Deserialize<'de> for WakeInput {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        if d.is_human_readable() {
            let h = HumanWakeInputOwned::deserialize(d)?;
            let args = WakeArgs {
                room: h.room,
                lead: h.lead,
                page: h.page,
                expect_entry: h.expect_entry,
                filter: match h.filter {
                    Some(f) if f.admit.len() > forms::WAKE_ADMIT_MAX => {
                        return Err(de::Error::custom("wake filter admit list exceeds limit"));
                    }
                    other => other,
                },
            };
            return Ok(match h.seat {
                None => WakeInput::Plain(args),
                Some(SeatJsonOwned::Read) => WakeInput::SeatRead(args),
                Some(SeatJsonOwned::Claim(c)) => WakeInput::SeatTake {
                    args,
                    action: Action::Claim(c),
                },
                Some(SeatJsonOwned::Finish(f)) => WakeInput::SeatTake {
                    args,
                    action: Action::Finish(f),
                },
            });
        }
        let (mut args, TagProbe(filter, has_tag), ActionProbe(action), ExpectEof) =
            <(WakeArgs, TagProbe, ActionProbe, ExpectEof)>::deserialize(d)?;
        args.filter = filter;
        match (has_tag, action) {
            (false, None) => Ok(WakeInput::Plain(args)),
            (true, None) => Ok(WakeInput::SeatRead(args)),
            (true, Some(action)) => Ok(WakeInput::SeatTake { args, action }),
            (false, Some(_)) => Err(de::Error::custom("wake action without seat tag")),
        }
    }
}

#[derive(Deserialize)]
struct GuardedTail {
    binding: Binding,
    revision: Id,
    admitted: bool,
    active: Option<Win>,
    last_complete: Option<OutcomeRef>,
    last_failure: Option<OutcomeRef>,
}

impl GuardedTail {
    fn with_line(self, line: WakeLine) -> GuardedWake {
        GuardedWake {
            line,
            binding: self.binding,
            revision: self.revision,
            admitted: self.admitted,
            active: self.active,
            last_complete: self.last_complete,
            last_failure: self.last_failure,
        }
    }
}

// A pre-turns guarded answer has no delimiter between pings and the binding. Decode
// a whole frame so we can retry that exact shape, never a partial field or suffix.
struct WakeFrame;
impl<'de> Visitor<'de> for WakeFrame {
    type Value = WakeOutput;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a plain or guarded wake answer")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut bytes = Vec::new();
        while let Ok(Some(byte)) = seq.next_element::<u8>() {
            bytes.push(byte);
        }
        if let Ok((line, rest)) = postcard::take_from_bytes::<WakeLine>(&bytes) {
            if rest.is_empty() {
                return Ok(WakeOutput::Plain(line));
            }
            if let Ok((tail, [])) = postcard::take_from_bytes::<GuardedTail>(rest) {
                return Ok(WakeOutput::Guarded(tail.with_line(line)));
            }
        }
        let Ok(((line, taken, rows, takes, clock, watch_ids, entry, pings, tail), [])) =
            postcard::take_from_bytes::<(_, _, _, _, _, _, _, _, GuardedTail)>(&bytes)
        else {
            return Err(de::Error::custom("invalid wake answer"));
        };
        Ok(WakeOutput::Guarded(tail.with_line(WakeLine {
            line,
            taken,
            rows,
            takes,
            clock,
            watch_ids,
            entry,
            pings,
            turns: Vec::new(),
            stop_turn: None,
        })))
    }
}

impl<'de> Deserialize<'de> for GuardedWake {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        if d.is_human_readable() {
            #[derive(Deserialize)]
            struct Nested {
                line: WakeLine,
                #[serde(flatten)]
                tail: GuardedTail,
            }
            let fields = Nested::deserialize(d)?;
            return Ok(fields.tail.with_line(fields.line));
        }
        match WakeOutput::deserialize(d)? {
            WakeOutput::Guarded(guarded) => Ok(guarded),
            WakeOutput::Plain(_) => Err(de::Error::custom("missing guarded wake answer tail")),
        }
    }
}

struct HumanGuardedOutputRef<'a> {
    line: &'a WakeLine,
    binding: &'a Binding,
    revision: Id,
    admitted: bool,
    active: Option<Win>,
    last_complete: &'a Option<OutcomeRef>,
    last_failure: &'a Option<OutcomeRef>,
}

impl Serialize for HumanGuardedOutputRef<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut out = s.serialize_struct("HumanGuardedOutputRef", 16)?;
        out.serialize_field("line", &self.line.line)?;
        out.serialize_field("taken", &self.line.taken)?;
        out.serialize_field("rows", &self.line.rows)?;
        out.serialize_field("takes", &self.line.takes)?;
        out.serialize_field("clock", &self.line.clock)?;
        out.serialize_field("watch_ids", &self.line.watch_ids)?;
        out.serialize_field("entry", &self.line.entry)?;
        out.serialize_field("pings", &self.line.pings)?;
        out.serialize_field("turns", &self.line.turns)?;
        out.serialize_field("stop_turn", &self.line.stop_turn)?;
        out.serialize_field("binding", self.binding)?;
        out.serialize_field("revision", &self.revision)?;
        out.serialize_field("admitted", &self.admitted)?;
        out.serialize_field("active", &self.active)?;
        out.serialize_field("last_complete", self.last_complete)?;
        out.serialize_field("last_failure", self.last_failure)?;
        out.end()
    }
}

#[derive(Deserialize)]
struct HumanWakeOutputOwned {
    line: String,
    taken: bool,
    rows: u64,
    takes: u64,
    #[serde(default)]
    clock: Option<WakeClock>,
    #[serde(default)]
    watch_ids: Vec<Id>,
    #[serde(default)]
    entry: Option<String>,
    #[serde(default)]
    pings: Vec<forms::WakePing>,
    #[serde(default)]
    turns: Vec<forms::WakeTurn>,
    #[serde(default)]
    stop_turn: Option<Id>,
    #[serde(default)]
    binding: Option<Binding>,
    #[serde(default)]
    revision: Option<Id>,
    #[serde(default)]
    admitted: Option<bool>,
    #[serde(default)]
    active: Option<Win>,
    #[serde(default)]
    last_complete: Option<OutcomeRef>,
    #[serde(default)]
    last_failure: Option<OutcomeRef>,
}

impl Serialize for WakeOutput {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if !s.is_human_readable() {
            return match self {
                WakeOutput::Plain(line) => line.serialize(s),
                WakeOutput::Guarded(g) => g.serialize(s),
            };
        }
        match self {
            WakeOutput::Plain(line) => line.serialize(s),
            WakeOutput::Guarded(g) => HumanGuardedOutputRef {
                line: &g.line,
                binding: &g.binding,
                revision: g.revision,
                admitted: g.admitted,
                active: g.active,
                last_complete: &g.last_complete,
                last_failure: &g.last_failure,
            }
            .serialize(s),
        }
    }
}

impl<'de> Deserialize<'de> for WakeOutput {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        if d.is_human_readable() {
            let h = HumanWakeOutputOwned::deserialize(d)?;
            let line = WakeLine {
                line: h.line,
                taken: h.taken,
                rows: h.rows,
                takes: h.takes,
                clock: h.clock,
                watch_ids: h.watch_ids,
                entry: h.entry,
                pings: h.pings,
                turns: h.turns,
                stop_turn: h.stop_turn,
            };
            return match (h.binding, h.revision, h.admitted) {
                (None, None, None)
                    if h.active.is_none()
                        && h.last_complete.is_none()
                        && h.last_failure.is_none() =>
                {
                    Ok(WakeOutput::Plain(line))
                }
                (Some(binding), Some(revision), Some(admitted)) => {
                    Ok(WakeOutput::Guarded(GuardedWake {
                        line,
                        binding,
                        revision,
                        admitted,
                        active: h.active,
                        last_complete: h.last_complete,
                        last_failure: h.last_failure,
                    }))
                }
                _ => Err(de::Error::custom("incomplete guarded wake fields")),
            };
        }
        d.deserialize_tuple(usize::MAX, WakeFrame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::rows::scope::Axis;
    use proptest::prelude::*;

    const P: Purpose = Purpose::new("talk.placed_test");

    fn tid(n: u64) -> Id {
        Id::of(P, &[&n.to_be_bytes()])
    }

    /// Every exact place of two worlds with two ids on each axis: no two share a slot, and a whole
    /// world's is the one it had before a place inside it could have one.
    #[test]
    fn each_exact_place_has_a_slot_of_its_own() {
        let mut slots = std::collections::BTreeSet::new();
        for n in 0..54 {
            let axis = |step: u64| match n / step % 3 {
                0 => Axis::Whole,
                one => Axis::One(tid(one)),
            };
            let place = Place {
                world: tid(n % 2),
                facet: axis(2),
                relationship: axis(6),
                project: axis(18),
            };
            assert!(slots.insert(slot_key_at(&place)), "{place:?}");
        }
        let world = tid(0);
        assert_eq!(slot_key_at(&Place::whole_world(world)), slot_key(world));
    }

    fn sample_win(n: u64) -> Win {
        Win {
            order: tid(n + 1),
            key: tid(n + 2),
            machine: tid(n + 3),
            generation: tid(n + 4),
            session: tid(n + 5),
        }
    }

    fn sample_binding(n: u64) -> Binding {
        Binding {
            room: tid(n + 10),
            lead: tid(n + 11),
            carrier: tid(n + 12),
            workload: tid(n + 13),
            authority: tid(n + 14),
        }
    }

    fn sample_args(page: Option<u32>) -> WakeArgs {
        WakeArgs {
            room: tid(1),
            lead: tid(2),
            page,
            expect_entry: None,
            filter: None,
        }
    }

    fn sample_claim() -> Claim {
        Claim {
            place: Place::whole_world(tid(3)),
            prior: 7,
            token: tid(4).to_hex(),
            entry: None,
            control: tid(5).to_hex(),
            revision: tid(6),
            win: sample_win(100),
        }
    }

    #[test]
    fn wire_layout_matches_exact_seat_tag_and_field_order() {
        let args = sample_args(Some(64));
        let action = Action::Claim(sample_claim());
        let mut expected_take = postcard::to_allocvec(&args).unwrap();
        expected_take.extend_from_slice(b"seat");
        expected_take.extend_from_slice(&postcard::to_allocvec(&action).unwrap());

        assert_eq!(encode_take_args(&args, &action), expected_take);
        assert_eq!(
            postcard::to_allocvec(&WakeInput::SeatTake {
                args: args.clone(),
                action: action.clone()
            })
            .unwrap(),
            expected_take
        );
        assert_eq!(
            decode_take_args(&expected_take).unwrap(),
            WakeInput::SeatTake {
                args: args.clone(),
                action: action.clone()
            }
        );
        assert_eq!(
            postcard::from_bytes::<WakeInput>(&expected_take).unwrap(),
            WakeInput::SeatTake {
                args: args.clone(),
                action
            }
        );

        let mut expected_read = postcard::to_allocvec(&args).unwrap();
        expected_read.extend_from_slice(b"seat");
        assert_eq!(encode_read_args(&args), expected_read);
        assert_eq!(
            decode_read_args(&expected_read).unwrap(),
            WakeInput::SeatRead(args.clone())
        );
        assert_eq!(
            postcard::from_bytes::<WakeInput>(&expected_read).unwrap(),
            WakeInput::SeatRead(args.clone())
        );

        // Cross-verb misuse and trailing/malformed/future tails are refused.
        assert!(decode_read_args(&expected_take).is_err());
        assert!(decode_take_args(&expected_read).is_err());
        let mut trailing = expected_take.clone();
        trailing.push(0);
        assert!(decode_take_args(&trailing).is_err());
        assert!(postcard::from_bytes::<WakeInput>(&trailing).is_err());
        let mut bad_tag = postcard::to_allocvec(&args).unwrap();
        bad_tag.extend_from_slice(b"next");
        assert!(decode_read_args(&bad_tag).is_err());
        assert!(decode_take_args(&bad_tag).is_err());
        assert!(postcard::from_bytes::<WakeInput>(&bad_tag).is_err());
        let mut short_tag = postcard::to_allocvec(&args).unwrap();
        short_tag.extend_from_slice(b"sea");
        assert!(decode_read_args(&short_tag).is_err());
        assert!(decode_take_args(&short_tag).is_err());
        assert!(postcard::from_bytes::<WakeInput>(&short_tag).is_err());
    }

    #[test]
    fn guarded_output_wire_prefix_and_json_roundtrip() {
        let plain = WakeLine {
            line: "due now: an answer in the room".into(),
            taken: false,
            rows: 3,
            takes: 2,
            clock: Some(WakeClock {
                gap_s: 60,
                per_hour: 5,
                deadline_s: 300,
                stop_revision: tid(9).to_hex(),
                due_token: Some(tid(10).to_hex()),
            }),
            watch_ids: vec![],
            entry: None,
            pings: vec![],
            turns: vec![],
            stop_turn: None,
        };
        let plain_bytes = postcard::to_allocvec(&WakeOutput::Plain(plain.clone())).unwrap();
        assert_eq!(plain_bytes, postcard::to_allocvec(&plain).unwrap());
        assert_eq!(
            postcard::from_bytes::<WakeOutput>(&plain_bytes).unwrap(),
            WakeOutput::Plain(plain.clone())
        );

        let guarded = GuardedWake {
            line: plain,
            binding: sample_binding(1),
            revision: tid(77),
            admitted: true,
            active: Some(sample_win(200)),
            last_complete: None,
            last_failure: None,
        };
        let guarded_bytes = postcard::to_allocvec(&WakeOutput::Guarded(guarded.clone())).unwrap();
        let expected_prefix = postcard::to_allocvec(&(
            &guarded.line,
            &guarded.binding,
            guarded.revision,
            guarded.admitted,
            guarded.active,
        ))
        .unwrap();
        assert!(guarded_bytes.starts_with(&expected_prefix));
        assert_eq!(
            postcard::from_bytes::<WakeOutput>(&guarded_bytes).unwrap(),
            WakeOutput::Guarded(guarded.clone())
        );

        let mut bad_tail = guarded_bytes.clone();
        bad_tail.push(1);
        assert!(postcard::from_bytes::<WakeOutput>(&bad_tail).is_err());

        // JSON round-trip for both Plain and Guarded outputs and inputs.
        let json = serde_json::to_value(&WakeOutput::Guarded(guarded.clone())).unwrap();
        let back: WakeOutput = serde_json::from_value(json).unwrap();
        assert_eq!(back, WakeOutput::Guarded(guarded));

        let plain_in = WakeInput::Plain(sample_args(Some(64)));
        let plain_json = serde_json::to_value(&plain_in).unwrap();
        assert_eq!(
            serde_json::from_value::<WakeInput>(plain_json).unwrap(),
            plain_in
        );
        let take_in = WakeInput::SeatTake {
            args: sample_args(None),
            action: Action::Finish(Finish {
                win: sample_win(1),
                outcome: Outcome::Unknown,
            }),
        };
        let take_json = serde_json::to_value(&take_in).unwrap();
        assert_eq!(
            serde_json::from_value::<WakeInput>(take_json).unwrap(),
            take_in
        );
    }

    proptest! {
        #[test]
        fn gap_and_hour_cap_hold_exactly_at_millisecond_boundaries(
            t0 in 1_000u64..10_000_000,
            gap_s in 1u64..600,
            per_hour in 1u64..6,
        ) {
            let gap_ms = gap_s * 1_000;
            let mut slot = SlotState::default();
            let b = sample_binding(1);
            for i in 0..per_hour {
                let start = t0 + i * gap_ms;
                prop_assert!(slot.allows_start(gap_s, per_hour, start));
                let win = sample_win(i * 10);
                slot.record_win(win, Moment(start), b, tid(i + 1));
                slot.finish_ended(
                    win,
                    Outcome::Ended {
                        started_ms: start,
                        ended_ms: start,
                        empty_tree: true,
                        complete: true,
                        turn: None,
                        repo: None,
                    },
                    start,
                    true,
                    true,
                    Moment(start),
                );
                {
                    prop_assert!(!slot.allows_start(gap_s, per_hour, start + gap_ms - 1));
                }
            }
            let after_last_gap = t0 + per_hour * gap_ms;
            {
                // Gap elapsed, but per_hour cap blocks until first start ages out of 3,600,000 ms.
                prop_assert!(!slot.allows_start(gap_s, per_hour, after_last_gap));
                prop_assert!(!slot.allows_start(gap_s, per_hour, t0 + HOUR_MS - 1));
            }
            let when_first_expires = (t0 + HOUR_MS).max(after_last_gap);
            prop_assert!(slot.allows_start(gap_s, per_hour, when_first_expires));
        }
    }

    #[test]
    fn guarded_output_json_preserves_pings() {
        let ping = forms::WakePing {
            turn: tid(41),
            author: tid(42),
            owner: true,
            at: core_pack_api::rows::scope::Moment(1_700_000_000_000),
        };
        let guarded = GuardedWake {
            line: WakeLine {
                line: "quiet".into(),
                taken: false,
                rows: 1,
                takes: 0,
                clock: None,
                watch_ids: vec![],
                entry: None,
                pings: vec![ping],
                turns: vec![],
                stop_turn: None,
            },
            binding: sample_binding(1),
            revision: tid(77),
            admitted: true,
            active: None,
            last_complete: None,
            last_failure: None,
        };
        let json = serde_json::to_value(&WakeOutput::Guarded(guarded.clone())).unwrap();
        let back: WakeOutput = serde_json::from_value(json).unwrap();
        assert_eq!(back, WakeOutput::Guarded(guarded));
    }
}
