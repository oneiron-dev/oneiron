mod role_presets;

use super::*;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::schedule::{JobDecl, When};
use core_rows::scope::{Moment, Place};
use core_decls::secret::{RequestClass, RequestShape};
use core_decls::setting::{Carrier, CompareRule, KeyDecl, Loss, Value, WorkBound};
use core_rows::store::{Batch, Change, KindDecl, Shape, Stamp, View};
use core_store::{Store, WriteHandle};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const WORLD: Purpose = Purpose::new("test.world");

pub(crate) fn place() -> Place {
    Place::whole_world(Id::of(WORLD, &[]))
}
pub(crate) fn stamp() -> Stamp {
    let x = Id::of(WORLD, &[b"x"]);
    Stamp { who: x, when: Moment(1), basis: x, machine: x }
}
pub(crate) fn apply(w: &mut WriteHandle, b: Batch) {
    w.apply(Change::from_batch(b, &stamp())).expect("the batch applies");
}
fn n(s: &'static str) -> Name {
    Name::new(s)
}

/// The core's own declaration for the tests: Pack's part, a key, and a word of Setting's notion.
pub(crate) fn core() -> Declaration {
    let mut d = declaration_part();
    d.keys.push(KeyDecl::new(n("setting.test_cadence"), Value::Int(60_000), Value::Int(60_000), CompareRule::LargerIsStricter));
    d
}

/// A pack that carries compiled code and declares one of everything.
pub(crate) fn mail(version: Version) -> Declaration {
    let mut d = Declaration::new(n("mail"), version);
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(n("mail.message"), n("mail.message"), Shape::Table)];
    d.effects = vec![EffectDecl { name: n("mail.send"), guarded: false }];
    let mut send = VerbDecl::write(
        n("mail.message.send"),
        n("mail.draft"),
        n("mail.receipt"),
        n("checkin.class.outbound_send"),
        Undo::ByVerbWithin { verb: n("mail.message.recall"), window: n("mail.undo_window") },
        &[n("mail.send")],
    );
    send.losses = vec![Loss::MoneyLeaving, Loss::SecretLeaving];
    send.money = Some(MoneyOut { quote: Quote::Setting { key: n("mail.price"), unit: n("credit") }, payer: PayerLine::Input });
    send.place = PlaceFrom::Input;
    send.shows_to = ShownTo::Input { people: true, contacts: true };
    let recall = VerbDecl::write(n("mail.message.recall"), n("mail.receipt"), n("mail.receipt"), n("checkin.class.reversible_work"), Undo::Unstated, &[n("mail.send")]);
    d.verbs = vec![send, recall, VerbDecl::read(n("mail.message.list"), n("mail.query"), n("mail.list"))];
    d.keys = vec![
        KeyDecl::new(n("mail.undo_window"), Value::Int(30_000), Value::Int(0), CompareRule::SmallerIsStricter),
        KeyDecl::new(n("mail.price"), Value::Int(1), Value::Int(0), CompareRule::SmallerIsStricter),
    ];
    d.jobs = vec![JobDecl::new(n("mail.sweep"), When::Setting(n("setting.test_cadence")))];
    d.hooks = vec![HookDecl {
        name: n("mail.audit"),
        at: HookAt::After(VerbSelector { verbs: vec![VerbPattern::Under(n("mail"))], keys: vec![] }),
        actors: vec![],
        priority: 0,
        outcomes: vec![OutcomeKind::Annotate],
    }];
    d.words = Words {
        purposes: vec![n("mail.message_id")],
        receipt_words: vec![n("mail.sent")],
        error_words: vec![n("mail.bounced")],
        role_presets: vec![RolePreset { role: n("member"), powers: vec![n("mail.message.list")] }],
    };
    d.grant_asked.powers = [n("mail.message.list")].into_iter().collect();
    d.hears = vec![n("mail.message")];
    d.files = vec![FileDecl::of("skills/mail/SKILL.md", b"# Mail\n")];
    d.requests.shapes = vec![RequestShape { host: "smtp.example".into(), method: "POST".into(), path: "/send".into(), class: RequestClass::Send }];
    d
}

/// A pack of words and data only.
pub(crate) fn notes() -> Declaration {
    let mut d = Declaration::new(n("notes"), Version::new(1, 0, 0));
    d.kinds = vec![KindDecl::new(n("notes.note"), n("notes.note"), Shape::Table)];
    d.words.error_words = vec![n("notes.too_long")];
    d
}

/// The person who installs a pack in these tests.
pub(crate) fn installer() -> core_decls::grant::Holder {
    core_decls::grant::Holder::person(Id::of(Purpose::new("test.pack.give"), &[b"installer"]))
}

pub(crate) fn refused_with(r: Result<impl std::fmt::Debug, Refusal>, word: Name) -> Refusal {
    match r {
        Err(e) => {
            assert_eq!(e.word, word, "refused with {e}");
            e
        }
        Ok(v) => panic!("expected a refusal ending in {word}, got {v:?}"),
    }
}

// ---------------------------------------------------------------------------------------------
// The table
// ---------------------------------------------------------------------------------------------

#[test]
fn pack_life_has_no_faults_and_names_every_invariant_it_keeps() {
    assert!(PACK_LIFE.faults(INVARIANTS).is_empty(), "{:?}", PACK_LIFE.faults(INVARIANTS));
    assert!(!PACK_LIFE.is_end(PackState::Absent));
    assert_eq!(PACK_LIFE.ends(PackState::Absent, PackMove::Install), vec![PackState::Active, PackState::Candidate]);
}

#[test]
fn words_kinds_and_the_part_of_the_core_hold_together() {
    assert!(words().iter().all(|w| w.is_under(&NOTION)));
    assert_eq!(words().iter().collect::<BTreeSet<_>>().len(), words().len());
    assert!(kinds().iter().all(KindDecl::travels), "every machine holds the catalogue");
    validate(&declaration_part()).expect("Pack's part of the core's declaration is valid");
    assert!(put_together(&core(), &[]).is_ok());
}

// ---------------------------------------------------------------------------------------------
// The declaration, its canonical form and its hash
// ---------------------------------------------------------------------------------------------

#[test]
fn a_declaration_has_one_canonical_form_and_one_hash() {
    let a = mail(Version::new(1, 0, 0));
    let mut b = a.clone();
    b.verbs.reverse();
    b.keys.reverse();
    b.words.receipt_words.push(n("mail.queued"));
    b.words.receipt_words.reverse();
    let mut a2 = a.clone();
    a2.words.receipt_words.push(n("mail.queued"));
    assert_eq!(a2.encode(), b.encode(), "the order of lists changes nothing");
    assert_eq!(a2.content_hash(), b.content_hash());
    assert_ne!(a.content_hash(), a2.content_hash(), "a new word is a new hash");
    assert_eq!(a.content_hash(), ContentHash(core_base::fingerprint::file_hash(&a.encode())), "a plain hash of the canonical bytes");

    let back = Declaration::decode(&a.encode()).expect("canonical bytes read back");
    assert_eq!(back, a.canonical());
    // Bytes that decode but are not the canonical form are refused: one declaration, one hash.
    let mut out_of_order = a.canonical();
    out_of_order.verbs.swap(0, 1);
    let mut loose = vec![DECLARATION_FORMAT];
    loose.extend(postcard::to_allocvec(&out_of_order).unwrap());
    refused_with(Declaration::decode(&loose), words::DECLARATION_UNREADABLE);
    refused_with(Declaration::decode(&[9, 1, 2]), words::DECLARATION_UNREADABLE);
}

/// The trial point: a declaration that holds `KindDecl`, `KeyDecl` and `JobDecl` in postcard
/// cannot keep its hash when one of them gains a field, and its old bytes no longer read back.
#[test]
fn a_field_added_to_a_held_type_changes_the_hash_and_old_bytes_do_not_read_back() {
    #[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
    struct KindBefore {
        name: Name,
        table: Name,
    }
    #[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
    struct KindAfter {
        name: Name,
        table: Name,
        added: bool,
    }
    #[derive(Serialize, Deserialize)]
    struct HolderBefore {
        kinds: Vec<KindBefore>,
        version: u32,
    }
    #[derive(Serialize, Deserialize, Debug)]
    struct HolderAfter {
        kinds: Vec<KindAfter>,
        version: u32,
    }
    let before = HolderBefore { kinds: vec![KindBefore { name: n("mail.message"), table: n("mail.message") }], version: 7 };
    let after = HolderAfter { kinds: vec![KindAfter { name: n("mail.message"), table: n("mail.message"), added: false }], version: 7 };
    let b1 = postcard::to_allocvec(&before).unwrap();
    let b2 = postcard::to_allocvec(&after).unwrap();
    assert_ne!(core_base::fingerprint::file_hash(&b1), core_base::fingerprint::file_hash(&b2), "the same pack gets a new hash");
    let read: Result<HolderAfter, _> = postcard::from_bytes(&b1);
    assert!(read.map(|h| h.version != 7).unwrap_or(true), "old bytes do not read back as the new type");
}

