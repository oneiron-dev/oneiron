//! `fold.compact` and the owed work `fold.write`. The ask is a row of the run (its note joins an earlier waiting
//! ask's, as the old ledger did). ONE fold is in flight for a run, not one fold ever (old `compaction/driver/mod.rs`
//! lines 609 to 615): the ask that owes the work is marked in flight and the work is keyed by that ask's own row,
//! so each fold is a new piece of work; an ask made while one is in flight waits, and the landing or the give-up
//! of the fold in flight owes the next. The work's order carries each folded turn's version as read: a turn gone
//! or changed before the landing ends the work and nothing lands (the epoch's batch expects every source at the
//! version read).

use super::ledger_rows::{StubEpoch, StubRow, advance_handle_high_water, new_key, run_rows};
use super::seat_sources::{
    SlotKind, VectorView, band_of_rows, inspect_vector, memory_sources_for_lineage,
    validate_turns_keys,
};
use super::{Call, output, unreadable};
use crate::declaration::{WRITER_FILE, WRITER_TEXT};
use crate::fold_ledger::FoldRecord;
use crate::forms::board_forms::FoldArgs;
use crate::forms::{CompactArgs, CompactAsked, LandOrder, Landing, StubPut, WriteOrder, Written};
use crate::model_forms::{Bind, CallAnswered, CallAsked, Finish, Message, Part, Role};
use crate::summary_checks::{self, CheckPolicy, SealedSpan, SummaryCheck};
use crate::{board, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::conversation::{MessageBody, TABLE_MESSAGE, fits_its_form, turn_key};
use core_pack_api::rows::memory::{
    EntityId, NewEntity, RecordBody, Source, TABLE_ENTITY, WriterClass,
};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey};
use core_pack_api::{ActInput, Answer, InnerCall, NextMove, WorkTry};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The agent's ask to fold at the next breakpoint, a row of `fold.run_state`: the FLIGHT state of the
/// run's fold, and no word of content (keys, ids, a flag). It is written from nothing, so a redaction of a turn seals
/// none of it and the pack's own acts end it; the asker's note stands in its own row ([`AskNote`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct CompactAsk {
    pub run: Id,
    pub asked_on: Vec<RowKey>,
    /// This ask owes the fold in flight (its work is keyed by this row's key).
    pub in_flight: bool,
    /// Who asked: whose kept frames of the folded turns its fold folds (`WriteOrder::reader`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asker: Option<Id>,
}

/// The asker's note of one ask, in its own row of `fold.pending` written from the turns the ask was made on (the
/// note may quote any of them): an erase of one takes it, a redaction seals it, and neither touches the flight. A note
/// joined from earlier asks is written from every list those asks were made on (`sources`, kept so that a note owed
/// again under a new key is written from all of them again). The note never goes to the writer (`land_fold`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct AskNote {
    pub run: Id,
    pub note: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<RowKey>,
}

/// The key of the note of the ask at `ask`: outside the run's prefix, so no scan of the run's asks or marks reads it.
fn note_key(ask: &RowKey) -> RowKey {
    RowKey::new(kinds::PENDING, [b"note/".as_slice(), &ask.key].concat())
}

/// The note of the ask at `ask` and the rows it is written from, as this act's view gives it (none when it has none
/// or is not shown); a note stored before `sources` was kept is written from `asked_on`.
fn note_of(call: &Call<'_>, ask: &RowKey, asked_on: &[RowKey]) -> Option<(String, Vec<RowKey>)> {
    let note = call
        .view
        .get(&note_key(ask))
        .and_then(|row| row.read_in_form::<AskNote>().ok())?;
    Some((
        note.note,
        if note.sources.is_empty() {
            asked_on.to_vec()
        } else {
            note.sources
        },
    ))
}

/// Every row of `lists` once, in the order first named.
fn union_of<'a>(lists: impl IntoIterator<Item = &'a [RowKey]>) -> Vec<RowKey> {
    let mut all: Vec<RowKey> = Vec::new();
    for key in lists.into_iter().flatten() {
        if !all.contains(key) {
            all.push(key.clone());
        }
    }
    all
}

/// The ask at `key` deleted, with its note where this act is shown it: a sealed note stays sealed, for the Owner to
/// open. Memory's delete of the pack's own row (`MemoryCalls::delete_own_kind`), so each row's lineage goes with it.
fn delete_ask(call: &Call<'_>, key: &RowKey) -> Result<Batch, Refusal> {
    let memory = call.core.memory();
    let batch = memory.delete_own_kind(call.view, &call.writer(), key)?;
    if call.view.get(&note_key(key)).is_some() {
        Ok(batch.and(memory.delete_own_kind(call.view, &call.writer(), &note_key(key))?))
    } else {
        Ok(batch)
    }
}

/// The run's asks to fold at the call's place.
fn asks_of(call: &Call<'_>, run: Id) -> Vec<(RowKey, CompactAsk)> {
    call.view
        .scan(&kinds::RUN_STATE, &super::ledger_rows::prefix(run))
        .into_iter()
        .filter(|(_, row): &(Vec<u8>, Row)| {
            row.place.is_inside(&call.cx.place) && row.kind == kinds::RUN_STATE
        })
        .filter_map(|(key, row)| {
            row.read_in_form::<CompactAsk>()
                .ok()
                .filter(|ask| ask.run == run)
                .map(|ask| (RowKey::new(kinds::RUN_STATE, key), ask))
        })
        .collect()
}

/// The newest steps that stay raw (`fold.hot_steps`).
pub(crate) fn hot_steps(call: &Call<'_>) -> u64 {
    match call.cx.settings.get(&keys::HOT_STEPS) {
        Some(Value::Int(steps)) => u64::try_from(*steps).unwrap_or(0),
        _ => crate::declaration::HOT_STEPS as u64,
    }
}

