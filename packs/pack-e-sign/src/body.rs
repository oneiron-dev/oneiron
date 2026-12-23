//! The compiled body of the e-sign pack: the request's rows, the ceremony of a person of the vault and the seal
//! work through the port. The state of a request is read from its events, every time: the request's own row holds
//! ids, states and moments for a list and for those who hear it, and decides nothing.
use crate::declaration::{REMIND_STEPS_DAYS, SEAL_RETRY_MS, declaration};
use crate::event_chain::{check_event_chain, common_part, fold_event_rows, forked, next_event_row};
use crate::forms::*;
use crate::request_fold::EsignState;
use crate::request_forms::*;
use crate::seal_port::*;
use crate::signing_ceremony::{
    LinkStanding, SigningAction, SigningCaller, SigningMoment, SigningStep, plan_signing_action,
};
use crate::{PACK, keys, kinds, port, purposes, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::powers::{DELETE, DELETE_OWN};
use core_pack_api::decls::grant::{GrantBasis, HolderKind};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    NewRecord, RecordBody, RecordId, Source, WriteContext, Writer, WriterClass, record_key,
};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{
    Batch, BlobHash, ByteRange, Draft, Expected, KindDecl, RowKey, View,
};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    InnerCall, NextMove, Pin, PortAnswer, PortCall, WorkTry, armed_about, read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};

/// The most bytes of one staged part of what a row keeps: the core's bound on one staging as it ships (64 MiB).
/// A vault that sets that bound lower hears the core's own refusal, which names its Setting. The sum has no bound
/// of this pack's: an item and a sealed copy of any length are kept whole, part by part.
pub const PART_BYTES: usize = 64 << 20;

/// Stages the bytes a row keeps: in one staging while they fit one part, else part by part. Answers the hash of
/// the whole and the hash of each part (none where the whole is the one part).
fn stage_kept(core: &dyn CoreCalls, bytes: &[u8]) -> Result<([u8; 32], Vec<[u8; 32]>), Refusal> {
    if bytes.len() <= PART_BYTES {
        return Ok((core.stage_blob(bytes)?.0, Vec::new()));
    }
    let parts = bytes
        .chunks(PART_BYTES)
        .map(|part| Ok(core.stage_blob(part)?.0))
        .collect::<Result<Vec<_>, Refusal>>()?;
    Ok((BlobHash::of(bytes).0, parts))
}

/// `batch` with every staged part of the bytes bound to the row at `key`, which the same batch puts.
fn bind_kept(batch: Batch, key: &RowKey, hash: [u8; 32], parts: &[[u8; 32]]) -> Batch {
    let whole = [hash];
    let staged = if parts.is_empty() { &whole[..] } else { parts };
    staged.iter().fold(batch, |batch, part| {
        batch.use_blob(key.clone(), BlobHash(*part))
    })
}

/// A stretch of the bytes the row at `key` keeps, read across its parts. A stretch that ends past the end is the
/// core's to refuse: the last part is asked for what is left of it.
fn read_kept(
    core: &dyn CoreCalls,
    view: &dyn View,
    key: &RowKey,
    hash: [u8; 32],
    parts: &[[u8; 32]],
    range: ByteRange,
) -> Result<Vec<u8>, Refusal> {
    if parts.is_empty() {
        return core.read_blob(view, key, &BlobHash(hash), range);
    }
    let (part, last) = (PART_BYTES as u64, parts.len() - 1);
    let (mut bytes, mut at, end) = (Vec::new(), range.from, range.from.saturating_add(range.len));
    for (number, hash) in parts.iter().enumerate() {
        let starts = number as u64 * part;
        let ends = if number == last {
            u64::MAX
        } else {
            starts + part
        };
        if at < ends && at < end {
            let len = end.min(ends) - at;
            bytes.extend(core.read_blob(
                view,
                key,
                &BlobHash(*hash),
                ByteRange {
                    from: at - starts,
                    len,
                },
            )?);
            at += len;
        }
    }
    Ok(bytes)
}

pub struct EsignBody {
    declaration: Declaration,
    pin: Pin,
}

impl Default for EsignBody {
    fn default() -> EsignBody {
        EsignBody::new()
    }
}

fn refusal(word: Name, text: impl Into<String>) -> Refusal {
    Refusal::new(word, text.into())
}

/// One word and one text for a request that does not stand and for one the caller may not see.
fn no_such_request() -> Refusal {
    refusal(
        words::NO_SUCH_REQUEST,
        "no request with that id at this place",
    )
}

fn owners_direct_act() -> Refusal {
    refusal(
        words::OWNERS_DIRECT_ACT,
        format!("{} is the Owner's own direct act", verbs::RESEAL),
    )
}

/// Actual authority recorded on a direct `esign.reseal` event: carries the actor and exact Grant
/// basis (Owner, Role, Explicit, LegacyOpening, or Once spend), never fabricating a fake Owner.
fn reseal_authority_record(
    cx: &ActContext,
    core: &dyn CoreCalls,
) -> Result<(String, String), Refusal> {
    if core.called_by_a_body() {
        return Err(owners_direct_act());
    }
    match core.grant_basis() {
        GrantBasis::Owner { .. } => Ok((cx.actor.id.to_hex(), format!("act:{}", cx.act.to_hex()))),
        GrantBasis::Role {
            role,
            membership_grant,
            ..
        } => Ok((
            cx.actor.id.to_hex(),
            format!(
                "role:{role}:grant:{}:act:{}",
                membership_grant.0.to_hex(),
                cx.act.to_hex()
            ),
        )),
        GrantBasis::Explicit { grant, giver } => Ok((
            giver.map_or(cx.actor.id, |g| g.0).to_hex(),
            format!("grant:{}:act:{}", grant.0.to_hex(), cx.act.to_hex()),
        )),
        GrantBasis::LegacyOpening { grant, giver } => Ok((
            giver.map_or(cx.actor.id, |g| g.0).to_hex(),
            format!("legacy_grant:{}:act:{}", grant.0.to_hex(), cx.act.to_hex()),
        )),
        GrantBasis::Once { ask } => Ok((
            cx.actor.id.to_hex(),
            format!("once:{}:act:{}", ask.to_hex(), cx.act.to_hex()),
        )),
        GrantBasis::None => Err(owners_direct_act()),
    }
}

fn not_a_direct_act() -> Refusal {
    refusal(
        words::NOT_A_DIRECT_ACT,
        "a saved value, an image, a review, a completion and a decline are the signer's own call, not another pack's",
    )
}

fn unreadable(what: &str) -> Refusal {
    refusal(
        words::UNREADABLE,
        format!("{what} does not read as its form"),
    )
}

fn invalid(refused: Refused) -> Refusal {
    refusal(words::REQUEST_INVALID, refused.0)
}

/// A refusal of a call of the port: a pack that is not installed, is off or does not fill it is "no sealer here".
fn no_sealer(refused: Refusal) -> Refusal {
    match refused.word.as_str() {
        "pack.route_halted" | "gate.not_a_filler" => refusal(
            words::NO_SEALER_HERE,
            format!(
                "the pack the Setting {} names does not fill the port here",
                keys::SEALER
            ),
        ),
        _ => refused,
    }
}

fn decode<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| unreadable(what))
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

/// The moment of the act in seconds: the unit of a request's windows.
fn seconds(cx: &ActContext) -> u64 {
    cx.at.0 / 1_000
}

