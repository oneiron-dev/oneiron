//! The style numbers through the base host (the continuity plan's need N8): an imported history with each reply's
//! model, read by `health.style` through `import.read`.

use crate::{home, vault_place};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_agent_health::forms::*;
use core_pack_api::decls::setting::Value;
use pack_agent_health::{body, declaration, keys, kinds, verbs, words};
use std::collections::BTreeSet;
use pack_source_import::forms::{Adapter, Format, Read, ReadAnswer, Run};
use proofs_host::{Build, LetIn, Vault, done, refused};

const STYLE_TEST: Purpose = Purpose::new("health.style_test");

/// A Claude Code session log: the owner asks, the agent replies, `replies` times; the reply's text and model by its
/// number; one line a second.
fn session_log(replies: usize, reply: impl Fn(usize) -> (String, &'static str)) -> Vec<u8> {
    session_log_at(10, "s-1", replies, reply)
}

/// [`session_log`] from `hour` o'clock of the same day, as the session `session`.
fn session_log_at(hour: u32, session: &str, replies: usize, reply: impl Fn(usize) -> (String, &'static str)) -> Vec<u8> {
    let line = |n: usize, speaker: &str, message: String| {
        let parent = n.checked_sub(1).map_or("null".to_string(), |before| format!("\"t-{session}-{before}\""));
        let at = format!("2026-09-20T{hour:02}:{:02}:{:02}Z", n / 60, n % 60);
        format!(r#"{{"type":"{speaker}","uuid":"t-{session}-{n}","parentUuid":{parent},"sessionId":"{session}","timestamp":"{at}","message":{message}}}"#)
    };
    let mut lines = Vec::new();
    for i in 0..replies {
        lines.push(line(2 * i, "user", r#"{"role":"user","content":"Go on"}"#.to_string()));
        let (text, model) = reply(i);
        let message = format!(r#"{{"role":"assistant","model":"{model}","content":[{{"type":"text","text":"{}"}}]}}"#, text.replace('\n', "\\n"));
        lines.push(line(2 * i + 1, "assistant", message));
    }
    lines.join("\n").into_bytes()
}

/// A reply of `len` characters, with bold and a list when asked.
fn reply(len: usize, bold: bool) -> String {
    let marks = if bold { "**Verdict** first\n- one\n" } else { "" };
    format!("{marks}{}", "a".repeat(len - marks.len()))
}

/// 200 replies of model A (long, bold, a list), then 200 of model B (short, plain), in one window: two rows, and the
/// card of the drift names the numbers that moved, from what to what. A second run over the same turns writes nothing.
#[test]
fn two_hundred_long_bold_replies_of_one_model_then_two_hundred_short_of_another_make_two_rows_a_card_naming_what_moved_and_the_erase_of_the_history_takes_them() {
    let mut vault = Vault::open(Build::default().with_pack(pack_source_import::declaration(), pack_source_import::body()).with_pack(declaration(), body()));
    vault.install(&pack_source_import::declaration());
    vault.install(&declaration());
    let log = session_log(400, |i| if i < 200 { (reply(1_200, true), "stand-in-model-a") } else { (reply(300, false), "stand-in-model-b") });
    let scribe = vault.let_in_agent("Scribe", Some(home()));
    let document = imported_history(&mut vault, Some(&scribe), "s-1", log);

    let agent: Id = scribe.person.into();
    let args = StyleArgs { agent: Some(agent), documents: vec![document, document] };
    let styled: Styled = vault.owner(verbs::STYLE, &args, home());
    assert_eq!(styled, Styled { turns: 400, unstated: 0, rows: 2, drifts: 1, ..Styled::default() });

    let rows: Vec<StyleRow> = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::STYLE).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    vault.reopen();
    let numbers: Vec<(&str, u32, u64, u32, u32)> = rows.iter().map(|r| (r.model.as_str(), r.numbers.turns, r.numbers.median_chars, r.numbers.bold_per_mille, r.numbers.lists_per_mille)).collect();
    assert_eq!(numbers.len(), 2, "one row per (agent, model, window)");
    assert!(numbers.contains(&("stand-in-model-a", 200, 1_200, 1_000, 1_000)) && numbers.contains(&("stand-in-model-b", 200, 300, 0, 0)), "{numbers:?}");

    let cards = vault.owner::<_, Cards>(verbs::CARDS, &CardsArgs::default(), home()).cards;
    let card = cards.iter().find(|c| c.card.sign == Sign::StyleDrift).expect("a card of the drift");
    assert_eq!((card.card.agent, card.tone, card.state), (agent, Tone::OffCourse, CardState::Open));
    let moved: Vec<(StyleNumber, i64, i64)> = card.moved.iter().map(|m| (m.number, m.before, m.after)).collect();
    assert_eq!(moved, [(StyleNumber::MedianChars, 1_200, 300), (StyleNumber::BoldShare, 1_000, 0), (StyleNumber::ListShare, 1_000, 0)]);

    let again: Styled = vault.owner(verbs::STYLE, &args, home());
    assert_eq!((again.rows, again.drifts), (0, 1), "the same turns: no row written again, the same drift found");

    // The rows are written from the history: its erase, with this pack's body switched off, takes them and the card
    // written from them; no stored row holds the model's name after it.
    assert!(vault.tables_holding(b"stand-in-model-a").iter().any(|t| t.contains("health.style")), "the row holds the model's name before");
    vault.reopen();
    let off = core_pack::verbs::SWITCH_OFF;
    done(vault.owner_answer(off.clone(), &pack_agent_health::PACK, vault_place()), &off);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, document), home());
    let left: Vec<_> = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::STYLE || row.kind == kinds::CARD).collect();
    vault.reopen();
    assert!(left.is_empty(), "the history's erase took its style rows and their card: {left:?}");
    assert_eq!(vault.tables_holding(b"stand-in-model-a"), Vec::<String>::new());
}

/// One history imported as `session` by `by` (`None`: the Owner), who attaches the source, hands in the file and
/// runs the import (an agent's writes held for the Owner's confirm, as every agent's write). The document it landed as.
fn imported_history(vault: &mut Vault, by: Option<&LetIn>, session: &str, log: Vec<u8>) -> Id {
    use pack_source_import::{forms as si, kinds as sk, verbs as sv};
    if let Some(by) = by {
        vault.give(core_pack_api::decls::grant::Holder::person(by.person), None, &[sv::SOURCE_ATTACH, sv::UPLOAD_PUT], core_grant::Reach::At(home()));
    }
    let made = |vault: &mut Vault, kind: Name, verb: Name, args: &dyn erased::Args| {
        let before = ids_of_kind(vault, &kind);
        args.call(vault, by, verb.clone());
        let new: Vec<Id> = ids_of_kind(vault, &kind).difference(&before).copied().collect();
        assert_eq!(new.len(), 1, "{verb} made one row of {kind}");
        new[0]
    };
    let source = made(vault, sk::SOURCE, sv::SOURCE_ATTACH, &si::Attach { adapter: Adapter::Shipped(Format::ClaudeCodeLog), standing: false });
    let upload = made(vault, sk::UPLOAD, sv::UPLOAD_PUT, &si::UploadPut { bytes: log });
    made(vault, sk::DOCUMENT, sv::RUN, &Run { source, upload: Some(upload), file_stem: Some(session.into()), lose_unlanded: false })
}

/// The ids of the stored rows of `kind`, each keyed by its id alone.
fn ids_of_kind(vault: &mut Vault, kind: &Name) -> BTreeSet<Id> {
    let ids = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == *kind).filter_map(|(key, _)| Id::from_stored(&key.key)).collect();
    vault.reopen();
    ids
}

/// A write of a form by `who`, done or confirmed (`crate::done_or_confirmed`), for forms of several types.
mod erased {
    use super::*;
    pub trait Args {
        fn call(&self, vault: &mut Vault, who: Option<&LetIn>, verb: Name);
    }
    impl<T: serde::Serialize> Args for T {
        fn call(&self, vault: &mut Vault, who: Option<&LetIn>, verb: Name) {
            crate::done_or_confirmed(vault, who, verb, self, home());
        }
    }
}

/// The agent of a history is proved, never the caller's word (the second reading of w1): a history another agent
/// imported is not counted as the agent named; the call is refused and writes nothing. (The agent's own history is
/// counted: the test of the two hundred replies imports as the agent.)
#[test]
fn a_history_the_agent_named_did_not_import_is_refused_as_not_proved_and_writes_nothing() {
    let mut vault = Vault::open(Build::default().with_pack(pack_source_import::declaration(), pack_source_import::body()).with_pack(declaration(), body()));
    vault.install(&pack_source_import::declaration());
    vault.install(&declaration());
    let scribe = vault.let_in_agent("Scribe", Some(home()));
    let scribes = imported_history(&mut vault, Some(&scribe), "s-1", session_log(40, |i| if i < 20 { (reply(1_200, true), "stand-in-model-a") } else { (reply(300, false), "stand-in-model-b") }));
    let other = vault.let_in_agent("Other", Some(home()));
    let as_other = vault.owner_answer(verbs::STYLE, &StyleArgs { agent: Some(other.person.into()), documents: vec![scribes] }, home());
    assert_eq!(refused(as_other).word, words::HISTORY_NOT_PROVED, "another agent's history");
    let both = vault.owner_answer(verbs::STYLE, &StyleArgs { agent: Some(other.person.into()), documents: vec![scribes, scribes] }, home());
    assert_eq!(refused(both).word, words::HISTORY_NOT_PROVED, "named twice, still another agent's");
    let written: Vec<_> = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::STYLE || row.kind == kinds::CARD).collect();
    vault.reopen();
    assert!(written.is_empty(), "nothing written: {written:?}");
}

