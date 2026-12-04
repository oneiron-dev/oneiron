//! The Coach pack in a real, rooted vault through the base host and the real Gate (`proofs-host`): the pack is
//! compiled into the build with no body (`Build::with_declaration`) and installed by the Owner with the core's own
//! verb. One test per sentence of the gate, or per key part of one, that can pass on the core as it is (the brief's
//! section 6), named as the sentence; the sentences that wait are NOT PASSED in `NOTES.md` with their needs, and have
//! no test here. No agent is made by hand and no Grant is given to an agent: there is no Coach in the vault yet (G30).

use core_gate::core_body::part_a::setting::{READ, SET, ValueInForce};
use core_gate::types::{CallAnswer, Receipt};
use core_grant::Reach;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::{ContentHash, Declaration};
use pack_coach::declaration::{FILES, jobs_waiting_for_g22};
use pack_coach::{JOBS, PACK, declaration, keys, kinds, when_empty};
use proofs_host::{Build, LetIn, Machine, Vault, refused};

const DAY_MS: u64 = 86_400_000;

/// The pack compiled into the build with no body and installed by the Owner: nothing by hand.
fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_declaration(declaration()));
    let install = vault.install(&declaration());
    assert!(install.refused.is_empty(), "the install refused nothing: {:?}", install.refused);
    vault
}

fn log_place() -> Place {
    core_vault::log::log_place()
}

/// The Owner's read of a key in force.
fn in_force(vault: &mut Vault, key: &Name) -> ValueInForce {
    vault.owner(READ, key, log_place())
}

fn name(value: &'static str) -> Value {
    Value::Name(Name::new(value))
}

fn every(period_ms: u64) -> Value {
    Trigger::Every { period_ms, first: None }.to_value()
}

/// The catalogue row of the pack, as stored (read after a close; the vault is opened again).
fn catalogue_row(vault: &mut Vault) -> (core_pack_api::rows::store::Row, core_pack::catalogue::CatalogueRow) {
    let rows = vault.stored_rows();
    vault.reopen();
    let row = rows.into_iter().find(|(key, _)| *key == core_pack::catalogue::row_key(&PACK)).map(|(_, row)| row).expect("the pack has its catalogue row");
    let read = core_pack::catalogue::read_body(&row.body).expect("the catalogue row reads");
    (row, read)
}

/// No receipt names a name of the pack's, and none is an act of a pack (the Coach pack has no act to start).
fn assert_nothing_of_the_pack(receipts: &[Receipt]) {
    for receipt in receipts {
        assert!(!receipt.verb.as_str().starts_with("coach."), "no act of a coach name: {}", receipt.verb);
        assert_ne!(receipt.actor.kind, HolderKind::Pack, "no act of a pack's own: {}", receipt.verb);
    }
}

