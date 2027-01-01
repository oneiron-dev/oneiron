//! Opening, pairing and restarting a vault under each start policy.

use super::*;
use crate::ReconnectPhase::{Ready,Fenced};
use crate::walk::bench::{admission, at, done, local_work, sign_chain};
use crate::call::tests::rooted::Caller;
use proofs_host::openings::plain;
use crate::walk::paired::{compare,disk,hand_lane,interrupted_pack_work,land,offer,pair,proof,vault_link};
use crate::walk::verbs::verbs;
use crate::fold::{FoldOutcome, fold_run};

mod switch_drill;
mod switch_signatures;

use crate::types::Receipt;
use crate::verbs::VerbBody;
use core_decls::grant::roles;
use core_grant::GrantState;
use core_machine::{MachineClass, MachineId};
use core_pack_api::{Answer, Declaration, Version};
use core_pack::Verdict;
use core_people::acts::KIND_PERSON_ADMITTED;
use core_people::{PersonId, PersonKind};
use core_rows::scope::Moment;
use core_vault::{ActBody, RootedBy, SignedAct};
use std::collections::BTreeMap;
use std::time::Instant;

fn args(store: StoreAt, keystore: Keystore, start: Start) -> OpenArgs {
    OpenArgs::new(store, keystore, at(1_000)).start(start).first_person("Ann")
}

fn opened(r: Result<Gate, Refusal>) -> Gate {
    r.expect("the vault opens")
}

fn refused<T>(r: Result<T, Refusal>) -> Refusal {
    match r {
        Ok(_) => panic!("refused"),
        Err(refusal) => refusal,
    }
}

fn open(start: Start) -> Gate {
    opened(Gate::open(args(StoreAt::InMemory, Keystore::in_memory(), start)))
}

fn tables_with_rows(gate: &Gate) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for (key, _) in gate.store.snapshot().raw_rows() {
        *out.entry(key.table.as_str().to_string()).or_insert(0) += 1;
    }
    out
}

fn first_person(gate: &Gate) -> PersonId {
    gate.folded.people.first_person().expect("the first commit wrote a first person")
}

fn receipts(gate: &Gate) -> Vec<(u64, Receipt)> {
    let view = gate.store.snapshot();
    let mut out: Vec<(u64, Receipt)> = view
        .scan(&crate::kinds::TABLE_RECEIPT, b"")
        .into_iter()
        .map(|(_, row)| (row.stamp.when.0, row.read_in_form::<Receipt>().expect("a receipt reads")))
        .collect();
    out.sort_by_key(|(when, r)| (*when, r.end != ReceiptEnd::FirstCommit));
    out
}

fn signer_public(gate: &Gate) -> Option<core_secret::PublicKey> {
    gate.signing_key.and_then(|k| gate.keystore.public(&k))
}

// Compare reopens without the random machine and person IDs.
#[derive(Debug, PartialEq, Eq)]
struct Standing {
    rooted: bool,
    rooted_by: Option<RootedBy>,
    owners: usize,
    first_is_owner: bool,
    first_holds_the_owner_role: bool,
    signer_speaks_for_first: bool,
    owner_keys_of_first: usize,
    recovery_root: bool,
    machines: Vec<Option<MachineClass>>,
    this_machine_has_a_profile: bool,
    acts_in_the_log: usize,
    verbs: usize,
}

fn standing(gate: &Gate) -> Standing {
    let f = &gate.folded;
    let first = first_person(gate);
    let signer = signer_public(gate);
    Standing {
        rooted: f.rooted,
        rooted_by: f.vault.rooted_by(),
        owners: f.owners().len(),
        first_is_owner: f.owners() == [first],
        first_holds_the_owner_role: f.grant.all().any(|(g, s)| {
            g.holder == Holder::person(first) && g.role == Some(roles::OWNER) && s == GrantState::Standing
        }),
        signer_speaks_for_first: signer.is_some_and(|k| f.people.person_of_key(&k) == Some(first)),
        owner_keys_of_first: f.people.owner_keys_of(&first).len(),
        recovery_root: f.people.recovery_root_of(&first).is_some(),
        machines: f.machine.everyone_in().iter().map(|m| f.machine.record(m).map(|r| r.class)).collect(),
        this_machine_has_a_profile: f.machine.record(&MachineId(gate.machine)).is_some(),
        acts_in_the_log: f.order().len(),
        verbs: gate.verbs.len(),
    }
}

#[test]
fn va_12_start_c_opens_with_exactly_the_rows_of_the_first_commit_and_no_root() {
    let gate = open(Start::NoRootYet);
    let view = gate.store.snapshot();
    let rows = tables_with_rows(&gate);

    let tables: Vec<&str> = rows.keys().map(String::as_str).collect();
    assert_eq!(
        tables,
        vec![
            "gate.local",
            "gate.receipt",
            "gate.receipt_line",
            "gate.receipt_line_here",
            "grant.grant",
            "memory.entity",
            "memory.erased_by_key",
            "memory.index.order",
            "memory.index.order.row",
            "memory.index.row",
            "memory.index.words.document",
            "memory.index.words.posting",
            "pack.catalogue",
            "project.in_force",
            "project.revision",
            "project.root",
            "setting.accepted",
            "setting.default",
            "store.copy",
        ],
        "{rows:?}"
    );
    assert_eq!(rows["store.copy"], 1);
    assert_eq!(rows["pack.catalogue"], 1);
    assert_eq!(rows["setting.default"], gate.tables.keys.iter().count());
    assert_eq!(rows["gate.receipt"], 1);
    assert_eq!(rows["gate.local"], 2, "the row of this copy, and the signing key this machine made before the first commit (card T26)");
    // Index rows and the receipt itself never become receipt lines.
    let named: usize = rows.iter().filter(|(table, _)| !table.starts_with("gate.receipt") && !table.starts_with("memory.index.")).map(|(_, n)| *n).sum();
    assert_eq!(rows["gate.receipt_line"] + rows["gate.receipt_line_here"], named);
    assert_eq!(rows["memory.entity"], 2, "the first person and the root project");
    assert!(gate.tables.jobs.iter().filter(|j| j.owner == core_pack::CORE).all(|j| !j.what.repeats_by_itself()));

    // A machine key exists even before rooting. Its storage ID identifies the copy.
    assert!(rows.keys().all(|t| !t.starts_with("vault.") && !t.starts_with("machine.")));
    assert!(core_vault::log::identity(&view).is_none());
    assert!(!gate.folded.rooted);
    assert_eq!(gate.folded.rooting(), core_people::Rooting::None);
    assert_eq!(core_rows::store::read_storage_id(&view), Some(gate.copy.storage));
    let key = super::read_machine_key(&view).expect("the machine's signing key");
    assert_eq!(gate.machine, MachineId::of_key(&key).0, "one name, the key's, from the first commit on");
    assert_eq!(gate.folded.machine.everyone_in(), vec![MachineId(gate.machine)], "the one machine is in");
    assert!(gate.folded.machine.record(&MachineId(gate.machine)).is_none(), "and has no profile");
    assert!(gate.signing_key.is_none());
    assert!(gate.copy.joined, "a vault made here is joined");

    let first = first_person(&gate);
    assert!(gate.folded.people.is_in(&first));
    assert_eq!(gate.folded.owners(), &[first]);
    assert!(view.get(&core_setting::default_row_key(&core_grant::KEY_ROLE_TABLE)).is_some(), "the role table's row");
    assert_eq!(gate.folded.role_value(), &core_grant::default_role_table());
    assert_eq!(core_project::read::root_project(&view), Some(core_project::moves::root_id(first)));

    let all = receipts(&gate);
    assert_eq!(all.len(), 1);
    let receipt = &all[0].1;
    assert_eq!((receipt.end, &receipt.verb), (ReceiptEnd::FirstCommit, &VERB_FIRST_COMMIT));
    assert_eq!(receipt.actor, Holder::person(first));
    assert!(receipt.under.is_empty() && receipt.acts.is_empty());
    let row = view.get(&crate::commit::receipt_key(&receipt.id)).expect("the receipt's row");
    assert_eq!((row.stamp.who, row.stamp.machine, row.stamp.basis), (first.0, gate.machine, receipt.id.0));

    assert_eq!(gate.verbs.len(), crate::core_body::all().len());
    assert!(gate.verbs.iter().all(|r| matches!(r.body, VerbBody::Core(_))));
    assert_eq!(read_local(&view).map(|l| l.made_with), Some(MadeWith::NoRootYet));
}

