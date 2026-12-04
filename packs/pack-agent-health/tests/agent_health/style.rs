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