/// The order of the next fold over `turns`: the turns from `from` to the last before the hot tail, each at its
/// version as this act reads it, and the ask that owes it, by key: keys and versions only, no word of any row.
/// In a mixed Talk + `loop.step` eligible prefix, stops the Talk group at its last complete turn before the first
/// private `loop.step`; never splits a Talk turn in half; never rewrites an ordinary private request as public-only.
/// `None` when nothing is left to fold.
fn order_over(
    call: &Call<'_>,
    run: Id,
    turns: Vec<RowKey>,
    from: u64,
    ask: RowKey,
    reader: Option<Id>,
) -> Result<Option<WriteOrder>, Refusal> {
    validate_turns_keys(run, &turns)?;
    let bounds = crate::log_coverage::hot_policy_bounds(turns.len(), hot_steps(call));
    let Some(mut last) = bounds.max_cold_end else {
        return Ok(None);
    };
    if from > last {
        return Ok(None);
    }
    let vector = inspect_vector(call, run, &turns)?;
    // Mixed Talk + `loop.step` prefix: stop the leading Talk group at the position before the first `loop.step`.
    if from < last && turns[from as usize].table == TABLE_MESSAGE {
        if let Some(rel) = turns[(from as usize + 1)..=(last as usize)]
            .iter()
            .position(|key| key.table == crate::loop_step::STEP)
        {
            last = from + rel as u64;
        }
    }
    // Never start or end mid-Talk-turn; if the hot-policy cut fell mid-Talk-turn, back up to the last complete turn.
    if turns[from as usize].table == TABLE_MESSAGE && call.view.get(&turns[from as usize]).is_some()
    {
        let starts_complete = matches!(
            vector.slot(from),
            Some(SlotKind::TalkMessage(msg)) if msg.complete_group.is_some_and(|(g_start, _)| g_start == from)
        );
        if !starts_complete {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                "cannot compact starting in the middle of or on an incomplete Talk turn",
            ));
        }
    }
    if turns[last as usize].table == TABLE_MESSAGE && call.view.get(&turns[last as usize]).is_some()
    {
        match vector.slot(last) {
            Some(SlotKind::TalkMessage(msg)) => match msg.complete_group {
                Some((g_start, g_end)) if g_end > last => {
                    let Some(prev) = g_start.checked_sub(1).filter(|prev| *prev >= from) else {
                        return Ok(None);
                    };
                    last = prev;
                }
                Some(_) => {}
                None => {
                    return Err(Refusal::new(
                        words::INPUT_UNREADABLE,
                        "cannot compact half of or an incomplete Talk turn",
                    ));
                }
            },
            _ => {
                return Err(Refusal::new(
                    words::INPUT_UNREADABLE,
                    "cannot compact an unreadable Talk message",
                ));
            }
        }
    }
    let span = &turns[from as usize..=last as usize];
    let mut versions = Vec::with_capacity(span.len());
    for (offset, turn) in span.iter().enumerate() {
        let pos = from + offset as u64;
        let row = call.view.get(turn).ok_or_else(|| {
            Refusal::new(
                words::SOURCE_GONE,
                "a turn of the span is not shown to this act",
            )
        })?;
        if turn.table == TABLE_MESSAGE {
            let Ok(msg) = row.read_in_form::<MessageBody>() else {
                return Err(unreadable("a Talk message"));
            };
            if !fits_its_form(turn, &row.body) {
                return Err(unreadable("a Talk message"));
            }
            let tkey = turn_key(msg.conversation, msg.turn);
            if call.view.get(&tkey).is_none() {
                return Err(Refusal::new(
                    words::SOURCE_GONE,
                    "a Talk turn header of the span is not shown to this act",
                ));
            }
            let complete_inside = matches!(
                vector.slot(pos),
                Some(SlotKind::TalkMessage(slot))
                    if slot.complete_group.is_some_and(|(g_start, g_end)| g_start >= from && g_end <= last)
            );
            if !complete_inside {
                return Err(Refusal::new(
                    words::INPUT_UNREADABLE,
                    "cannot compact half of or an incomplete Talk turn",
                ));
            }
        }
        versions.push(row.version());
    }
    Ok(Some(WriteOrder {
        run,
        turns,
        from,
        through: last,
        versions,
        reader,
        asks: vec![ask],
    }))
}

/// The ask's flight row put at its key, written from nothing (it holds no word).
fn put_ask(
    call: &Call<'_>,
    key: RowKey,
    place: core_pack_api::rows::scope::Place,
    ask: &CompactAsk,
) -> Result<Batch, Refusal> {
    let draft = Draft::in_form(key, kinds::RUN_STATE, place, ask)
        .map_err(|_| unreadable("the ask's row"))?;
    call.core.memory().put_table_row(
        call.view,
        call.kind(&kinds::RUN_STATE),
        &call.writer(),
        draft,
        &[],
    )
}

/// The note of the ask at `ask` put in its own row, written from `sources` (every list of turns its words were asked
/// on). A SEALED source refuses the put `fold.span_sealed`: nothing is written from a sealed row.
fn put_note(
    call: &Call<'_>,
    ask: &RowKey,
    place: core_pack_api::rows::scope::Place,
    run: Id,
    note: String,
    sources: Vec<RowKey>,
) -> Result<Batch, Refusal> {
    band_of_rows(call, &sources)?;
    let lineage_sources = memory_sources_for_lineage(call, run, &sources)?;
    let draft = Draft::in_form(
        note_key(ask),
        kinds::PENDING,
        place,
        &AskNote { run, note, sources },
    )
    .map_err(|_| unreadable("the ask's note"))?;
    call.core.memory().put_table_row(
        call.view,
        call.kind(&kinds::PENDING),
        &call.writer(),
        draft,
        &lineage_sources,
    )
}

/// The answer that owes `order`: the work keyed by the ask's own row, so a run folds again after a fold ended.
fn owing(answer: Answer, order: &WriteOrder) -> Answer {
    answer.enqueuing(verbs::WRITE, &order.asks[0].key, output(order))
}