/// THE INSTALL WITH NO BODY (the lead's line; the first half of the brief's 6.1 that the core can carry): the kind,
/// the 23 keys and the 16 files are in the catalogue at the pin in force, the declaration's hash, each file by the hash
/// of its bytes; every key is in force at its default with its declared mark; no row of the pack's is written and
/// nothing is armed: a tick runs nothing of it, and no name of its jobs is a verb. NO AGENT IS THERE YET: the
/// declaration in force brings none (G30), and this test makes none by hand.
#[test]
fn the_pack_is_installed_with_no_body_its_kind_keys_and_files_are_in_the_catalogue_pinned_by_hash_and_no_row_is_written_and_nothing_is_armed() {
    let mut vault = vault();
    let (found, row) = catalogue_row(&mut vault);
    let pin = row.pin_in_force().expect("a pin in force");
    assert_eq!(pin.hash, declaration().content_hash(), "the pin in force is the declaration's hash");
    let in_catalogue: Declaration = row.declaration(&pin.hash).expect("the declaration of the pin in force");
    assert_eq!(in_catalogue.content_hash(), declaration().content_hash(), "the catalogue holds the declaration of the build");
    assert_eq!(in_catalogue.kinds.iter().map(|k| k.name.clone()).collect::<Vec<_>>(), vec![kinds::NOTE]);
    assert!(in_catalogue.agents.is_empty() && in_catalogue.jobs.is_empty() && in_catalogue.grant_asked.powers.is_empty(), "no agent, no job, no Grant asked: they wait for G30 and G22");
    for (path, bytes) in FILES {
        let file = core_pack::files::file_in_force(&PACK, Some(&(found.clone(), row.clone())), path).expect("each file is in force");
        assert_eq!((file.file.hash, file.file.len, &file.pin), (ContentHash::of(bytes), bytes.len() as u64, &pin), "{path} is pinned by the hash of its bytes");
    }
    let unknown = core_pack::files::file_in_force(&PACK, Some(&(found, row)), "recipes/not-a-recipe.md");
    assert_eq!(unknown.map(|_| ()).map_err(|r| r.word), Err(core_pack::words::FILE_NOT_DECLARED), "a path the pin does not declare is no file");

    for key in &declaration().keys {
        let read = in_force(&mut vault, &key.name);
        assert_eq!(read.value, key.default, "{} is in force at its default", key.name);
        assert_eq!(read.mark.map(|m| m.is_normal()), Some(key.name != keys::LINE_WHEN_EMPTY), "{} carries its declared mark", key.name);
    }
    assert_eq!(in_force(&mut vault, &keys::DISTILL_ON).value, Value::Bool(false), "distill ships switched off");

    for job in &JOBS {
        assert_eq!(refused(vault.owner_answer(job.name.clone(), &(), log_place())).word, core_gate::words::NO_SUCH_VERB, "{} is no verb", job.name);
    }
    let ticks = vault.tick_reports(4);
    assert!(ticks.iter().all(|t| t.refused.is_empty()), "a tick refuses nothing of a pack with no body");
    assert_nothing_of_the_pack(&ticks.into_iter().flat_map(|t| t.receipts).collect::<Vec<_>>());
    let stored = vault.stored_rows();
    for (key, row) in &stored {
        assert_ne!(row.kind, kinds::NOTE, "no note is written");
        assert!(!key.table.as_str().starts_with("coach."), "no table of the pack's: {}", key.table);
    }
    // A name as a stored row holds it (postcard: its length, then its bytes). A key's name is held (by its default and
    // the catalogue: the look is not blind); no job's name is held by any row: nothing of the Coach is armed or due.
    let holds = |name: &Name| {
        let encoded = postcard::to_allocvec(name).expect("a name encodes");
        stored.iter().any(|(key, row)| [&key.key[..], &row.body[..]].iter().any(|bytes| bytes.windows(encoded.len()).any(|w| w == encoded.as_slice())))
    };
    assert!(holds(&keys::ISSUES_EVERY), "a key's name is found where it is stored");
    for job in &JOBS {
        assert!(!holds(&job.name), "no row holds the job {}", job.name);
    }
}

/// THE DOOR THAT TURNS WHEN G22 LANDS: a build that declares the Coach's eight jobs for its pack with no body does not
/// open today (`pack.nothing_runs_it`). The day a declarative job can name a verb, this test is the one to change.
#[test]
fn todays_build_refuses_the_coachs_jobs_for_a_pack_with_no_body() {
    let machine = Machine::new();
    let opening = proofs_host::Opening { compiled: vec![jobs_waiting_for_g22(declaration())], ..machine.opening() };
    let refusal = match proofs_host::Host::open(opening) {
        Ok(_) => panic!("a build with the jobs of a bodyless pack opens: G22 landed, turn this test"),
        Err(refusal) => refusal,
    };
    assert_eq!(refusal.word, core_pack::words::NOTHING_RUNS_IT, "{refusal}");
}

/// A member given the ordinary Grant for Settings (`setting.set`, reach the vault) by the Owner, and the Owner's row
/// that lets reversible work go unasked: the set-up of a person who may change Settings at all (the core's own proof
/// of G194).
fn a_member_who_may_set(vault: &mut Vault) -> LetIn {
    let member = vault.let_in("a member", None);
    vault.give(Holder::person(member.person), None, &[SET], Reach::Vault);
    vault.never_ask_for_reversible_work();
    member
}

