//! Install the test client into a fresh Gate vault. TRIAL[seam-T13] Gate supplies the
//! caller's scope and the narrowed view for each operation.

use core_gate::ReceiptEnd;
use core_gate::core_body::part_a::memory::{SEARCH, SearchHit, SearchQuery};
use core_gate::core_body::part_a::pack::CatalogueAnswer;
use core_pack::{PackState, verbs as pack};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::{grant::Holder, pack::warnings, setting::Value};
use core_pack_api::rows::memory::{RecordId, TABLE_RECORD, record_key};
use core_pack_api::rows::scope::Place;
use proofs_host::{Build, Vault, decode, done, log_place, refused_with_receipt};
use proofs_test_client::forms::{
    ArchiveArgs, ArchiveOutput, DigestArgs, DigestSeen, FindArgs, ListArgs, NoteFound, NoteSeen,
    PutArgs, PutOutput,
};
use proofs_test_client::{JOB_DIGEST_COUNT, PACK, body, declaration, keys, kinds, verbs};

const SEEDS: &str = "buy seeds for the tomatoes";

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("notes.real_vault_test"), &[b"home world"]))
}

fn installed() -> Vault {
    let decl = declaration();
    // TRIAL[gate-j1-13] Pack expects its own declaration encoding inside Gate's frame.
    let install = ActInput { args: decl.encode(), ..ActInput::default() };
    let mut vault = Vault::open(Build::default().with_pack(decl, body()));
    let answer = vault.owner_frame(pack::INSTALL, install, log_place());
    let installed: CatalogueAnswer = decode(&done(answer, &pack::INSTALL).0);
    assert_eq!(installed.row.map(|r| r.state), Some(PackState::Active));
    assert_eq!(installed.warnings, [warnings::CODE_NOT_TESTED_YET]);
    let lifted: CatalogueAnswer = vault.owner(pack::LIFT_HOLD, &PACK, log_place());
    assert_eq!(lifted.warnings, [warnings::NOTHING_WAS_HELD]);
    vault
}

fn put(vault: &mut Vault, text: &str) -> Id {
    let reply = vault.owner_answer(verbs::PUT, &PutArgs { text: text.into() }, home());
    let (output, receipt) = done(reply, &verbs::PUT);
    let out: PutOutput = decode(&output);
    assert_eq!((receipt.verb, receipt.place), (verbs::PUT, home()));
    assert!(receipt.changed.contains(&record_key(RecordId(out.note))));
    assert_eq!(out.bytes, text.len() as u64);
    out.note
}

fn list(vault: &mut Vault, count: Option<u32>) -> Vec<NoteSeen> {
    vault.owner(verbs::LIST, &ListArgs { count }, home())
}

// TRIAL[gate-g3-27] TRIAL[memory-21] The pack searches only index entries admitted by Gate.
#[test]
fn as_the_owner_put_then_find_gives_the_note_back() {
    let mut vault = installed();
    let id = put(&mut vault, SEEDS);
    let query = FindArgs { words: "tomatoes".into(), count: None };
    let hits: Vec<NoteFound> = vault.owner(verbs::FIND, &query, home());
    assert_eq!(hits.len(), 1);
    assert_eq!((hits[0].note.note, hits[0].note.text.as_str()), (id, SEEDS));
    assert!(hits[0].score > 0.0);
}

// TRIAL[notes-21] TRIAL[gate-j7c-1] Only a reader of the whole partition sees its index count.
#[test]
fn a_second_note_at_the_same_place_lands() {
    let mut vault = installed();
    let first = put(&mut vault, "first");
    let second = put(&mut vault, "second");
    let seen = list(&mut vault, None);
    let rows: Vec<_> = seen.iter().map(|n| (n.note, n.text.as_str())).collect();
    assert_eq!(rows, [(second, "second"), (first, "first")]);
    vault.put_setting(keys::DEFAULT_COUNT, Value::Int(1));
    assert_eq!(list(&mut vault, None), seen[..1]);
    assert_eq!(list(&mut vault, Some(2)), seen);
}

// TRIAL[notes-20] The job runs at the log place. Its grant must reach notes in another world.
#[test]
fn the_job_fires_at_tick_with_no_step_of_the_host_after_the_install() {
    let decl = declaration();
    let mut vault = Vault::open(Build::default().with_pack(decl.clone(), body()));
    vault.install(&decl);
    put(&mut vault, SEEDS);
    for _ in 0..2 {
        let report = vault.tick_after(86_400_000);
        assert!(report.receipts.iter().any(|r| r.verb == JOB_DIGEST_COUNT));
        let days: Vec<DigestSeen> = vault.owner(verbs::DIGEST_READ, &DigestArgs {}, home());
        assert_eq!(days.iter().map(|d| d.count).collect::<Vec<_>>(), [1]);
    }
}

// TRIAL[notes-17] TRIAL[gate-g5-12] Archiving goes through Memory's own archive mark.
#[test]
fn archive_the_declared_undo_of_put_takes_the_note_out_of_list() {
    let mut vault = installed();
    let note = put(&mut vault, SEEDS);
    let archived: ArchiveOutput = vault.owner(verbs::ARCHIVE, &ArchiveArgs { note }, home());
    assert_eq!(archived.note, note);
    assert!(list(&mut vault, None).is_empty());
}

#[test]
fn a_call_by_a_person_without_the_power_is_refused_with_grants_word() {
    let mut vault = installed();
    let ben = vault.let_in("Ben", None);
    let seq = vault.host().gate().seq();
    let args = PutArgs { text: "ben's note".into() };
    let (refusal, receipt) = refused_with_receipt(vault.call_as(&ben.key, verbs::PUT, &args, home()));
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "{}", refusal.why);
    let receipt = receipt.expect("a refusal after the proof leaves its receipt");
    assert_eq!(receipt.actor, Holder::person(ben.person));
    assert_eq!((receipt.end, receipt.verb), (ReceiptEnd::Refused, verbs::PUT));
    assert_eq!(vault.host().gate().seq(), seq + 1, "only the refusal receipt committed");
    assert!(list(&mut vault, None).is_empty());
    let read = vault.call_as(&ben.key, verbs::LIST, &ListArgs::default(), home());
    assert_eq!(refused_with_receipt(read).0.word, core_grant::words::MISSING_POWER);
}

#[test]
fn the_cores_own_search_finds_the_note_with_the_packs_body_switched_off() {
    let mut vault = installed();
    let note = put(&mut vault, SEEDS);
    done(vault.owner_answer(pack::SWITCH_OFF, &PACK, log_place()), &pack::SWITCH_OFF);
    let query = SearchQuery {
        words: Some("tomatoes".into()), vector: None, tables: vec![TABLE_RECORD],
        limit: 0, inside: Vec::new(),
    };
    let hits: Vec<SearchHit> = vault.owner(SEARCH, &query, home());
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].key, record_key(RecordId(note)));
    assert_eq!(hits[0].row.kind, kinds::NOTE);
    assert!(hits[0].score > 0.0);
}