/// `fold.compact`: records the ask and owes the work `fold.write` over the turns past the standing epoch and before
/// the hot tail. With nothing to fold, or with a fold of the run in flight, the ask stands and no work is owed now.
pub(crate) fn compact(call: &Call<'_>, args: CompactArgs) -> Result<Answer, Refusal> {
    let rows = run_rows(call, args.run);
    let asks = asks_of(call, args.run);
    let in_flight = asks.iter().find(|(_, ask)| ask.in_flight);
    // A second ask before its fold starts joins its note to the waiting one (old `folds.rs`, `SelfFoldCall::Compact`);
    // the ask in flight keeps its own, in its own row.
    let waiting: Vec<&(RowKey, CompactAsk)> =
        asks.iter().filter(|(_, ask)| !ask.in_flight).collect();
    // An earlier note one of whose sources is sealed since is not joined (nothing is written from a sealed row): it
    // would refuse every later ask of the run, even one with no note of its own, and leave the run stuck.
    let earlier: Vec<(String, Vec<RowKey>)> = waiting
        .iter()
        .filter_map(|(key, ask)| note_of(call, key, &ask.asked_on))
        .filter(|(_, sources)| band_of_rows(call, sources).is_ok())
        .collect();
    let noted_on = union_of(
        earlier
            .iter()
            .map(|(_, sources)| sources.as_slice())
            .chain([args.turns.as_slice()]),
    );
    let note = earlier
        .into_iter()
        .map(|(note, _)| note)
        .chain(args.note)
        .reduce(|a, b| format!("{a}\n{b}"));
    if args.turns.is_empty() {
        return Err(Refusal::new(
            words::INPUT_UNREADABLE,
            "an ask to fold names the log's turns; this one names none",
        ));
    }
    validate_turns_keys(args.run, &args.turns)?;
    let mut batch = Batch::new();
    for (key, _) in &waiting {
        batch = batch.and(delete_ask(call, key)?);
    }
    // Until talk and loop.steps read the log (G82), the caller's list is held to what each standing epoch was
    // written from: the span of an epoch names the same turns in this list (as `fold.stub.put` holds a mark's).
    for (_, stub) in &rows.stubs {
        if let Some(epoch) = &stub.epoch {
            if super::ledger_rows::span_sources(&args.turns, epoch.from, epoch.through)
                .ok()
                .as_ref()
                != Some(&stub.sources)
            {
                return Err(Refusal::new(
                    words::STALE_REQUEST,
                    format!(
                        "the log's turns t{}–t{} are not those epoch {} was written from",
                        epoch.from, epoch.through, epoch.number
                    ),
                ));
            }
        }
    }
    let key = new_key(kinds::RUN_STATE, args.run, call.cx.act);
    let from = rows.prefix_end().map_or(0, |end| end.saturating_add(1));
    let asker = Some(call.cx.for_whom.id);
    // The fold in flight is owed again under its own key: the core makes nothing for work that is queued or open,
    // and asks again work its entry refused for good. A try the Gate ended `gate.work_entry_guarded` (its held call
    // ended `gate.envelope_changed`) stays queued: that word is declared taken again, and the core tries it after its
    // back-off. Work cancelled for good is not asked again.
    let (order, again) = match in_flight {
        Some((owed, _))
            if call
                .core
                .work_not_asked_again(&verbs::WRITE, &owed.key)
                .is_some() =>
        {
            (None, None)
        }
        Some((owed, ask)) => (
            None,
            order_over(
                call,
                args.run,
                ask.asked_on.clone(),
                from,
                owed.clone(),
                ask.asker.or(asker),
            )
            .ok()
            .flatten(),
        ),
        None => (
            order_over(call, args.run, args.turns.clone(), from, key.clone(), asker)?,
            None,
        ),
    };
    let ask = CompactAsk {
        run: args.run,
        asked_on: args.turns,
        in_flight: order.is_some(),
        asker,
    };
    batch = batch.and(put_ask(call, key.clone(), call.cx.place, &ask)?);
    if let Some(note) = note {
        batch = batch.and(put_note(
            call,
            &key,
            call.cx.place,
            args.run,
            note,
            noted_on,
        )?);
    }
    let folds = rows.marks.iter().map(|(_, row)| row.mark.fold).collect();
    let answer = Answer {
        output: output(&CompactAsked { folds }),
        batch,
        ..Answer::default()
    };
    Ok(match order.or(again) {
        Some(order) => owing(answer, &order),
        None => answer,
    })
}

/// The asks of `order` go (the old ledger took an ask when its fold started) and an ask that waited while it was in
/// flight is owed next, from `from` (past the epoch just landed, or where the ended fold began). An ask whose next
/// span cannot be read waits for the next `fold.compact`. At a landing (`landed`, the span's sources) the waiting
/// ask is held to the epoch that just landed: its list names the same turns at that span, or it is not owed and
/// waits (old `compaction/driver/mod.rs` 609 to 615: nothing begins while the log disagrees with the watermark).
fn answered_and_next(
    call: &Call<'_>,
    order: &WriteOrder,
    from: u64,
    landed: Option<&[RowKey]>,
    mut answer: Answer,
) -> Result<Answer, Refusal> {
    let asks = asks_of(call, order.run);
    for (key, _) in asks.iter().filter(|(key, _)| order.asks.contains(key)) {
        answer.batch = std::mem::take(&mut answer.batch).and(delete_ask(call, key)?);
    }
    let Some((key, ask)) = asks
        .iter()
        .find(|(key, ask)| !ask.in_flight && !order.asks.contains(key))
        .cloned()
    else {
        // At a landing cut before the end of its ask's span, the rest is owed next under the same ask, at a new row
        // (old `compaction_host/pending.rs` left it for the next pass): the work in flight is open, so its own key
        // would make nothing. A landing at the span's end leaves nothing to fold, and the ask goes.
        let Some((owed, ask)) = asks
            .into_iter()
            .find(|(key, _)| landed.is_some() && order.asks.first() == Some(key))
        else {
            return Ok(answer);
        };
        let key = new_key(kinds::RUN_STATE, order.run, call.cx.act);
        let Ok(Some(next)) = order_over(
            call,
            order.run,
            ask.asked_on.clone(),
            from,
            key.clone(),
            ask.asker.or(order.reader),
        ) else {
            return Ok(answer);
        };
        let note = note_of(call, &owed, &ask.asked_on);
        answer.batch = std::mem::take(&mut answer.batch).and(put_ask(
            call,
            key.clone(),
            call.cx.place,
            &CompactAsk {
                in_flight: true,
                ..ask.clone()
            },
        )?);
        // The note goes on with its ask, written from the same rows; a source sealed since keeps it from going on.
        if let Some(Ok(note)) = note
            .map(|(note, sources)| put_note(call, &key, call.cx.place, order.run, note, sources))
        {
            answer.batch = std::mem::take(&mut answer.batch).and(note);
        }
        return Ok(owing(answer, &next));
    };
    if landed.is_some_and(|span| {
        super::ledger_rows::span_sources(&ask.asked_on, order.from, order.through)
            .ok()
            .as_deref()
            != Some(span)
    }) {
        return Ok(answer);
    }
    let place = call.view.get(&key).map_or(call.cx.place, |row| row.place);
    let Ok(Some(next)) = order_over(
        call,
        order.run,
        ask.asked_on.clone(),
        from,
        key.clone(),
        ask.asker.or(order.reader),
    ) else {
        return Ok(answer);
    };
    answer.batch = std::mem::take(&mut answer.batch).and(put_ask(
        call,
        key,
        place,
        &CompactAsk {
            in_flight: true,
            ..ask
        },
    )?);
    Ok(owing(answer, &next))
}