#[test]
fn a_machine_with_no_profile_proves_its_outside_door_with_the_key_that_names_it() {
    let gate = open(Start::NoRootYet);
    let signer = gate.ws_door_signer().expect("a signer for the outside door");
    assert_eq!(MachineId::of_key(&signer.public()).0, gate.machine);
}

#[test]
fn va_1_start_a_roots_the_vault_in_one_commit_with_its_id_the_first_acts_fingerprint() {
    let gate = open(Start::OwnersKey);
    let view = gate.store.snapshot();

    let identity = core_vault::log::identity(&view).expect("a rooted store holds the vault's id");
    let first_act = core_vault::log::act(&view, &identity.first.expect("the first act is here")).expect("it is in the log");
    assert_eq!(first_act.body.kind, core_vault::part::KIND_FIRST_ACT);
    assert_eq!(identity.vault, core_vault::vault_id_of(&first_act), "VA-1: the vault's id is the first act's fingerprint");
    assert_eq!(Some(first_act.body.signer), signer_public(&gate), "the owner's key, kept here, signed it");

    let s = standing(&gate);
    assert!(s.rooted);
    assert_eq!(s.rooted_by, Some(RootedBy::OwnerKey));
    assert!(s.first_is_owner && s.first_holds_the_owner_role, "{s:?}");
    assert!(s.signer_speaks_for_first, "the first person is bound to the key that roots the vault");
    assert!(s.recovery_root, "the first way back in");
    assert_eq!(s.machines, vec![Some(MachineClass::Yours)]);
    assert!(s.this_machine_has_a_profile);
    assert_eq!(read_local(&view).and_then(|l| l.machine), Some(gate.machine));
    let root = core_project::moves::root_id(first_person(&gate));
    assert!(core_project::read_in_force(&view, root).is_some(), "the root project is sealed at the rooting");

    let acts = core_vault::log::acts(&view);
    assert_eq!(acts.len(), s.acts_in_the_log);
    for act in &acts {
        assert_eq!(core_vault::log::verdict(&view, &act.id()), Some(core_vault::Verdict::Counted), "{}", act.body.kind);
    }
    let all = receipts(&gate);
    assert_eq!(all.iter().map(|(_, r)| r.verb.clone()).collect::<Vec<_>>(), vec![VERB_FIRST_COMMIT, VERB_ROOTING]);
    let rooting = &all[1].1;
    assert_eq!(rooting.actor, Holder::person(first_person(&gate)), "the receipt is stamped with the first person");
    let bases: std::collections::BTreeSet<Id> = view
        .scan(&core_vault::log::TABLE_VERDICT, b"")
        .into_iter()
        .map(|(_, row)| row.stamp.basis)
        .collect();
    assert_eq!(bases, [rooting.id.0].into(), "one commit holds every act's verdict");
    assert_eq!(gate.folded.store_seq, gate.seq(), "the folded state is current");
}

#[test]
fn start_b_roots_on_our_hosts_key_and_the_first_person_holds_no_key() {
    let account = Id::of(PURPOSE_FRESH, &[b"the account of the sign-up"]);
    let gate = open(Start::HostedFor { account });
    let view = gate.store.snapshot();
    let s = standing(&gate);
    assert!(s.rooted);
    assert_eq!(s.rooted_by, Some(RootedBy::OurHost));
    assert!(s.first_is_owner && s.first_holds_the_owner_role, "{s:?}");
    assert!(!s.signer_speaks_for_first, "our host is no person of the vault");
    assert_eq!(s.owner_keys_of_first, 0, "the first person holds no key");
    assert!(!s.recovery_root, "the way back in comes with the owner's first key");
    assert_eq!(s.machines, vec![Some(MachineClass::Hosted)]);
    let host = signer_public(&gate).expect("our host's key is kept here");
    assert_eq!(gate.folded.people.person_of_key(&host), None);
    assert_eq!(gate.folded.vault.root().map(|r| r.key), Some(host));
    assert_eq!(gate.folded.rooting(), core_people::Rooting::Hosted { host });
    assert_eq!(read_local(&view).and_then(|l| l.account), Some(account), "the account is kept in the Gate's local row only");
    // The first admission lets the host seal the root project for its owner.
    let root = core_project::moves::root_id(first_person(&gate));
    assert!(core_project::read_in_force(&view, root).is_some(), "the root project of start B is in force");
}

// PK-4. The build supplies setting defaults. Installation alone activates the jobs.
#[test]
fn sg_2_a_later_open_under_a_build_with_a_new_key_writes_its_default_in_one_commit() {
    let dir = tempfile::tempdir().expect("a folder");
    let keys = tempfile::tempdir().expect("a folder");
    let folder = dir.path().join("vault");
    let defaults = {
        let ks = Keystore::open(keys.path()).expect("the keystore opens");
        let gate = opened(Gate::open(args(StoreAt::Folder(folder.clone()), ks, Start::NoRootYet)));
        tables_with_rows(&gate)["setting.default"]
    };
    let mut notes = crate::tables::tests::words_pack("notes");
    notes.body = core_pack_api::BodyForm::Compiled;
    let limit = Name::new("notes.limit");
    notes.keys = vec![core_decls::setting::KeyDecl::new(
        limit.clone(),
        core_decls::setting::Value::Int(5),
        core_decls::setting::Value::Int(0),
        core_decls::setting::CompareRule::SmallerIsStricter,
    )];
    notes.jobs = vec![core_decls::schedule::JobDecl::new(Name::new("notes.sweep"), core_decls::schedule::When::Every { period_ms: 60_000 })];
    let reopen = |compiled: Vec<Declaration>| {
        let ks = Keystore::open(keys.path()).expect("the keystore opens again");
        let mut a = args(StoreAt::Folder(folder.clone()), ks, Start::NoRootYet);
        a.compiled = compiled;
        opened(Gate::open(a))
    };
    let gate = reopen(vec![notes.clone()]);
    let rows = tables_with_rows(&gate);
    assert_eq!(rows["setting.default"], defaults + 1, "the new key's accepted default");
    assert!(gate.store.snapshot().get(&core_setting::default_row_key(&limit)).is_some());
    assert!(!rows.contains_key("schedule.due"), "a pack that is not installed arms no job here");
    let upkeep: Vec<Receipt> = receipts(&gate).into_iter().map(|(_, r)| r).filter(|r| r.verb == VERB_OPEN).collect();
    assert_eq!(upkeep.len(), 1, "one commit");
    assert_eq!(upkeep[0].actor, Holder::machine(gate.machine));
    let seq = gate.seq();
    drop(gate);
    let again = reopen(vec![notes]);
    assert_eq!(again.seq(), seq, "nothing new: a plain open writes nothing");
}

fn commit_rows(gate: &mut Gate, what: &[u8], batch: Batch, times: Times) {
    let call = CallId::of(&[b"test", what]);
    let plan = plan_of(call, core_pack::verbs::INSTALL, Holder::person(first_person(gate)), Origin::Host, ReceiptEnd::Applied, batch);
    if let Err(r) = commit::commit_at(gate, plan, times) {
        panic!("the commit lands: {r}");
    }
}

#[test]
fn pk_4_a_compiled_pack_is_in_the_tables_and_its_verbs_are_inert_until_it_is_installed() {
    let mail: Declaration = crate::tables::tests::mail(Version::new(1, 0, 0));
    let send = Name::new("mail.message.send");
    let mut a = args(StoreAt::InMemory, Keystore::in_memory(), Start::NoRootYet);
    a.compiled = vec![mail.clone()];
    a.bodies = vec![Arc::new(verbs(mail.pin(), |_| Ok(Answer::default())))];
    let mut gate = opened(Gate::open(a));
    assert!(gate.tables.verbs.get(&send).is_some(), "the build's declaration is in the tables");
    assert!(gate.tables.kinds.contains(&Name::new("mail.message")));
    assert!(gate.verbs.get(&send).is_none(), "a body with no install is inert");
    assert_eq!(gate.verbs.here_of(&mail.name), None);

    let (_, b) = core_pack::install(&gate.store.snapshot(), &mail, vault_place()).expect("the install's rows");
    commit_rows(&mut gate, b"install", b, at(2_000));
    rebuild_tables(&mut gate, at(2_000)).expect("rebuilt");
    assert!(gate.verbs.get(&send).is_none(), "a candidate's verbs do not run (PK-4)");
    let verdict = Verdict { hash: mail.content_hash(), passed: true };
    let b = core_pack::record_verdict(&gate.store.snapshot(), &mail.name, verdict, vault_place()).expect("the verdict's rows");
    commit_rows(&mut gate, b"verdict", b, at(2_001));
    assert!(gate.verbs.get(&send).is_none(), "the table of verbs moves only when it is built again");
    assert!(!gate.store.markers(&core_pack::WORK_REBUILD_VERB_TABLE).is_empty(), "the install owes the rebuild");
    rebuild_tables(&mut gate, at(2_002)).expect("rebuilt");
    assert!(matches!(gate.verbs.get(&send).map(|r| &r.body), Some(VerbBody::Pack(_))), "installed, on, its body here");
    assert!(gate.verbs.runs_here(&mail.name));
    assert_eq!(gate.folded.store_seq, gate.seq(), "the rebuild keeps the folded state current");
}

