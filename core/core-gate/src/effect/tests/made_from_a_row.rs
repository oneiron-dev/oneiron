//! The design's rule "an erase leaves nothing" (chapter 3, 1.5), for an outside request whose intent is still OPEN
//! when a row it was made from is taken back: written and not sent yet (a port failed, the budget, another
//! machine), or of unknown end and sent again on the Owner's word. The intent names the rows its request was made
//! from (`IntentRow::read`); right before every send each is judged again, so the request does not leave and the
//! intent ends as the erase's sweep ends it, whatever family of the tick carries it.

use super::*;

/// The rows of the vault as they stand: key and version.
fn versions(g: &Gate) -> Vec<(RowKey, Id)> {
    g.store.snapshot().raw_rows().into_iter().map(|(key, row)| (key.clone(), row.version())).collect()
}

/// An act's request was made from a row (here a Setting's row, at the version it was served). The row is
/// redacted, and changed, before the tick: the open intent is not sent, it ends failed before the send with
/// `gate.envelope_changed`. The twin made from no row is sent.
#[test]
fn an_open_intent_made_from_a_row_taken_back_since_is_never_sent() {
    let script = Script::new();
    let mut g = gate(&script);
    let before = versions(&g);
    keep_what_was_sent(&mut g);
    let read: Vec<(RowKey, Id)> = versions(&g).into_iter().filter(|(key, at)| key.table.as_str().starts_with("setting") && !before.contains(&(key.clone(), *at))).collect();
    assert_eq!(read.len(), 1, "the Setting's row is the row the request is made from");
    let made_from = JournalFacts { read: read.clone(), ..JournalFacts::default() };
    journal_act(&mut g, &header("made from it", MAIL_SEND, Origin::Host), &[request(b"from the row")], None, &made_from, 100);
    journal_act(&mut g, &header("made from none", MAIL_SEND, Origin::Host), &[request(b"from nothing")], None, &JournalFacts::default(), 110);
    let (row, _) = &read[0];
    let mark = core_memory::stored::draft(core_memory::mark_key_of(row), core_memory::shapes::KIND_REDACTION_MARK, place(), &core_memory::Mark::Redacted { at: Moment(120) });
    let changed = core_setting::set(&g.store.snapshot(), &g.tables.keys, &crate::tables::keys::KEEP_WHAT_WAS_SENT, core_setting::SettingPlace::Vault, core_decls::setting::Value::Bool(false)).expect("the Setting is set");
    commit_rows(&mut g, changed.put(mark), 120);
    for at in [1_000, 1_100, 1_200] {
        tick(&mut g, at);
    }
    let ended = intent(&g, key("made from it", 0));
    assert!(matches!(&ended.outcome, Some(IntentOutcome::Failed { before_send: true, word, .. }) if *word == words::ENVELOPE_CHANGED), "{:?}", ended.outcome);
    assert_eq!(script.sends(), 1, "the request made from no row left; the one made from the row taken back did not");
    assert_eq!(script.last_wire().act, key("made from none", 0).call.0, "what left is the other request");
}