/// A drift between two STORED rows, found by a call that reads no history (the dial was lowered), opens a card that
/// names their history (the second reading of w1; before the mend no source was named and the act was refused), and
/// the erase of that history takes the card.
#[test]
fn a_drift_between_two_stored_rows_opens_a_card_naming_their_history_whose_erase_takes_it() {
    let mut vault = Vault::open(Build::default().with_pack(pack_source_import::declaration(), pack_source_import::body()).with_pack(declaration(), body()));
    vault.install(&pack_source_import::declaration());
    vault.install(&declaration());
    let scribe = vault.let_in_agent("Scribe", Some(home()));
    let first = imported_history(&mut vault, Some(&scribe), "s-1", session_log(40, |i| if i < 20 { (reply(1_200, true), "stand-in-model-a") } else { (reply(300, false), "stand-in-model-b") }));
    let agent: Id = scribe.person.into();
    done(vault.set(None, keys::STYLE_DRIFT, Value::Int(1_000_000)), &keys::STYLE_DRIFT);
    let quiet: Styled = vault.owner(verbs::STYLE, &StyleArgs { agent: Some(agent), documents: vec![first] }, home());
    assert_eq!((quiet.rows, quiet.drifts), (2, 0), "two rows, no drift past the raised dial");

    done(vault.set(None, keys::STYLE_DRIFT, Value::Int(100)), &keys::STYLE_DRIFT);
    let stored_only: Styled = vault.owner(verbs::STYLE, &StyleArgs { agent: Some(agent), documents: vec![] }, home());
    assert_eq!((stored_only.rows, stored_only.drifts), (0, 1));
    let cards = vault.owner::<_, Cards>(verbs::CARDS, &CardsArgs::default(), home()).cards;
    assert!(cards.iter().any(|c| c.card.sign == Sign::StyleDrift && c.card.agent == agent), "a card of the drift");

    vault.reopen();
    let off = core_pack::verbs::SWITCH_OFF;
    done(vault.owner_answer(off.clone(), &pack_agent_health::PACK, vault_place()), &off);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, first), home());
    let left: Vec<_> = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::STYLE || row.kind == kinds::CARD).collect();
    vault.reopen();
    assert!(left.is_empty(), "the history's erase took the rows and the card written from them: {left:?}");
}