#[test]
fn restored_image_open_folds_projects_in_force_and_refolds_grants() {
    use core_replica::copies::{self, ImageForm, KeyCustody, RestoreFacts};
    use core_rows::store::Stamp;
    use proofs_host::{Machine, Vault};

    let mut vault = Vault::open(Default::default());
    let owner = vault.owner_person();
    let child = vault.start_project("Orchard", vault_place().world);
    let member = vault.let_in("Jo", Some(child));
    let source = vault.host().gate().store_snapshot();
    let projects = core_project::read::held_projects(&source);
    assert_eq!(projects.len(), 2);
    let now = vault.now() + 1;
    vault.close();

    let machine = Machine::new();
    let opening = |start| {
        let mut request = args(
            StoreAt::Folder(machine.data()),
            Keystore::open(&machine.keys()).unwrap(),
            start,
        );
        request.times = at(now);
        request
    };
    let joining = opened(Gate::open(opening(Start::Joining)));
    let kinds: Vec<_> = joining
        .tables
        .kinds
        .iter()
        .map(|e| e.what.clone())
        .collect();
    let storage = joining.copy.storage;
    drop(joining);
    let key = FileKey::generate();
    let image =
        copies::seal_image(&source, ImageForm::Backup, &kinds, &key, None, Moment(now)).unwrap();
    let facts = RestoreFacts {
        kinds: &kinds,
        custody: &KeyCustody::default(),
        now: Moment(now),
        by: owner.0,
        zones: &core_schedule::NO_ZONE,
    };
    {
        let (store, mut writer) = machine.closed_store_with_writer();
        let restored = copies::land_into_empty(&store.snapshot(), &image, &key, &facts).unwrap();
        let stamp = Stamp {
            who: owner.0,
            when: facts.now,
            basis: image.content,
            machine: storage,
        };
        writer.apply(restored.into_change(&stamp)).unwrap();
        let view = store.snapshot();
        assert!(read_local(&view).is_none());
        assert!(view.scan(&core_project::TABLE_IN_FORCE, b"").is_empty());
    }
    let reopen = || opened(Gate::open_existing(opening(Start::OwnersKey).into()));
    let gate = reopen();
    let view = gate.store.snapshot();
    assert_eq!(
        view.scan(&core_project::TABLE_IN_FORCE, b"").len(),
        projects.len()
    );
    for project in projects {
        assert!(core_project::read_in_force(&view, project).is_some());
    }
    assert!(
        gate.folded
            .grant
            .standing_of(&Holder::person(member.person))
            .iter()
            .any(|grant| grant.reach == core_grant::Reach::At(child))
    );
    let seq = gate.seq();
    assert_eq!(gate.folded.store_seq, seq);
    drop(view);
    drop(gate);
    assert_eq!(reopen().seq(), seq, "the projects already stand");
}

#[test]
fn a_machine_that_joins_later_writes_only_its_storage_row_and_roots_nothing() {
    let mut gate = open(Start::Joining);
    let rows = tables_with_rows(&gate);
    // Replica restores into a store that contains only store.copy.
    assert_eq!(rows.keys().map(String::as_str).collect::<Vec<_>>(), vec!["store.copy"]);
    let view = gate.store.snapshot();
    assert!(read_local(&view).is_none());
    assert!(gate.folded.people.first_person().is_none());
    assert!(core_vault::log::identity(&view).is_none(), "it never makes a first signed act");
    assert_eq!(refused(gate.root(Start::OwnersKey, at(2_000))).word, words::NO_FIRST_PERSON);
    assert_eq!(gate.verbs.len(), crate::core_body::all().len(), "the table of verbs holds the core's verbs only");
}

fn admit_many(gate: &mut Gate, n: usize, per_commit: usize, times: Times) {
    for offset in (0..n).step_by(per_commit) {
        let made = (offset + per_commit).min(n);
        let drafts = (offset + 1..=made).map(|i| {
            let person = PersonId::of(&[b"admitted", &(i as u64).to_le_bytes()]);
            (None, KIND_PERSON_ADMITTED, admission(person))
        });
        let acts = sign_chain(gate, drafts.collect(), times);
        let read = gate.read_state(times);
        let steps = fold_run(&read, &acts).expect("the acts fold");
        assert!(steps.iter().all(|s| s.outcome == FoldOutcome::Counted));
        let after = steps.last().expect("one step at least").next.clone();
        let batch = steps.into_iter().fold(Batch::new(), |b, s| b.and(s.batch));
        let call = CallId::of(&[b"admit", &(made as u64).to_le_bytes()]);
        let plan = plan_of(call, KIND_PERSON_ADMITTED, Holder::person(first_person(gate)), Origin::Host, ReceiptEnd::Applied, batch);
        let done = commit::commit_at(gate, plan, times).expect("lands");
        gate.folded = std::sync::Arc::new(after);
        std::sync::Arc::make_mut(&mut gate.folded).store_seq = done.committed.seq;
    }
}

#[test]
#[ignore]
fn open_cost_by_the_number_of_acts_in_the_log() {
    for (what, start) in [("C", Start::NoRootYet), ("A", Start::OwnersKey)] {
        let started = Instant::now();
        let gate = open(start);
        println!("OPEN-COST in memory, empty store, start {what}: open_ms={} (core_decl alone: {} ms)", started.elapsed().as_millis(), {
            let t = Instant::now();
            crate::tables::core_decl().expect("checks");
            t.elapsed().as_millis()
        });
        drop(gate);
    }
    for n in [0usize, 100, 400] {
        let dir = tempfile::tempdir().expect("a folder");
        let keys = tempfile::tempdir().expect("a folder");
        let folder = dir.path().join("vault");
        {
            let ks = Keystore::open(keys.path()).expect("the keystore opens");
            let mut gate = opened(Gate::open(args(StoreAt::Folder(folder.clone()), ks, Start::OwnersKey)));
            admit_many(&mut gate, n, 50, at(3_000));
        }
        let ks = Keystore::open(keys.path()).expect("the keystore opens again");
        let started = Instant::now();
        let gate = opened(Gate::open(args(StoreAt::Folder(folder.clone()), ks, Start::NoRootYet)));
        let took = started.elapsed();
        println!("OPEN-COST acts={} commits={} open_ms={}", gate.folded.order().len(), gate.seq(), took.as_millis());
    }
}

/// What `open` costs when it folds the log from the first act (no checkpoint): stores of 200 and
/// 800 signed acts besides the rooting's, in a folder, opened three times each. Run once in
/// release: `cargo test --release -p core-gate open_folds_the_whole_log -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, run by hand in release mode"]
fn open_folds_the_whole_log_at_every_open_and_this_is_what_it_costs() {
    for n in [200usize, 800] {
        let dir = tempfile::tempdir().expect("a folder");
        let keys = tempfile::tempdir().expect("a folder");
        let folder = dir.path().join("vault");
        {
            let ks = Keystore::open(keys.path()).expect("the keystore opens");
            let mut gate = opened(Gate::open(args(StoreAt::Folder(folder.clone()), ks, Start::OwnersKey)));
            admit_many(&mut gate, n, 50, at(3_000));
        }
        let mut took = Vec::new();
        let mut acts = 0;
        for _ in 0..3 {
            let ks = Keystore::open(keys.path()).expect("the keystore opens again");
            let started = Instant::now();
            let gate = opened(Gate::open(args(StoreAt::Folder(folder.clone()), ks, Start::NoRootYet)));
            took.push(started.elapsed().as_millis());
            acts = gate.folded.order().len();
        }
        let per_act = *took.iter().min().expect("three opens") as f64 / acts as f64;
        println!(
            "JB-OPEN-COST profile={} acts={acts} open_ms={took:?} min_ms={} ms_per_act={per_act:.3}",
            if cfg!(debug_assertions) { "debug" } else { "release" },
            took.iter().min().expect("three opens"),
        );
    }
}