/// The default role the writer's call is bound by when `fold.writer` is `"auto"`, empty, or unset.
const WRITER_ROLE: &str = "compaction";

/// Resolves the writer role from `fold.writer` (`keys::WRITER`).
/// Whether the writer's role is served on this machine only, as the hub's `model.offers` answers in this act (G109, good
/// defaults B11): every offer that can serve the writer's call runs here. A refused or unreadable answer proves nothing.
pub(super) fn writer_served_at_home(call: &Call<'_>) -> bool {
    let asked = forms_model_call::OffersAsked {
        bind: Bind::Role(writer_role(call)),
        kind: forms_model_call::CallKind::Generate,
    };
    let Ok(args) = postcard::to_allocvec(&asked) else {
        return false;
    };
    let input = ActInput {
        args,
        ..ActInput::default()
    }
    .encode();
    match call.core.call_verb(&crate::hub::OFFERS, &input) {
        // The answer's first part is `OffersShown`: a reader of it alone reads the same.
        InnerCall::Done(bytes) => postcard::from_bytes::<forms_model_call::OffersShown>(&bytes)
            .is_ok_and(|shown| forms_model_call::served_on_this_machine_only(&shown)),
        _ => false,
    }
}

fn writer_role(call: &Call<'_>) -> String {
    match call.cx.settings.get(&keys::WRITER) {
        Some(Value::Text(role)) => {
            let trimmed = role.trim();
            if trimmed.is_empty() || trimmed == "auto" {
                WRITER_ROLE.to_owned()
            } else {
                trimmed.to_owned()
            }
        }
        _ => WRITER_ROLE.to_owned(),
    }
}

/// Builds [`CheckPolicy`] from `fold.tries` and `fold.check` (`keys::CHECK`), keeping
/// [`CheckPolicy::default()`] for any key that is omitted or not a valid integer.
fn check_policy(call: &Call<'_>, tries: u32) -> CheckPolicy {
    let mut policy = CheckPolicy {
        tries,
        ..CheckPolicy::default()
    };
    let Some(Value::Map(map)) = call.cx.settings.get(&keys::CHECK) else {
        return policy;
    };
    let int = |key: &str| map.get(key).and_then(Value::as_int);
    if let Some(tokens) = int("min_tokens").and_then(|v| u64::try_from(v).ok()) {
        policy.floor_tokens = tokens;
    }
    if let Some(percent) = int("max_repeated_line_percent") {
        policy.max_repeated_line_share = percent.clamp(0, 100) as f64 / 100.0;
    }
    if let Some(repeats) = int("max_consecutive_repeats").and_then(|v| usize::try_from(v).ok()) {
        policy.max_consecutive_repeats = repeats;
    }
    if let Some(percent) = int("min_distinct_word_percent") {
        policy.min_distinct_token_share = percent.clamp(0, 100) as f64 / 100.0;
    }
    if let Some(words) = int("distinct_min_words").and_then(|v| usize::try_from(v).ok()) {
        policy.distinct_min_tokens = words;
    }
    policy
}

/// A token, counted from above (one byte a token: the chief's ruling (e), until the core counts).
fn tokens(text: &str) -> u64 {
    text.len() as u64
}

/// One try of the work `fold.write`. The work makes no call that may be held: a try cannot wait on a held act
/// (core-pack-api's `NextMove`: waiting ends the try `gate.work_entry_guarded`), and an unkept answer is handed to no
/// try. So the writer's paid call is made by the pack's own act `fold.land`, which this try calls with the order:
/// that act waits on the writer's call when it is held, receives its unkept answer after the Owner's yes, and lands
/// the epoch with the stub of its span in its own batch. EVERY try walks the chain of attempts from the first:
/// attempt 1 is `fold.land` with no failed check, and each kept `Again(check)` calls attempt k+1 with that check, in
/// the same try, up to `fold.tries` and never past it. Attempt k's request and its place among this try's calls are
/// the same in every try, so a held or done attempt is found again (the core names an inner act of a work by the
/// work, the request and its number among the try's calls): a try after a guarded one asks nothing new.
pub(crate) fn write(call: &Call<'_>, input: &[u8]) -> Result<Answer, Refusal> {
    let tried = WorkTry::read(input)?;
    let order: WriteOrder =
        postcard::from_bytes(&tried.bytes).map_err(|_| unreadable("the order of the fold"))?;
    let span = order
        .turns
        .get(order.from as usize..=order.through as usize)
        .filter(|span| span.len() == order.versions.len())
        .ok_or_else(|| unreadable("the order's span"))?;
    // A fold that ends unlanded answers its asks and owes the one that waited, from where it began.
    let give_up = |word| {
        answered_and_next(
            call,
            &order,
            order.from,
            None,
            Answer::default().then(NextMove::GiveUp { word }),
        )
    };
    // A span that has its epoch is never written again (old `compaction/tables.rs`: no second epoch for a span);
    // what is left of the work is the board's fold, piece by piece. A try after a held board fold is handed no
    // `left` and starts again at the first piece: the board passes over a frame it folded already.
    // The epoch may end before the order's `through` (the cut, below): this fold's is the one its own ask landed,
    // written from exactly the first turns of its span; its span is what the board folds. Another order's epoch is
    // never taken for this one's.
    let own = |row: &StubRow| {
        row.ask.is_some()
            && row.ask.as_ref() == order.asks.first()
            && span.get(..row.sources.len()) == Some(row.sources.as_slice())
    };
    let landed = run_rows(call, order.run).stubs.iter().find_map(|(_, row)| {
        row.epoch
            .as_ref()
            .filter(|epoch| own(row) && epoch.from == order.from && epoch.through <= order.through)
            .map(|epoch| epoch.through)
    });
    let board_from = tried
        .left
        .as_deref()
        .and_then(|left| left.strip_prefix(BOARD_STEP))
        .map(|rest| <[u8; 8]>::try_from(rest).map_or(0, u64::from_be_bytes));
    if landed.is_some() || board_from.is_some() {
        // A board step that finds no epoch (an erase took it after the landing or between two pieces) ends the work
        // and folds nothing: the uncut order's `through` is no epoch's, and no frame past the cut goes on its word.
        let Some(through) = landed else {
            return Ok(Answer::default());
        };
        let folded = usize::try_from(through - order.from)
            .map_or(span.len(), |last| last.saturating_add(1))
            .min(span.len());
        return board_fold(call, &order, &span[..folded], board_from.unwrap_or(0));
    }
    // A retry names the check the attempt before failed (old `engine_executor/compaction_host.rs`) and the
    // ATTEMPT's number, never the try's.
    let mut failed = None;
    // `fold.tries` 0 makes no attempt: the walk asks nothing and the fold ends `fold.kept_raw`.
    for number in 1..=tries_of(call) {
        let land = LandOrder {
            order: order.clone(),
            failed: failed.take(),
            number,
        };
        match call.core.call_verb(
            &verbs::LAND,
            &ActInput {
                args: output(&land),
                ..ActInput::default()
            }
            .encode(),
        ) {
            InnerCall::Done(bytes) => match postcard::from_bytes::<Landing>(&bytes)
                .map_err(|_| unreadable("the landing"))?
            {
                // CHOICE[FOLD-12]: the folded turns' frames are folded by one owed call after the epoch's own commit:
                // the next try.
                Landing::Landed(written) => {
                    return Ok(Answer {
                        output: output(&written),
                        ..Answer::default()
                    }
                    .ending_in(words::LANDED)
                    .then(NextMove::TryAgainAfter {
                        after_ms: 0,
                        left: BOARD_STEP.to_vec(),
                    }));
                }
                Landing::Again(check) => failed = Some(check),
                // The act ended the fold with its word; the try answers its asks and owes the next with that word.
                Landing::GaveUp(word) => return give_up(word),
            },
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            InnerCall::DoneNotAtHand(_) | InnerCall::Refused(_) => {
                return give_up(words::WRITER_UNREACHABLE);
            }
        }
    }
    // The last attempt answers `GaveUp(fold.kept_raw)`, never `Again`; a `fold.tries` lowered between two attempts
    // ends the walk here, with no attempt past it asked.
    give_up(words::KEPT_RAW)
}