/// 6.6 and 6.9, THE KEY PART: a holder of the ordinary Grant for Settings sets a NORMAL key of the Coach (a cadence)
/// and it lands with a receipt of `setting.set`; the RISKY `coach.line.when_empty` is refused to them with
/// `setting.risky_needs_owner` and stays `wait`; the Owner sets it. (That the COACH is refused it waits for the
/// Coach, G30, and for its Grant over `engine.controls`, G142.)
#[test]
fn a_risky_key_of_the_coach_is_refused_to_a_holder_of_the_ordinary_grant_with_setting_risky_needs_owner_and_set_by_the_owner() {
    let mut vault = vault();
    let member = a_member_who_may_set(&mut vault);
    let cadence = vault.set_signed(Some(member.key), keys::AUDITS_EVERY, every(2 * DAY_MS));
    assert!(matches!(&cadence, CallAnswer::Done { receipt, .. } if receipt.verb == SET), "a normal key lands with its receipt: {cadence:?}");
    assert_eq!(in_force(&mut vault, &keys::AUDITS_EVERY).value, every(2 * DAY_MS));
    let tried = vault.set_signed(Some(member.key), keys::LINE_WHEN_EMPTY, name(when_empty::OVERDRAW));
    assert_eq!(refused(tried).word, core_setting::words::RISKY_NEEDS_OWNER);
    assert_eq!(in_force(&mut vault, &keys::LINE_WHEN_EMPTY).value, name(when_empty::WAIT), "the member's try changed nothing");
    let set = vault.set_signed(None, keys::LINE_WHEN_EMPTY, name(when_empty::LOCAL_MODEL));
    vault.done_or_confirmed(set, &SET);
    assert_eq!(in_force(&mut vault, &keys::LINE_WHEN_EMPTY).value, name(when_empty::LOCAL_MODEL), "the Owner sets it");
}

/// 6.9, THE KEY PART: `coach.line.when_empty` is RISKY and at `wait` from the install, and holds across a close and
/// a reopen; a value the Owner sets holds across a reopen too, and so does his move back to `wait`. (That a due wake
/// then waits and no model is called waits for G22 and the payer.)
#[test]
fn coach_line_when_empty_at_wait_holds_across_a_reopen() {
    let mut vault = vault();
    vault.reopen();
    let read = in_force(&mut vault, &keys::LINE_WHEN_EMPTY);
    assert_eq!((read.value, read.mark.map(|m| m.is_normal())), (name(when_empty::WAIT), Some(false)), "wait, RISKY, after a reopen");
    for value in [when_empty::LOCAL_MODEL, when_empty::WAIT] {
        let set = vault.set_signed(None, keys::LINE_WHEN_EMPTY, name(value));
        vault.done_or_confirmed(set, &SET);
        vault.reopen();
        assert_eq!(in_force(&mut vault, &keys::LINE_WHEN_EMPTY).value, name(value), "{value} holds across a reopen");
    }
}

/// 6.3, THE KEY PART: the cadence keys and the switches hold across a close and a reopen (two cadences changed, one
/// job switched off, the rest at their defaults), and a tick after the reopen owes nothing of this pack. (That a late
/// job runs once and counts on from now waits for G22.)
#[test]
fn the_cadence_keys_hold_across_a_close_and_a_reopen_and_a_tick_owes_nothing_of_this_pack() {
    let mut vault = vault();
    for (key, value) in [(keys::ISSUES_EVERY, every(DAY_MS / 2)), (keys::TUNE_EVERY, every(7 * DAY_MS)), (keys::SEATS_ON, Value::Bool(false))] {
        let set = vault.set_signed(None, key, value);
        vault.done_or_confirmed(set, &SET);
    }
    vault.reopen();
    assert_eq!(in_force(&mut vault, &keys::ISSUES_EVERY).value, every(DAY_MS / 2));
    assert_eq!(in_force(&mut vault, &keys::TUNE_EVERY).value, every(7 * DAY_MS));
    assert_eq!(in_force(&mut vault, &keys::SEATS_ON).value, Value::Bool(false), "one job off");
    assert_eq!(in_force(&mut vault, &keys::AUDITS_EVERY).value, every(DAY_MS), "a cadence nobody set keeps its default");
    assert_eq!(in_force(&mut vault, &keys::AUDITS_ON).value, Value::Bool(true), "and the others stay on");
    let ticks = vault.tick_reports(4);
    assert!(ticks.iter().all(|t| t.refused.is_empty()));
    assert_nothing_of_the_pack(&ticks.into_iter().flat_map(|t| t.receipts).collect::<Vec<_>>());
}

/// THE SECOND READER WHO MUST NOT (the four every pack owes): a member let in with no Grant for Settings changes no
/// key of the Coach, a normal one included, and the value in force stays the default.
#[test]
fn a_member_without_the_grant_for_settings_changes_no_key_of_the_coach() {
    let mut vault = vault();
    let member = vault.let_in("a member", None);
    let tried = vault.set_signed(Some(member.key), keys::IMPROVE_MIN_OUTCOMES, Value::Int(1));
    assert_eq!(refused(tried).word, core_grant::words::MISSING_POWER, "a member with no power for Settings is refused");
    assert_eq!(in_force(&mut vault, &keys::IMPROVE_MIN_OUTCOMES).value, Value::Int(5));
}