// The host signs for a keyless owner. These acts exercise the fold at commit.
fn commit_signed(gate: &mut Gate, what: &[u8], acts: Vec<SignedAct>, batch: Batch, times: Times) -> Result<(), Refusal> {
    let verb = acts.first().map(|a| a.body.kind.clone()).expect("one act at least");
    let mut plan = plan_of(CallId::of(&[b"start b", what]), verb, Holder::person(first_person(gate)), Origin::Host, ReceiptEnd::Applied, batch);
    plan.acts = acts;
    commit::commit_at(gate, plan, times).map(|_| ())
}

fn give_role(holder: Holder, role: Name) -> Vec<u8> {
    let give = core_grant::fold::Give::new(
        holder, Some(role), Default::default(), core_grant::Reach::Vault, core_grant::GrantKind::Ordinary,
    );
    core_grant::fold::payload(&give)
}

// The device enrolment, proof of possession and recovery root land together.
fn the_owners_first_key(gate: &mut Gate) -> (Keystore, KeyHandle) {
    let first = first_person(gate);
    let vault = gate.folded.vault.vault();
    let mut device = Keystore::in_memory();
    let (dh, rh, kit) = (device.generate(), device.generate(), device.generate());
    let (dk, rk) = (device.public(&dh).expect("made"), device.public(&rh).expect("made"));
    use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
    use core_people::keys::{binding_draft, enrol_key, set_recovery_root_keys};
    let poss = |h: &KeyHandle, k, class| device.sign(h, PURPOSE_KEY_POSSESSION, &possession_message(vault, first, k, class)).expect("signs");
    let people = &gate.folded.people;
    let of_device = poss(&dh, dk, KeyClass::Device);
    let of_root = poss(&rh, rk, KeyClass::RecoveryRoot);
    let enrol = enrol_key(people, first, dk, KeyClass::Device, Some(of_device))
        .expect("People drafts the enrolment");
    let root = set_recovery_root_keys(people, first, rk, device.public(&kit), Some(of_root))
        .expect("People drafts the recovery root");
    let bind = binding_draft(first, dk);
    let acts = sign_chain(
        gate,
        vec![
            (None, enrol.kind, enrol.payload),
            (Some((&device, dh)), bind.kind, bind.payload),
            (Some((&device, dh)), root.kind, root.payload),
        ],
        at(2_000),
    );
    commit_signed(gate, b"first key", acts, Batch::new(), at(2_000)).expect("the first owner key lands");
    (device, dh)
}

#[test]
fn start_b_after_the_owners_first_key_our_hosts_word_no_longer_counts_for_owning() {
    let mut gate = open(Start::HostedFor { account: Id::of(PURPOSE_FRESH, &[b"the sign-up"]) });
    let (device, dh) = the_owners_first_key(&mut gate);
    assert!(gate.folded.people.owner_key_required(), "an owner key is bound");
    assert_eq!(gate.folded.vault.state(), core_vault::life::RootState::Rooted, "Vault's part: the account alone no longer vouches");
    let p2 = PersonId::of(&[b"start b", b"after"]);
    let admit = sign_chain(&gate, vec![(Some((&device, dh)), KIND_PERSON_ADMITTED, admission(p2))], at(2_100));
    commit_signed(&mut gate, b"admit", admit, Batch::new(), at(2_100)).expect("the Owner's own key admits");
    let by_host = sign_chain(&gate, vec![(None, core_grant::fold::act_kinds::GIVE, give_role(Holder::person(p2), roles::MEMBER))], at(2_200));
    let refusal = refused(commit_signed(&mut gate, b"by host", by_host, Batch::new(), at(2_200)));
    assert_eq!(refusal.word, core_grant::words::OWNER_KEY_REQUIRED, "{refusal}");
    let by_key = sign_chain(&gate, vec![(Some((&device, dh)), core_grant::fold::act_kinds::GIVE, give_role(Holder::person(p2), roles::MEMBER))], at(2_300));
    commit_signed(&mut gate, b"by key", by_key, Batch::new(), at(2_300)).expect("the Owner's key gives");
    assert!(!gate.folded.grant.standing_of(&Holder::person(p2)).is_empty());
}

// T23. The owner can opt into account confirmation for risky settings.
#[test]
fn the_owners_change_of_a_risky_setting_passes_with_the_key_and_with_the_setting_on_by_the_sign_in_alone() {
    use core_setting::{SettingActPayload, SettingPlace, SlotId, SlotRead, SlotWrite};
    use crate::tables::keys::{RECOVERY_WAIT_MS, SIGN_IN_CHANGES_RISKY_SETTINGS};
    use core_decls::setting::Value;
    let set = |gate: &Gate, key: Name, value: Value| {
        let seen = gate.folded.setting.heads(&SlotId { key: key.clone(), place: SettingPlace::Vault });
        SettingActPayload { writes: vec![SlotWrite::set(key, SettingPlace::Vault, &value, seen)] }.encode()
    };
    let wait_now = |gate: &Gate| gate.folded.setting.read(&SlotId { key: RECOVERY_WAIT_MS, place: SettingPlace::Vault }, &gate.tables.keys, &SlotRead::NoRow).map(|(read, _)| read);
    let mut gate = open(Start::HostedFor { account: Id::of(PURPOSE_FRESH, &[b"the sign-up"]) });
    let by_sign_in = sign_chain(&gate, vec![(None, core_setting::ACT_SET, set(&gate, RECOVERY_WAIT_MS, Value::Int(0)))], at(1_500));
    let refusal = refused(commit_signed(&mut gate, b"risky, signed in", by_sign_in, Batch::new(), at(1_500)));
    assert_eq!(refusal.word, core_people::words::OWNER_KEY_ASKED, "{refusal}");
    let (device, key) = the_owners_first_key(&mut gate);
    let by_key = sign_chain(&gate, vec![(Some((&device, key)), core_setting::ACT_SET, set(&gate, RECOVERY_WAIT_MS, Value::Int(0)))], at(2_100));
    commit_signed(&mut gate, b"risky, by key", by_key, Batch::new(), at(2_100)).expect("the Owner's key changes the risky Setting");
    assert_eq!(wait_now(&gate), Some(SlotRead::Value(Value::Int(0))));
    // The account must vouch again after the owner changes this setting.
    let first = first_person(&gate);
    let saw: Vec<core_secret::PublicKey> = [device.public(&key), gate.folded.people.recovery_root_of(&first)].into_iter().flatten().collect();
    let switch = postcard::to_allocvec(&core_people::acts::SignInSwitch { saw }).expect("encodes");
    let on = sign_chain(
        &gate,
        vec![(Some((&device, key)), core_setting::ACT_SET, set(&gate, SIGN_IN_CHANGES_RISKY_SETTINGS, Value::Bool(true))), (Some((&device, key)), core_people::acts::KIND_SIGN_IN_SWITCH, switch)],
        at(2_200),
    );
    commit_signed(&mut gate, b"the setting on", on, Batch::new(), at(2_200)).expect("the Owner's key switches the Setting on");
    let by_sign_in = sign_chain(&gate, vec![(None, core_setting::ACT_SET, set(&gate, RECOVERY_WAIT_MS, Value::Int(3_600_000)))], at(2_300));
    commit_signed(&mut gate, b"risky, signed in, setting on", by_sign_in, Batch::new(), at(2_300)).expect("with the Setting on, the sign-in alone changes it");
    assert_eq!(wait_now(&gate), Some(SlotRead::Value(Value::Int(3_600_000))));
}

