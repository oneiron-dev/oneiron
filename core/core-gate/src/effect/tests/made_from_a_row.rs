use super::*;
use crate::tables::keys::KEEP_WHAT_WAS_SENT;
use core_setting::SettingPlace;

#[test]
fn an_open_intent_made_from_a_row_taken_back_since_is_never_sent() {
    let script = Script::new();
    let mut g = gate(&script);
    let row = core_setting::value_row_key(&KEEP_WHAT_WAS_SENT, &SettingPlace::Vault);
    assert!(g.store.snapshot().get(&row).is_none());
    keep_what_was_sent(&mut g);
    let version = g.store.snapshot().get(&row).expect("the setting was written").version();
    let made_from = JournalFacts {
        read: vec![(row.clone(), version)],
        ..JournalFacts::default()
    };
    let h = header("made from it", MAIL_SEND, Origin::Host);
    journal_act_with(&mut g, &h, &[request(b"from the row")], None, &made_from, 100);
    queue(&mut g, "made from none", request(b"from nothing"), None, 110);
    let mark = core_memory::stored::draft(
        core_memory::mark_key_of(&row),
        core_memory::shapes::KIND_REDACTION_MARK,
        place(),
        &core_memory::Mark::Redacted { at: Moment(120) },
    );
    let changed = retention_setting(&g, false);
    commit_rows(&mut g, changed.put(mark), 120);
    for at in [1_000, 1_100, 1_200] {
        tick(&mut g, at);
    }
    failed_before_send(&g, key("made from it", 0), words::ENVELOPE_CHANGED);
    assert_eq!(script.sends(), 1, "the request made from no row left; the one made from the row taken back did not");
    assert_eq!(script.last_wire().act, key("made from none", 0).call.0, "what left is the other request");
}