/// A vault with `source-import` and this pack, and the agent Scribe let in at home.
fn vault_with_scribe() -> (Vault, LetIn) {
    let mut vault = Vault::open(Build::default().with_pack(pack_source_import::declaration(), pack_source_import::body()).with_pack(declaration(), body()));
    vault.install(&pack_source_import::declaration());
    vault.install(&declaration());
    let scribe = vault.let_in_agent("Scribe", Some(home()));
    (vault, scribe)
}

/// The stored rows of `kind`, each with its key.
fn stored_of_kind(vault: &mut Vault, kind: &Name) -> Vec<(RowKey, core_pack_api::rows::store::Row)> {
    let rows = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == *kind).collect();
    vault.reopen();
    rows
}

/// The stored style rows, each read in its form.
fn style_rows(vault: &mut Vault) -> Vec<StyleRow> {
    stored_of_kind(vault, &kinds::STYLE).into_iter().filter_map(|(_, row)| row.read_in_form::<StyleRow>().ok()).collect()
}

/// The second reading of w3: a drift card written AGAIN keeps naming every history its numbers came from. Call 1
/// reads the agent's first history and opens the card; call 2 reads none and writes the card again (the dial
/// changed); call 3 reads only a second history, whose model drifts again. The card then still names the FIRST
/// history, whose erase takes it. (Before the core's HEALTH-PUT-AGAIN, call 2 was refused `memory.not_shown`.)
#[test]
fn a_drift_card_written_again_keeps_naming_its_history_so_the_erase_of_that_history_takes_it() {
    let (mut vault, scribe) = vault_with_scribe();
    let first = imported_history(&mut vault, Some(&scribe), "s-1", session_log(40, |i| if i < 20 { (reply(1_200, true), "stand-in-model-a") } else { (reply(300, false), "stand-in-model-b") }));
    let second = imported_history(&mut vault, Some(&scribe), "s-2", session_log_at(12, "s-2", 20, |_| (reply(900, true), "stand-in-model-c")));
    let agent: Id = scribe.person.into();
    let opened: Styled = vault.owner(verbs::STYLE, &StyleArgs { agent: Some(agent), documents: vec![first] }, home());
    assert_eq!((opened.rows, opened.drifts), (2, 1));
    done(vault.set(None, keys::STYLE_DRIFT, Value::Int(100)), &keys::STYLE_DRIFT);
    let again: Styled = vault.owner(verbs::STYLE, &StyleArgs { agent: Some(agent), documents: vec![] }, home());
    assert_eq!((again.rows, again.drifts, again.card_left), (0, 1, false), "the card written again");
    let later: Styled = vault.owner(verbs::STYLE, &StyleArgs { agent: Some(agent), documents: vec![second] }, home());
    assert_eq!((later.rows, later.drifts, later.card_left), (1, 2, false), "model c's row; the drifts a to b and b to c");

    vault.reopen();
    let off = core_pack::verbs::SWITCH_OFF;
    done(vault.owner_answer(off.clone(), &pack_agent_health::PACK, vault_place()), &off);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, first), home());
    let left = stored_of_kind(&mut vault, &kinds::CARD);
    assert!(left.is_empty(), "the first history's erase took the card written again from it: {left:?}");
}