// ---------------------------------------------------------------------------------------------
// validate
// ---------------------------------------------------------------------------------------------

#[test]
fn validate_takes_a_pack_that_declares_one_of_everything() {
    validate(&mail(Version::new(1, 0, 0))).expect("valid");
    validate(&notes()).expect("valid");
}

#[test]
fn validate_refuses_a_name_not_under_the_packs_own() {
    let mut d = mail(Version::new(1, 0, 0));
    d.kinds.push(KindDecl::new(n("calendar.event"), n("mail.event"), Shape::Table));
    refused_with(validate(&d), words::NOT_UNDER_OWN_NAME);

    let mut d = mail(Version::new(1, 0, 0));
    d.words.error_words.push(n("store.stale"));
    refused_with(validate(&d), words::NOT_UNDER_OWN_NAME);

    // A verb's power is the pack's own, never a core power that people hold without this pack.
    let mut d = mail(Version::new(1, 0, 0));
    d.verbs[2].power = n("memory.read");
    refused_with(validate(&d), words::NOT_UNDER_OWN_NAME);

    // A record of a pack lives in Memory's table for its shape (TRIAL pack-6).
    let mut d = mail(Version::new(1, 0, 0));
    d.kinds.push(KindDecl::new(n("mail.thread"), core_rows::memory::TABLE_RECORD, Shape::Record));
    validate(&d).expect("a pack's record kind in Memory's record table");
}

/// Need SI-EDGE: a pack declares a kind of edge between its entities in Memory's edge table, under its own name only.
#[test]
fn validate_takes_a_packs_edge_kind_in_memorys_edge_table() {
    let mut d = mail(Version::new(1, 0, 0));
    d.kinds.push(KindDecl::new(n("mail.links_to"), core_rows::memory::TABLE_EDGE, Shape::Table));
    validate(&d).expect("a pack's edge kind in Memory's edge table");
    let mut d = mail(Version::new(1, 0, 0));
    d.kinds.push(KindDecl::new(n("other.links_to"), core_rows::memory::TABLE_EDGE, Shape::Table));
    refused_with(validate(&d), words::NOT_UNDER_OWN_NAME);
}

#[test]
fn validate_refuses_a_name_declared_twice_inside_one_pack() {
    let mut d = mail(Version::new(1, 0, 0));
    d.words.error_words.push(n("mail.sent"));
    refused_with(validate(&d), words::DECLARED_TWICE);
    let mut d = mail(Version::new(1, 0, 0));
    d.files.push(FileDecl::of("skills/mail/SKILL.md", b"other"));
    refused_with(validate(&d), words::DECLARED_TWICE);
    let mut d = mail(Version::new(1, 0, 0));
    d.verbs[0].effects.push(n("mail.send"));
    refused_with(validate(&d), words::DECLARED_TWICE);
}

#[test]
fn validate_refuses_a_default_that_refuses_work_and_names_no_carrier() {
    let mut d = mail(Version::new(1, 0, 0));
    d.keys.push(KeyDecl::new(n("mail.daily_cap"), Value::Int(100), Value::Int(0), CompareRule::SmallerIsStricter).refuses_work(WorkBound::Cap, None));
    refused_with(validate(&d), core_setting::words::DEFAULT_WITHOUT_CARRIER);
    d.keys.last_mut().unwrap().refuses_work.as_mut().unwrap().carrier = Some(Carrier::Loss(Loss::MoneyLeaving));
    validate(&d).expect("a carrier named");
}

#[test]
fn validate_refuses_a_verb_that_can_make_money_leave_and_says_no_quote() {
    let mut d = mail(Version::new(1, 0, 0));
    d.verbs[0].money = None;
    refused_with(validate(&d), words::MONEY_WITHOUT_QUOTE);
    let mut d = mail(Version::new(1, 0, 0));
    d.verbs[0].losses.retain(|l| *l != Loss::MoneyLeaving);
    refused_with(validate(&d), words::MONEY_WITHOUT_QUOTE);
}

#[test]
fn validate_refuses_a_write_that_declares_itself_out_of_every_guarded_effect() {
    let mut d = mail(Version::new(1, 0, 0));
    d.verbs[1].effects.clear();
    refused_with(validate(&d), words::WRITE_WITHOUT_EFFECT);
}

#[test]
fn a_verb_that_names_no_way_to_be_undone_holds_on_silence_as_data() {
    let d = mail(Version::new(1, 0, 0));
    let t = put_together(&core(), &[d]).expect("a build");
    let entry = |v: &'static str| t.verbs.get(&n(v)).expect("declared").holds_on_silence;
    assert!(entry("mail.message.recall"), "unstated: holds on silence");
    assert!(!entry("mail.message.send"), "undone within its window: goes ahead on silence");
    assert!(!entry("mail.message.list"), "a read is never asked");
}

#[test]
fn validate_refuses_hook_outcomes_their_point_does_not_allow() {
    let mut d = mail(Version::new(1, 0, 0));
    d.hooks[0].outcomes.push(OutcomeKind::Rewrite);
    refused_with(validate(&d), words::HOOK_OUTCOME_NOT_ALLOWED);
    let mut d = mail(Version::new(1, 0, 0));
    d.hooks[0].at = HookAt::Host { moment: HostMoment::Compact, phase: Phase::Before };
    d.hooks[0].outcomes = vec![OutcomeKind::Skip];
    refused_with(validate(&d), words::HOOK_OUTCOME_NOT_ALLOWED);
    let mut d = mail(Version::new(1, 0, 0));
    d.hooks[0].at = HookAt::Before(VerbSelector { verbs: vec![VerbPattern::Exact(n("setting.set"))], keys: vec![n("grant.role_scope")] });
    d.hooks[0].outcomes = vec![OutcomeKind::Ask];
    refused_with(validate(&d), words::NOT_UNDER_OWN_NAME);
}

#[test]
fn a_pack_with_no_body_declares_nothing_to_run_and_a_file_path_is_plain() {
    let mut d = notes();
    d.verbs.push(VerbDecl::read(n("notes.list"), n("notes.query"), n("notes.list")));
    refused_with(validate(&d), words::NOTHING_RUNS_IT);
    let mut d = notes();
    d.files.push(FileDecl::of("../etc/passwd", b""));
    refused_with(validate(&d), words::FILE_PATH);
}

// ---------------------------------------------------------------------------------------------
// Putting a build together
// ---------------------------------------------------------------------------------------------

#[test]
fn a_build_is_the_same_in_any_order_and_gives_each_notion_its_part() {
    let m = mail(Version::new(1, 0, 0));
    let a = put_together(&core(), &[m.clone(), notes()]).expect("a build");
    let b = put_together(&core(), &[notes(), m.clone()]).expect("a build");
    assert_eq!(a.pins, b.pins);
    assert_eq!(a.verbs.iter().map(|d| d.name.clone()).collect::<Vec<_>>(), b.verbs.iter().map(|d| d.name.clone()).collect::<Vec<_>>());
    // Store and Memory: kinds; Setting: keys; Schedule: jobs; the Gate: verbs, effects, hooks.
    assert!(a.kinds.contains(&n("mail.message")) && a.kinds.contains(&n("notes.note")) && a.kinds.contains(&KIND_CATALOGUE));
    assert_eq!(a.keys.owner_of(&n("mail.price")), Some(&n("mail")));
    assert!(a.jobs.contains(&n("mail.sweep")));
    assert_eq!(a.verbs.owner_of(&verbs::INSTALL), Some(&CORE));
    assert_eq!(a.verbs_of(&n("mail")).count(), 3);
    assert!(a.effects.contains(&n("mail.send")) && a.words.contains(&n("notes.too_long")) && a.purposes.contains(&n("mail.message_id")));
    assert_eq!(a.hooks_on(&n("mail.message.send"), Phase::After).count(), 1);
    assert_eq!(a.hooks_on(&n("mail.message.send"), Phase::Before).count(), 0);
    assert!(a.requests.contains_key(&n("mail")));
}

