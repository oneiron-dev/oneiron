//! The style numbers through the base host (the continuity plan's need N8): an imported history with each reply's
//! model, read by `health.style` through `import.read`.

use crate::{home, vault_place};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_agent_health::forms::*;
use pack_agent_health::{body, declaration, kinds, verbs};
use pack_source_import::forms::{Adapter, Format, Read, ReadAnswer, Run};
use proofs_host::{Build, Vault, done};

const STYLE_TEST: Purpose = Purpose::new("health.style_test");

/// A Claude Code session log: the owner asks, the agent replies, `replies` times; the reply's text and model by its
/// number; one line a second.
fn session_log(replies: usize, reply: impl Fn(usize) -> (String, &'static str)) -> Vec<u8> {
    let line = |n: usize, speaker: &str, message: String| {
        let parent = n.checked_sub(1).map_or("null".to_string(), |before| format!("\"t-{before}\""));
        let at = format!("2026-09-20T10:{:02}:{:02}Z", n / 60, n % 60);
        format!(r#"{{"type":"{speaker}","uuid":"t-{n}","parentUuid":{parent},"sessionId":"s-1","timestamp":"{at}","message":{message}}}"#)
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
    let source = vault.owner::<_, pack_source_import::forms::SourceStated>(
        pack_source_import::verbs::SOURCE_ATTACH,
        &pack_source_import::forms::Attach { adapter: Adapter::Shipped(Format::ClaudeCodeLog), standing: false },
        home(),
    );
    let upload = vault.owner::<_, pack_source_import::forms::Uploaded>(pack_source_import::verbs::UPLOAD_PUT, &pack_source_import::forms::UploadPut { bytes: log }, home());
    let ran: pack_source_import::forms::Ran =
        vault.owner(pack_source_import::verbs::RUN, &Run { source: source.source, upload: Some(upload.upload), file_stem: Some("s-1".into()), lose_unlanded: false }, home());
    let ReadAnswer::Items(items) = vault.owner(pack_source_import::verbs::READ, &Read::Items { batch: ran.batch }, home()) else { panic!("items") };
    let document = items.into_iter().find_map(|item| item.document).expect("the history landed as a document");

    let agent = Id::of(STYLE_TEST, &[b"agent"]);
    let args = StyleArgs { agent: Some(agent), documents: vec![document, document] };
    let styled: Styled = vault.owner(verbs::STYLE, &args, home());
    assert_eq!(styled, Styled { turns: 400, unstated: 0, rows: 2, drifts: 1 });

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