// The device owns its key. The Gate stores the act to sign until the call resumes.
#[test]
fn the_owners_own_key_signs_a_risky_change_through_call_and_it_lands_once() {
    use crate::core_body::part_a::setting::{SET, SlotValue};
    use crate::tables::keys::RECOVERY_WAIT_MS;
    use crate::types::CallAnswer;
    use core_decls::setting::Value;
    use core_setting::{SettingPlace, SlotId, SlotRead};
    let mut gate = open(Start::HostedFor { account: Id::of(PURPOSE_FRESH, &[b"the sign-up"]) });
    let (device, key) = the_owners_first_key(&mut gate);
    let owner_key = device.public(&key).expect("the Owner's key");
    let wait_now = |gate: &Gate| gate.folded.setting.read(&SlotId { key: RECOVERY_WAIT_MS, place: SettingPlace::Vault }, &gate.tables.keys, &SlotRead::NoRow).map(|(read, _)| read);
    let before = wait_now(&gate);
    let call = CallId::of(&[b"the Owner's risky change, by the key on his device"]);
    let caller = Caller::Device(&device, &key);
    let change = SlotValue { key: RECOVERY_WAIT_MS, place: SettingPlace::Vault, value: Value::Int(0) };
    let request = |gate: &Gate, caller: Caller<'_>, t| caller.request(gate, call, SET, plain(&change).encode(), t);
    let tell = |gate: &mut Gate, t: Times| gate.call(request(gate, caller, t), t);
    let asks_to_sign = |answer: &CallAnswer| matches!(answer, CallAnswer::Refused { refusal, receipt: None } if refusal.word == crate::words::SIGN_THIS_FIRST);
    let read_as = |gate: &Gate, caller, t| gate.acts_to_sign(call, &request(gate, caller, t).presented, t);

    let seq = gate.seq();
    let first = tell(&mut gate, at(2_100));
    assert!(asks_to_sign(&first), "{first:?}");
    let frames = read_as(&gate, caller, at(2_100));
    let [frame] = frames.as_slice() else { panic!("one act to sign: {frames:?}") };
    assert_eq!((&frame.kind, frame.signer, gate.seq()), (&core_setting::ACT_SET, owner_key, seq), "the Owner's own act, and nothing written");

    // M2-04. Only the requesting key may read the act under this challenge.
    let mut stranger = Keystore::in_memory();
    let strangers = stranger.generate();
    assert!(read_as(&gate, Caller::Device(&stranger, &strangers), at(2_100)).is_empty(), "another key reads no frame of this call");
    let stale = request(&gate, caller, at(2_000)).presented;
    assert!(gate.acts_to_sign(call, &stale, at(2_100)).is_empty(), "a proof over another challenge reads nothing");
    assert!(gate.acts_to_sign(call, &core_people::Presented::OneMachine, at(2_100)).is_empty(), "no key reads nothing");

    let by_another_key = SignedAct::sign(ActBody { signer: stranger.public(&strangers).expect("made"), ..frame.clone() }, &stranger, &strangers).expect("signs");
    let over_other_bytes = SignedAct::sign(ActBody { payload: [frame.payload.as_slice(), &[0]].concat(), ..frame.clone() }, &device, &key).expect("signs");
    for (not_taken, t) in [(by_another_key, at(2_101)), (over_other_bytes, at(2_102))] {
        gate.hand_signed_acts(call, vec![not_taken]);
        let answer = tell(&mut gate, t);
        assert!(asks_to_sign(&answer), "{answer:?}");
    }
    assert_eq!((gate.seq(), wait_now(&gate)), (seq, before.clone()), "nothing landed");

    let signed = SignedAct::sign(frame.clone(), &device, &key).expect("the device signs the act");
    gate.hand_signed_acts(call, vec![signed.clone()]);
    let landed = tell(&mut gate, at(2_103));
    assert!(matches!(landed, CallAnswer::Done { .. }), "{landed:?}");
    assert_eq!(wait_now(&gate), Some(SlotRead::Value(Value::Int(0))), "the risky Setting changed");
    assert_eq!(gate.folded.vault.seq_of(&owner_key).map(|(_, last)| last), Some(signed.id()), "the act on the log is the one his device signed");

    let seq = gate.seq();
    gate.hand_signed_acts(call, vec![signed]);
    let again = tell(&mut gate, at(2_104));
    assert!(matches!(again, CallAnswer::Done { .. }), "{again:?}");
    assert_eq!((gate.seq(), read_as(&gate, caller, at(2_104)).len()), (seq, 0), "landed once");
}

// The Gate refuses a looser policy from a delegate. A replicated act stays in the log without counting.
#[test]
fn a_grant_holders_loosening_of_the_encryption_policy_is_refused_in_the_policys_word() {
    use crate::core_body::part_b::people::{INVITE, InviteArgs, Invited};
    use crate::types::CallAnswer;
    use crate::walk::crypto_policy::next_revision;
    use core_decls::setting::Value;
    use core_secret::policy::{KEY_CRYPTO_POLICY, Policy};
    use core_setting::{SettingActPayload, SettingPlace, SlotId, SlotRead, SlotWrite};
    let mut gate = open(Start::OwnersKey);
    let place = core_vault::log::log_place();
    let invite = InviteArgs { kind: PersonKind::Human, label: "Bob".into(), lasts: 86_400_000, by_link: true, asks_account: false };
    let answer = Caller::Owner.call(&mut gate, "the Owner invites bob", INVITE, plain(&invite).encode(), at(1_100));
    let (output, _) = done(answer);
    let handed: crate::call::HandedValue = postcard::from_bytes(&output).expect("the link");
    let invited: Invited = postcard::from_bytes(&handed.answer).expect("the invitation");
    let mut device = Keystore::in_memory();
    let bobs = device.generate();
    let accepted = crate::call::invitee::accept_on_own_proof(&mut gate, &device, &bobs, invited.invitation, handed.value.as_slice().try_into().expect("a link's secret"), "bob accepts", place, at(1_200));
    assert!(matches!(accepted, Ok(CallAnswer::Done { .. })), "{accepted:?}");
    let names_the_key = core_grant::setting_key_power(&KEY_CRYPTO_POLICY).expect("a key's power");
    let give = core_grant::fold::Give::new(Holder::person(invited.person), None, [core_setting::ACT_SET, names_the_key].into_iter().collect(), core_grant::Reach::Vault, core_grant::GrantKind::Ordinary);
    let acts = sign_chain(&gate, vec![(None, core_grant::act_kinds::GIVE, core_grant::fold::payload(&give))], at(1_300));
    commit_signed(&mut gate, b"the Owner's Grant names the policy", acts, Batch::new(), at(1_300)).expect("the Owner's give");

    let slot = SlotId { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault };
    let in_force = |gate: &Gate| gate.folded.setting.read(&slot, &gate.tables.keys, &SlotRead::NoRow).map(|(read, _)| read);
    let bob_states = |gate: &mut Gate, what: &[u8], value: &Value, t: u64| {
        let payload = SettingActPayload { writes: vec![SlotWrite::set(KEY_CRYPTO_POLICY, SettingPlace::Vault, value, gate.folded.setting.heads(&slot))] }.encode();
        let acts = sign_chain(gate, vec![(Some((&device, bobs)), core_setting::ACT_SET, payload)], at(t));
        commit_signed(gate, what, acts, Batch::new(), at(t))
    };
    let second = next_revision(&Policy::default_of_the_build());
    bob_states(&mut gate, b"bob states revision 2", &second.to_value(), 1_400).expect("under the Owner's Grant an act that loosens nothing counts");
    assert_eq!(in_force(&gate), Some(SlotRead::Value(second.to_value())));
    // Revision three drops a required part of the long-term policy.
    let mut looser = next_revision(&second).to_value();
    let lines = (|| {
        let Value::Map(policy) = &mut looser else { return None };
        let Value::Map(classes) = policy.get_mut("classes")? else { return None };
        let Value::Map(kept) = classes.get_mut("kept-for-years")? else { return None };
        let Value::Map(rule) = kept.get_mut("rule")? else { return None };
        let Value::List(lines) = rule.get_mut("lines")? else { return None };
        lines.truncate(1);
        Some(lines.len())
    })();
    assert_eq!(lines, Some(1), "the rule's lines as Secret writes them");
    let check = |signer| core_secret::policy::check(&[second.to_value()], Some(&looser), signer).err().map(|refusal| refusal.word);
    assert_eq!((check(core_decls::setting::ChangeSigner::UnderGrant), check(core_decls::setting::ChangeSigner::Owner)), (Some(core_secret::words::POLICY_GRANT_ONLY_TIGHTENS), None));
    let args = crate::core_body::part_a::setting::SlotValue { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault, value: looser.clone() };
    let answer = Caller::Device(&device, &bobs).call(
        &mut gate, "bob loosens the rule through call", crate::core_body::part_a::setting::SET,
        plain(&args).encode(), at(1_500),
    );
    assert!(matches!(&answer, CallAnswer::Refused { refusal, receipt: Some(_) } if refusal.word == core_secret::words::POLICY_GRANT_ONLY_TIGHTENS), "{answer:?}");
    bob_states(&mut gate, b"bob's signed loosening arrives", &looser, 1_600).expect("an act that counts for nothing is still an act of the log");
    let now = gate.folded.setting.read(&slot, &gate.tables.keys, &SlotRead::NoRow);
    assert_eq!(now, Some((SlotRead::Value(second.to_value()), core_setting::SlotStanding::Settled)), "the loosening counts for nothing");
}