#[test]
fn pk_5_a_name_declared_by_two_packs_is_refused_naming_both() {
    // Every name sits under its pack's own name, so two packs can declare one name only when one
    // pack's name is, or sits under, the other's. That is refused, naming both.
    let e = refused_with(put_together(&core(), &[notes(), notes()]), words::DECLARED_TWICE);
    assert!(e.why.contains("the pack notes and the pack notes"), "{e}");
    let mut a = Declaration::new(n("a"), Version::new(1, 0, 0));
    a.words.error_words = vec![n("a.b.x")];
    let mut b = Declaration::new(n("a.b"), Version::new(1, 0, 0));
    b.words.error_words = vec![n("a.b.x")];
    let e = refused_with(put_together(&core(), &[b, a.clone()]), words::DECLARED_TWICE);
    assert!(e.why.contains("the pack a.b and the pack a "), "{e}");
    // No pack takes a notion's name, so none can declare a name of the core's.
    let mut memory = Declaration::new(n("memory"), Version::new(1, 0, 0));
    memory.words.error_words = vec![n("memory.mine")];
    refused_with(put_together(&core(), &[memory]), words::RESERVED_NAME);
    let mut c = core();
    c.words.receipt_words.push(n("pack.row_unreadable"));
    refused_with(put_together(&c, &[a]), words::DECLARED_TWICE);
}

#[test]
fn pk_5_a_clashing_install_is_left_out_and_the_vault_still_opens() {
    let compiled = [mail(Version::new(1, 0, 0))];
    let mut bad = notes();
    bad.name = n("mail.extra");
    bad.kinds = vec![KindDecl::new(n("mail.extra.k"), n("mail.extra.k"), Shape::Table)];
    bad.words.error_words = vec![];
    let (tables, left_out) = open_tables(&core(), &compiled, &[notes(), bad.clone()]).expect("the vault opens");
    assert_eq!(left_out.len(), 1);
    assert_eq!(left_out[0].0.name, bad.name);
    assert_eq!(left_out[0].1.word, words::DECLARED_TWICE);
    assert!(tables.kinds.contains(&n("notes.note")) && !tables.kinds.contains(&n("mail.extra.k")), "left out whole");
}

#[test]
fn a_reference_nobody_declares_is_refused() {
    let mut d = mail(Version::new(1, 0, 0));
    d.verbs[1].effects = vec![n("mail.nowhere")];
    refused_with(put_together(&core(), &[d]), words::UNKNOWN_REFERENCE);
    let mut d = mail(Version::new(1, 0, 0));
    d.jobs = vec![JobDecl::new(n("mail.sweep"), When::Setting(n("setting.missing")))];
    refused_with(put_together(&core(), &[d]), words::UNKNOWN_REFERENCE);
    // A heard kind (the packs' need TRAIN-N2): under a pack that is NOT in the build it waits for that pack, and the
    // build is not refused; a kind nobody declares under a pack that IS here, under the pack's own name or under
    // a notion of the core is still a reference nobody declares.
    let mut d = mail(Version::new(1, 0, 0));
    d.hears.push(n("notes.note"));
    put_together(&core(), &[d.clone()]).expect("a heard kind of a pack that is not in the build waits for it");
    put_together(&core(), &[d, notes()]).expect("it hears a kind another pack of the build declares");
    for nobody in ["notes.nothing", "mail.nothing", "memory.nothing"] {
        let mut d = mail(Version::new(1, 0, 0));
        d.hears.push(n(nobody));
        refused_with(put_together(&core(), &[d, notes()]), words::UNKNOWN_REFERENCE);
    }
}

/// A kind that says its rows go with the rows of another kind names a kind of the build, as `erased_with` does: a
/// name nobody declares is refused at the build, and is not taken as a line that takes nothing with it.
#[test]
fn a_kind_that_goes_with_a_kind_nobody_declares_is_refused() {
    let mut d = mail(Version::new(1, 0, 0));
    d.kinds[0].goes_with = vec![n("notes.nobody")];
    refused_with(put_together(&core(), &[d.clone()]), words::UNKNOWN_REFERENCE);
    d.kinds[0].goes_with = vec![n("notes.note")];
    refused_with(put_together(&core(), &[d.clone()]), words::UNKNOWN_REFERENCE);
    put_together(&core(), &[d, notes()]).expect("it goes with a kind another pack of the build declares");
}

#[test]
fn an_install_while_the_vault_runs_brings_values_not_keys() {
    let tables = put_together(&core(), &[mail(Version::new(1, 0, 0))]).expect("a build");
    let mut fresh = notes();
    fresh.name = n("calendar");
    fresh.kinds = vec![KindDecl::new(n("calendar.event"), n("calendar.event"), Shape::Table)];
    fresh.words.error_words = vec![];
    check_install(&tables, &fresh).expect("words and data install");
    let mut with_key = fresh.clone();
    with_key.keys.push(KeyDecl::new(n("calendar.step"), Value::Int(1), Value::Int(0), CompareRule::SmallerIsStricter));
    refused_with(check_install(&tables, &with_key), core_setting::words::NEW_KEY_WHILE_RUNNING);
    // A newer version of an installed pack is an upgrade, not a clash.
    check_install(&tables, &mail(Version::new(1, 1, 0))).expect("an upgrade of mail");
    let mut takes = fresh.clone();
    takes.kinds.push(KindDecl::new(n("calendar.message"), n("calendar.message"), Shape::Table));
    takes.verbs = vec![];
    check_install(&tables, &takes).expect("still its own names");
}

// ---------------------------------------------------------------------------------------------
// The catalogue
// ---------------------------------------------------------------------------------------------

pub(crate) fn store_with_core() -> (Store, WriteHandle) {
    let (store, mut w) = Store::open_in_memory();
    apply(&mut w, first_commit(&core(), place()).expect("the first commit"));
    (store, w)
}

#[test]
fn the_first_commit_holds_the_cores_own_row() {
    let (store, _w) = store_with_core();
    let (_, row) = read_row(&store.snapshot(), &CORE).unwrap().expect("the core's row");
    assert_eq!(row.state, PackState::Active);
    assert_eq!(row.choice.pin, core().pin());
    assert_eq!(store.markers(&WORK_REBUILD_VERB_TABLE).len(), 1);
}

#[test]
fn pk_3_install_asks_nothing_and_lands_active_or_as_a_candidate() {
    let (store, mut w) = store_with_core();
    let (row, b) = install(&store.snapshot(), &notes(), place()).expect("installs");
    assert_eq!(row.state, PackState::Active, "no code: active at once");
    assert!(b.wants.iter().any(|x| matches!(x, core_rows::store::Want::Owe { work, .. } if *work == WORK_REBUILD_VERB_TABLE)));
    apply(&mut w, b);
    let (row, b) = install(&store.snapshot(), &mail(Version::new(1, 0, 0)), place()).expect("installs");
    assert_eq!(row.state, PackState::Candidate, "code lands as a candidate");
    apply(&mut w, b);
    refused_with(install(&store.snapshot(), &mail(Version::new(1, 1, 0)), place()), words::ALREADY_INSTALLED);
    refused_with(install(&store.snapshot(), &core(), place()), words::RESERVED_NAME);
}