/// `fold.tries`, the attempts one fold makes (the pack's default where the Setting is unset).
fn tries_of(call: &Call<'_>) -> u32 {
    match call.cx.settings.get(&keys::TRIES) {
        Some(Value::Int(tries)) => u32::try_from(*tries).unwrap_or(0),
        _ => crate::declaration::TRIES as u32,
    }
}

/// `fold.land`, the act of the pack's own work `fold.write`. Its power is in no role, and the body answers
/// `fold.no_such_entry` to every caller but one: the pack's own act (`is_own_act_of`) whose CALLING BODY is this
/// pack's (`calling_pack`: a verb of another pack called inside an act of this pack, the board's or the hub's, is
/// refused), inside a try of `fold.write` (`run_of_act`, where the core names one). Every source is read again at its version: a turn gone or changed
/// ends the fold with nothing landed and the log whole. Then the writer's nested call (`model.generate.unkept`,
/// bound by the role `compaction`), the ported checks of its reply, and the epoch with the stub of its span in ONE
/// batch, this act's, that expects every turn at the version read. A writer's call held for an ask: this act waits
/// on it, runs again after the Owner's yes and receives the unkept answer (an act above a held call waits at any
/// depth, and the Gate hands an unkept answer once to the act that waits on it). A reply that fails its checks is
/// answered `Again` up to `fold.tries`, then the fold ends `fold.kept_raw` and the raw window stays. A fold that ends
/// unlanded answers `GaveUp(word)`, and the work's try answers its asks and owes the one that waited.
pub(crate) fn land_fold(call: &Call<'_>, args: LandOrder) -> Result<Answer, Refusal> {
    // The core tells `run_of_act` None to an act that was held or waited and runs later (shared core page 24, item
    // 4): the land act after the Owner's yes. A run named is the work's; NEED[FOLD-LAND-RUN-AFTER-HOLD].
    let in_the_work = call
        .core
        .run_of_act()
        .is_none_or(|run| run.kind == verbs::WRITE);
    if !call.cx.is_own_act_of(&crate::PACK)
        || call.core.calling_pack().as_ref() != Some(&crate::PACK)
        || !in_the_work
    {
        return Err(Refusal::new(
            words::NO_SUCH_ENTRY,
            "fold.land is the act of the pack's own work fold.write, called by its body",
        ));
    }
    let LandOrder {
        order,
        failed,
        number,
    } = args;
    let failed = failed.as_deref().and_then(|name| {
        SummaryCheck::ALL
            .iter()
            .copied()
            .find(|check| check.as_str() == name)
    });
    let span = order
        .turns
        .get(order.from as usize..=order.through as usize)
        .filter(|span| span.len() == order.versions.len())
        .ok_or_else(|| unreadable("the order's span"))?;
    // A give-up answers with its word and leaves the asks to the work's try, which answers them with that word: an
    // ask deleted here would withhold this act's kept answer, and every earlier attempt's, from the work's next try.
    let give_up = |word| {
        Ok(Answer {
            output: output(&Landing::GaveUp(word)),
            ..Answer::default()
        })
    };
    let Ok(()) = validate_turns_keys(order.run, &order.turns) else {
        return give_up(words::INPUT_UNREADABLE);
    };
    // Inspect ONLY `span` (never hot-tail or earlier-epoch rows) so `land_fold`'s read set and
    // held-call envelope never depend on rows outside the folded span.
    let Ok(vector) = inspect_vector(call, order.run, span) else {
        return give_up(words::INPUT_UNREADABLE);
    };
    let mut texts = Vec::with_capacity(span.len());
    // First positional use of each additional source. The request binds all of them;
    // the epoch takes only sources of the part actually kept after the pin cut.
    let mut supplemental: BTreeMap<RowKey, (Id, usize)> = BTreeMap::new();
    for (offset, (turn, version)) in span.iter().zip(&order.versions).enumerate() {
        let rel = offset as u64;
        let Some(row) = call.view.get(turn) else {
            // The ordering act saw this closed step. ReadersOfSources can withhold
            // the whole step from the pack's work when its source is SEALED.
            if turn.table == crate::loop_step::STEP
                && !call.core.memory().erase_recorded(call.view, turn, None)
            {
                return give_up(words::SPAN_SEALED);
            }
            return give_up(words::SOURCE_GONE);
        };
        if &row.version() != version {
            return give_up(words::STALE_REQUEST);
        }
        if turn.table == crate::loop_step::STEP {
            // Never cast `loop.step` to a record: it is not PUBLIC.
            let Ok(_) = band_of_rows(call, [turn]) else {
                return give_up(words::SPAN_SEALED);
            };
            let Some(SlotKind::ClosedStep(step)) = vector.slot(rel) else {
                return give_up(words::INPUT_UNREADABLE);
            };
            for source in &step.memory_sources {
                supplemental
                    .entry(source.key.clone())
                    .or_insert((source.version, offset));
            }
            // Keep the console on its own lines so failure pins remain verbatim.
            let projection = &step.projection;
            let header = serde_json::json!({
                "step": step.step,
                "reply": projection.reply,
                "end": projection.end,
            });
            texts.push(format!("{header}\n{}", projection.console));
        } else if turn.table == TABLE_MESSAGE {
            let Ok(msg) = row.read_in_form::<MessageBody>() else {
                return give_up(words::INPUT_UNREADABLE);
            };
            if !fits_its_form(turn, &row.body) {
                return give_up(words::INPUT_UNREADABLE);
            }
            let tkey = turn_key(msg.conversation, msg.turn);
            if call.view.get(&tkey).is_none() {
                return give_up(words::SOURCE_GONE);
            }
            let Some(SlotKind::TalkMessage(slot)) = vector.slot(rel) else {
                return give_up(words::INPUT_UNREADABLE);
            };
            let Some((g_start, _g_end)) = slot.complete_group else {
                return give_up(words::INPUT_UNREADABLE);
            };
            supplemental
                .entry(slot.turn_key.clone())
                .or_insert((slot.turn_version, offset));
            let content = if rel == g_start && !slot.turn_text.is_empty() {
                if slot.text.is_empty() {
                    slot.turn_text.clone()
                } else {
                    format!("{}\n{}", slot.turn_text, slot.text)
                }
            } else {
                slot.text.clone()
            };
            texts.push(content);
        } else if turn.table == core_pack_api::rows::memory::TABLE_RECORD {
            match row
                .read_in_form::<RecordBody>()
                .map(|body| body.text)
                .or_else(|_| row.read::<RecordBody>().map(|body| body.text).ok_or(()))
            {
                Ok(text) => texts.push(text),
                Err(()) => return give_up(words::INPUT_UNREADABLE),
            }
        } else {
            return give_up(words::INPUT_UNREADABLE);
        }
    }
    // The ask's note has no proven level and never goes to the writer. Handoffs have
    // their own visible, banded entities and travel only as bound sources of the epoch.
    if order.asks.iter().any(|ask| call.view.get(ask).is_none()) {
        return give_up(words::SOURCE_GONE);
    }
    let packets = super::packet::visible(call, order.run);
    for packet in &packets {
        supplemental.insert(packet.source.key.clone(), (packet.source.version, 0));
    }
    let Ok(band) = band_of_rows(call, span.iter().chain(supplemental.keys())) else {
        return give_up(words::SPAN_SEALED);
    };
    let band = packets
        .iter()
        .fold(band, |band, packet| band.max(packet.band));
    // NEEDS[R8-LEAVE-JUDGE]: FAIL CLOSED as claim-extraction does (need G109), opened at home only (good defaults B11,
    // 28 Dec 2026): a span public to every route goes to any writer; a private or unstamped span only where every
    // offer the writer's role can be served by runs on this machine (`model.offers` read in this act); a restricted
    // span, and any span off this machine, is kept raw, its work ended `fold.route_not_proved`. The one leave judge
    // replaces this line.
    let home = band > level::PUBLIC && writer_served_at_home(call);
    if !forms_model_call::may_hand_to_model(band, home) {
        return give_up(words::ROUTE_NOT_PROVED);
    }
    // Another order's epoch standing over any turn of this span: this order does not land and asks no writer (two
    // orders for one run cannot both land; the count's row in the landing batch holds the same for a race).
    if run_rows(call, order.run)
        .stubs
        .iter()
        .filter_map(|(_, row)| row.epoch.as_ref())
        .any(|epoch| epoch.from <= order.through && order.from <= epoch.through)
    {
        return give_up(words::STALE_REQUEST);
    }
    let share = match call.cx.settings.get(&keys::SUMMARY_SHARE) {
        Some(Value::Int(percent)) => *percent,
        _ => crate::declaration::SUMMARY_SHARE_PERCENT,
    };
    // The summary's budget the request carries: the share of the WHOLE span read (old `compaction_host/pending.rs`
    // held the pins to the driver's one budget). The cut: the span ends before the step whose pin does not fit it,
    // never at zero steps and never mid-Talk-turn; the order that lands is the cut one.
    let read_tokens: u64 = (order.from..)
        .zip(&texts)
        .map(|(step, text)| summary_checks::step_input_tokens(step, text, tokens))
        .sum();
    let budget = super::window::percent_of(read_tokens, share);
    let mut kept = summary_checks::steps_that_pin(
        &texts.iter().map(String::as_str).collect::<Vec<_>>(),
        budget,
        tokens,
    );
    if kept < span.len() {
        let cut_rel = (kept - 1) as u64;
        if let Some(SlotKind::TalkMessage(slot)) = vector.slot(cut_rel)
            && let Some((g_start, g_end)) = slot.complete_group
            && g_end > cut_rel
        {
            if g_start > 0 {
                kept = g_start as usize;
            } else {
                kept = (g_end + 1) as usize;
            }
        }
    }
    let kept_supplemental: Vec<_> = supplemental
        .iter()
        .filter(|(_, (_, first))| *first < kept)
        .map(|(key, (version, _))| (key.clone(), *version))
        .collect();
    // Every turn read shapes the request (the budget is the whole span's share), the turns past the cut too.
    let read = span;
    let (span, texts) = (&span[..kept], &texts[..kept]);
    let order = WriteOrder {
        through: order.from + kept as u64 - 1,
        versions: order.versions[..kept].to_vec(),
        ..order.clone()
    };
    let steps: Vec<(u64, &str)> = (order.from..)
        .zip(texts.iter().map(String::as_str))
        .collect();
    let span_tokens: u64 = steps
        .iter()
        .map(|(step, text)| summary_checks::step_input_tokens(*step, text, tokens))
        .sum();
    let tries = tries_of(call);
    // A retry's request names the check the try before failed and its number: an inner call is named by its caller
    // and the request, so a retry with the same request would find the earlier call again instead of asking anew.
    // The agent's note of its asks to fold, which old `driver/request.rs` sent, stays home (rule A, above).
    // The pins: each failed turn's first console line, kept word for word (old `compaction_host/pending.rs`); the
    // request carries them and the check fails a summary that drops one (old `compaction/gate.rs`).
    let pins = summary_checks::window_pins(texts.iter().map(String::as_str));
    // A first step whose pins alone pass the budget is folded alone, its summary's budget raised by its pins' lines.
    let pinned = tokens(&pins.join("\n"));
    let budget = if pinned > budget {
        budget.saturating_add(pinned)
    } else {
        budget
    };
    let mut request =
        summary_checks::request_input(order.from, &steps, &pins, None, budget, failed);
    if !packets.is_empty() {
        request["packets"] = packets
            .into_iter()
            .map(|packet| serde_json::Value::String(packet.text))
            .collect();
    }
    if failed.is_some() {
        request["try"] = serde_json::Value::from(number);
    }
    let request = request.to_string();
    // The instructions as they are in force now; where they are not to be had nothing is asked, and the window stays raw.
    let instruction = call.core.text_in_force(WRITER_FILE, WRITER_TEXT)?;
    let text = |text: &str| Part::Text {
        text: text.to_owned(),
        signature: None,
    };
    let asked = CallAsked {
        bind: if band > level::PUBLIC {
            Bind::Role(writer_role(call)).on_device()
        } else {
            Bind::Role(writer_role(call))
        },
        messages: vec![
            Message {
                role: Role::System,
                parts: vec![text(&instruction.text)],
            },
            Message {
                role: Role::User,
                parts: vec![text(&request)],
            },
        ],
        tools: Vec::new(),
        params: Default::default(),
        // The hub holds a reply to a schema of six keywords only; the reply's own checks are this pack's.
        schema: None,
        deadline: None,
        nobody_waits: true,
        voice: None,
    };
    // The chief's rule of 03:45: this call may be held, and it names in `ActInput::binds` every row its request is
    // made from, read in this act: every turn of the span read (the turns past the cut too: the budget the request
    // carries is the share of all of them), every header, step source and packet read, the ask's own row (its note's
    // row shapes no request), the vault's fork of the instructions where it keeps one, and the hub's fill turn at this place, the row its walk's attempts bind their fill to
    // (the hub marks `model.fill` nameable by its callers: one yes covers the walk and the fill). The Gate reads each
    // named row through this body's view (landing 70): a row changed or erased between the ask and the yes ends the
    // held call, and no request leaves. The stubs this act reads to number the epoch shape no request and are not named.
    let binds = read
        .iter()
        .chain(supplemental.keys())
        .chain(&order.asks)
        .chain(&instruction.read_from)
        .cloned()
        .chain([crate::hub::fill_turn(&call.cx.place)])
        .collect();
    let answered = match call.core.call_verb(
        &crate::hub::GENERATE_UNKEPT,
        &ActInput {
            args: output(&asked),
            binds,
            ..ActInput::default()
        }
        .encode(),
    ) {
        // The Gate keeps no answer of this verb: what is handed here was written in this run, whole.
        InnerCall::Done(bytes) => {
            postcard::take_from_bytes::<CallAnswered>(&bytes)
                .map_err(|_| unreadable("the writer's answer"))?
                .0
        }
        InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
        InnerCall::DoneNotAtHand(_) | InnerCall::Refused(_) => {
            return give_up(words::WRITER_UNREACHABLE);
        }
    };
    let reply: String = answered
        .parts
        .iter()
        .filter_map(|part| {
            if let Part::Text { text, .. } = part {
                Some(text.as_str())
            } else {
                None
            }
        })
        .collect();
    let sealed = SealedSpan {
        turn_start: order.from,
        last_turn: Some(order.through),
        watermark_turn: None,
        pins: &pins,
        summary_token_budget: budget,
        window_tokens: span_tokens,
    };
    let policy = check_policy(call, tries);
    let summary = match summary_checks::check_summary(
        &sealed,
        &reply,
        answered.finish == Finish::Stop,
        &policy,
        tokens,
    ) {
        Ok(summary) => summary,
        Err(failure) if number < tries => {
            return Ok(Answer {
                output: output(&Landing::Again(failure.check.as_str().to_owned())),
                ..Answer::default()
            });
        }
        Err(_) => return give_up(words::KEPT_RAW),
    };
    land(
        call,
        &order,
        span,
        &vector,
        &kept_supplemental,
        summary,
        band,
    )
}