/// Call 1 counts ten long bold replies of model A (history `first`); call 2 counts ten short plain replies of the same
/// model in the same window (history `second`). The vault, `first` and `second`.
fn a_row_written_by_two_calls() -> (Vault, Id, Id) {
    let (mut vault, scribe) = vault_with_scribe();
    let first = imported_history(&mut vault, Some(&scribe), "s-1", session_log(10, |_| (reply(1_200, true), "stand-in-model-a")));
    let second = imported_history(&mut vault, Some(&scribe), "s-2", session_log_at(11, "s-2", 10, |_| (reply(300, false), "stand-in-model-a")));
    let agent: Id = scribe.person.into();
    let one: Styled = vault.owner(verbs::STYLE, &StyleArgs { agent: Some(agent), documents: vec![first] }, home());
    assert_eq!((one.turns, one.rows), (10, 1));
    let two: Styled = vault.owner(verbs::STYLE, &StyleArgs { agent: Some(agent), documents: vec![second] }, home());
    assert_eq!((two.turns, two.rows, two.rows_left), (10, 1, 0), "this call's ten turns; the one row written again");
    (vault, first, second)
}

/// The second reading of w3: a style row written again counts the histories of EVERY call that made it. The row
/// counts all twenty turns (before: call 2's ten alone replaced it, or the put was refused), and the erase of EITHER
/// history takes it: the first in one vault, the second in its twin (the second reading of w4: only the first was
/// erased before).
#[test]
fn a_style_row_written_again_counts_the_histories_of_every_call_that_made_it_and_either_erase_takes_it() {
    let (mut vault, first, second) = a_row_written_by_two_calls();
    let rows = style_rows(&mut vault);
    assert_eq!(rows.len(), 1, "one row of (model A, the day): {rows:?}");
    let n = rows[0].numbers;
    assert_eq!((n.turns, n.bold_per_mille, n.lists_per_mille, n.median_chars), (20, 500, 500, 750), "both calls' histories counted: {n:?}");
    let agent = rows[0].agent;
    let same: Styled = vault.owner(verbs::STYLE, &StyleArgs { agent: Some(agent), documents: vec![first, second] }, home());
    assert_eq!(same.rows, 0, "both histories again: the row already counts them, nothing is written");

    let (twin, _, twins_second) = a_row_written_by_two_calls();
    for (mut vault, erased, which) in [(vault, first, "FIRST"), (twin, twins_second, "SECOND")] {
        vault.reopen();
        let off = core_pack::verbs::SWITCH_OFF;
        done(vault.owner_answer(off.clone(), &pack_agent_health::PACK, vault_place()), &off);
        vault.erase(&RowKey::by_id(TABLE_ENTITY, erased), home());
        let left = stored_of_kind(&mut vault, &kinds::STYLE);
        assert!(left.is_empty(), "the {which} history's erase took the row both calls wrote: {left:?}");
    }
}