/// PK2, PK11: a verdict pins the evidence it judged (one content hash); a verdict on any other hash is refused.
#[test]
fn pk_2_a_verdict_belongs_to_one_content_hash() {
    let (store, mut w) = store_with_core();
    let m1 = mail(Version::new(1, 0, 0));
    let (_, b) = install(&store.snapshot(), &m1, place()).unwrap();
    apply(&mut w, b);
    // A replay of the same install is the same row and writes nothing.
    let (_, again) = install(&store.snapshot(), &m1, place()).unwrap();
    assert!(again.is_empty());
    // A verdict for another hash is refused.
    let other = Verdict { hash: notes().content_hash(), passed: true };
    refused_with(record_verdict(&store.snapshot(), &n("mail"), other, place()), words::VERDICT_FOR_OTHER_HASH);
    // It fails: the candidate stays, refused, and does not run.
    apply(&mut w, record_verdict(&store.snapshot(), &n("mail"), Verdict { hash: m1.content_hash(), passed: false }, place()).unwrap());
    let (_, row) = read_row(&store.snapshot(), &n("mail")).unwrap().unwrap();
    assert_eq!(row.state, PackState::RefusedCandidate);
    assert_eq!(here(&row, &[BodyHere { name: n("mail"), version: m1.version, hash: m1.content_hash() }]), Here::Candidate);
    // A new hash starts again as a candidate, with no verdict.
    let mut m1b = m1.clone();
    m1b.words.receipt_words.push(n("mail.retried"));
    let (row, b) = replace(&store.snapshot(), &m1b, place()).unwrap();
    assert_eq!((row.state, row.verdict), (PackState::Candidate, None));
    apply(&mut w, b);
    apply(&mut w, record_verdict(&store.snapshot(), &n("mail"), Verdict { hash: m1b.content_hash(), passed: true }, place()).unwrap());
    assert_eq!(read_row(&store.snapshot(), &n("mail")).unwrap().unwrap().1.state, PackState::Active);
}

#[test]
fn pk_6_an_upgrade_that_asks_for_more_changes_nothing_until_the_ask_is_answered() {
    let (store, mut w) = store_with_core();
    let m1 = mail(Version::new(1, 0, 0));
    apply(&mut w, install(&store.snapshot(), &m1, place()).unwrap().1);
    apply(&mut w, record_verdict(&store.snapshot(), &n("mail"), Verdict { hash: m1.content_hash(), passed: true }, place()).unwrap());

    let mut m2 = mail(Version::new(1, 1, 0));
    m2.grant_asked.powers.insert(n("mail.message.send"));
    m2.trust_asked.setting_classes.insert(n("setting.class.mail"));
    refused_with(upgrade(&store.snapshot(), &mail(Version::new(1, 0, 0)), place()), words::VERSION_NOT_NEWER);
    let (wider, b) = upgrade(&store.snapshot(), &m2, place()).unwrap();
    assert_eq!(wider.powers, [n("mail.message.send")].into_iter().collect());
    assert_eq!(wider.setting_classes.len(), 1);
    // Card T13: the new code owes its test run; what is in force does not change, so the verb table is not rebuilt.
    let owed: Vec<&Name> = b.wants.iter().filter_map(|x| match x { core_rows::store::Want::Owe { work, .. } => Some(work), _ => None }).collect();
    assert_eq!(owed, vec![&WORK_TEST_RUN], "the test run of the new code is the only work owed: nothing in force changes");
    apply(&mut w, b);
    let (_, row) = read_row(&store.snapshot(), &n("mail")).unwrap().unwrap();
    assert_eq!(row.pin_in_force(), Some(m1.pin()), "the old pin stays in force");

    // Its test passes; still nothing changes until the ask is answered.
    apply(&mut w, record_verdict(&store.snapshot(), &n("mail"), Verdict { hash: m2.content_hash(), passed: true }, place()).unwrap());
    refused_with(accept_upgrade(&store.snapshot(), &n("mail"), false, place()), words::UPGRADE_WAITS);
    apply(&mut w, accept_upgrade(&store.snapshot(), &n("mail"), true, place()).unwrap());
    let (_, row) = read_row(&store.snapshot(), &n("mail")).unwrap().unwrap();
    assert_eq!(row.pin_in_force(), Some(m2.pin()));
    assert!(row.choice.saw.contains(&m1.pin()));

    // An upgrade that wants nothing new lands by policy, once its test passed.
    let m3 = { let mut d = m2.clone(); d.version = Version::new(1, 2, 0); d };
    let (wider, b) = upgrade(&store.snapshot(), &m3, place()).unwrap();
    assert!(wider.is_empty());
    apply(&mut w, b);
    refused_with(accept_upgrade(&store.snapshot(), &n("mail"), false, place()), words::UPGRADE_WAITS);
    apply(&mut w, record_verdict(&store.snapshot(), &n("mail"), Verdict { hash: m3.content_hash(), passed: true }, place()).unwrap());
    apply(&mut w, accept_upgrade(&store.snapshot(), &n("mail"), false, place()).unwrap());
}

/// Row pack-refusal-true (M2-32): a build before opens a vault that holds a newer declaration; the act its refusal
/// names, the Owner's one acceptance of the linked declaration, runs there and takes the older one back. The newer
/// declaration keeps its bytes, and the newer build takes its own again with the same act.
#[test]
fn the_owners_one_act_takes_an_older_linked_declaration_back() {
    let (store, mut w) = store_with_core();
    let m1 = mail(Version::new(1, 0, 0));
    apply(&mut w, install(&store.snapshot(), &m1, place()).unwrap().1);
    apply(&mut w, record_verdict(&store.snapshot(), &n("mail"), Verdict { hash: m1.content_hash(), passed: true }, place()).unwrap());
    let mut m2 = mail(Version::new(1, 1, 0));
    m2.grant_asked.powers.insert(n("mail.message.send"));
    let (wider, b) = accept_declared(&store.snapshot(), &m2, place()).unwrap();
    assert_eq!(wider.powers, [n("mail.message.send")].into_iter().collect());
    apply(&mut w, b);
    refused_with(accept_declared(&store.snapshot(), &m2, place()), words::VERSION_NOT_NEWER);

    let (wider, b) = accept_declared(&store.snapshot(), &m1, place()).expect("the older linked declaration is taken back");
    assert!(wider.is_empty(), "the older declaration asks nothing beyond the newer");
    apply(&mut w, b);
    let (_, row) = read_row(&store.snapshot(), &n("mail")).unwrap().unwrap();
    assert_eq!(row.pin_in_force(), Some(m1.pin()));
    assert!(row.held.contains_key(&m2.content_hash()), "the newer declaration keeps its bytes");
    assert!(row.choice.saw.contains(&m2.pin()));

    apply(&mut w, accept_declared(&store.snapshot(), &m2, place()).expect("the newer build takes its own again").1);
    let (_, row) = read_row(&store.snapshot(), &n("mail")).unwrap().unwrap();
    assert_eq!(row.pin_in_force(), Some(m2.pin()));
}

#[test]
fn the_comparison_of_two_declarations_names_each_new_power() {
    let old = mail(Version::new(1, 0, 0));
    let mut new = mail(Version::new(2, 0, 0));
    new.verbs[2].losses.push(Loss::DataWithNoCopy);
    new.words.role_presets[0].powers.push(n("mail.message.send"));
    new.requests.shapes.push(RequestShape { host: "pay.example".into(), method: "POST".into(), path: "/charge".into(), class: RequestClass::Pay });
    new.hooks[0].outcomes.push(OutcomeKind::Redact);
    let w = widening(&old, &new);
    assert_eq!(w.losses, vec![(n("mail.message.list"), Loss::DataWithNoCopy)]);
    assert_eq!(w.presets, [(n("member"), n("mail.message.send"))].into_iter().collect());
    assert_eq!(w.requests.len(), 1);
    assert_eq!(w.hooks, [(n("mail.audit"), OutcomeKind::Redact)].into_iter().collect());
    assert!(widening(&old, &old).is_empty());
}

#[test]
fn pk_4_a_pack_runs_here_only_when_installed_on_and_its_body_matches_the_pin() {
    let (store, mut w) = store_with_core();
    let m1 = mail(Version::new(1, 0, 0));
    apply(&mut w, install(&store.snapshot(), &m1, place()).unwrap().1);
    let row = || read_row(&store.snapshot(), &n("mail")).unwrap().unwrap().1;
    let body = BodyHere { name: n("mail"), version: m1.version, hash: m1.content_hash() };
    assert_eq!(here(&row(), &[body.clone()]), Here::Candidate);
    apply(&mut w, lift_hold(&store.snapshot(), &n("mail"), place()).unwrap());
    assert_eq!(here(&row(), &[body.clone()]), Here::Active);
    assert!(here(&row(), &[body.clone()]).runs_here());
    let old_body = BodyHere { hash: notes().content_hash(), ..body.clone() };
    assert_eq!(here(&row(), &[old_body]), Here::PassedOn, "a body of another hash: passed on");
    assert_eq!(here(&row(), &[]), Here::PassedOn, "no body here: its verbs are passed on");
    apply(&mut w, switch_off(&store.snapshot(), &n("mail"), place()).unwrap());
    assert_eq!(here(&row(), &[body.clone()]), Here::Off);
    refused_with(switch_off(&store.snapshot(), &n("mail"), place()), core_base::register::WORD_NO_SUCH_MOVE);
    apply(&mut w, switch_on(&store.snapshot(), &n("mail"), place()).unwrap());
    assert_eq!(here(&row(), &[body]), Here::Active);
    // A pack with no body needs none.
    apply(&mut w, install(&store.snapshot(), &notes(), place()).unwrap().1);
    assert_eq!(here(&read_row(&store.snapshot(), &n("notes")).unwrap().unwrap().1, &[]), Here::Active);
}

