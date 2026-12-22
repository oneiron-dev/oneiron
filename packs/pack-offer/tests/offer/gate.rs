//! The sentences of the pack's gate (NOTES.md, "The gate"). The pack has no body: it is installed with the core's
//! verb and one tick, nothing by hand, and every assertion reads the vault through the Gate or by a scan of every
//! stored row. What the skills write is an ordinary note of the pack `notes`; `notes` is installed where a test
//! needs one.

use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use proofs_test_client::forms::{FindArgs, ListArgs, NoteSeen, PutArgs, PutOutput};
use proofs_test_client::verbs::{FIND, LIST, PUT};
use pack_offer::{PACK_TEXT, declaration};
use proofs_host::{Build, Vault, refused_with_receipt};

/// The powers `PACK.md` tells the Owner to give an agent that uses the skills: the three verbs, then the sight.
const NAMED_IN_PACK_MD: [Name; 4] = [FIND, LIST, PUT, powers::READ];

/// What the skill `offer-brief-section` writes: an ordinary note. Its first word is found nowhere else in a vault.
const NOTE: &str = "Zinnober offer. For small studios instead of spreadsheets. Tier Studio, 40 EUR a month. Trial of 14 days, no payment method asked.";

/// Where the notes of one product are kept in these tests: one world. A project's own place needs a project
/// started with a birth its Owner's device signed, which the test set-up cannot do yet (need OFFER-N2); a place
/// that names a project nobody started is refused by the Gate (`project.unknown_project`).
fn world_of_the_notes() -> Place {
    Place::whole_world(Id::of(Purpose::new("offer.gate_test"), &[b"the world of one product"]))
}

/// A vault that can run `notes`, with `notes` and this pack installed by the core's verb and one tick each.
fn vault_with_notes() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()));
    vault.install(&proofs_test_client::declaration());
    vault.install(&declaration());
    vault
}

/// `PACK.md`, "What an agent that uses them needs": an agent given exactly the powers it names, at the place of
/// the notes, reads the note a skill needs; an agent given the three verbs without the sight is let through and
/// shown nothing.
#[test]
fn an_agent_given_the_grant_pack_md_names_reads_the_note_and_without_the_sight_it_reads_nothing() {
    let mut vault = vault_with_notes();
    let text = std::str::from_utf8(PACK_TEXT).expect("UTF-8");
    for power in &NAMED_IN_PACK_MD {
        assert!(text.contains(&format!("`{}`", power.as_str())), "PACK.md names {}", power.as_str());
    }
    let put: PutOutput = vault.owner(PUT, &PutArgs { text: NOTE.into() }, world_of_the_notes());
    let without_the_sight = vault.let_in_agent("agent-without-the-sight", None);
    vault.give(Holder::person(without_the_sight.person), None, &NAMED_IN_PACK_MD[..3], Reach::At(world_of_the_notes()));
    let shown: Vec<NoteSeen> = vault.done_by(Some(without_the_sight.key), LIST, &ListArgs::default(), world_of_the_notes());
    assert_eq!(shown, Vec::new(), "the verbs' powers alone let the read through and show no note");
    let with_the_grant = vault.let_in_agent("agent-with-the-grant", None);
    vault.give(Holder::person(with_the_grant.person), None, &NAMED_IN_PACK_MD, Reach::At(world_of_the_notes()));
    let shown: Vec<NoteSeen> = vault.done_by(Some(with_the_grant.key), LIST, &ListArgs::default(), world_of_the_notes());
    assert_eq!(shown.iter().map(|n| (n.note, n.text.as_str())).collect::<Vec<_>>(), [(put.note, NOTE)], "the Grant PACK.md names shows the note");
}

/// What holds of sentence 4 today: an ordinary note (`notes` has no kind for a brief; need OFFER-N1).
#[test]
fn after_a_close_a_reopen_and_a_tick_an_ordinary_note_reads_back_unchanged_and_nothing_of_this_pack_ran() {
    let mut vault = vault_with_notes();
    let put: PutOutput = vault.owner(PUT, &PutArgs { text: NOTE.into() }, world_of_the_notes());
    vault.close();
    vault.reopen();
    let reports = vault.tick_reports(3);
    let notes: Vec<NoteSeen> = vault.owner(LIST, &ListArgs::default(), world_of_the_notes());
    assert_eq!(notes.iter().map(|n| (n.note, n.text.as_str())).collect::<Vec<_>>(), [(put.note, NOTE)]);
    assert!(reports.iter().flat_map(|r| &r.receipts).all(|r| !r.verb.as_str().starts_with("offer.")), "nothing of this pack ran");
}

/// What holds of sentence 5 today, on an ordinary note: a member with no power at the place is refused by the
/// Gate, and the Owner's erase of the note leaves no stored row with its text.
#[test]
fn a_member_with_no_power_reads_no_note_and_an_erased_note_leaves_no_stored_row_with_its_text() {
    let mut vault = vault_with_notes();
    let put: PutOutput = vault.owner(PUT, &PutArgs { text: NOTE.into() }, world_of_the_notes());
    let member = vault.let_in("member-with-no-power", None);
    let (refusal, _) = refused_with_receipt(vault.call_as(&member.key, LIST, &ListArgs::default(), world_of_the_notes()));
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "{}", refusal.why);
    let (refusal, _) = refused_with_receipt(vault.call_as(&member.key, FIND, &FindArgs { words: "Zinnober".into(), count: None }, world_of_the_notes()));
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "{}", refusal.why);
    assert!(!vault.tables_holding(b"Zinnober").is_empty(), "the scan sees the note's words before the erase");
    vault.reopen();
    vault.erase(&record_key(RecordId(put.note)), world_of_the_notes());
    assert_eq!(vault.tables_holding(b"Zinnober"), Vec::<String>::new(), "no stored row holds the erased note's text");
}