/// The second reading of w3: a standing card never refuses the whole act. The card names the first history, which
/// the Owner then archives (an archived row is shown to no act). A call over a second history finds a new drift, so
/// the card would change; it cannot be written again without dropping the archived history, so it is LEFT as it
/// stood, the answer says so, and the call's new row is written all the same (before: the whole act was refused).
#[test]
fn a_standing_card_that_cannot_be_written_again_is_left_as_it_stood_and_the_calls_rows_are_written() {
    let (mut vault, scribe) = vault_with_scribe();
    let first = imported_history(&mut vault, Some(&scribe), "s-1", session_log(40, |i| if i < 20 { (reply(1_200, true), "stand-in-model-a") } else { (reply(300, false), "stand-in-model-b") }));
    let second = imported_history(&mut vault, Some(&scribe), "s-2", session_log_at(12, "s-2", 20, |_| (reply(900, true), "stand-in-model-c")));
    let agent: Id = scribe.person.into();
    let opened: Styled = vault.owner(verbs::STYLE, &StyleArgs { agent: Some(agent), documents: vec![first] }, home());
    assert_eq!((opened.rows, opened.drifts), (2, 1));
    let card_before = stored_of_kind(&mut vault, &kinds::CARD);
    assert_eq!(card_before.len(), 1);
    let archive = core_pack_api::decls::grant::powers::ARCHIVE;
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&RowKey::by_id(TABLE_ENTITY, first)).expect("a key encodes"), ..Default::default() };
    let archived = vault.owner_frame(archive.clone(), frame, home());
    vault.done_or_confirmed(archived, &archive);

    let later: Styled = vault.owner(verbs::STYLE, &StyleArgs { agent: Some(agent), documents: vec![second] }, home());
    assert_eq!((later.rows, later.card_left), (1, true), "model c's row written; the card left as it stood");
    // b to c touches this call's row: listed by its rows' ids; a to b lies between stored rows alone: counted.
    assert_eq!((later.drifts_left.len(), later.drifts_left_unlisted, later.drifts), (1, 1, 2), "the answer names this call's drift no card records: {later:?}");
    assert_ne!(later.drifts_left[0].from, later.drifts_left[0].to);
    assert_eq!(stored_of_kind(&mut vault, &kinds::CARD), card_before, "the card stands exactly as it was");
    let models: BTreeSet<String> = style_rows(&mut vault).into_iter().map(|r| r.model).collect();
    assert!(models.contains("stand-in-model-c"), "the call's row is stored: {models:?}");
}