#[test]
fn pk_1_a_removed_declaration_stays_while_rows_of_its_kinds_remain() {
    let (store, mut w) = store_with_core();
    let d = notes();
    apply(&mut w, install(&store.snapshot(), &d, place()).unwrap().1);
    let note = core_rows::store::RowKey::new(n("notes.note"), b"n1".to_vec());
    apply(&mut w, Batch::new().put(core_rows::store::Draft::of(note.clone(), n("notes.note"), place(), &"hello".to_string())));
    apply(&mut w, remove(&store.snapshot(), &n("notes"), place()).unwrap());
    let (_, row) = read_row(&store.snapshot(), &n("notes")).unwrap().unwrap();
    assert_eq!(row.state, PackState::Removed);
    assert_eq!(row.declaration(&d.content_hash()).unwrap().kinds[0].name, n("notes.note"), "the declaration stays");
    assert_eq!(here(&row, &[]), Here::Removed);
    refused_with(forget(&store.snapshot(), &n("notes")), words::ROWS_REMAIN);
    apply(&mut w, Batch::new().delete(note));
    apply(&mut w, forget(&store.snapshot(), &n("notes")).unwrap());
    assert!(read_row(&store.snapshot(), &n("notes")).unwrap().is_none());
}

#[test]
fn pk_1_a_removed_pack_may_be_installed_again_and_keeps_what_it_held() {
    let (store, mut w) = store_with_core();
    let d = notes();
    apply(&mut w, install(&store.snapshot(), &d, place()).unwrap().1);
    apply(&mut w, remove(&store.snapshot(), &n("notes"), place()).unwrap());
    let mut d2 = notes();
    d2.version = Version::new(2, 0, 0);
    d2.kinds = vec![KindDecl::new(n("notes.page"), n("notes.page"), Shape::Table)];
    let (row, b) = install(&store.snapshot(), &d2, place()).unwrap();
    apply(&mut w, b);
    assert_eq!(row.state, PackState::Active);
    assert!(row.held.contains_key(&d.content_hash()), "the old declaration is still held for its kinds");
}

#[test]
fn pk_7_a_catalogue_row_is_proved_by_the_install_act_that_names_its_hash() {
    let (store, mut w) = store_with_core();
    let d = notes();
    apply(&mut w, install(&store.snapshot(), &d, place()).unwrap().1);
    let (_, row) = read_row(&store.snapshot(), &n("notes")).unwrap().unwrap();
    check_proof(&row, &InstallAct { pin: d.pin() }).expect("proved by its act");
    let mut other = d.clone();
    other.words.error_words.push(n("notes.other"));
    refused_with(check_proof(&row, &InstallAct { pin: other.pin() }), words::NOT_PROVED);
    // A machine that sends a row whose bytes were changed under the same pin proves nothing.
    let mut forged = row.clone();
    forged.held.insert(d.content_hash(), other.encode());
    refused_with(check_proof(&forged, &InstallAct { pin: d.pin() }), words::NOT_PROVED);
}

#[test]
fn two_installs_that_did_not_see_each_other_keep_the_pin_both_saw() {
    let v = |major| mail(Version::new(major, 0, 0)).pin();
    let base = PinChoice::first(v(1));
    let ours = base.then(v(2));
    let theirs = base.then(v(3));
    for (a, b) in [(&ours, &theirs), (&theirs, &ours)] {
        assert_eq!(meet(a, b), PinsMeet::Apart { in_force: Some(v(1)) }, "the pin both saw, from either side");
    }
    // Neither saw any pin: nothing is in force, neither version runs.
    assert_eq!(meet(&PinChoice::first(v(2)), &PinChoice::first(v(3))), PinsMeet::Apart { in_force: None });
    // One saw the other: the later stands.
    let later = ours.then(v(4));
    assert_eq!(meet(&later, &ours), PinsMeet::Ours(later.clone()));
    assert_eq!(meet(&ours, &later), PinsMeet::Theirs(later.clone()));
    // An act that saw both picks one; it stands against either.
    let picked = pick(&v(3), &ours, &theirs).unwrap();
    assert!(matches!(meet(&picked, &ours), PinsMeet::Ours(_)));
    assert!(matches!(meet(&ours, &picked), PinsMeet::Theirs(_)));
    assert!(matches!(meet(&theirs, &picked), PinsMeet::Same(c) if c.pin == v(3) && c.saw.contains(&v(2))));
    refused_with(pick(&v(9), &ours, &theirs), words::NOT_PROVED);
    // On a row: while apart, the pin both saw is the one in force, so neither new body runs.
    let m2 = mail(Version::new(2, 0, 0));
    let mut row = CatalogueRow {
        choice: ours.clone(),
        apart: Some(theirs.clone()),
        held: [(m2.content_hash(), m2.encode())].into_iter().collect(),
        state: PackState::Active,
        verdict: None,
        upgrade: None,
        gives: Default::default(),
        came_with: Default::default(),
        in_force: Default::default(),
        fills_since: Default::default(),
    };
    assert_eq!(row.pin_in_force(), Some(v(1)));
    assert_eq!(here(&row, &[BodyHere { name: n("mail"), version: m2.version, hash: m2.content_hash() }]), Here::PassedOn);
    row.apart = Some(PinChoice::first(v(3)));
    assert_eq!(here(&row, &[]), Here::NoPinInForce);
}

// ---------------------------------------------------------------------------------------------
// The body
// ---------------------------------------------------------------------------------------------

#[test]
fn the_core_reads_place_audience_and_money_from_the_frame_only() {
    let d = mail(Version::new(1, 0, 0));
    let send = &d.verbs[0];
    let elsewhere = Place::whole_world(Id::of(WORLD, &[b"other"]));
    let line = Id::of(WORLD, &[b"line"]);
    let alice = Audience::Person(Id::of(WORLD, &[b"alice"]));
    let shop = Audience::Contact(Id::of(WORLD, &[b"shop"]));
    let frame = ActInput { place: Some(elsewhere), audience: vec![alice, shop], payer: Some(line), amount: None, args: b"opaque".to_vec(), recipients: Vec::new(), binds: Vec::new() };
    let read = read_input(send, &place(), &frame.encode()).expect("reads");
    assert_eq!(read.place, elsewhere);
    assert_eq!(read.audience, vec![alice, shop]);
    assert_eq!(read.money, Some(MoneyRead { amount: Amount::Setting(n("mail.price")), unit: n("credit"), line: LineRead::Line(line) }));
    assert_eq!(read.args, b"opaque");
    // What the declaration reads must be there, and what it does not read must not be.
    refused_with(read_input(send, &place(), &ActInput { payer: None, ..frame.clone() }.encode()), words::INPUT_FRAME);
    refused_with(read_input(send, &place(), &ActInput { amount: Some(5), ..frame.clone() }.encode()), words::INPUT_FRAME);
    let list = &d.verbs[2];
    refused_with(read_input(list, &place(), &ActInput { audience: vec![shop], ..ActInput::default() }.encode()), words::INPUT_FRAME);
    assert_eq!(read_input(list, &place(), &ActInput::default().encode()).unwrap().place, place());
    let mut people_only = send.clone();
    people_only.shows_to = ShownTo::Input { people: true, contacts: false };
    refused_with(read_input(&people_only, &place(), &frame.encode()), words::INPUT_FRAME);
    refused_with(read_input(send, &place(), b"\xff\xff"), words::INPUT_FRAME);
}

