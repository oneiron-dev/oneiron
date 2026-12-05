//! `health.style`: an agent's turns in the histories named, read through `import.read` with each turn's model, put
//! into one row of numbers per (agent, model, window), and a card `StyleDrift` when a number moves past
//! `health.style.drift_per_mille` between the rows of two models. The rows written before for the agent at the call's
//! place stand beside the new ones (a row of the same key is written again), so a switch is seen across runs.

use super::{HealthBody, NOT_SHOWN_WORDS, answer, card_key, encode, nested_read, unencodable, writer_of};
use crate::cards::{self, CardRow, Finding};
use crate::forms::{CardRef, DRIFTS_LEFT_LISTED_AT_MOST, LeftDrift, Sign, STYLE_DOCUMENTS_AT_MOST, StyleArgs, StyleRow, Styled, import};
use crate::style::{self, StyledTurn, Window};
use crate::{keys, kinds, others, receipts, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use std::collections::{BTreeMap, BTreeSet};
use core_pack_api::{ActContext, Answer, CoreCalls, HeldAct};

/// The speaker of an imported history whose turns are the agent's own.
const AGENT_SPEAKER: &str = "assistant";
/// The longest model's name a row keeps, in bytes; a turn stating a longer one counts as unstated (a row is small).
const MODEL_AT_MOST: usize = 200;
const STYLE_ROW: Purpose = Purpose::new("health.style_row");

impl HealthBody {
    pub(super) fn style(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: StyleArgs) -> Result<Answer, Refusal> {
        if args.documents.len() > STYLE_DOCUMENTS_AT_MOST {
            return Err(Refusal::new(words::INPUT_TOO_LARGE, format!("at most {STYLE_DOCUMENTS_AT_MOST} documents in one call")));
        }
        let Some(agent) = args.agent else {
            return answer(&Styled::default(), Batch::new());
        };
        // A history named twice is read once: its turns count once.
        let documents: BTreeSet<Id> = args.documents.iter().copied().collect();
        // The agent of a history is proved by a row, never by the caller's word (the second reading of w1): a history
        // counts as the agent's only when the agent itself imported it, as the Gate stamped its document.
        let proved = |d: &Id| view.get(&RowKey::by_id(TABLE_ENTITY, *d)).map(|row| row.stamp.who) == Some(agent);
        if let Some(document) = documents.iter().find(|d| !proved(d)) {
            return Err(Refusal::new(words::HISTORY_NOT_PROVED, format!("the history {document:?} was not imported by the agent named: its turns are not proved the agent's")));
        }
        let read = match read_turns(core, &documents)? {
            Ok(read) => read,
            Err(held) => return Ok(Answer::waiting_on(held)),
        };
        let mut out = Styled::default();
        let window_s = self.int(cx, &keys::REVIEW_WINDOW).max(1);
        let window_of = |at_ms: i64| at_ms.div_euclid(1000).div_euclid(window_s) * window_s;
        // The rows this call's histories reach: (window start, model).
        let mut reached: BTreeSet<(i64, &str)> = BTreeSet::new();
        for turn in read.iter().flat_map(|seen| &seen.turns).filter(|t| t.speaker == AGENT_SPEAKER) {
            match (&turn.model, turn.at_ms) {
                (Some(model), Some(at_ms)) if model.len() <= MODEL_AT_MOST => {
                    out.turns += 1;
                    reached.insert((window_of(at_ms), model));
                }
                _ => out.unstated += 1,
            }
        }
        // A row written again counts the histories of EVERY call that made it (the second reading of w3): the stored
        // row's own histories are read again beside this call's, so each is counted whole and once. A row naming a
        // history this act is not shown, or one no longer proved the agent's, cannot be counted whole: it is left. So
        // is a row whose re-read would pass the one ceiling of histories in an act (the second reading of w5: before,
        // the whole act was refused, for ever once a day's row passed it); the call's other rows are written.
        let stored = reached.iter().filter_map(|&(start_s, model)| {
            let stored = core.memory().sources_of(view, &style_key(agent, start_s, model))?;
            let histories = stored.shown.iter().map(|s| Id::from_stored(&s.key).filter(|d| s.table == TABLE_ENTITY && proved(d))).collect::<Option<Vec<Id>>>();
            Some(((start_s, model), histories.filter(|_| stored.not_shown == 0)))
        });
        let (again, left) = style::read_again_within(STYLE_DOCUMENTS_AT_MOST, &documents, stored);
        out.rows_left = left.len() as u32;
        let read_again = match read_turns(core, &again)? {
            Ok(read) => read,
            Err(held) => return Ok(Answer::waiting_on(held)),
        };
        // Each row is written from the documents whose turns it counts: their erase takes it (and its card).
        let (mut turns, mut written_from) = (Vec::new(), BTreeMap::<(i64, &str), BTreeSet<Id>>::new());
        for seen in read.iter().chain(&read_again) {
            for turn in seen.turns.iter().filter(|t| t.speaker == AGENT_SPEAKER) {
                let (Some(model), Some(at_ms)) = (&turn.model, turn.at_ms) else { continue };
                let at = (window_of(at_ms), model.as_str());
                if reached.contains(&at) && !left.contains(&at) {
                    written_from.entry(at).or_default().insert(seen.document);
                    turns.push(StyledTurn { agent, model, at_s: at_ms.div_euclid(1000), text: &turn.text });
                }
            }
        }
        let new = style::windows(&turns, window_s, &self.hedges(cx));
        // The agent's rows at the call's place: those stored, with each new one in place of a stored one of its key.
        let mut rows: Vec<Window> = view
            .scan(&kinds::TABLE_STYLE, &agent_prefix(agent))
            .into_iter()
            .filter(|(_, row)| row.kind == kinds::STYLE && row.place == cx.place)
            .filter_map(|(_, row)| row.read_in_form::<StyleRow>().ok())
            .map(|r| Window { agent: r.agent, model: r.model, start_s: r.window_s, first_s: r.first_s, numbers: r.numbers })
            .filter(|stored| !new.iter().any(|n| n.start_s == stored.start_s && n.model == stored.model))
            .chain(new.iter().cloned())
            .collect();
        rows.sort_by(|a, b| (a.first_s, &a.model, a.start_s).cmp(&(b.first_s, &b.model, b.start_s)));
        let kind = |name| self.declaration.kinds.iter().find(|k| k.name == name).expect("declared");
        let writer = writer_of(cx, core);
        let mut batch = Batch::new();
        for row in &new {
            let stored = StyleRow { agent, model: row.model.clone(), window_s: row.start_s, first_s: row.first_s, numbers: row.numbers };
            if view.get(&style_key(agent, row.start_s, &row.model)).and_then(|r| r.read_in_form::<StyleRow>().ok()).as_ref() == Some(&stored) {
                continue;
            }
            let draft = Draft::in_form(style_key(agent, row.start_s, &row.model), kinds::STYLE, cx.place, &stored).map_err(|_| unencodable())?;
            let sources: Vec<RowKey> = written_from.get(&(row.start_s, row.model.as_str())).into_iter().flatten().map(|&d| RowKey::by_id(TABLE_ENTITY, d)).collect();
            batch = batch.and(core.memory().put_table_row(view, kind(kinds::STYLE), &writer, draft, &sources)?);
            out.rows += 1;
        }
        let drift = self.int(cx, &keys::STYLE_DRIFT);
        let owners = core.owners().unwrap_or_default();
        let owner_copy = matches!(cx.settings.get(&keys::CARD_OWNER_COPY), Some(Value::Bool(true)));
        let reference = CardRef { agent, sign: Sign::StyleDrift, task: None };
        let key = card_key(&reference, cx.place);
        let mut card: Option<CardRow> = view.get(&key).and_then(|row| row.read_in_form::<CardRow>().ok());
        let before = card.clone();
        // The card's sources are every history its numbers came from: those it named before (a put again replaces
        // them), and each compared row's, stored rows included, so that the erase of any of them reaches the card.
        let mut sources: Vec<RowKey> = core.memory().sources_of(view, &key).map(|s| s.shown).unwrap_or_default();
        let (mut card_unwritable, mut found_drifts) = (false, Vec::new());
        for found in style::drifts(&rows, drift) {
            let (from, to) = (style_key(agent, found.before.1, &found.before.0), style_key(agent, found.after.1, &found.after.0));
            let finding = Finding {
                card: reference,
                measured: found.moved.iter().map(|m| m.by_per_mille).max().unwrap_or(0),
                dial: drift,
                evidence: vec![row_id(&from), row_id(&to)],
                diagnostic: None,
                seals: Vec::new(),
            };
            let (told, owner) = cards::route(&reference, None, None, owner_copy);
            let (mut merged, _) = cards::merge(card.take(), &finding, &told, owner, &owners, cx.at);
            merged.moved = found.moved;
            card = Some(merged);
            for (start_s, model) in [&found.before, &found.after].map(|(m, s)| (*s, m.as_str())) {
                let read = written_from.get(&(start_s, model));
                sources.extend(read.into_iter().flatten().map(|&d| RowKey::by_id(TABLE_ENTITY, d)));
                match core.memory().sources_of(view, &style_key(agent, start_s, model)) {
                    Some(stored) if stored.not_shown == 0 => sources.extend(stored.shown),
                    None if read.is_some() => {}
                    // A compared row names a history this act is not shown: the card could not name every history its
                    // numbers came from. It is left, standing or not, and never refuses the act (the second readings
                    // of w3 and w4).
                    _ => card_unwritable = true,
                }
            }
            out.drifts += 1;
            // Only a drift that touches a row of this call is listed, by its rows' ids (the second reading of w5).
            let this_calls = [&found.before, &found.after].iter().any(|(m, s)| written_from.contains_key(&(*s, m.as_str())));
            if this_calls && found_drifts.len() < DRIFTS_LEFT_LISTED_AT_MOST {
                found_drifts.push(LeftDrift { from: row_id(&from), to: row_id(&to) });
            }
        }
        if let Some(card) = card.filter(|c| before.as_ref().is_none_or(|b| CardRow { updated_at: b.updated_at, ..c.clone() } != *b)) {
            if !card_unwritable {
                let draft = Draft::in_form(key, kinds::CARD, cx.place, &card).map_err(|_| unencodable())?;
                sources.sort();
                sources.dedup();
                // The core's not-shown and erase words alone leave the card (a history it names, or the card that
                // stands, is not shown to this act, or an erase closed its key) and the call's rows are written all
                // the same, whoever calls; every other refusal refuses the act.
                match core.memory().put_table_row(view, kind(kinds::CARD), &writer, draft, &sources) {
                    Ok(written) => {
                        let done = Answer { output: encode(&out), batch: batch.and(written), ..Answer::default() };
                        return Ok(done.ending_in(receipts::CARD_OPENED));
                    }
                    Err(refusal) if NOT_SHOWN_WORDS.contains(&refusal.word.as_str()) => {}
                    Err(refusal) => return Err(refusal),
                }
            }
            // A left card reaches nobody: the answer names the drifts of this call it would have recorded, by ids.
            out.card_left = true;
            out.drifts_left_unlisted = out.drifts - found_drifts.len() as u32;
            out.drifts_left = found_drifts;
        }
        let done = Answer { output: encode(&out), batch, ..Answer::default() };
        Ok(if out.rows > 0 { done.ending_in(receipts::STYLED) } else { done })
    }

    /// The hedge list in force (`health.style.hedges`): its texts; a value of another type reads as the default.
    fn hedges(&self, cx: &ActContext) -> Vec<String> {
        let texts = |v: &Value| match v {
            Value::List(items) => Some(items.iter().filter_map(|i| if let Value::Text(t) = i { Some(t.clone()) } else { None }).collect()),
            _ => None,
        };
        cx.settings.get(&keys::STYLE_HEDGES).and_then(texts).unwrap_or_else(|| texts(&crate::declaration::hedges()).unwrap_or_default())
    }
}

/// The turns of each history, read through `import.read`; a read held for an answer is handed back as held.
fn read_turns(core: &dyn CoreCalls, documents: &BTreeSet<Id>) -> Result<Result<Vec<import::TurnsSeen>, HeldAct>, Refusal> {
    let mut read = Vec::new();
    for &document in documents {
        match nested_read::<_, import::ReadAnswer>(core, &others::IMPORT_READ, &import::Read::Turns { document })? {
            Ok(import::ReadAnswer::Turns(seen)) => read.push(seen),
            Ok(_) => return Err(Refusal::new(words::NESTED_CALL_REFUSED, "import.read did not answer turns")),
            Err(held) => return Ok(Err(held)),
        }
    }
    Ok(Ok(read))
}

/// `<agent>/style/`: the start of an agent's style rows.
fn agent_prefix(agent: Id) -> Vec<u8> {
    let mut key = agent.to_stored().to_vec();
    key.extend_from_slice(b"/style/");
    key
}

/// The key of a style row: `<agent>/style/<window start, big-endian>/<an id of the model's name>`, under the agent so
/// that it goes with the agent's erase. The name itself is not in the key: a receipt names the keys it changed, and
/// the name must go with the row.
pub fn style_key(agent: Id, window_s: i64, model: &str) -> RowKey {
    let mut key = agent_prefix(agent);
    key.extend_from_slice(&window_s.to_be_bytes());
    key.push(b'/');
    key.extend_from_slice(&Id::of(STYLE_MODEL, &[model.as_bytes()]).to_stored());
    RowKey::new(kinds::TABLE_STYLE, key)
}

const STYLE_MODEL: Purpose = Purpose::new("health.style_model");

/// A style row as a card's evidence: an id of its key.
fn row_id(key: &RowKey) -> Id {
    Id::of(STYLE_ROW, &[&key.key])
}