/// The second reading of w4: with NO card standing, a drift against a stored row that names a history this act is not
/// shown (the Owner archived it) never refuses the whole act. The call's new row stands, no card is opened, and the
/// answer names the drift (before: refused `health.sources_not_shown`, the call's rows lost).
#[test]
fn a_drift_over_an_archived_history_with_no_card_standing_keeps_the_calls_rows_and_names_the_drift_in_the_answer() {
    let (mut vault, scribe) = vault_with_scribe();
    let first = imported_history(&mut vault, Some(&scribe), "s-1", session_log(20, |_| (reply(1_200, true), "stand-in-model-a")));
    let second = imported_history(&mut vault, Some(&scribe), "s-2", session_log_at(12, "s-2", 20, |_| (reply(300, false), "stand-in-model-c")));
    let agent: Id = scribe.person.into();
    let one: Styled = vault.owner(verbs::STYLE, &StyleArgs { agent: Some(agent), documents: vec![first] }, home());
    assert_eq!((one.rows, one.drifts), (1, 0), "one model: one row, no drift, no card");
    let archive = core_pack_api::decls::grant::powers::ARCHIVE;
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&RowKey::by_id(TABLE_ENTITY, first)).expect("a key encodes"), ..Default::default() };
    let archived = vault.owner_frame(archive.clone(), frame, home());
    vault.done_or_confirmed(archived, &archive);

    let later: Styled = vault.owner(verbs::STYLE, &StyleArgs { agent: Some(agent), documents: vec![second] }, home());
    assert_eq!((later.rows, later.drifts, later.card_left), (1, 1, true), "model c's row written; the drift found; no card");
    assert_eq!((later.drifts_left.len(), later.drifts_left_unlisted), (1, 0), "the drift a to c, by its rows' ids: {later:?}");
    assert!(stored_of_kind(&mut vault, &kinds::CARD).is_empty(), "no card opened");
    let models: BTreeSet<String> = style_rows(&mut vault).into_iter().map(|r| r.model).collect();
    assert!(models.contains("stand-in-model-c"), "the call's row is stored: {models:?}");
}

/// The reading of w5, line 3: the core's erase word leaves the card as its not-shown words do. The Owner erases the drift
/// card, so its key stays shut; a later call of the Owner's whose drift would write the card there writes its row and
/// leaves the card (before: refused `memory.row_erased` for the Owner alone, the call's rows lost, while any other
/// caller, answered `memory.not_shown` for the same key, had its rows written).
#[test]
fn a_card_whose_key_an_erase_closed_is_left_and_the_owners_style_call_writes_its_rows() {
    let (mut vault, scribe) = vault_with_scribe();
    let first = imported_history(&mut vault, Some(&scribe), "s-1", session_log(40, |i| if i < 20 { (reply(1_200, true), "stand-in-model-a") } else { (reply(300, false), "stand-in-model-b") }));
    let second = imported_history(&mut vault, Some(&scribe), "s-2", session_log_at(12, "s-2", 20, |_| (reply(900, true), "stand-in-model-c")));
    let agent: Id = scribe.person.into();
    let opened: Styled = vault.owner(verbs::STYLE, &StyleArgs { agent: Some(agent), documents: vec![first] }, home());
    assert_eq!((opened.rows, opened.drifts), (2, 1));
    let card = stored_of_kind(&mut vault, &kinds::CARD);
    assert_eq!(card.len(), 1);
    vault.erase(&card[0].0, home());
    assert!(stored_of_kind(&mut vault, &kinds::CARD).is_empty(), "the card is erased");

    let later: Styled = vault.owner(verbs::STYLE, &StyleArgs { agent: Some(agent), documents: vec![second] }, home());
    assert_eq!((later.rows, later.card_left), (1, true), "model c's row written; the card left");
    let models: BTreeSet<String> = style_rows(&mut vault).into_iter().map(|r| r.model).collect();
    assert!(models.contains("stand-in-model-c"), "the call's row is stored: {models:?}");
    assert!(stored_of_kind(&mut vault, &kinds::CARD).is_empty(), "no card written at the erased key");
}