#[test]
fn a_hook_returns_only_the_outcomes_it_declared_and_none_grants() {
    let d = mail(Version::new(1, 0, 0));
    let hook = &d.hooks[0];
    check_outcomes(hook, &[HookOutcome::Annotate("sent".into())]).expect("declared");
    refused_with(check_outcomes(hook, &[HookOutcome::Redact { fields: vec!["to".into()] }]), words::HOOK_OUTCOME_NOT_ALLOWED);
    refused_with(check_outcomes(hook, &[HookOutcome::Rewrite(vec![])]), words::HOOK_OUTCOME_NOT_ALLOWED);
    let ends = [HookEnd::Failed { why: "panicked".into() }, HookEnd::CouldNotStart { why: "no runner".into() }];
    assert_ne!(ends[0], ends[1], "could not start is apart from failed");
}

/// A compiled body for the tests: it reads one row through its view and answers with a batch.
struct MailBody;

impl CompiledBody for MailBody {
    fn pin(&self) -> Pin {
        mail(Version::new(1, 0, 0)).pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name != &n("mail.message.send") {
            return Err(Refusal::new(n("mail.bounced"), "no such verb in this body"));
        }
        let seen = view.scan(&n("mail.message"), b"").len() as u8;
        let note = core.call_port(&core_pack_api::PortCall::new(n("notes.render"), n("notes.render")), input, None).answered()?;
        let key = core_rows::store::RowKey::by_id(n("mail.message"), cx.act);
        let batch = Batch::new().expect(key.clone(), core_rows::store::Expected::Absent).put(core_rows::store::Draft::of(key, n("mail.message"), cx.place, &note));
        Ok(Answer { output: vec![seen], batch, waits_on: None, ..Answer::default() })
    }
    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Annotate(format!("{} ran", point.verb))])
    }
}

struct FakeGate;

impl CoreCalls for FakeGate {
    fn call_verb(&self, verb: &Name, _input: &[u8]) -> core_pack_api::InnerCall {
        core_pack_api::InnerCall::Refused(Refusal::new(words::NOT_INSTALLED, format!("{verb} is not here")))
    }
    fn stage_blob(&self, _bytes: &[u8]) -> Result<core_rows::store::BlobHash, Refusal> {
        Err(Refusal::new(words::NOT_INSTALLED, "nothing stages bytes here"))
    }
    fn read_blob(&self, _view: &dyn View, _row: &core_rows::store::RowKey, _hash: &core_rows::store::BlobHash, _range: core_rows::store::ByteRange) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(words::NOT_INSTALLED, "nothing reads bytes here"))
    }
    fn fill_outcome(&self, _: &core_pack_api::PortCall) -> Option<core_pack_api::PortAnswer> {
        None
    }
    fn call_port(&self, _call: &core_pack_api::PortCall, request: &[u8], _bound: Option<&core_pack_api::BoundEnvelope>) -> core_pack_api::PortAnswer {
        core_pack_api::PortAnswer::Answered(request.to_vec())
    }
    fn memory(&self) -> &dyn core_rows::memory::MemoryCalls {
        &core_memory::narrowed::NarrowedMemory
    }
}

#[test]
fn a_compiled_body_answers_with_bytes_and_a_batch_and_writes_nothing() {
    let (store, _w) = store_with_core();
    let before = store.snapshot().seq();
    let who = core_decls::grant::Holder { kind: core_decls::grant::HolderKind::Person, id: Id::of(WORLD, &[b"alice"]) };
    // TRIAL[seam-T13]: the hand-made context carries no scope, as in the trial; brief 19.
    let cx = ActContext { actor: who, for_whom: who, place: place(), settings: Default::default(), at: Moment(5), act: Id::of(WORLD, &[b"act"]), scope: core_rows::scope::ScopeValue::nothing(who.id, Moment(5)) };
    let body = MailBody;
    let answer = body.call(&n("mail.message.send"), &cx, &store.snapshot(), b"hi", &FakeGate).expect("answers");
    assert_eq!(answer.output, vec![0]);
    assert_eq!(answer.batch.wants.len(), 1);
    assert_eq!(store.snapshot().seq(), before, "the body wrote nothing; only the Gate applies its batch");
    let outcomes = body.hook(&n("mail.audit"), &cx, &store.snapshot(), &HookPoint { verb: n("mail.message.send"), phase: Phase::After, args: vec![], result: Some(vec![]) }).unwrap();
    check_outcomes(&mail(Version::new(1, 0, 0)).hooks[0], &outcomes).expect("declared outcomes only");
    assert_eq!(body.pin(), mail(Version::new(1, 0, 0)).pin());
}

// ---------------------------------------------------------------------------------------------
// Card T15: every name resolves in the table that owns it; card T12: ports, operations and the outcome entry
// ---------------------------------------------------------------------------------------------

#[test]
fn t15_a_class_an_effect_or_a_power_nobody_declares_stops_the_build_and_the_install_naming_the_nearest() {
    // The trial's fault met four times by hand: a class spelled without Check-in's prefix for classes.
    let mut misspelt = mail(Version::new(1, 0, 0));
    if let Access::Write { class, .. } = &mut misspelt.verbs[1].access {
        *class = n("checkin.reversible_work");
    }
    let r = refused_with(put_together(&core(), &[misspelt]), words::UNKNOWN_REFERENCE);
    assert!(r.why.contains("checkin.reversible_work"), "{r}");
    // A power under the pack's own name that no verb of it is guarded by: the nearest declared name is shown.
    let mut asks = mail(Version::new(1, 0, 0));
    asks.grant_asked.powers.insert(n("mail.message.lst"));
    let r = refused_with(put_together(&core(), &[asks.clone()]), words::UNKNOWN_REFERENCE);
    assert!(r.why.contains("nearest declared name is mail.message.list"), "{r}");
    // The same at install while the vault runs.
    let tables = put_together(&core(), &[]).expect("the core alone is a build");
    let mut asks_notes = notes();
    asks_notes.grant_asked.powers.insert(n("notes.lst"));
    refused_with(check_install(&tables, &asks_notes), words::UNKNOWN_REFERENCE);
    assert!(check_install(&tables, &notes()).is_ok());
    // A risky Setting asked for that Setting's table does not have (the join of `risky_asked`, brief 19).
    let mut risky = notes();
    risky.risky_asked = vec![RiskyAsked { key: n("setting.no_such_guard"), why: "a test".into() }];
    refused_with(put_together(&core(), &[risky]), words::UNKNOWN_REFERENCE);
}

#[test]
fn t15_a_name_under_a_pack_not_in_the_build_waits_for_it_and_refuses_nothing() {
    let mut fills = notes();
    fills.ports_filled = vec![n("calendar.slot")];
    let tables = put_together(&core(), &[fills.clone()]).expect("a port of a pack that is not here does not stop the build");
    assert_eq!(tables.waiting.len(), 1);
    assert_eq!(tables.waiting[0].name, n("calendar.slot"));
    assert!(!tables.holds(NameTable::Port, &n("calendar.slot")));
    // Once the pack that offers it is in the build, it resolves; a misspelling under that pack's name then stops it.
    let mut calendar = Declaration::new(n("calendar"), Version::new(1, 0, 0));
    calendar.ports_offered = vec![PortDecl::new(n("calendar.slot"), n("calendar.ask"), n("calendar.free"))];
    assert!(put_together(&core(), &[fills.clone(), calendar.clone()]).unwrap().waiting.is_empty());
    // At install while the vault runs, the answer names what waits, so the Gate can show the item as not available here.
    let in_force = put_together(&core(), &[]).unwrap();
    let waits = check_install(&in_force, &fills).expect("an install is not refused for a pack that is not here");
    assert_eq!(waits.iter().map(|u| u.name.clone()).collect::<Vec<_>>(), vec![n("calendar.slot")]);
    fills.ports_filled = vec![n("calendar.slots")];
    refused_with(put_together(&core(), &[fills, calendar]), words::UNKNOWN_REFERENCE);
}

fn wire_send(safe_to_repeat: bool) -> PortDecl {
    let mut port = PortDecl::new(n("mail.wire"), n("mail.draft"), n("mail.receipt"));
    port.operations = vec![core_pack_api::PortOperation {
        name: n("mail.wire.send"),
        reach: core_pack_api::Reach::EffectOutside,
        request: n("mail.draft"),
        answer: n("mail.receipt"),
        look_up: true,
        safe_to_repeat,
        awaited: false,
        host_filled: false,
    }];
    port
}

