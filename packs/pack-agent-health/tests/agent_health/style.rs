//! The style numbers through the base host (the continuity plan's need N8): an imported history with each reply's
//! model, read by `health.style` through `import.read`.

use crate::{home};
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

/// A vault with `source-import` and this pack, and the agent Scribe let in at home.
fn vault_with_scribe() -> (Vault, LetIn) {
    let mut vault = Vault::open(Build::default().with_pack(pack_source_import::declaration(), pack_source_import::body()).with_pack(declaration(), body()));
    vault.install(&pack_source_import::declaration());
    vault.install(&declaration());
    let scribe = vault.let_in_agent("Scribe", Some(home()));
    (vault, scribe)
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