// F29. Previous builds published the receiving key without the signing pin.
#[test]
fn a_vault_that_holds_the_receiving_key_without_the_pin_is_given_the_pin() {
    let mut gate = open(Start::OwnersKey);
    let me = MachineId(gate.machine);
    assert!(!gate.states_its_keys() && !gate.states_its_receiving_key(), "a vault born now states neither key at its first commit");

    let key = crate::core_body::part_b::replica::machine_key_here(&gate.keystore, &gate.folded.machine, me).expect("this machine's key is here");
    let receives = gate.keystore.receiving_key().expect("a receiving key");
    let drafts = [crate::core_body::part_b::act(core_machine::pairing::receiving_key_draft(me, receives))];
    let read = gate.read_state(at(1_100));
    let public = gate.keystore.public(&key).expect("its public half");
    let acts = crate::call::sign::sign_drafts_with(&gate, &read, &crate::judge::ProvedActor::Machine(me), (key, public), &drafts, at(1_100)).expect("signed");
    let mut plan = plan_of(CallId::of(&[b"a build from before the pin states its receiving key"]), VERB_MACHINE_KEYS_STATED, core_decls::grant::Holder::machine(me.0), Origin::Host, ReceiptEnd::Applied, Batch::new());
    plan.acts = acts;
    crate::commit::commit_at(&mut gate, plan, at(1_100)).expect("the receiving key alone is committed");
    assert!(gate.states_its_receiving_key() && !gate.folded.machine.has_pinned_a_signing_key(&me));
    assert!(!gate.states_its_keys(), "the receiving key alone is not both keys: the host states them again");

    gate.state_this_machines_keys(at(1_200)).unwrap_or_else(|r| panic!("the keys stated again: {r}"));
    assert!(gate.states_its_keys() && gate.folded.machine.signing_keys_of(&me).is_some(), "the missing pin is published and trusted");
}

fn door_key(gate: &Gate) -> core_secret::PublicKey {
    let seq = gate.seq();
    let key = gate
        .keystore
        .public(&gate.own_machine_key().expect("own key"))
        .unwrap();
    assert_eq!(MachineId::of_key(&key).0, gate.machine());
    assert_eq!(gate.machine_signer_key(), Some(key));
    assert_eq!(gate.ws_door_signer().unwrap().public(), key);
    assert_eq!(gate.peer_signer().unwrap().public(), key);
    let proof = gate.present_machine_key(CallId::of(&[b"prove door"]), at(2_000));
    let Some(core_people::Presented::Key { key: presented, .. }) = proof else {
        panic!("expected key proof");
    };
    assert_eq!(presented, key);
    assert_eq!(gate.seq(), seq, "reading the door key must not write");
    key
}

fn no_door_key(gate: &Gate) {
    let seq = gate.seq();
    assert!(gate.own_machine_key().is_none());
    assert!(gate.ws_door_signer().is_none());
    assert!(gate.peer_signer().is_none());
    assert!(
        gate.present_machine_key(CallId::of(&[b"prove door"]), at(2_000))
            .is_none()
    );
    assert_eq!(gate.seq(), seq);
}

#[test]
fn own_machine_key_and_ws_door_signer_across_gate_states() {
    let account = Id::of(PURPOSE_FRESH, &[b"hosted-door-signer-account"]);
    let mut home = open(Start::OwnersKey);
    let hosted = open(Start::HostedFor { account });
    for gate in [&home, &hosted] {
        assert_ne!(door_key(gate), signer_public(gate).expect("root key"));
    }
    let dir = tempfile::tempdir().unwrap();
    let unrooted = || disk(dir.path(), Start::NoRootYet, 1_000).open().unwrap();
    let gate = unrooted();
    assert!(!gate.folded.rooted);
    let key = door_key(&gate);
    assert_eq!(read_machine_key(&gate.store.snapshot()), Some(key));
    drop(gate);
    let mut gate = unrooted();
    assert!(!gate.folded.rooted);
    assert_eq!(door_key(&gate), key);
    gate.root(Start::OwnersKey, at(2_500)).unwrap();
    assert!(gate.folded.rooted);
    assert_eq!(door_key(&gate), key);

    let mut joining = open(Start::Joining);
    no_door_key(&joining);
    let pin = offer(&mut home, vault_link(None), 3_000);
    let answer = joining.answer_pairing(&pin, at(3_001)).unwrap();
    assert_eq!(door_key(&joining), answer.key);

    for start in [Start::NoRootYet, Start::OwnersKey] {
        let mut gate = open(start);
        gate.keystore = Keystore::in_memory();
        gate.signing_key = Some(gate.keystore.generate());
        no_door_key(&gate);
    }
}

#[test]
fn joining_copy_recovers_door_and_peer_signer_after_restart_before_log() {
    let mut home = open(Start::OwnersKey);
    let answer = core_machine::pairing::LinkAnswer {
        owner: first_person(&home),
        class: MachineClass::Yours,
    };
    let pin = offer(&mut home, vault_link(Some(answer)), 1_100);
    let dir = tempfile::tempdir().unwrap();
    let join = || disk(dir.path(), Start::Joining, 1_000).open().unwrap();
    let mut gate = join();
    no_door_key(&gate);
    let answer = gate.answer_pairing(&pin, at(1_200)).unwrap();
    let machine = gate.machine();
    assert_eq!(door_key(&gate), answer.key);
    drop(gate);
    let gate = join();
    assert_eq!(gate.machine(), machine);
    assert!(!gate.folded.rooted);
    assert_eq!(door_key(&gate), answer.key);

    // Recovering the transport identity does not admit callers before the log arrives.
    let mut keys = Keystore::in_memory();
    let key = keys.generate();
    let call = CallId::of(&[b"probe bind before log"]);
    let t = at(1_300);
    let binding = [0x55; 32];
    let message = gate.challenge_for(call, t).sealed_message(&binding);
    let presented = core_people::Presented::SealedKey {
        key: keys.public(&key).unwrap(),
        signature: keys
            .sign(
                &key,
                core_people::proof::PURPOSE_SEALED_CALLER_PROOF,
                &message,
            )
            .unwrap(),
        channel_binding: binding,
    };
    assert_eq!(
        gate.bind_key(call, &presented, t).unwrap_err().word,
        core_people::words::KEY_NOT_BOUND
    );
}

#[test]
fn p02_fix_after_restart_skips_refused_try_and_commits_from_fresh_snapshots() {
    use core_run::{ClosedAs, TryId, TryState, WorkId};
    use std::collections::BTreeSet;

    // A missing work row makes the first claim unrecoverable. The other two share
    // a root row, so both can close only if restart takes a fresh cut for each.
    fn inject_tries(g: &mut Gate) -> [TryId; 3] {
        let purpose = Purpose::new("test.p02_restart");
        let mut work = [0u32, 1, 2].map(|n| WorkId(Id::of(purpose, &[&n.to_be_bytes()])));
        work.sort_by_key(|w| {
            core_run::try_id_of(*w, 1, MachineId(g.machine), 1)
                .0
                .to_stored()
        });
        let [bad, root, child] = work;
        let here = run_here(g, at(10));
        let worker = crate::tick::due::worker(g);
        let mut claim = |work: WorkId, root, ms| {
            let mut new = local_work(g, crate::effect::rows::KIND_SEND_WORK, work, vault_place());
            new.root = root;
            let (id, batch) = core_run::enqueue(&g.store.snapshot(), &here, new, 60_000).unwrap();
            land(g, batch, ms);
            let batch =
                core_run::claim(&g.store.snapshot(), &here, id, worker, 60_000, None).unwrap();
            land(g, batch, ms + 1);
            id
        };
        let ids = [
            claim(bad, None, 10),
            claim(root, None, 12),
            claim(child, Some(root), 14),
        ];
        assert!(
            ids.windows(2)
                .all(|w| w[0].0.to_stored() < w[1].0.to_stored())
        );
        let key = core_run::work_key(bad);
        let version = g.store.snapshot().get(&key).unwrap().version();
        let batch = Batch::new()
            .expect(key.clone(), Expected::Version(version))
            .delete(key);
        land(g, batch, 16);
        ids
    }

    for start in [Start::OwnersKey, Start::Joining] {
        let dir = tempfile::tempdir().unwrap();
        let mut gate = disk(dir.path(), start, 1).open().unwrap();
        let home = if gate.folded.rooted {
            None
        } else {
            let mut home = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), at(1))
                .start(Start::OwnersKey)
                .first_person("Owner")
                .open()
                .unwrap();
            pair(&mut home, &mut gate, None, 3);
            crate::receive::exchange(&mut home, &mut gate, at(6));
            Some(home)
        };
        let [bad, root, child] = inject_tries(&mut gate);
        drop(gate);
        let start = if home.is_some() {
            Start::Joining
        } else {
            Start::NoRootYet
        };
        let mut gate = disk(dir.path(), start, 50).open().unwrap();
        if let Some(home) = home {
            assert_eq!(gate.reconnect_state().phase, Fenced);
            let e = proof(MachineId(home.machine), 60);
            compare(&mut gate, e);
            hand_lane(&mut gate, e);
            let report = gate
                .reconnect_and_replay(e, vec![], at(60), None, false)
                .unwrap();
            assert_eq!(report.phase, Ready, "{report:?}");
            assert_eq!(report.reclaimed_tries, 2);
        }
        assert_eq!(gate.reconnect_state().phase, Ready);
        assert!(gate.reconnect_state().reclaimed_after_restart);
        let view = gate.store.snapshot();
        assert_eq!(
            core_run::read_try(&view, bad).unwrap().state(),
            TryState::Claimed
        );
        for recovered in [root, child] {
            let row = core_run::read_try(&view, recovered).unwrap();
            assert_eq!(row.state(), TryState::Closed);
            assert_eq!(row.closed_as(), Some(&ClosedAs::Lapsed));
        }
        let ready: BTreeSet<_> = core_run::ready(&view)
            .into_iter()
            .map(|id| {
                core_run::read_try(&view, id)
                    .unwrap()
                    .goes_on_from()
                    .unwrap()
            })
            .collect();
        assert_eq!(ready, [root, child].into_iter().collect());
    }
}