/// The mail pack whose send calls its own port's operation and is heard by a verb only the core calls.
fn mail_with_port(safe_to_repeat: bool) -> Declaration {
    let mut d = mail(Version::new(1, 0, 0));
    d.ports_offered = vec![wire_send(safe_to_repeat)];
    let heard = VerbDecl::write(n("mail.message.outcome"), n("mail.outcome"), n("mail.receipt"), n("checkin.class.reversible_work"), Undo::Unstated, &[n("mail.send")]);
    d.verbs.push(VerbDecl { callers: core_pack_api::Callers::CoreOnly, ..heard });
    d.verbs[0].ports = vec![core_pack_api::PortCall::new(n("mail.wire"), n("mail.wire.send"))];
    d.verbs[0].on_outcome = Some(n("mail.message.outcome"));
    d
}

#[test]
fn t12_the_outcome_entry_is_a_verb_only_the_core_calls_and_a_port_call_names_a_declared_operation() {
    let tables = put_together(&core(), &[mail_with_port(false)]).expect("the send, its port and its outcome entry");
    assert!(!tables.safe_to_repeat(&n("mail.message.send")), "an effect outside not declared safe to repeat");
    assert!(put_together(&core(), &[mail_with_port(true)]).unwrap().safe_to_repeat(&n("mail.message.send")));
    assert!(!tables.safe_to_repeat(&n("mail.message.list")), "a verb that calls no effect outside sends nothing again");
    // The entry that hears the outcome may be called by others: refused.
    let mut open_entry = mail_with_port(false);
    open_entry.verbs.last_mut().unwrap().callers = core_pack_api::Callers::HoldersOfPower;
    refused_with(validate(&open_entry), words::OUTCOME_ENTRY);
    // The entry is no verb of this pack.
    let mut elsewhere = mail_with_port(false);
    elsewhere.verbs[0].on_outcome = Some(n("mail.nobody"));
    refused_with(validate(&elsewhere), words::OUTCOME_ENTRY);
    // An operation the port does not declare: refused in the pack itself, and at the build for another pack's port.
    let mut wrong_op = mail_with_port(false);
    wrong_op.verbs[0].ports[0].operation = n("mail.wire.sned");
    refused_with(validate(&wrong_op), words::NO_SUCH_OPERATION);
    let mut caller = notes();
    caller.body = BodyForm::Compiled;
    let mut ask = VerbDecl::read(n("notes.mail_out"), n("notes.note"), n("notes.note"));
    ask.ports = vec![core_pack_api::PortCall::new(n("mail.wire"), n("mail.wire.fetch"))];
    caller.verbs = vec![ask];
    refused_with(put_together(&core(), &[mail_with_port(false), caller]), words::NO_SUCH_OPERATION);
}

#[test]
fn t15_t12_an_upgrade_that_asks_a_new_risky_setting_or_a_new_port_operation_widens() {
    let old = mail(Version::new(1, 0, 0));
    let mut new = mail_with_port(false);
    new.version = Version::new(1, 1, 0);
    new.risky_asked = vec![RiskyAsked { key: n("mail.undo_window"), why: "send at once".into() }];
    let w = widening(&old, &new);
    assert_eq!(w.risky_asked, BTreeSet::from([n("mail.undo_window")]));
    assert_eq!(w.port_calls, BTreeSet::from([(n("mail.message.send"), n("mail.wire"), n("mail.wire.send"))]));
    assert_eq!(w.callers, BTreeSet::from([n("mail.message.outcome")]), "a verb new with another way of calling");
    assert!(!w.is_empty());
    assert!(widening(&new, &new).is_empty());
}

#[test]
fn t15_the_role_rows_are_checked_against_the_verbs_both_ways() {
    let tables = put_together(&core(), &[mail(Version::new(1, 0, 0))]).unwrap();
    let member = n("member");
    let list = n("mail.message.list");
    let check = check_role_rows(&tables, [(&member, &list)]).expect("a role holds a power a verb is guarded by");
    assert!(check.in_no_role_row.contains(&verbs::INSTALL), "no role row reaches pack.install: only the Owner calls it");
    let ghost = n("memory.share_own_ghost");
    refused_with(check_role_rows(&tables, [(&member, &ghost)]), words::UNKNOWN_REFERENCE);
}

#[test]
fn the_words_are_the_contracts_list_and_the_runtimes_each_once() {
    let all = words();
    assert!(all.contains(&core_pack_api::words::NO_SETTLE_ENTRY), "the contract's one list is taken whole");
    assert_eq!(all.iter().collect::<BTreeSet<_>>().len(), all.len());
}

#[test]
fn t13_an_install_of_code_owes_the_test_run_and_an_install_of_words_owes_none() {
    // Card T13: "An install of a pack that carries code owes that run"; the core runs it at a tick where the body is
    // and records the verdict for the candidate's hash. A pack of words and data is active at once and owes nothing.
    let (store, mut w) = store_with_core();
    let (row, batch) = install(&store.snapshot(), &mail(Version::new(1, 0, 0)), place()).expect("installs");
    assert_eq!(row.state, PackState::Candidate);
    apply(&mut w, batch);
    let owed = store.markers(&WORK_TEST_RUN);
    assert_eq!(owed.len(), 1);
    assert_eq!(owed[0].key, b"mail".to_vec(), "the marker names the pack; its row names the hash to test");
    let (row, batch) = install(&store.snapshot(), &notes(), place()).expect("installs");
    assert_eq!(row.state, PackState::Active);
    apply(&mut w, batch);
    assert_eq!(store.markers(&WORK_TEST_RUN).len(), 1, "words and data owe no test run");
    // A new version of code beside the active pin owes its own run.
    let (_, batch) = upgrade(&store.snapshot(), &notes_with_code(), place()).expect("an upgrade");
    assert!(batch.wants.iter().any(|x| matches!(x, core_rows::store::Want::Owe { work, .. } if *work == WORK_TEST_RUN)));
}

fn notes_with_code() -> Declaration {
    let mut d = notes();
    d.version = Version::new(2, 0, 0);
    d.body = BodyForm::Sandboxed { code: ContentHash::of(b"the notes body") };
    d
}

// ---------------------------------------------------------------------------------------------
// The organ: its recipe and its frame are values; the runner is the host's (PK6, PK22)
// ---------------------------------------------------------------------------------------------

fn recipe() -> OrganRecipe {
    OrganRecipe {
        version: Some("1.0.0".into()),
        threads: None,
        memory_bytes: None,
        builds: vec![OrganBuild { platform: "x86_64-unknown-linux-gnu".into(), hash: ContentHash::of(b"the organ"), bytes: 9 }],
    }
}

struct Runner(bool);
impl OrganRunner for Runner {
    fn start(&self, _build: &OrganBuild) -> Result<(), Refusal> {
        if self.0 { Ok(()) } else { Err(Refusal::new(n("host.sandbox_refused"), "the sandbox would not start it")) }
    }
}

#[test]
fn pk6_an_organ_starts_only_through_the_hosts_runner_from_the_pinned_recipe_and_an_absent_runner_is_a_visible_non_start() {
    let r = recipe();
    r.check().expect("a recipe with one plain build");
    let pinned = r.hash();
    let linux = "x86_64-unknown-linux-gnu";
    // The host's side, as a host writes it: Pack hands over the pinned build as a value; the host's runner starts it.
    let host = |runner: Option<&dyn OrganRunner>, pinned: &ContentHash, platform: &str| match (build_to_start(&r, pinned, platform), runner) {
        (Err(e), _) => OrganStart::NotStarted { word: e.word, why: e.why },
        (Ok(_), None) => OrganStart::NotStarted { word: words::ORGAN_NOT_STARTED, why: "this host has no runner for organs".into() },
        (Ok(build), Some(runner)) => match runner.start(build) {
            Ok(()) => OrganStart::Started { platform: platform.to_string(), hash: build.hash },
            Err(e) => OrganStart::NotStarted { word: e.word, why: e.why },
        },
    };
    assert_eq!(build_to_start(&r, &pinned, linux).expect("the pinned build").hash, ContentHash::of(b"the organ"));
    assert!(matches!(host(Some(&Runner(true)), &pinned, linux), OrganStart::Started { .. }));
    let not = |s: OrganStart| match s {
        OrganStart::NotStarted { word, .. } => word,
        OrganStart::Started { .. } => panic!("started where it must not"),
    };
    assert_eq!(not(host(None, &pinned, linux)), words::ORGAN_NOT_STARTED, "no runner: not a success");
    assert_eq!(not(host(Some(&Runner(true)), &pinned, "aarch64-apple-darwin")), words::ORGAN_NOT_STARTED);
    assert_eq!(not(host(Some(&Runner(true)), &ContentHash::of(b"another recipe"), linux)), words::ORGAN_NOT_STARTED);
    assert_eq!(not(host(Some(&Runner(false)), &pinned, linux)), n("host.sandbox_refused"), "the runner's own refusal");
    // The old facet's checks.
    let mut twice = recipe();
    twice.builds.push(twice.builds[0].clone());
    refused_with(twice.check(), words::ORGAN_RECIPE);
    refused_with(OrganRecipe { builds: Vec::new(), ..recipe() }.check(), words::ORGAN_RECIPE);
    refused_with(OrganRecipe { threads: Some(0), ..recipe() }.check(), words::ORGAN_RECIPE);
}