/// The epoch and stub take the Memory lineage of every kept turn and handoff.
/// The batch expects every positional turn and supplemental source
/// at the version read: a row changed since makes the batch stale. The epoch carries `band`, the highest band of
/// what its summary was written from. Positional keys stay distinct in `StubRow::sources`.
fn land(
    call: &Call<'_>,
    order: &WriteOrder,
    span: &[RowKey],
    vector: &VectorView,
    kept_supplemental: &[(RowKey, Id)],
    summary: String,
    band: u8,
) -> Result<Answer, Refusal> {
    let rows = run_rows(call, order.run);
    // The run's count of epochs: its row is read at a version and put again in this batch at the next number, so two
    // orders for one run cannot both land (the second's batch finds the count changed and is stale), and the number
    // and watermark stay when an erase takes the epoch (a row of no word, written from nothing).
    let counted = call.view.get(&count_key(order.run));
    let count = counted
        .as_ref()
        .and_then(|row| row.read_in_form::<EpochCount>().ok());
    let standing = rows
        .stubs
        .iter()
        .filter_map(|(_, row)| row.epoch.as_ref().map(|epoch| epoch.number))
        .max()
        .unwrap_or(0);
    let number = count
        .as_ref()
        .map_or(0, |count| count.last)
        .max(standing)
        .saturating_add(1);
    let watermark = count
        .as_ref()
        .map_or(order.through, |count| count.watermark.max(order.through));
    let writer = call.writer();
    // The work is the pack's own act: its writer is the pack, which may label content only as the answer of
    // something outside (the writer's model is one). "Generated, under the run's person" is need G101.
    let source = match writer.writer.class {
        WriterClass::Agent => Source::Generated,
        _ => Source::ToolOutput,
    };
    // An epoch is one of its own by its run, its span and the ask its fold answers: never by its words. The ask's row
    // makes each fold's key new, so a span folded again after an erase took its epoch is not put at a key the erase
    // shut (`memory.not_shown`), which would end the work refused and leave its ask in flight.
    let ask = order
        .asks
        .first()
        .map(|ask| ask.key.as_slice())
        .unwrap_or_default();
    let origin = [
        b"fold.epoch/".as_slice(),
        &order.run.to_stored(),
        &order.from.to_be_bytes(),
        &order.through.to_be_bytes(),
        ask,
    ]
    .concat();
    // A loop.step is a pack row, not a Memory source. Its verified Memory rows
    // are supplemental; the step itself stays in the positional keys and expectations.
    let mut lineage_sources: Vec<_> = span
        .iter()
        .filter(|key| key.table != crate::loop_step::STEP)
        .cloned()
        .collect();
    for (supp_key, _) in kept_supplemental {
        if !lineage_sources.contains(supp_key) {
            lineage_sources.push(supp_key.clone());
        }
    }
    let new = NewEntity {
        origin,
        place: call.cx.place,
        label: format!("fold epoch {number}"),
        fields: Default::default(),
        level: band,
        document: Some(summary),
        source,
        written_from: lineage_sources.clone(),
    };
    let (EntityId(id), mut batch) =
        call.core
            .memory()
            .put_entity(call.view, call.kind(&kinds::EPOCH), &writer, new)?;
    let key = RowKey::by_id(TABLE_ENTITY, id);
    let epoch = StubEpoch {
        key: key.clone(),
        number,
        from: order.from,
        through: order.through,
    };
    let mut ledger = rows.ledger();
    ledger.last = ledger.last.saturating_add(1);
    // The summary's one copy is the epoch's document: the stub renders from it (old `folds.rs`: "its summary is the
    // only copy of its words").
    let record = FoldRecord {
        fold: ledger.last,
        from: order.from,
        through: order.through,
        summary: None,
        ids: Vec::new(),
        handles: vector.slots[..span.len()]
            .iter()
            .filter_map(|slot| match slot {
                SlotKind::ClosedStep(step) if !step.projection.console.is_empty() => {
                    Some(super::window::output_handle(step.step))
                }
                _ => None,
            })
            .collect(),
        kind: None,
        note: None,
        outputs: Vec::new(),
        marked_at: None,
    };
    let stub = StubRow {
        run: order.run,
        record,
        unfolds: Vec::new(),
        sources: span.to_vec(),
        epoch: Some(epoch),
        ask: order.asks.first().cloned(),
    };
    let stub_key = new_key(kinds::STUB, order.run, call.cx.act);
    let draft = Draft::in_form(stub_key.clone(), kinds::STUB, call.cx.place, &stub)
        .map_err(|_| unreadable("the stub's row"))?;
    batch = batch.and(call.core.memory().put_table_row(
        call.view,
        call.kind(&kinds::STUB),
        &writer,
        draft,
        &lineage_sources,
    )?);
    for (turn, version) in span.iter().zip(&order.versions) {
        batch = batch.expect(turn.clone(), Expected::Version(*version));
    }
    for (supp_key, supp_version) in kept_supplemental {
        batch = batch.expect(supp_key.clone(), Expected::Version(*supp_version));
    }
    let place = counted.as_ref().map_or(call.cx.place, |row| row.place);
    let draft = Draft::in_form(
        count_key(order.run),
        kinds::RUN_STATE,
        place,
        &EpochCount {
            run: order.run,
            last: number,
            watermark,
        },
    )
    .map_err(|_| unreadable("the run's count of epochs"))?;
    batch = batch.and(call.core.memory().put_table_row(
        call.view,
        call.kind(&kinds::RUN_STATE),
        &writer,
        draft,
        &[],
    )?);
    batch = batch.expect(
        count_key(order.run),
        counted.map_or(Expected::Absent, |row| Expected::Version(row.version())),
    );
    batch = batch.and(advance_handle_high_water(call, order.run, ledger.last)?);
    let written = Written {
        word: words::LANDED,
        epoch: Some(key),
        stubs: vec![StubPut {
            fold: ledger.last,
            key: stub_key,
        }],
    };
    let landed = Answer {
        output: output(&Landing::Landed(written)),
        batch,
        ..Answer::default()
    }
    .ending_in(words::LANDED);
    // The asks this fold answers go with the landing; an ask made while it was in flight is folded next.
    answered_and_next(
        call,
        order,
        order.through.saturating_add(1),
        Some(span),
        landed,
    )
}