#[test]
fn p02_clean_paired_home_reopen_without_fence_or_open_tries_allows_home_jobs() {
    use crate::tick::TickBudget;
    use crate::walk::bench::owner;
    use core_decls::schedule::{JobDecl, When};
    use core_pack_api::ActInput;
    use core_pack_api::{BodyForm, VerbDecl};
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    let job = Name::new("homejob.pulse");
    let form = Name::new("homejob.unit");
    let mut decl = Declaration::new(Name::new("homejob"), Version::new(1, 0, 0));
    decl.body = BodyForm::Compiled;
    decl.verbs = vec![VerbDecl::read(job.clone(), form.clone(), form)];
    decl.jobs = vec![
        JobDecl::new(job.clone(), When::Every { period_ms: 100 })
            .on_the_home_machine()
            .may_be_taken_again()
            .under_power(job.clone()),
    ];
    decl.grant_asked.powers.insert(job.clone());

    let runs = Arc::new(AtomicUsize::new(0));
    let counter = runs.clone();
    let body = Arc::new(verbs(decl.pin(), move |call| {
        if *call.verb == job {
            counter.fetch_add(1, SeqCst);
        }
        Ok(Answer::default())
    }));
    let home_dir = tempfile::tempdir().unwrap();
    let peer_dir = tempfile::tempdir().unwrap();
    let home_at = |ms, start| {
        disk(home_dir.path(), start, ms)
            .compiled(vec![decl.clone()])
            .bodies(vec![body.clone()])
            .open()
            .unwrap()
    };
    let peer_at = |ms| disk(peer_dir.path(), Start::Joining, ms).open().unwrap();
    let mut home = home_at(1_000, Start::OwnersKey);
    let input = ActInput {
        args: decl.encode(),
        ..Default::default()
    };
    done(owner(&mut home, core_pack::verbs::INSTALL, input, 1_010));
    let report = home.tick(at(1_020), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);

    let mut peer = peer_at(1_030);
    pair(&mut home, &mut peer, None, 1_040);
    crate::receive::exchange(&mut home, &mut peer, at(1_043));
    assert!(!sole_local_copy(&home));
    assert!(core_run::open_tries(&home.store.snapshot()).is_empty());

    for ms in [2_000, 3_000] {
        let before = runs.load(SeqCst);
        drop(home);
        home = home_at(ms, Start::NoRootYet);
        assert!(!sole_local_copy(&home));
        assert!(clean_paired_home_reopen(&home));
        assert_eq!(home.reconnect_state().phase, Ready);
        assert_eq!(home.reconnect_state().reason, None);
        home.may_act_now(at(ms), None).unwrap();
        let report = home.tick(at(ms), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        assert!(
            runs.load(SeqCst) > before,
            "home job did not run on reopen at {ms}"
        );
    }
    drop(peer);
    let mut peer = peer_at(3_100);
    assert!(!clean_paired_home_reopen(&peer));
    assert_eq!(peer.reconnect_state().phase, Fenced);
    assert!(peer.may_act_now(at(3_100), None).is_err());
}

#[test]
fn p02_paired_home_reopen_with_saved_fence_or_open_try_stays_fenced() {
    use core_run::{TryState, read_try, ready};

    #[derive(Clone, Copy)]
    enum Restart {
        SavedFence,
        OpenTry,
        OpenTryThenTick,
    }
    for restart in [
        Restart::SavedFence,
        Restart::OpenTry,
        Restart::OpenTryThenTick,
    ] {
        let home_dir = tempfile::tempdir().unwrap();
        let peer_dir = tempfile::tempdir().unwrap();
        let mut home = disk(home_dir.path(), Start::OwnersKey, 1).open().unwrap();
        let mut peer = disk(peer_dir.path(), Start::Joining, 2).open().unwrap();
        pair(&mut home, &mut peer, None, 3);
        crate::receive::exchange(&mut home, &mut peer, at(6));
        assert!(!sole_local_copy(&home));
        assert!(core_run::open_tries(&home.store.snapshot()).is_empty());
        let interrupted = match restart {
            Restart::SavedFence => {
                home.rotate_reconnect_fence(crate::ReconnectBlockReason::RestartFenced);
                None
            }
            Restart::OpenTry | Restart::OpenTryThenTick => {
                let id = interrupted_pack_work(&mut home);
                let running = read_try(&home.store.snapshot(), id).unwrap();
                assert_eq!(running.state(), TryState::Running);
                Some((id, running))
            }
        };
        drop(home);
        let mut home = disk(home_dir.path(), Start::NoRootYet, 100).open().unwrap();
        assert!(!sole_local_copy(&home));
        // The saved fence is checked separately on open, even when no tries remain.
        assert_eq!(clean_paired_home_reopen(&home), interrupted.is_none());
        assert_eq!(home.reconnect_state().phase, Fenced);
        assert!(home.may_act_now(at(100), None).is_err());
        if let Some((id, running)) = &interrupted {
            assert!(!home.reconnect_state().reclaimed_after_restart);
            assert_eq!(
                read_try(&home.store.snapshot(), *id).as_ref(),
                Some(running)
            );
            if matches!(restart, Restart::OpenTryThenTick) {
                home.tick(at(101), crate::tick::TickBudget::default());
                let view = home.store.snapshot();
                assert_eq!(read_try(&view, *id).as_ref(), Some(running));
                assert!(ready(&view).is_empty());
            }
        } else {
            assert!(core_run::open_tries(&home.store.snapshot()).is_empty());
        }
        let e = proof(MachineId(peer.machine), 102);
        compare(&mut home, e);
        let report = home
            .reconnect_and_replay(e, vec![], at(102), None, false)
            .unwrap();
        assert_eq!(report.phase, Ready, "{report:?}");
        assert_eq!(home.reconnect_state().phase, Ready);
        home.may_act_now(at(102), None).unwrap();
        if let Some((id, _)) = interrupted {
            assert_eq!(report.reclaimed_tries, 1);
            assert!(home.reconnect_state().reclaimed_after_restart);
            let view = home.store.snapshot();
            let ready = ready(&view);
            assert_eq!(ready.len(), 1);
            assert_eq!(read_try(&view, ready[0]).unwrap().goes_on_from(), Some(id));
        } else {
            assert_eq!(report.reclaimed_tries, 0);
        }
    }
}

mod crash_recovery {
    use super::*;
    use core_store::{FolderFiles, StoreFiles, words as storage};
    use std::fs;
    use std::path::PathBuf;
    use tempfile::{TempDir, tempdir};

    struct Disk {
        store: TempDir,
        keys: TempDir,
    }

    impl Disk {
        fn new() -> Self {
            Self {
                store: tempdir().unwrap(),
                keys: tempdir().unwrap(),
            }
        }

        fn args(&self, start: Start) -> OpenArgs {
            let ks = Keystore::open(self.keys.path()).unwrap();
            args(StoreAt::Folder(self.store.path().to_owned()), ks, start)
        }

        fn existing(&self) -> Result<Gate, Refusal> {
            Gate::open_existing(self.args(Start::OwnersKey).into())
        }

        fn journal(&self) -> PathBuf {
            self.store.path().join("oneiron.journal")
        }
    }

    #[test]
    fn a_torn_rooting_is_not_a_new_vault_and_only_a_normal_open_finishes_it() {
        let d = Disk::new();
        let gate = opened(Gate::open(d.args(Start::OwnersKey)));
        let person = first_person(&gate);
        assert!(gate.folded.rooted);
        drop(gate);
        let mut torn = fs::read(d.journal()).unwrap();
        torn.pop().unwrap();
        fs::write(d.journal(), &torn).unwrap();

        // Store can trim the last record. Existing-only must neither root the
        // surviving first commit nor silently admit an unrooted copy.
        assert_eq!(refused(d.existing()).word, crate::words::CANNOT_OPEN);
        let prefix = fs::read(d.journal()).unwrap();
        assert!(torn.starts_with(&prefix) && prefix.len() < torn.len());
        assert_eq!(refused(d.existing()).word, crate::words::CANNOT_OPEN);
        assert_eq!(fs::read(d.journal()).unwrap(), prefix);

        let repaired = opened(Gate::open(d.args(Start::OwnersKey)));
        assert_eq!(first_person(&repaired), person);
        assert!(repaired.folded.rooted);
        let seq = repaired.seq();
        drop(repaired);
        let again = opened(d.existing());
        assert_eq!(first_person(&again), person);
        assert_eq!(again.seq(), seq);
        let verbs: Vec<_> = receipts(&again).into_iter().map(|(_, r)| r.verb).collect();
        assert_eq!(verbs.iter().filter(|v| **v == VERB_FIRST_COMMIT).count(), 1);
        assert_eq!(verbs.iter().filter(|v| **v == VERB_ROOTING).count(), 1);
    }

    #[test]
    fn an_incomplete_receipt_does_not_advance_the_fold_or_survive_a_retry() {
        let d = Disk::new();
        let mut gate = opened(Gate::open(d.args(Start::OwnersKey)));
        let seq = gate.seq();
        let before = receipts(&gate).len();
        let prefix = fs::read(d.journal()).unwrap();
        commit_rows(&mut gate, b"retry", Batch::new(), at(2000));
        assert_eq!(receipts(&gate).len(), before + 1);
        drop(gate);
        let mut torn = fs::read(d.journal()).unwrap();
        assert!(torn.starts_with(&prefix) && torn.len() > prefix.len() + 1);
        torn.truncate(prefix.len() + (torn.len() - prefix.len()) / 2);
        fs::write(d.journal(), torn).unwrap();

        let mut gate = opened(d.existing());
        assert_eq!(gate.seq(), seq);
        assert_eq!(gate.folded.store_seq, seq);
        assert_eq!(receipts(&gate).len(), before);
        assert_eq!(fs::read(d.journal()).unwrap(), prefix);
        commit_rows(&mut gate, b"retry", Batch::new(), at(2000));
        drop(gate);
        let gate = opened(d.existing());
        assert_eq!(gate.seq(), seq + 1);
        assert_eq!(receipts(&gate).len(), before + 1);
    }

    #[test]
    fn a_bad_record_before_a_good_root_is_not_repaired_as_a_tail() {
        let d = Disk::new();
        let mut gate = opened(Gate::open(d.args(Start::NoRootYet)));
        let first = fs::read(d.journal()).unwrap();
        gate.root(Start::OwnersKey, at(2500)).unwrap();
        let before = standing(&gate);
        drop(gate);
        let good = fs::read(d.journal()).unwrap();
        assert!(good.starts_with(&first) && good.len() > first.len());
        let mut bad = good.clone();
        bad[first.len() - 1] ^= 1;
        fs::write(d.journal(), &bad).unwrap();
        let err = refused(d.existing());
        assert_eq!(err.word, storage::DAMAGED, "{err}");
        assert_eq!(fs::read(d.journal()).unwrap(), bad);
        fs::write(d.journal(), good).unwrap();
        assert_eq!(standing(&opened(d.existing())), before);
    }

    #[test]
    fn a_corrupt_format_stamp_is_reported_without_restamping() {
        let d = Disk::new();
        let before = standing(&opened(Gate::open(d.args(Start::OwnersKey))));
        let stamp = d.store.path().join("oneiron.format");
        let good = fs::read(&stamp).unwrap();
        let journal = fs::read(d.journal()).unwrap();
        fs::write(&stamp, b"not this build\n").unwrap();
        let err = refused(d.existing());
        assert_eq!(err.word, storage::FORMAT_MISMATCH, "{err}");
        assert_eq!(fs::read(&stamp).unwrap(), b"not this build\n");
        assert_eq!(fs::read(d.journal()).unwrap(), journal);
        fs::write(stamp, good).unwrap();
        assert_eq!(standing(&opened(d.existing())), before);
    }

    #[test]
    fn an_unreadable_journal_is_an_io_error_not_an_empty_store() {
        let d = Disk::new();
        let gate = opened(Gate::open(d.args(Start::OwnersKey)));
        let person = first_person(&gate);
        drop(gate);
        let saved = d.store.path().join("saved");
        fs::rename(d.journal(), &saved).unwrap();
        fs::create_dir(d.journal()).unwrap();
        let err = refused(d.existing());
        assert_eq!(err.word, storage::IO, "{err}");
        assert!(err.why.contains("journal"), "{err}");
        fs::remove_dir(d.journal()).unwrap();
        fs::rename(saved, d.journal()).unwrap();
        assert_eq!(first_person(&opened(d.existing())), person);
    }

    #[test]
    fn a_locked_open_cannot_trim_even_a_torn_header() {
        let d = Disk::new();
        let gate = opened(Gate::open(d.args(Start::OwnersKey)));
        let seq = gate.seq();
        drop(gate);
        let prefix = fs::read(d.journal()).unwrap();
        let torn = [prefix.as_slice(), &[1, 2, 3]].concat();
        fs::write(d.journal(), &torn).unwrap();
        let lock = FolderFiles::new(d.store.path()).lock_writer().unwrap();
        assert_eq!(refused(d.existing()).word, storage::WRITER_LOCKED);
        assert_eq!(fs::read(d.journal()).unwrap(), torn);
        drop(lock);
        assert_eq!(opened(d.existing()).seq(), seq);
        assert_eq!(fs::read(d.journal()).unwrap(), prefix);
    }

    #[test]
    fn gate_open_rehydrates_keystore_prefixes_from_custody_table() {
        const SECRET_VAL: &[u8] = b"gate-rehydrate-settled-secret-0123456789";
        let d = Disk::new();
        let mut gate = opened(Gate::open(d.args(Start::OwnersKey)));

        let put_args = crate::core_body::part_b::secret::PutArgs {
            bindings: vec![core_secret::broker::Binding {
                account: Id::of(crate::judge::PURPOSE_EFFECT, &[b"account"]),
                destination: core_secret::broker::Destination {
                    host: "api.example.com".into(),
                    subdomains: false,
                },
                purpose: Name::new("test.purpose"),
            }],
            placement: core_secret::broker::Placement::BearerHeader,
            paid: false,
            value: SECRET_VAL.to_vec(),
        };
        let input = proofs_host::openings::plain(&put_args);
        let verb = crate::core_body::part_b::secret::PUT;
        done(crate::walk::bench::owner(&mut gate, verb, input, 2_000));

        let swept = crate::tick::deposits::sweep(&mut gate).expect("deposit sweeps");
        assert_eq!(swept.kept, 1, "settled the committed put deposit");
        assert!(gate.keystore.pending_deposits().is_empty());
        drop(gate);

        let reopened = opened(Gate::open(d.args(Start::OwnersKey)));
        let custody: Vec<core_secret::CustodyRecord> = reopened
            .store
            .snapshot()
            .scan(&core_secret::custody::TABLE_CUSTODY, b"")
            .into_iter()
            .filter_map(|(_, row)| {
                core_secret::custody::read_custody_record(&row.body)
                    .ok()
                    .or_else(|| row.read::<core_secret::CustodyRecord>())
            })
            .collect();
        assert_eq!(custody.len(), 1, "one settled custody record on disk");

        // The base64 form of SECRET_VAL must be recognized even without passing custody.
        let b64_blob = "payload:Z2F0ZS1yZWh5ZHJhdGUtc2V0dGxlZC1zZWNyZXQtMDEyMzQ1Njc4OQ==";
        for records in [custody.as_slice(), &[]] {
            assert_eq!(
                reopened.keystore.classify_blob_taint(b64_blob.as_bytes(), records, None),
                core_secret::BlobTaint::TaintedLive,
            );
        }
        assert_ne!(
            reopened.keystore.mask_known_values(b64_blob),
            b64_blob,
            "rehydrated prefixes also mask base64 immediately on reopen"
        );
        assert_eq!(
            reopened
                .keystore
                .classify_blob_taint(b"benign blob after reopen", &custody, None),
            core_secret::BlobTaint::Clean,
        );
    }
}