proptest::proptest! {
    /// PK22: a message of any size reaches the other side whole, across as many frames as the limit makes; the size
    /// is never a reason to cut or refuse it.
    #[test]
    fn pk22_a_message_of_any_size_crosses_whole_in_frames(message in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..4096), limit in 1u32..600) {
        let bytes = organ::frames(&message, limit);
        let (read, used) = organ::read_message(&bytes, limit).expect("the frames read back");
        proptest::prop_assert_eq!(read, message);
        proptest::prop_assert_eq!(used, bytes.len());
    }
}

#[test]
fn pk22_a_frame_over_the_limit_or_cut_short_is_refused_never_read_short() {
    let bytes = organ::frames(b"hello organ", 4);
    refused_with(organ::read_message(&bytes, 3), words::ORGAN_FRAME);
    refused_with(organ::read_message(&bytes[..bytes.len() - 1], 4), words::ORGAN_FRAME);
    let mut flag = bytes.clone();
    flag[4] = 7;
    refused_with(organ::read_message(&flag, 4), words::ORGAN_FRAME);
}

// ---------------------------------------------------------------------------------------------
// PACK-FILES: a file is served at the pin in force, by its declared path, with the pinned bytes only
// ---------------------------------------------------------------------------------------------

#[test]
fn pk12_pk14_a_file_is_served_at_the_pin_in_force_by_its_declared_path_and_only_with_its_pinned_bytes() {
    let (store, mut w) = store_with_core();
    let mut v1 = notes();
    v1.files = vec![FileDecl::of("skills/notes/SKILL.md", b"# Notes v1\n")];
    apply(&mut w, install(&store.snapshot(), &v1, place()).unwrap().1);
    let file = file_in_force(&n("notes"), read_row(&store.snapshot(), &n("notes")).unwrap().as_ref(), "skills/notes/SKILL.md").expect("declared at the pin in force");
    assert_eq!(file.pin, v1.pin(), "the reader learns which version it read (PK12)");
    assert_eq!(serve(&file, Some(b"# Notes v1\n")), Ok(&b"# Notes v1\n"[..]));
    // Bytes of another version, or none here: never served as the file.
    refused_with(serve(&file, Some(b"# Notes v2\n")), words::FILE_BYTES_NOT_PINNED);
    refused_with(serve(&file, None), words::FILE_BYTES_MISSING);
    // A path the declaration does not list, as a repository path would be (PK14), and a pack not installed.
    refused_with(file_in_force(&n("notes"), read_row(&store.snapshot(), &n("notes")).unwrap().as_ref(), "../mail/skills/mail/SKILL.md"), words::FILE_NOT_DECLARED);
    refused_with(file_in_force(&n("mail"), read_row(&store.snapshot(), &n("mail")).unwrap().as_ref(), "skills/mail/SKILL.md"), words::NOT_INSTALLED);
    // A pack switched off serves nothing until it is on again.
    apply(&mut w, switch_off(&store.snapshot(), &n("notes"), place()).unwrap());
    refused_with(file_in_force(&n("notes"), read_row(&store.snapshot(), &n("notes")).unwrap().as_ref(), "skills/notes/SKILL.md"), words::NOT_INSTALLED);
}

#[test]
fn pk13_the_packs_own_list_and_the_vaults_are_compared_and_a_line_only_the_vault_holds_is_shown() {
    // Draft chapter 2, "The pack's own list, and the vault's": two writers, so that an agent can compare them.
    let mut d = notes();
    d.values = vec![KeyValue { key: n("setting.test_cadence"), value: Value::Int(120_000) }];
    d.risky_asked = vec![RiskyAsked { key: n("setting.allow_unsigned_bodies"), why: "a test".into() }];
    let pack = pack_list(&d);
    assert_eq!(pack.len(), 2);
    let landed = |key: &'static str, v: i64| ChangeLine { key: n(key), value: Some(Value::Int(v)) };
    let relaxed = ChangeLine { key: n("setting.allow_unsigned_bodies"), value: Some(Value::Bool(true)) };
    assert!(compare(&pack, &[landed("setting.test_cadence", 120_000), relaxed.clone()]).agrees(), "the Owner's relaxing matches the ask");
    let differs = compare(&pack, &[landed("setting.test_cadence", 120_000), relaxed, landed("setting.other", 1)]);
    assert_eq!(differs.only_in_vault, vec![landed("setting.other", 1)], "a change the pack did not list is shown");
    let missing = compare(&pack, &[]);
    assert_eq!(missing.only_in_pack.len(), 2);
}

/// PK2, PK9, PK18: a body installed again with the same fingerprint (content hash) keeps its approval; any other
/// hash is tested again.
#[test]
fn pk2_pk9_a_reinstall_honours_a_passed_verdict_only_for_the_hash_it_judged() {
    let (store, mut w) = store_with_core();
    let m1 = mail(Version::new(1, 0, 0));
    apply(&mut w, install(&store.snapshot(), &m1, place()).unwrap().1);
    apply(&mut w, record_verdict(&store.snapshot(), &n("mail"), Verdict { hash: m1.content_hash(), passed: true }, place()).unwrap());
    apply(&mut w, remove(&store.snapshot(), &n("mail"), place()).unwrap());
    // The same bytes again: the verdict it earned stands, and no test run is owed.
    let (row, batch) = install(&store.snapshot(), &m1, place()).unwrap();
    assert_eq!(row.state, PackState::Active);
    assert!(!batch.wants.iter().any(|x| matches!(x, core_rows::store::Want::Owe { work, .. } if *work == WORK_TEST_RUN)));
    // Other bytes under the same name and version: refused, one name and version stand for one hash (CF-13).
    let mut m1b = m1.clone();
    m1b.words.error_words.push(n("mail.refused"));
    refused_with(install(&store.snapshot(), &m1b, place()), words::ALREADY_INSTALLED);
    // Other bytes under a new version: a candidate, tested again.
    m1b.version = Version::new(1, 0, 1);
    let (row, batch) = install(&store.snapshot(), &m1b, place()).unwrap();
    assert_eq!(row.state, PackState::Candidate);
    assert!(batch.wants.iter().any(|x| matches!(x, core_rows::store::Want::Owe { work, .. } if *work == WORK_TEST_RUN)));
}

#[test]
fn pk10_two_request_shapes_that_can_match_one_request_with_two_classes_are_refused() {
    let shape = |path: &str, class: RequestClass| RequestShape { host: "the-same-host-in-every-shape".into(), method: "POST".into(), path: path.into(), class };
    let with = |shapes: Vec<RequestShape>| {
        let mut d = mail(Version::new(1, 0, 0));
        d.requests.shapes = shapes;
        validate(&d)
    };
    refused_with(with(vec![shape("/v1/users/*/send", RequestClass::Send), shape("/v1/users/me/send", RequestClass::Read)]), words::REQUEST_AMBIGUOUS);
    refused_with(with(vec![shape("/v1/**", RequestClass::Send), shape("/v1/users/me", RequestClass::Read)]), words::REQUEST_AMBIGUOUS);
    // The same class, or shapes no one request can match both of: kept.
    assert!(with(vec![shape("/v1/users/*/send", RequestClass::Send), shape("/v1/users/me/send", RequestClass::Send)]).is_ok());
    assert!(with(vec![shape("/v1/users/*/send", RequestClass::Send), shape("/v1/users/*/list", RequestClass::Read)]).is_ok());
    assert!(with(vec![shape("/v1/users/*", RequestClass::Send), shape("/v1/users/*/list", RequestClass::Read)]).is_ok());
}

#[path = "tests_job_call.rs"]
mod job_call;