/// A run's count of epochs: the last number given and the last turn any epoch covered (the watermark). Ids and
/// numbers, no word of content; a row of `fold.run_state` outside the run's prefix, written from nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct EpochCount {
    pub run: Id,
    pub last: u64,
    pub watermark: u64,
}

/// The key of a run's count of epochs.
fn count_key(run: Id) -> RowKey {
    RowKey::new(
        kinds::RUN_STATE,
        [b"epochs/".as_slice(), &run.to_stored()].concat(),
    )
}

/// What a landed fold leaves for the next try of its work: the owed call of the board's fold.
const BOARD_STEP: &[u8] = b"board.frame.fold";

/// The most turns one `board.frame.fold` takes: the board's own bound (shared/names/context-board.md, "At most 256
/// turns"; a longer list is refused whole).
const BOARD_PIECE: usize = 256;

/// The owed call: the board folds the reader's kept frames of the folded turns (`board.frame.fold`), one piece of
/// at most [`BOARD_PIECE`] turns a try, from the turn `from` of the span; the next piece's start is what the try
/// leaves. Held for a person when this pack's own work calls it (the board's G10): the try waits on it, and the
/// next try finds it.
fn board_fold(
    call: &Call<'_>,
    order: &WriteOrder,
    span: &[RowKey],
    from: u64,
) -> Result<Answer, Refusal> {
    let start = usize::try_from(from).unwrap_or(usize::MAX).min(span.len());
    let end = start.saturating_add(BOARD_PIECE).min(span.len());
    let args = FoldArgs {
        reader: order.reader,
        run: order.run,
        turns: span[start..end].to_vec(),
    };
    match call.core.call_verb(
        &board::FRAME_FOLD,
        &ActInput {
            args: output(&args),
            ..ActInput::default()
        }
        .encode(),
    ) {
        InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) if end < span.len() => {
            Ok(Answer::default().then(NextMove::TryAgainAfter {
                after_ms: 0,
                left: [BOARD_STEP, &(end as u64).to_be_bytes()].concat(),
            }))
        }
        InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(Answer::default()),
        InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
        InnerCall::Refused(_) => Ok(Answer::default().then(NextMove::GiveUp {
            word: words::BOARD_NOT_FOLDED,
        })),
    }
}