/// The reading of w5, line 1: a write's answer is kept by the Gate for a repeat of the call. A style call that reads
/// no history (the stored rows alone, after the dial was lowered) keeps its answer; when the Owner has archived the
/// history its rows came from, the drift card is left. The answer names that drift by ids and counts, never by a
/// model's name: the kept answer (read back by repeating the call) holds none, and neither does a repeat after the
/// Owner erases the history (before: `drifts_left` named both models in the kept answer).
#[test]
fn a_left_drift_is_answered_by_ids_so_the_erase_of_its_history_leaves_no_model_name_in_the_kept_answer() {
    let (mut vault, scribe) = vault_with_scribe();
    let first = imported_history(&mut vault, Some(&scribe), "s-1", session_log(40, |i| if i < 20 { (reply(1_200, true), "stand-in-model-a") } else { (reply(300, false), "stand-in-model-b") }));
    let agent: Id = scribe.person.into();
    done(vault.set(None, keys::STYLE_DRIFT, Value::Int(1_000_000)), &keys::STYLE_DRIFT);
    let quiet: Styled = vault.owner(verbs::STYLE, &StyleArgs { agent: Some(agent), documents: vec![first] }, home());
    assert_eq!((quiet.rows, quiet.drifts), (2, 0), "two rows, no drift past the raised dial");
    let archive = core_pack_api::decls::grant::powers::ARCHIVE;
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&RowKey::by_id(TABLE_ENTITY, first)).expect("a key encodes"), ..Default::default() };
    let archived = vault.owner_frame(archive.clone(), frame, home());
    vault.done_or_confirmed(archived, &archive);
    done(vault.set(None, keys::STYLE_DRIFT, Value::Int(100)), &keys::STYLE_DRIFT);

    // One act over the stored rows alone, told by its call id: a repeat of that id answers the answer the Gate kept.
    let frame = core_pack_api::ActInput { args: postcard::to_allocvec(&StyleArgs { agent: Some(agent), documents: vec![] }).expect("plain data"), ..Default::default() }.encode();
    let kept = |vault: &mut Vault| {
        let answer = vault.host().call_with_this_machines_key(core_gate::types::CallId::of(&[b"one style act"]), verbs::STYLE, frame.clone(), home());
        done(answer.expect("this machine keeps the Owner's key"), &verbs::STYLE).0
    };
    let holds_a_model_name = |bytes: &[u8]| bytes.windows(b"stand-in-model".len()).any(|w| w == b"stand-in-model");
    let output = kept(&mut vault);
    let later: Styled = proofs_host::decode(&output);
    assert_eq!((later.rows, later.drifts, later.card_left), (0, 1, true), "the drift a to b found, its card left");
    assert!(!holds_a_model_name(&output), "the answer holds no model's name");
    let repeat = kept(&mut vault);
    assert_eq!(repeat, output, "a repeat answers the kept answer");
    assert!(!holds_a_model_name(&repeat), "the kept answer holds no model's name");

    vault.erase(&RowKey::by_id(TABLE_ENTITY, first), home());
    assert!(!holds_a_model_name(&kept(&mut vault)), "the repeat past the erase answers no model's name");
}

/// This pack's copy of `import.read`'s forms reads, byte for byte, what the pack `source-import` writes: the ask for
/// a document's turns and its answer (the guide's mistake 15).
#[test]
fn the_copied_forms_of_import_read_match_the_pack_source_import_byte_for_byte() {
    let document = Id::of(STYLE_TEST, &[b"document"]);
    assert_eq!(postcard::to_allocvec(&import::Read::Turns { document }).unwrap(), postcard::to_allocvec(&Read::Turns { document }).unwrap());
    let turn = pack_source_import::forms::Turn { speaker: "assistant".into(), at_ms: Some(7), text: "**b**".into(), model: Some("stand-in-model-a".into()), segment: "s/1".into() };
    let theirs = ReadAnswer::Turns(pack_source_import::forms::TurnsSeen { document, turns: vec![turn], imported_by: document, imported_at: core_pack_api::rows::scope::Moment(9) });
    let bytes = postcard::to_allocvec(&theirs).unwrap();
    let ours: import::ReadAnswer = postcard::from_bytes(&bytes).expect("reads as this pack's copy");
    assert_eq!(postcard::to_allocvec(&ours).unwrap(), bytes);
}