/// The day of a moment as `YYYY-MM-DD` (what a date field holds), by the civil calendar, no zone.
pub fn day_text(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64 + 719_468;
    let (era, day_of_era) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The hash an event's row is named by in the row after it: the core's one hashing place, under a purpose of its own.
pub fn event_hash(row: &EsignEventRow) -> [u8; 32] {
    *Id::of(purposes::EVENT_HASH, &[&encode(row)]).as_bytes()
}

/// The hash a review names the values shown by: one recipient's current values by field id, in the order of the
/// ids (postcard of the map), under a purpose of its own. The signer's side makes it from what `esign.read` gave.
pub fn values_hash(values: &BTreeMap<String, FieldValue>) -> [u8; 32] {
    *Id::of(purposes::REVIEW_VALUES, &[&encode(values)]).as_bytes()
}

/// A key under a request: the request's stored id, then a part that begins with `/`. Such a row goes with its request.
fn under(kind: Name, request: Id, part: &[u8], number: &[u8]) -> RowKey {
    RowKey::new(
        kind,
        [request.to_stored().as_slice(), part, number].concat(),
    )
}

/// The field of an event's record that holds the event as it was written (JSON of [`EsignEventRow`]).
pub const EVENT_FIELD: &str = "event";

/// The key of one event's place in its request's chain: the request, then the event's sequence AND its own hash.
/// Two machines that each append at the same place write two keys, and both events stand.
fn event_ref_key(request: Id, sequence: u64, hash: &[u8; 32]) -> RowKey {
    under(
        kinds::EVENT_REF,
        request,
        b"/event/",
        &[sequence.to_be_bytes().as_slice(), hash].concat(),
    )
}

/// Who writes an event's record: the proved class of a person's own direct act. A call another body made while it
/// ran (its input is that body's choice, whoever the proved actor is), an act with no proved writer, and an act of
/// the pack's own or of a machine write as an agent (the door writes the proved actor's id, and no body can raise
/// a class to a person's).
fn event_writer(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    let class = match cx.actor.kind {
        HolderKind::Person if !core.called_by_a_body() => core
            .memory()
            .writer()
            .map_or(WriterClass::Agent, |proved| proved.class),
        _ => WriterClass::Agent,
    };
    WriteContext {
        writer: Writer {
            id: cx.actor.id,
            class,
        },
        at: cx.at,
    }
}

/// Whether the request's first event's record (it stands at the request's own id) is given by this act's view:
/// the one rule by which a request stands for a read, a list and a write. A discarded draft's is deleted.
fn root_stands(view: &dyn View, core: &dyn CoreCalls, request: Id) -> bool {
    core.memory()
        .read_row(view, &record_key(RecordId(request)))
        .is_some()
}

fn item_key(request: Id, item: u32) -> RowKey {
    under(kinds::ITEM, request, b"/item/", &item.to_be_bytes())
}

/// The sealed copies of one item, oldest first: under the request, the item, then the sequence of the sealing event.
fn sealed_prefix(request: Id, item: u32) -> Vec<u8> {
    [
        request.to_stored().as_slice(),
        b"/sealed/",
        &item.to_be_bytes(),
        b"/",
    ]
    .concat()
}

fn sealed_key(request: Id, item: u32, event: u64) -> RowKey {
    RowKey::new(
        kinds::SEALED,
        [
            sealed_prefix(request, item).as_slice(),
            &event.to_be_bytes(),
        ]
        .concat(),
    )
}

/// The key of one piece of seal work: the request, and for a reseal the event that asked for it.
fn seal_work(request: Id, reseal: Option<u64>) -> Vec<u8> {
    [
        request.to_stored().as_slice(),
        &reseal.map_or(Vec::new(), |event| event.to_be_bytes().to_vec()),
    ]
    .concat()
}

/// The row of one signature image: under its request, then its recipient, then the stored id its reference spells.
fn image_key(request: Id, recipient: &str, image_ref: &str) -> Option<RowKey> {
    let image = core_pack_api::base::hex::decode::<33>(image_ref)?;
    Some(under(
        kinds::SIGNATURE_IMAGE,
        request,
        format!("/image/{recipient}/").as_bytes(),
        &image,
    ))
}

/// The hash the vault keeps of an outsider's link: the core's one hashing place, under a purpose of its own.
pub fn link_hash(link: &str) -> [u8; 32] {
    *Id::of(purposes::LINK_HASH, &[link.as_bytes()]).as_bytes()
}

/// The rows of one recipient's links: under the request, then the recipient, then the hash of the link.
fn link_prefix(request: Id, recipient: &str) -> Vec<u8> {
    [
        request.to_stored().as_slice(),
        format!("/link/{recipient}/").as_bytes(),
    ]
    .concat()
}

/// The verifier's word against the sealer's, field by field (the old seal's rule): the level asked, the level
/// reached and why it is lower. A seal may fall short of its level, never pass it, and each shortfall names the
/// levels it fell between.
pub fn coherent(sealed: &Sealed, checked: &Verdict, profile: SealProfile) -> bool {
    sealed.requested == profile
        && sealed.achieved <= profile
        && checked.verdict == SealVerdict::Passed
        && checked.achieved == Some(sealed.achieved)
        && sealed.degraded.is_empty() == (sealed.achieved == profile)
        && sealed
            .degraded
            .iter()
            .all(|degrade| degrade.requested == profile && degrade.achieved == sealed.achieved)
}

fn status_of(state: &EsignState) -> Status {
    match state.status {
        DocumentStatus::Draft => Status::Draft,
        DocumentStatus::Pending if state.seal_failed.is_some() => Status::SealFailed,
        DocumentStatus::Pending if state.ready_to_seal() => Status::AwaitingSeal,
        DocumentStatus::Pending => Status::Pending,
        DocumentStatus::Completed => Status::Completed,
        DocumentStatus::Rejected => Status::Rejected,
        DocumentStatus::Voided => Status::Voided,
        DocumentStatus::Expired => Status::Expired,
    }
}

/// One request as an act reads it: its row, its chain and the state the chain gives.
struct Loaded {
    id: Id,
    row: RequestRow,
    /// The version of the request's row as this act read it; none for a request this act drafts.
    version: Option<Id>,
    place: Place,
    events: Vec<EsignEventRow>,
    /// How many events stood when the act read the request: the ones after them are this act's.
    read_events: usize,
    state: EsignState,
    /// Where two machines each appended at one place: every event past the part the branches share (`events` is
    /// then that part). Empty: one chain.
    fork: Vec<EsignEventRow>,
}

impl Loaded {
    /// The request of this id for an act that extends its chain: as [`Loaded::read_over_a_fork`] reads it, and
    /// refused with the fork's word while a fork stands.
    fn read(
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        id: Id,
    ) -> Result<Loaded, Refusal> {
        let request = Loaded::read_over_a_fork(cx, view, core, id)?;
        // A branch that ended the request refuses every act that would extend it, as an ended request does.
        if !request.fork.is_empty()
            && matches!(
                request.state.status,
                DocumentStatus::Completed
                    | DocumentStatus::Rejected
                    | DocumentStatus::Expired
                    | DocumentStatus::Voided
            )
        {
            return Err(refusal(
                words::REQUEST_ENDED,
                format!(
                    "a branch of this request's fork ended it ({:?}): an ended request takes no other act",
                    status_of(&request.state)
                ),
            ));
        }
        if !request.fork.is_empty() {
            return Err(refusal(
                words::CHAIN_FORKED,
                "two events of this request name the same event before them: two machines each appended at one place, and both events are kept; the request is read and may be voided, and takes no other act until the fork is settled",
            ));
        }
        Ok(request)
    }

    /// The request of this id, cut to the call's place: a request out of reach answers as one that is not there,
    /// and so does one whose events this act's view does not give (one rule for every read). Its events are records
    /// of Memory's, found by the rows of the pack's own table that name each event's place in the chain. Over a
    /// fork the chain is the part the branches share, the state is that part's, and the branches are kept beside
    /// it: what a read shows, and what a void is appended to.
    fn read_over_a_fork(
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        id: Id,
    ) -> Result<Loaded, Refusal> {
        let gone = no_such_request;
        let stored = view
            .get(&RowKey::by_id(kinds::REQUEST, id))
            .filter(|row| row.place.is_inside(&cx.place))
            .ok_or_else(gone)?;
        let row: RequestRow = stored
            .read_in_form()
            .map_err(|_| unreadable("the request's row"))?;
        // A discarded draft's row is a fence: whatever copy of the draft this machine still holds is not read. And
        // the fence wins over a later row: a request stands only while its first event's record does, and the
        // discard's delete leaves Memory's mark on that record on every machine, whatever row a copy wrote after.
        if row.status == Status::Discarded || !root_stands(view, core, id) {
            return Err(gone());
        }
        let prefix = [id.to_stored().as_slice(), b"/event/"].concat();
        let mut events = Vec::new();
        for (key, named) in view.scan(&kinds::EVENT_REF, &prefix) {
            let named: EventRef = named
                .read_in_form()
                .map_err(|_| unreadable("an event's place in the chain"))?;
            let record = core
                .memory()
                .read_row(view, &record_key(RecordId(named.record)))
                .ok_or_else(gone)?;
            let event: EsignEventRow = record
                .read::<RecordBody>()
                .and_then(|body| serde_json::from_str(body.fields.get(EVENT_FIELD)?).ok())
                .ok_or_else(|| unreadable("an event's record"))?;
            // The key says where the event stands and what it is: a record that is another event is no event of this chain.
            if key != event_ref_key(id, event.sequence, &event_hash(&event)).key {
                return Err(invalid(Refused("broken document hash chain")));
            }
            events.push(event);
        }
        let fork = if forked(&events) {
            events.split_off(common_part(&events))
        } else {
            Vec::new()
        };
        check_event_chain(&events, event_hash).map_err(invalid)?;
        // Every event of a branch names an event that stands: the last of the shared part, or one of a branch.
        let stands: BTreeSet<(u64, [u8; 32])> = events
            .last()
            .into_iter()
            .chain(&fork)
            .map(|row| (row.sequence + 1, event_hash(row)))
            .collect();
        // The request's row names the count and the hash of the last event of ONE chain: a changed or missing last
        // row shows too. Over a fork the row is the later machine's, and names one branch.
        let row_names_the_chain = row.events == events.len() as u64
            && row.head == events.last().map_or([0; 32], event_hash);
        if fork
            .iter()
            .any(|row| !stands.contains(&(row.sequence, row.previous_sha256)))
            || (fork.is_empty() && !row_names_the_chain)
        {
            return Err(invalid(Refused("broken document hash chain")));
        }
        let mut state = fold_event_rows(&events)
            .map_err(invalid)?
            .ok_or_else(gone)?;
        // A branch that ended the request ends it on every branch: the state is the shared part's with that branch
        // folded on it, so a read beside a sealed copy says "completed" or "rejected", never "pending". When two
        // branches ended it differently, a seal wins (its sealed copy stands, and the old fix 9608 voids no completed
        // request), then an expiry, then a void; between two ends of one kind, the earlier, then the lower hash.
        let rank = |event: &EsignEvent| match event {
            EsignEvent::Sealed { .. } => Some(0),
            EsignEvent::Expired { .. } => Some(1),
            EsignEvent::Voided { .. } => Some(2),
            _ => None,
        };
        if let Some(end) = fork
            .iter()
            .filter_map(|row| Some((rank(&row.event)?, row.at, event_hash(row), row)))
            .min_by_key(|(rank, at, hash, _)| (*rank, *at, *hash))
            .map(|(.., row)| row)
        {
            let by_place: BTreeMap<(u64, [u8; 32]), &EsignEventRow> = fork
                .iter()
                .map(|row| ((row.sequence + 1, event_hash(row)), row))
                .collect();
            let mut branch = vec![end];
            while let Some(before) = branch
                .last()
                .and_then(|row| by_place.get(&(row.sequence, row.previous_sha256)))
            {
                branch.push(before);
            }
            for row in branch.into_iter().rev() {
                state.apply(&row.event, row.at).map_err(invalid)?;
            }
        }
        Ok(Loaded {
            id,
            row,
            version: Some(stored.version()),
            place: stored.place,
            read_events: events.len(),
            events,
            state,
            fork,
        })
    }

    /// Applies `event` at the act's moment and puts it after the chain's last.
    fn append(
        &mut self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        kind: &KindDecl,
        event: EsignEvent,
        batch: Batch,
    ) -> Result<Batch, Refusal> {
        self.state.apply(&event, seconds(cx)).map_err(invalid)?;
        self.put_event(cx, view, core, kind, event, batch)
    }

    /// Puts an event the state already holds (the ceremony's plan applied it): a record of Memory's, written once,
    /// that names the hash of the event before, and the row of its place in the chain. The first event's record is
    /// the request's root (its id is the request's); every later one is written from it, so an erase of the request
    /// takes them all. An event earlier than the last one, or past the chain's ceiling, is refused here, before
    /// anything is written.
    fn put_event(
        &mut self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        kind: &KindDecl,
        event: EsignEvent,
        batch: Batch,
    ) -> Result<Batch, Refusal> {
        let actor = EsignAuditActor {
            actor: cx.actor.id.to_hex(),
            ip: None,
            user_agent: None,
        };
        let row = next_event_row(&self.events, event, actor, seconds(cx), event_hash).map_err(
            |refused| match refused.0 {
                "too many document events" => refusal(
                    words::CEILING,
                    format!(
                        "a request's chain holds at most {} events",
                        crate::event_chain::EVENTS_AT_MOST
                    ),
                ),
                _ => invalid(refused),
            },
        )?;
        let writer = event_writer(cx, core);
        // The record's id is made from the act and the event's number within it, never from what the event says.
        let written = (self.events.len() - self.read_events) as u32;
        let origin = [
            b"event/".as_slice(),
            &cx.act.to_stored(),
            &written.to_be_bytes(),
        ]
        .concat();
        let fields = BTreeMap::from([(
            EVENT_FIELD.to_string(),
            serde_json::to_string(&row).map_err(|_| unreadable("an event"))?,
        )]);
        let source = if writer.writer.class == WriterClass::Outside {
            Source::ToolOutput
        } else {
            Source::Observed
        };
        let written_from = if row.sequence == 0 {
            Vec::new()
        } else {
            vec![record_key(RecordId(self.id))]
        };
        let (RecordId(record), put) = core.memory().put_record(
            view,
            kind,
            &writer,
            NewRecord {
                place: self.place,
                text: String::new(),
                fields,
                source,
                level: level::PRIVATE,
                written_from,
                origin,
                occurred: None,
            },
        )?;
        if row.sequence == 0 {
            self.id = record;
        }
        let key = event_ref_key(self.id, row.sequence, &event_hash(&row));
        let draft = Draft::in_form(
            key.clone(),
            kinds::EVENT_REF,
            self.place,
            &EventRef { record },
        )
        .map_err(|_| unreadable("an event's place in the chain"))?;
        self.events.push(row);
        Ok(batch.and(put).expect(key, Expected::Absent).put(draft))
    }

    fn shown(&self) -> RequestState {
        RequestState {
            request: self.id,
            status: status_of(&self.state),
            events: self.events.len() as u64,
        }
    }

    /// The request's own row as the chain now stands, joined to `batch`, and the answer of a write. The row is put
    /// over the version this act read (a draft: over none). An act that wrote no event writes no row: it answers
    /// the state as it stands, and `batch` as it was handed.
    fn done(mut self, batch: Batch) -> Result<Answer, Refusal> {
        let shown = self.shown();
        if self.events.len() == self.read_events {
            return Ok(Answer {
                output: encode(&shown),
                batch,
                ..Answer::default()
            });
        }
        self.row.status = shown.status;
        self.row.events = shown.events;
        self.row.head = self.events.last().map_or([0; 32], event_hash);
        let key = self.request_key();
        let draft = Draft::in_form(key.clone(), kinds::REQUEST, self.place, &self.row)
            .map_err(|_| unreadable("the request's row"))?;
        // The receipt of the act ends in the word of the last event it wrote.
        let ends_in = self
            .events
            .last()
            .and_then(|row| crate::receipts::of(row.event.receipt_word()));
        let expected = self.version.map_or(Expected::Absent, Expected::Version);
        Ok(Answer {
            output: encode(&shown),
            batch: batch.expect(key, expected).put(draft),
            ends_in,
            ..Answer::default()
        })
    }

    fn request_key(&self) -> RowKey {
        RowKey::by_id(kinds::REQUEST, self.id)
    }

    /// The answer of a write, with the expiry armed for the next window to end while the request waits on its
    /// signers: the first among the recipients who still act, or the request's own. One deadline a request: arming
    /// again moves it. A request that no longer waits, and one whose windows have no end ([`NO_END`]), is disarmed.
    /// An act that wrote no event arms nothing.
    fn done_armed(self, batch: Batch) -> Result<Answer, Refusal> {
        let state = &self.state;
        let windows = state
            .document
            .recipients
            .iter()
            .filter(|known| known.role.acts())
            .filter_map(|known| state.recipients.get(&known.id))
            .filter(|progress| progress.signing != SigningStatus::Completed)
            .map(|progress| progress.expires_at);
        // In milliseconds; none for a window that ends past every moment.
        let due = windows
            .chain([state.document.expires_at])
            .min()
            .unwrap_or(0)
            .checked_mul(1_000)
            .map(Moment);
        let (key, waits, wrote) = (
            self.request_key(),
            state.status == DocumentStatus::Pending && !state.seal_owed(),
            self.events.len() > self.read_events,
        );
        let answer = self.done(batch)?;
        // A step that wrote no event moved no window and ended nothing: the deadline armed before it stands.
        Ok(match due.filter(|_| waits) {
            _ if !wrote => answer,
            Some(due) => answer.arming(verbs::EXPIRE, key, due),
            None => answer.disarming(verbs::EXPIRE, key),
        })
    }

    /// `batch` with a link for each outsider (an acting recipient who names no person of the vault) whose turn it
    /// is and who has none yet. The link is the act's next random bytes as hex: no caller chooses or foresees
    /// them, and a run again of this act after a wait draws the same. The vault keeps the link's hash and never
    /// the link. The link itself is for the notice that leaves; no notice leaves yet, so until one does it
    /// reaches nobody and is kept nowhere.
    fn with_links_owed(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        mut batch: Batch,
    ) -> Result<Batch, Refusal> {
        let now = seconds(cx);
        for known in self
            .state
            .document
            .recipients
            .iter()
            .filter(|known| known.role.acts() && known.principal_ref.is_none())
        {
            let prefix = link_prefix(self.id, &known.id);
            if self.state.require_turn(&known.id, now).is_err()
                || !view.scan(&kinds::LINK, &prefix).is_empty()
            {
                continue;
            }
            let hash = link_hash(&core_pack_api::base::hex::encode(&core.act_random()?));
            let lifetime = crate::link_lifetime::link_lifetime(&self.state.document, now);
            let row = LinkRow {
                recipient: known.id.clone(),
                hash,
                made_at: now,
                hard_expires_at: lifetime.hard_expires_at,
                cap_expires_at: lifetime.cap_expires_at,
                revoked: false,
            };
            let key = RowKey::new(kinds::LINK, [prefix.as_slice(), &hash].concat());
            batch = batch.put(
                Draft::in_form(key, kinds::LINK, self.place, &row)
                    .map_err(|_| unreadable("a link's row"))?,
            );
        }
        Ok(batch)
    }

    /// The caller is the person this recipient names: a person of the vault signs in their own name. Anyone else
    /// hears the word and the text of a request that does not stand: the sign verbs tell a caller who is no
    /// recipient nothing of a request.
    fn acts_as(&self, cx: &ActContext, recipient: &str) -> Result<(), Refusal> {
        let named = self
            .state
            .document
            .recipients
            .iter()
            .find(|known| known.id == recipient)
            .and_then(|known| known.principal_ref.as_deref());
        if named != Some(cx.actor.id.to_hex().as_str()) {
            return Err(no_such_request());
        }
        Ok(())
    }

    /// What a review says was shown, checked against what the request holds: the hash of every frozen item as
    /// the send fixed it, this recipient's fields, the rules' text by its version, and this recipient's values
    /// by their hash (the event keeps the values themselves). The evidence the event keeps adds the hash of the
    /// rules' bytes. A review that says nothing of it, or says otherwise, is refused.
    fn review_evidence(
        &self,
        recipient: &str,
        shown: Option<&ReviewShown>,
    ) -> Result<ReviewEvidence, Refusal> {
        let differs = |what: &str| {
            refusal(
                words::REVIEW_MISMATCH,
                format!("the review does not name {what} as the request holds it"),
            )
        };
        let shown = shown.ok_or_else(|| differs("what the signer was shown"))?;
        if shown.item_sha256 != self.row.frozen {
            return Err(differs("the hash of every frozen item"));
        }
        let mut fields: Vec<&str> = self
            .state
            .recipient_fields(recipient)
            .map(|field| field.id.as_str())
            .collect();
        fields.sort_unstable();
        if shown.fields.iter().map(String::as_str).ne(fields) {
            return Err(differs("this recipient's fields"));
        }
        if shown.disclosure_version != crate::disclosure_version() {
            return Err(differs("the version of the rules' text"));
        }
        // The values the event will keep as reviewed are the ones the signer says were shown, or none is kept.
        if shown.values_sha256 != values_hash(&self.state.recipient_values(recipient)) {
            return Err(differs("this recipient's values"));
        }
        Ok(ReviewEvidence {
            item_sha256: shown.item_sha256.clone(),
            fields: shown.fields.clone(),
            disclosure_version: shown.disclosure_version.clone(),
            disclosure_sha256: BlobHash::of(crate::RULES_SEED).0,
        })
    }
}

impl EsignBody {
    pub fn new() -> EsignBody {
        let declaration = declaration();
        let pin = declaration.pin();
        EsignBody { declaration, pin }
    }

    /// The kind of an event's record, as the declaration this body is made from carries it.
    fn event_kind(&self) -> &KindDecl {
        self.declaration
            .kinds
            .iter()
            .find(|kind| kind.name == kinds::EVENT)
            .expect("the declaration this body is made from holds the kind of an event")
    }

    /// The rules a request is drafted under, from the Settings in force: the request carries them from then on
    /// (the window, and the reminder steps the reminders will read).
    fn lifecycle(&self, cx: &ActContext) -> EsignLifecycleRules {
        let seconds_of = |days: Option<i64>, fallback: i64| {
            u64::try_from(days.unwrap_or(fallback))
                .unwrap_or(0)
                .saturating_mul(86_400)
        };
        let steps: Vec<i64> = cx
            .settings
            .get(&keys::REMIND_STEPS)
            .and_then(|value| value.as_list())
            .map(|list| list.iter().filter_map(|step| step.as_int()).collect())
            .unwrap_or_default();
        let step = |n: usize| seconds_of(steps.get(n).copied(), REMIND_STEPS_DAYS[n]);
        // The window is the stricter bound: reminder steps that would fall after it are trimmed to it, and no
        // draft is refused for them (the steps refuse nothing).
        let window = self.window_seconds(cx);
        let cap = step(2).min(window);
        let reminders = cx
            .settings
            .get(&keys::REMIND_ON)
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        EsignLifecycleRules {
            expiry_after_seconds: window,
            first_reminder_after_seconds: step(0).min(cap),
            repeat_reminder_every_seconds: step(1),
            reminder_cap_seconds: cap,
            notices: EsignNoticeSwitches {
                reminders,
                ..EsignNoticeSwitches::default()
            },
            token_cap_seconds: None,
        }
    }

    /// The Setting `esign.window` in force for this act, in seconds; [`NO_END`] while nobody has set one.
    fn window_seconds(&self, cx: &ActContext) -> u64 {
        match cx.settings.get(&keys::WINDOW) {
            None | Some(Value::Absent) => NO_END,
            Some(days) => days
                .as_int()
                .and_then(|days| u64::try_from(days).ok())
                .unwrap_or(0)
                .saturating_mul(86_400),
        }
    }

    /// The draft with its rules stamped and every window of 0 set from them; rules that do not hold together are
    /// refused with the Settings that make them. A deadline the caller chose never passes a window that is set:
    /// the request's, and each recipient's, is cut to the window counted from now. Under none it stands.
    fn stamped(
        &self,
        cx: &ActContext,
        document: &EsignDocument,
        rules: &EsignLifecycleRules,
    ) -> Result<EsignDocument, Refusal> {
        let mut stamped = with_lifecycle(document, seconds(cx), rules).map_err(|refused| {
            refusal(
                words::REQUEST_INVALID,
                format!(
                    "{}: see the Settings {} and {}",
                    refused.0,
                    keys::WINDOW,
                    keys::REMIND_STEPS
                ),
            )
        })?;
        stamped.expires_at = stamped
            .expires_at
            .min(seconds(cx).saturating_add(rules.expiry_after_seconds));
        for recipient in &mut stamped.recipients {
            recipient.expires_at = recipient.expires_at.min(stamped.expires_at);
        }
        Ok(stamped)
    }

    /// `esign.recipients.set`: the recipients of a draft, whole, checked as a draft under the rules it was drafted with.
    fn set_recipients(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: RecipientsArgs,
    ) -> Result<Answer, Refusal> {
        let mut request = Loaded::read(cx, view, core, args.request)?;
        let mut document = request.state.document.clone();
        document.recipients = args.recipients;
        let rules = document
            .lifecycle
            .clone()
            .unwrap_or_else(|| self.lifecycle(cx));
        let document = self.stamped(cx, &document, &rules)?;
        let batch = request.append(
            cx,
            view,
            core,
            self.event_kind(),
            EsignEvent::Drafted { document },
            Batch::new(),
        )?;
        request.done(batch)
    }

    /// The frozen bytes of one item of a request.
    fn original(
        &self,
        view: &dyn View,
        core: &dyn CoreCalls,
        request: &Loaded,
        item: u32,
    ) -> Result<Vec<u8>, Refusal> {
        let key = item_key(request.id, item);
        let kept = view
            .get(&key)
            .and_then(|row| row.read_in_form::<ItemRow>().ok())
            .ok_or_else(|| {
                refusal(
                    words::VERSION_CHANGED,
                    "a frozen item of the request is gone",
                )
            })?;
        read_kept(
            core,
            view,
            &key,
            kept.hash,
            &kept.parts,
            ByteRange {
                from: 0,
                len: kept.len,
            },
        )
    }

    /// A field on a page its item's PDF lacks is refused before anything is written, so that a sent request never
    /// freezes a field no signer can fill (the old fix 9609). The fields are walked once, for the highest page each
    /// item is asked for, and only an item that holds a field is read (`original_of`) and its pages asked behind
    /// the port: with no sealer named none is read at all. `Some`: the filler's act waits, and this act waits on it.
    fn pages_hold(
        &self,
        cx: &ActContext,
        core: &dyn CoreCalls,
        document: &EsignDocument,
        original_of: impl Fn(u32) -> Result<Vec<u8>, Refusal>,
    ) -> Result<Option<Answer>, Refusal> {
        let Some(filler) = self.sealer(cx) else {
            return Ok(None);
        };
        let mut highest_page: BTreeMap<u32, u32> = BTreeMap::new();
        for field in &document.fields {
            let highest = highest_page.entry(field.item).or_default();
            *highest = (*highest).max(field.geometry.page);
        }
        for (item, highest) in highest_page {
            let to = PortCall::new(port::SEAL, port::INSPECT).filled_by(filler.clone());
            let pages = match core.call_port(
                &to,
                &encode(&InspectRequest {
                    pdf: original_of(item)?,
                }),
                None,
            ) {
                PortAnswer::Held(held) => return Ok(Some(Answer::waiting_on(held))),
                other => decode::<Inspected>(
                    &other.answered().map_err(no_sealer)?,
                    "the sealer's answer",
                )?
                .pages
                .len(),
            };
            if highest as usize > pages {
                return Err(refusal(
                    words::REQUEST_INVALID,
                    "a field names a page its item lacks",
                ));
            }
        }
        Ok(None)
    }

    /// `esign.draft`: the request's row, its first event and one row for each frozen item, which uses the bytes.
    fn draft(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: DraftArgs,
    ) -> Result<Answer, Refusal> {
        // No file is claimed: the caller names no item. The items are made from the bytes handed in.
        if !args.document.items.is_empty() {
            return Err(refusal(
                words::REQUEST_INVALID,
                "a draft names no item: its items are made from the bytes handed in",
            ));
        }
        // A PDF is taken as it is and never decoded here; a template is written by this pack, the same bytes every
        // time, and its unsafe content is refused by the template's own rules.
        let originals = args.originals.into_iter().map(|original| match original {
            Original::Pdf(bytes) => Ok(bytes),
            Original::Template { template, values } => {
                crate::html_template::render_html_template(&template, &values).map_err(|why| {
                    refusal(
                        words::REQUEST_INVALID,
                        format!("the template is refused: {why:?}"),
                    )
                })
            }
        });
        let originals = originals.collect::<Result<Vec<_>, Refusal>>()?;
        // What a body can check of a PDF without a reader of one (the old check of the pinned file, as far as it
        // reaches here): the bytes are there and begin as a PDF does. The pages are the filler's to read.
        if originals.iter().any(|bytes| !bytes.starts_with(b"%PDF-")) {
            return Err(refusal(words::REQUEST_INVALID, "signing item is not a PDF"));
        }
        let mut named = args.document;
        named.items = originals
            .iter()
            .map(|bytes| EsignItem {
                sha256: BlobHash::of(bytes).0,
                len: bytes.len() as u64,
            })
            .collect();
        let document = self.stamped(cx, &named, &self.lifecycle(cx))?;
        let state = EsignState::draft(document.clone(), seconds(cx)).map_err(invalid)?;
        let handed = |item: u32| {
            originals.get(item as usize).cloned().ok_or_else(|| {
                refusal(
                    words::REQUEST_INVALID,
                    "a field names an item the draft does not hold",
                )
            })
        };
        if let Some(waits) = self.pages_hold(cx, core, &document, handed)? {
            return Ok(waits);
        }
        // The request's id is the id of its first event's record, which Memory makes from the act: the same call,
        // told again, drafts the same request. Until that record is put the act's own id stands in.
        let row = RequestRow {
            status: Status::Draft,
            events: 0,
            head: [0; 32],
            drafted_by: cx.actor.id,
            frozen: Vec::new(),
        };
        let mut loaded = Loaded {
            id: cx.act,
            row,
            version: None,
            place: cx.place,
            events: Vec::new(),
            read_events: 0,
            state,
            fork: Vec::new(),
        };
        let mut batch = loaded.put_event(
            cx,
            view,
            core,
            self.event_kind(),
            EsignEvent::Drafted { document },
            Batch::new(),
        )?;
        let id = loaded.id;
        for (item, bytes) in originals.iter().enumerate() {
            // The item is kept whole, whatever its length: staged part by part, each part bound to the item's row.
            let (hash, parts) = stage_kept(core, bytes)?;
            let key = item_key(id, item as u32);
            let kept = ItemRow {
                hash,
                len: bytes.len() as u64,
                parts,
            };
            batch = bind_kept(
                batch.put(
                    Draft::in_form(key.clone(), kinds::ITEM, cx.place, &kept)
                        .map_err(|_| unreadable("an item's row"))?,
                ),
                &key,
                hash,
                &kept.parts,
            );
        }
        loaded.done(batch)
    }

    /// `esign.fields.place`: the fields of a draft, whole, checked as a draft.
    fn place_fields(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: FieldsArgs,
    ) -> Result<Answer, Refusal> {
        let mut request = Loaded::read(cx, view, core, args.request)?;
        let event = request
            .state
            .placed_fields_draft(&args.fields, seconds(cx))
            .map_err(invalid)?;
        if let EsignEvent::Drafted { document } = &event
            && let Some(waits) = self.pages_hold(cx, core, document, |item| {
                self.original(view, core, &request, item)
            })?
        {
            return Ok(waits);
        }
        let batch = request.append(cx, view, core, self.event_kind(), event, Batch::new())?;
        request.done(batch)
    }

    /// `esign.draft.discard`: the draft's words and bytes go, and its row stays as a fence that holds none of them.
    /// The events are records of Memory's: they are deleted by the core's own verb, as an act inside this one
    /// (the caller's own draft by `memory.delete_own`, another person's by `memory.delete`), which leaves Memory's
    /// mark, so a copy that arrives later from another machine is refused. The rows of the pack's own tables under
    /// the request are deleted here. The request's row is put as "discarded": a row that travels, so the draft is
    /// read and listed on no machine again, whatever copy of it that machine still holds. A discard that was cut
    /// short (the records gone, the row still a draft's) reads the request's row alone, so it is asked again and
    /// ends; while the records stand, whether the request was sent is read from its events.
    fn discard(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: RequestRef,
    ) -> Result<Answer, Refusal> {
        let key = RowKey::by_id(kinds::REQUEST, args.request);
        let stored = view
            .get(&key)
            .filter(|row| row.place.is_inside(&cx.place))
            .ok_or_else(no_such_request)?;
        let mut row: RequestRow = stored
            .read_in_form()
            .map_err(|_| unreadable("the request's row"))?;
        match row.status {
            Status::Draft => {}
            Status::Discarded => return Err(no_such_request()),
            _ => {
                return Err(refusal(
                    words::REQUEST_ENDED,
                    "only a draft is discarded: a sent request is voided",
                ));
            }
        }
        // The first event's record, and with it every later one (each is written from it) and every row keyed
        // under the request: its places in the chain, its items and images with their bytes.
        let root = record_key(RecordId(args.request));
        let records_stand = core.memory().read_row(view, &root).is_some();
        if records_stand {
            // The row is a state and decides nothing: a request one of whose events froze it was sent, on this
            // copy or on another (a fork whose later row says "draft"), and a sent request is voided.
            if let Ok(request) = Loaded::read_over_a_fork(cx, view, core, args.request)
                && (request.state.status != DocumentStatus::Draft
                    || request
                        .fork
                        .iter()
                        .any(|row| matches!(row.event, EsignEvent::Frozen)))
            {
                return Err(refusal(
                    words::REQUEST_ENDED,
                    "only a draft is discarded: a sent request is voided",
                ));
            }
            // The delete may be held for a person's yes: it names the rows it is made from, the record it deletes
            // and the request's row whose state says this is still a draft. A yes then covers these rows as they
            // stood at the ask; a draft that was edited or sent in between is not deleted on an older yes.
            let input = ActInput {
                place: Some(cx.place),
                args: encode(&root),
                binds: vec![root.clone(), key.clone()],
                ..ActInput::default()
            }
            .encode();
            let deleted = match core.call_verb(&DELETE_OWN, &input) {
                InnerCall::Refused(not_own) if not_own.word.as_str() == "gate.not_own_row" => {
                    core.call_verb(&DELETE, &input)
                }
                own => own,
            };
            match deleted {
                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => {}
                InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                InnerCall::Refused(gone)
                    if ["memory.no_such_row", "memory.not_shown"].contains(&gone.word.as_str()) => {
                }
                InnerCall::Refused(refused) => return Err(refused),
            }
        }
        let shown = RequestState {
            request: args.request,
            status: Status::Discarded,
            events: 0,
        };
        row = RequestRow {
            status: Status::Discarded,
            events: 0,
            head: [0; 32],
            drafted_by: row.drafted_by,
            frozen: Vec::new(),
        };
        let fence = Draft::in_form(key.clone(), kinds::REQUEST, stored.place, &row)
            .map_err(|_| unreadable("the request's row"))?;
        let mut batch = Batch::new()
            .expect(key.clone(), Expected::Version(stored.version()))
            .put(fence);
        // Where the records were already gone (a discard cut short after its delete), what is left under the
        // request on this machine is deleted here.
        if !records_stand {
            let prefix = args.request.to_stored();
            for table in [kinds::EVENT_REF, kinds::ITEM, kinds::SIGNATURE_IMAGE] {
                for (under, _) in view.scan(&table, &prefix) {
                    batch = batch.delete(RowKey::new(table.clone(), under));
                }
            }
        }
        Ok(Answer {
            output: encode(&shown),
            batch,
            ..Answer::default()
        }
        .disarming(verbs::EXPIRE, key))
    }

    /// `esign.send`: the version is fixed (each item's hash in the request's row), "frozen" is written, and the
    /// expiry is armed for the end of the request's window. No notice leaves by it today, and it marks no
    /// recipient "sent".
    fn send(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: RequestRef,
    ) -> Result<Answer, Refusal> {
        let mut request = Loaded::read(cx, view, core, args.request)?;
        // The pages are read once more at the send: a sealer named after the draft has not read them yet.
        if let Some(waits) = self.pages_hold(cx, core, &request.state.document, |item| {
            self.original(view, core, &request, item)
        })? {
            return Ok(waits);
        }
        // The version is fixed: each item's stored bytes are still the bytes the draft was bound to.
        let mut frozen = Vec::new();
        for (item, named) in request.state.document.items.iter().enumerate() {
            let row = view
                .get(&item_key(request.id, item as u32))
                .and_then(|row| row.read_in_form::<ItemRow>().ok());
            let kept = row
                .filter(|kept| kept.hash == named.sha256 && kept.len == named.len)
                .ok_or_else(|| {
                    refusal(
                        words::VERSION_CHANGED,
                        "a frozen item of the request is gone or is not the bytes the draft named",
                    )
                })?;
            frozen.push(kept.hash);
        }
        let batch = request.append(
            cx,
            view,
            core,
            self.event_kind(),
            EsignEvent::Frozen,
            Batch::new(),
        )?;
        let batch = request.with_links_owed(cx, view, core, batch)?; // LINKS-AT-THE-SEND
        request.row.frozen = frozen;
        // A request with only copies and viewers owes its seal at once: no signer is invented (the old fix 9607).
        let (id, owed) = (request.id, request.state.ready_to_seal());
        let answer = request.done_armed(batch)?;
        Ok(if owed {
            answer.enqueuing(verbs::SEAL_STEP, &seal_work(id, None), Vec::new())
        } else {
            answer
        })
    }

    /// `esign.reseal`: a sealed request owes one more seal, from the frozen original; one at a time.
    fn reseal(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: RequestRef,
    ) -> Result<Answer, Refusal> {
        let (owner, authority) = reseal_authority_record(cx, core)?;
        let mut request = Loaded::read(cx, view, core, args.request)?;
        if request.state.reseal_pending {
            return Err(refusal(words::REQUEST_INVALID, "reseal already pending"));
        }
        let asked = EsignEvent::ResealRequested { owner, authority };
        let event = request.events.len() as u64;
        let batch = request.append(cx, view, core, self.event_kind(), asked, Batch::new())?;
        let id = request.id;
        Ok(request.done(batch)?.enqueuing(
            verbs::SEAL_STEP,
            &seal_work(id, Some(event)),
            Vec::new(),
        ))
    }

    /// `esign.extend`: the window moves, and the expiry is armed for its new end. Where the Setting `esign.window`
    /// is set, the new end never passes it, counted from now: a later one is cut to it.
    fn extend(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: ExtendArgs,
    ) -> Result<Answer, Refusal> {
        let mut request = Loaded::read(cx, view, core, args.request)?;
        let expires_at = args
            .expires_at
            .min(seconds(cx).saturating_add(self.window_seconds(cx)));
        let batch = request.append(
            cx,
            view,
            core,
            self.event_kind(),
            EsignEvent::Extended { expires_at },
            Batch::new(),
        )?;
        request.done_armed(batch)
    }

    /// `esign.void`: the request ends with no seal; its expiry is disarmed. A fork does not stop it: the void is
    /// appended to the part the branches share, and ends the request on every branch. A fork one of whose branches
    /// already ended the request (a seal, an expiry) refuses it with `esign.request_ended`.
    fn void(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: VoidArgs,
    ) -> Result<Answer, Refusal> {
        let mut request = Loaded::read_over_a_fork(cx, view, core, args.request)?;
        // The old fix 9608, over a fork: a request one branch sealed or expired has ended there, and an ended
        // request is not voided. The part the branches share would take the void, so the branches are asked first.
        if request.fork.iter().any(|row| {
            matches!(
                row.event,
                EsignEvent::Sealed { .. } | EsignEvent::Expired { .. }
            )
        }) {
            return Err(refusal(
                words::REQUEST_ENDED,
                "a branch of this request's fork was sealed or expired: a request that ended is not voided",
            ));
        }
        let batch = request.append(
            cx,
            view,
            core,
            self.event_kind(),
            EsignEvent::Voided {
                reason: args.reason,
            },
            Batch::new(),
        )?;
        request.done_armed(batch)
    }

    /// `esign.sign`: one step of the ceremony by a person of the vault whom the recipient names.
    fn sign(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: SignArgs,
    ) -> Result<Answer, Refusal> {
        // Every act that sets what is signed (a value, a review, a completion, a decline) is the signer's own
        // direct act: a call another body made while it ran carries the first holder's proof and an input that
        // body chose, and signs in nobody's name. The load of the page sets nothing.
        if core.called_by_a_body() && !matches!(args.action, SignAction::Load) {
            return Err(not_a_direct_act());
        }
        let mut request = Loaded::read(cx, view, core, args.request)?;
        request.acts_as(cx, &args.recipient)?;
        // A signature's image is evidence only once it is bound to this recipient of this request.
        if let SignAction::SaveField {
            value: FieldValue::Signature { image_ref },
            ..
        } = &args.action
        {
            let bound =
                image_key(request.id, &args.recipient, image_ref).and_then(|key| view.get(&key));
            if bound.is_none() {
                return Err(refusal(
                    words::REQUEST_INVALID,
                    "signature image is not bound to this recipient",
                ));
            }
        }
        // Who acts is the PROVED writer of the act: an act no human made is an automated one, whatever the input says.
        let caller = match core.memory().writer().map(|writer| writer.class) {
            Some(WriterClass::Human) => SigningCaller::Person,
            _ => SigningCaller::Agent,
        };
        let action = match args.action {
            SignAction::Load => SigningAction::Load,
            SignAction::SaveField { field, value } => SigningAction::SaveField { field, value },
            SignAction::Review => SigningAction::Review,
            SignAction::Complete { stated_yes } => SigningAction::Complete {
                stated_yes,
                next: args.next.clone(),
            },
            SignAction::Decline { reason } => SigningAction::Reject { reason },
        };
        let now = seconds(cx);
        let today = day_text(now);
        // An automated sign act lands only with BOTH halves open: the Owner's risky dial for the vault, and the
        // request's own rule for this recipient (`automated`, which the sender sets; closed by default). The old
        // rule asked each principal's own policy: that half waits for the rows of a principal.
        let dial_open = cx
            .settings
            .get(&keys::AGENT_MAY_SIGN)
            .and_then(|value| value.as_bool())
            .unwrap_or(false);
        let opened_by_the_request = request
            .state
            .document
            .recipients
            .iter()
            .any(|known| known.id == args.recipient && known.automated);
        let moment = SigningMoment {
            now,
            today: &today,
            agent_may_sign: dial_open && opened_by_the_request,
        };
        // A person of the vault brings no link: nothing is revoked, and the recipient's window alone ends the turn.
        let link = LinkStanding {
            revoked: false,
            hard_expires_at: u64::MAX,
        };
        let mut plan = plan_signing_action(
            &request.state,
            &args.recipient,
            link,
            &action,
            caller,
            moment,
        )
        .map_err(|refused| match refused.0 {
            "invalid capability" => refusal(
                words::WINDOW_ENDED,
                format!(
                    "the recipient's window ended: {} opens it again",
                    verbs::EXTEND
                ),
            ),
            _ => invalid(refused),
        })?;
        let step = match plan.step {
            SigningStep::Page => Step::Page,
            SigningStep::AwaitingSeal => Step::AwaitingSeal,
            SigningStep::StatedYesRequired => Step::StatedYesRequired,
            SigningStep::ReviewRequired { .. } => Step::ReviewRequired,
            SigningStep::NotYourTurn => {
                return Err(refusal(
                    words::NOT_YOUR_TURN,
                    "an earlier recipient of this ordered request has not answered",
                ));
            }
            // An ended request answers its status; what the step wrote before it met the end ("viewed") is kept.
            SigningStep::Ended { .. } => Step::Ended,
            // CHOICE[SIGN-6]: an automated sign act with the dial closed goes to a human; nothing is written.
            SigningStep::NeedsAHuman { .. } if !dial_open => {
                return Err(refusal(
                    words::NEEDS_A_HUMAN,
                    format!(
                        "an automated sign act: the Setting {} is closed",
                        keys::AGENT_MAY_SIGN
                    ),
                ));
            }
            SigningStep::NeedsAHuman { .. } => {
                return Err(refusal(
                    words::NEEDS_A_HUMAN,
                    "an automated sign act: this request does not open this recipient to one",
                ));
            }
        };
        let mut batch = Batch::new();
        for mut event in std::mem::take(&mut plan.events) {
            // A review is written as evidence of what was shown, after the ceremony's own gates (the turn, the
            // window, an ended request) and only when that is what the request holds.
            if let EsignEvent::Reviewed { shown, .. } = &mut event {
                *shown = Some(request.review_evidence(&args.recipient, args.shown.as_ref())?);
            }
            batch = request.append(cx, view, core, self.event_kind(), event, batch)?;
        }
        // A signature that opens the next recipient's turn makes that recipient's link in its own commit.
        let batch = request.with_links_owed(cx, view, core, batch)?; // LINKS-AT-A-SIGNATURE
        let (id, shown, owed) = (request.id, request.shown(), plan.seal_owed);
        let mut answer = request.done_armed(batch)?;
        answer.output = encode(&SignOutput { state: shown, step });
        // The seal is owed work, never written inline: the same request is one piece of work.
        Ok(if owed {
            answer.enqueuing(verbs::SEAL_STEP, &seal_work(id, None), Vec::new())
        } else {
            answer
        })
    }

    /// `esign.signature.put`: the recipient and the turn are judged BEFORE the bytes are decoded; the image is then
    /// decoded whole under its ceilings, written again as PNG and kept under this recipient of this request.
    fn put_signature(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: SignatureArgs,
    ) -> Result<Answer, Refusal> {
        // The image is what a signature field will show: the signer's own direct act, as a saved value is.
        if core.called_by_a_body() {
            return Err(not_a_direct_act());
        }
        let request = Loaded::read(cx, view, core, args.request)?;
        request.acts_as(cx, &args.recipient)?;
        request
            .state
            .require_turn(&args.recipient, seconds(cx))
            .map_err(invalid)?;
        let png = crate::signature_image::canonical_signature_png(&args.image).map_err(invalid)?;
        let hash = core.stage_blob(&png)?;
        let image_ref = Id::of(
            purposes::SIGNATURE_IMAGE,
            &[&request.id.to_stored(), args.recipient.as_bytes(), &hash.0],
        )
        .to_hex();
        let key = image_key(request.id, &args.recipient, &image_ref)
            .ok_or_else(|| unreadable("the image's reference"))?;
        let kept = ItemRow {
            hash: hash.0,
            len: png.len() as u64,
            parts: Vec::new(),
        };
        let batch = Batch::new()
            .put(
                Draft::in_form(key.clone(), kinds::SIGNATURE_IMAGE, request.place, &kept)
                    .map_err(|_| unreadable("an image's row"))?,
            )
            .use_blob(key, hash);
        Ok(Answer {
            output: encode(&SignaturePut { image_ref }),
            batch,
            ..Answer::default()
        })
    }

    /// The pack that fills the port here, from the Setting; none when it names none.
    fn sealer(&self, cx: &ActContext) -> Option<Name> {
        cx.settings
            .get(&keys::SEALER)
            .and_then(|value| value.as_text())
            .filter(|name| !name.is_empty())
            .and_then(|name| Name::parse(name).ok())
    }

    /// One try of the seal work: every item through the port, then ONE commit with the sealed copies, the event
    /// and the newer status. A try that cannot finish leaves the request "signed and waiting for a seal".
    // CHOICE[SIGN-4]: with no filler the request stays "signed and waiting for a seal".
    // CHOICE[SIGN-5]: no sweep looks for missed seals: the work the last answer owed is tried again.
    fn seal_step(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        input: &[u8],
    ) -> Result<Answer, Refusal> {
        let handed = WorkTry::read(input)?;
        let id = handed
            .key
            .get(..33)
            .and_then(Id::from_stored)
            .ok_or_else(|| unreadable("the key of the seal work"))?;
        // The next try: after the wait the filler named, where it named one; else after the vault's own.
        let again = |fillers_wait: Option<u64>| {
            let own = cx
                .settings
                .get(&keys::SEAL_RETRY_MS)
                .and_then(|value| value.as_int())
                .unwrap_or(SEAL_RETRY_MS)
                .max(1) as u64;
            Ok(Answer::default().then(NextMove::TryAgainAfter {
                after_ms: fillers_wait.unwrap_or(own).max(1),
                left: Vec::new(),
            }))
        };
        // A request that is gone (erased, discarded) or no longer owes a seal (voided, sealed) ends the work; a
        // request that does not read (a chain that no longer checks) refuses the try, and is seen.
        let mut request = match Loaded::read(cx, view, core, id) {
            Err(gone) if gone.word == words::NO_SUCH_REQUEST => return Ok(Answer::default()),
            // No seal starts while a fork stands: the work ends with the fork's word, and what settles the fork owes it again.
            Err(fork) if fork.word == words::CHAIN_FORKED => {
                return Ok(Answer::default().then(NextMove::GiveUp {
                    word: words::CHAIN_FORKED,
                }));
            }
            // A branch of a fork ended the request (sealed, expired, voided): it owes no seal here.
            Err(ended) if ended.word == words::REQUEST_ENDED => return Ok(Answer::default()),
            read => read?,
        };
        if !request.state.ready_to_seal() {
            return Ok(Answer::default());
        }
        let Some(filler) = self.sealer(cx) else {
            return again(None);
        };
        let profile = match cx
            .settings
            .get(&keys::SEAL_PROFILE)
            .and_then(|value| value.as_int())
            .unwrap_or(0)
        {
            ..=0 => SealProfile::BaselineB,
            1 => SealProfile::BaselineT,
            2 => SealProfile::BaselineLt,
            _ => SealProfile::BaselineLta,
        };
        let rejected = request.state.rejection.is_some();
        let evidence_lines: Vec<String> = request
            .events
            .iter()
            .map(|row| {
                format!(
                    "{} {} {} {}",
                    row.sequence,
                    row.at,
                    row.event.receipt_word(),
                    row.actor.actor
                )
            })
            .collect();
        let chain_head = request.events.last().map_or([0; 32], event_hash);
        // The copies of this seal are keyed by the sequence its event will have: an older copy is never written over.
        let event = request.events.len() as u64;
        let (mut batch, mut hashes, mut profiles) = (Batch::new(), Vec::new(), Vec::new());
        // The fields are walked once, each into its item's own list.
        let mut fields_of: BTreeMap<u32, Vec<EsignField>> = BTreeMap::new();
        for field in &request.state.document.fields {
            fields_of.entry(field.item).or_default().push(field.clone());
        }
        for item in 0..request.state.document.items.len() as u32 {
            let key = item_key(id, item);
            let kept = view
                .get(&key)
                .and_then(|row| row.read_in_form::<ItemRow>().ok());
            let Some(kept) =
                kept.filter(|kept| request.row.frozen.get(item as usize) == Some(&kept.hash))
            else {
                return Ok(Answer::default().then(NextMove::GiveUp {
                    word: words::VERSION_CHANGED,
                }));
            };
            let original = read_kept(
                core,
                view,
                &key,
                kept.hash,
                &kept.parts,
                ByteRange {
                    from: 0,
                    len: kept.len,
                },
            )?;
            let mut fields = Vec::new();
            for field in fields_of.remove(&item).unwrap_or_default() {
                let Some(saved) = request.state.signatures.get(&field.id) else {
                    continue;
                };
                let value = match &saved.value {
                    FieldValue::Text(text) => SealValue::Text(text.clone()),
                    FieldValue::Checked(checked) => SealValue::Checked(*checked),
                    // The image as it was bound to its recipient: the PNG bytes this pack wrote.
                    FieldValue::Signature { image_ref } => {
                        let image = image_key(id, &saved.recipient, image_ref).and_then(|key| {
                            Some((view.get(&key)?.read_in_form::<ItemRow>().ok()?, key))
                        });
                        let Some((kept, key)) = image else {
                            return Ok(Answer::default().then(NextMove::GiveUp {
                                word: words::VERSION_CHANGED,
                            }));
                        };
                        SealValue::SignaturePng(core.read_blob(
                            view,
                            &key,
                            &BlobHash(kept.hash),
                            ByteRange {
                                from: 0,
                                len: kept.len,
                            },
                        )?)
                    }
                };
                fields.push(SealField {
                    id: field.id,
                    geometry: field.geometry,
                    meta: field.meta,
                    value,
                });
            }
            let asked = SealRequest {
                operation: Id::of(
                    purposes::SEAL_OPERATION,
                    &[&id.to_stored(), &chain_head, &item.to_be_bytes()],
                ),
                profile,
                original,
                fields,
                evidence_lines: evidence_lines.clone(),
                chain_head,
            };
            let to = PortCall::new(port::SEAL, port::SEAL_ITEM).filled_by(filler.clone());
            let sealed = match core.call_port(&to, &encode(&asked), None) {
                PortAnswer::Answered(bytes) => {
                    match decode::<SealAnswer>(&bytes, "the sealer's answer") {
                        Ok(SealAnswer::Sealed(sealed)) => sealed,
                        // The filler will not make this seal: the request says so, with the filler's own code, in an
                        // event of its chain, and the work ends. The Owner's `esign.reseal` asks again. What was
                        // staged for the items before this one is not written.
                        Ok(SealAnswer::Unable(
                            Unable::Fatal { code, .. } | Unable::InputInvalid { code },
                        )) => {
                            let code = if code.is_empty() {
                                words::SEAL_NOT_MADE.as_str().to_string()
                            } else {
                                code
                            };
                            let batch = request.append(
                                cx,
                                view,
                                core,
                                self.event_kind(),
                                EsignEvent::SealFailed { code },
                                Batch::new(),
                            )?;
                            return request.done_armed(batch);
                        }
                        Ok(SealAnswer::Unable(
                            Unable::Retryable { retry_after_ms, .. }
                            | Unable::Unavailable { retry_after_ms },
                        )) => return again(retry_after_ms),
                        Err(_) => return again(None),
                    }
                }
                // No filler here, a filler that waits or refuses: the request stays as it is, and the work is tried again.
                _ => return again(None),
            };
            // "Completed" and "rejected" are written only with a sealed copy that verified and that is a real new
            // revision of the frozen bytes: they stand first, unchanged, and the seal is appended after them.
            let verified = sealed.self_verify.self_verify_ok
                && sealed.self_verify.verdict == SealVerdict::Passed;
            let new_revision = sealed.bytes.len() > asked.original.len()
                && sealed.bytes.starts_with(&asked.original);
            if !verified || !new_revision {
                return again(None);
            }
            // The sealer's own word never admits a seal alone: the port's verify reads the sealed bytes again, and
            // its report must agree with what the sealer said, field by field.
            let to = PortCall::new(port::SEAL, port::VERIFY).filled_by(filler.clone());
            let checked = core
                .call_port(
                    &to,
                    &encode(&VerifyRequest {
                        pdf: sealed.bytes.clone(),
                    }),
                    None,
                )
                .answered()
                .ok()
                .and_then(|bytes| decode::<VerifyAnswer>(&bytes, "the sealer's answer").ok());
            let Some(VerifyAnswer::Verified(checked)) = checked else {
                return again(None);
            };
            // BOTH flags (the old seal's rule): the sealer's own verification above, and the report's here.
            if !checked.self_verify_ok || !coherent(&sealed, &checked, profile) {
                return again(None);
            }
            // A sealed copy is longer than its item: it is kept in parts as the item is.
            let (hash, parts) = stage_kept(core, &sealed.bytes)?;
            let row = SealedRow {
                item,
                event,
                hash,
                len: sealed.bytes.len() as u64,
                achieved: sealed.achieved,
                rejected,
                parts,
            };
            let key = sealed_key(id, item, event);
            batch = bind_kept(
                batch.expect(key.clone(), Expected::Absent).put(
                    Draft::in_form(key.clone(), kinds::SEALED, request.place, &row)
                        .map_err(|_| unreadable("a sealed copy's row"))?,
                ),
                &key,
                hash,
                &row.parts,
            );
            hashes.push(hash);
            profiles.push(encode(&(
                sealed.requested,
                sealed.achieved,
                sealed.degraded,
            )));
        }
        let batch = request.append(
            cx,
            view,
            core,
            self.event_kind(),
            EsignEvent::Sealed {
                rejected,
                item_sha256: hashes,
                item_profiles: profiles,
            },
            batch,
        )?;
        request.done_armed(batch)
    }

    /// `esign.expire`: the firing of the job armed for the request, or a holder of its power by hand.
    fn expire(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        input: &[u8],
        args: &[u8],
    ) -> Result<Answer, Refusal> {
        let id = if cx.is_own_act_of(&PACK) {
            Id::from_stored(&armed_about(input)?.key)
                .ok_or_else(|| unreadable("the row the expiry is armed for"))?
        } else {
            decode::<RequestRef>(args, "the request")?.request
        };
        let mut request = Loaded::read(cx, view, core, id)?;
        let Some(recipient) = request.state.expiry_target(seconds(cx)) else {
            // Nothing is overdue (the window moved, or the request ended): no event and no row is written. The act
            // that moved the window armed its new end; the act that ended the request disarmed it.
            return request.done_armed(Batch::new());
        };
        // The old rule: the first recipient past a window expires the request, and an expired request stays so.
        let batch = request.append(
            cx,
            view,
            core,
            self.event_kind(),
            EsignEvent::Expired { recipient },
            Batch::new(),
        )?;
        request.done_armed(batch)
    }

    fn read(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: RequestRef,
    ) -> Result<Answer, Refusal> {
        let mut request = Loaded::read_over_a_fork(cx, view, core, args.request)?;
        let fork = std::mem::take(&mut request.fork);
        let sealed = view
            .scan(
                &kinds::SEALED,
                &[request.id.to_stored().as_slice(), b"/sealed/"].concat(),
            )
            .into_iter()
            .filter_map(|(_, row)| row.read_in_form::<SealedRow>().ok());
        let shown = RequestShown {
            state: request.shown(),
            recipients: request
                .state
                .recipients
                .iter()
                .map(|(id, state)| (id.clone(), state.clone()))
                .collect(),
            values: request.state.signatures.values().cloned().collect(),
            sealed: sealed
                .map(|row| SealedShown {
                    item: row.item,
                    event: row.event,
                    hash: row.hash,
                    len: row.len,
                    achieved: row.achieved,
                    rejected: row.rejected,
                })
                .collect(),
            document: request.state.document,
            events: request.events,
            fork: (!fork.is_empty()).then(|| ForkShown {
                word: words::CHAIN_FORKED.as_str().to_string(),
                events: fork,
            }),
        };
        Ok(Answer {
            output: encode(&shown),
            ..Answer::default()
        })
    }

    fn list(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let requests = view
            .scan(&kinds::REQUEST, &[])
            .into_iter()
            .filter(|(_, row)| row.place.is_inside(&cx.place))
            .filter_map(|(key, _)| {
                // The rule of the read, and its status: a discarded draft or a request whose first event's record does
                // not stand is not listed, and over a fork (whose row is one branch's) a branch that ended the request
                // decides the status. A request the read does not answer is not listed.
                Some(
                    Loaded::read_over_a_fork(cx, view, core, Id::from_stored(&key)?)
                        .ok()?
                        .shown(),
                )
            });
        Ok(Answer {
            output: encode(&Listed {
                requests: requests.collect(),
            }),
            ..Answer::default()
        })
    }

    /// The sealed copy of one item of a request: its row and its key. ONE rule for every read: the request is
    /// loaded first, as its own read loads it, so a caller who may not read the request hears of no copy of it.
    fn sealed_row(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        request: Id,
        item: u32,
        event: Option<u64>,
    ) -> Result<(RowKey, SealedRow), Refusal> {
        let request = Loaded::read_over_a_fork(cx, view, core, request)?.id;
        let found = match event {
            Some(event) => view
                .get(&sealed_key(request, item, event))
                .map(|row| (sealed_key(request, item, event), row)),
            None => view
                .scan(&kinds::SEALED, &sealed_prefix(request, item))
                .pop()
                .map(|(key, row)| (RowKey::new(kinds::SEALED, key), row)),
        };
        let Some((key, row)) = found else {
            // The route is asked before the copy is said to be missing: with no filler here there is none to have.
            self.route(cx, core)?;
            return Err(refusal(
                words::NO_SUCH_REQUEST,
                "the request holds no such sealed copy of that item",
            ));
        };
        Ok((
            key,
            row.read_in_form()
                .map_err(|_| unreadable("a sealed copy's row"))?,
        ))
    }

    /// The pack that fills the port here, or `esign.no_sealer_here`: the Setting names none, or the pack it names
    /// is not installed, is off or does not fill the port. No call tells a body whether a pack fills a port, so
    /// an empty report is asked of it and only the route's own refusal is read.
    fn route(&self, cx: &ActContext, core: &dyn CoreCalls) -> Result<Name, Refusal> {
        let filler = self.sealer(cx).ok_or_else(|| {
            refusal(
                words::NO_SEALER_HERE,
                format!(
                    "no pack fills the port here: the Setting {} names none",
                    keys::SEALER
                ),
            )
        })?;
        let to = PortCall::new(port::SEAL, port::VERIFY).filled_by(filler.clone());
        match core
            .call_port(&to, &encode(&VerifyRequest { pdf: Vec::new() }), None)
            .answered()
        {
            Err(refused) if no_sealer(refused.clone()).word == words::NO_SEALER_HERE => {
                Err(no_sealer(refused))
            }
            _ => Ok(filler),
        }
    }

    /// `esign.verify`: the report of the pack that fills the port, on the sealed copy as it is stored.
    fn verify(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: ItemRef,
    ) -> Result<Answer, Refusal> {
        let (key, row) = self.sealed_row(cx, view, core, args.request, args.item, args.event)?;
        let filler = self.sealer(cx).ok_or_else(|| {
            refusal(
                words::NO_SEALER_HERE,
                format!(
                    "no pack fills the port here: the Setting {} names none",
                    keys::SEALER
                ),
            )
        })?;
        let pdf = read_kept(
            core,
            view,
            &key,
            row.hash,
            &row.parts,
            ByteRange {
                from: 0,
                len: row.len,
            },
        )?;
        let to = PortCall::new(port::SEAL, port::VERIFY).filled_by(filler);
        let answer = core
            .call_port(&to, &encode(&VerifyRequest { pdf }), None)
            .answered()
            .map_err(no_sealer)?;
        decode::<VerifyAnswer>(&answer, "the sealer's answer")?;
        Ok(Answer {
            output: answer,
            ..Answer::default()
        })
    }

    /// `esign.item.read`: a stretch of a frozen item of a request, by the rule of the request's own read.
    fn read_item(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: ItemRange,
    ) -> Result<Answer, Refusal> {
        let key = item_key(
            Loaded::read_over_a_fork(cx, view, core, args.request)?.id,
            args.item,
        );
        let row = view
            .get(&key)
            .ok_or_else(|| refusal(words::NO_SUCH_REQUEST, "the request holds no such item"))?;
        let kept: ItemRow = row
            .read_in_form()
            .map_err(|_| unreadable("an item's row"))?;
        Ok(Answer {
            output: read_kept(
                core,
                view,
                &key,
                kept.hash,
                &kept.parts,
                ByteRange {
                    from: args.from,
                    len: args.len,
                },
            )?,
            ..Answer::default()
        })
    }

    fn read_sealed(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: SealedRange,
    ) -> Result<Answer, Refusal> {
        let (key, row) = self.sealed_row(cx, view, core, args.request, args.item, args.event)?;
        Ok(Answer {
            output: read_kept(
                core,
                view,
                &key,
                row.hash,
                &row.parts,
                ByteRange {
                    from: args.from,
                    len: args.len,
                },
            )?,
            ..Answer::default()
        })
    }
}

impl CompiledBody for EsignBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        if name != &verbs::RESEAL {
            return Ok(core_pack_api::PowerRequirement::ordinary());
        }
        if pick.called_by_a_body() {
            return Err(owners_direct_act());
        }
        let Some(verb) = self.declaration.verbs.iter().find(|v| &v.name == name) else {
            return Err(refusal(words::NO_SUCH_ENTRY, "unknown esign verb"));
        };
        let frame = read_input(verb, &cx.place, input)?;
        let _: RequestRef = decode(&frame.args, "the request reference")?;
        Ok(core_pack_api::PowerRequirement::act_power())
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self
            .declaration
            .verbs
            .iter()
            .find(|verb| &verb.name == name)
            .ok_or_else(|| {
                refusal(
                    words::NO_SUCH_ENTRY,
                    format!("the e-sign pack has no entry {name}"),
                )
            })?;
        if name == &verbs::SEAL_STEP {
            return self.seal_step(cx, view, core, input);
        }
        let args = read_input(verb, &cx.place, input)?.args;
        match name {
            n if n == &verbs::DRAFT => self.draft(cx, view, core, decode(&args, "the draft")?),
            n if n == &verbs::FIELDS_PLACE => {
                self.place_fields(cx, view, core, decode(&args, "the fields")?)
            }
            n if n == &verbs::RECIPIENTS_SET => {
                self.set_recipients(cx, view, core, decode(&args, "the recipients")?)
            }
            n if n == &verbs::DRAFT_DISCARD => {
                self.discard(cx, view, core, decode(&args, "the request")?)
            }
            n if n == &verbs::SEND => self.send(cx, view, core, decode(&args, "the request")?),
            n if n == &verbs::EXTEND => {
                self.extend(cx, view, core, decode(&args, "the new window")?)
            }
            n if n == &verbs::VOID => self.void(cx, view, core, decode(&args, "the void")?),
            n if n == &verbs::RESEAL => self.reseal(cx, view, core, decode(&args, "the request")?),
            n if n == &verbs::SIGN => self.sign(cx, view, core, decode(&args, "the sign act")?),
            n if n == &verbs::SIGNATURE_PUT => {
                self.put_signature(cx, view, core, decode(&args, "the signature image")?)
            }
            n if n == &verbs::EXPIRE => self.expire(cx, view, core, input, &args),
            n if n == &verbs::READ => self.read(cx, view, core, decode(&args, "the request")?),
            n if n == &verbs::LIST => self.list(cx, view, core),
            n if n == &verbs::VERIFY => self.verify(cx, view, core, decode(&args, "the item")?),
            n if n == &verbs::ITEM_READ => {
                self.read_item(cx, view, core, decode(&args, "the stretch")?)
            }
            n if n == &verbs::SEALED_READ => {
                self.read_sealed(cx, view, core, decode(&args, "the stretch")?)
            }
            _ => Err(refusal(
                words::NO_SUCH_ENTRY,
                format!("the e-sign pack has no entry {name}"),
            )),
        }
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
