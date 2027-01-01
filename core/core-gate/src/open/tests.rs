//! `open` on stores in memory and in folders (`tempfile`): the three starts, a machine that joins
//! later, a second open, a reopen, a compiled pack that is inert until installed, a rooting made
//! later. Named after step 3's VA ids (1.4) where they fit.

use super::*;
use crate::fold::{FoldOutcome, fold_run};

mod crypto_switch; // the encryption switch joined: the policy read at a seal, a seal parked, the inventory's question
mod switch_drill; // the switch's first test, steps 0 to 2, and the three verbs of a key record
mod switch_signatures; // the switch's piece 11: a policy act signed format 2, a receipt signed by the machine

use crate::types::Receipt;
use crate::verbs::VerbBody;
use core_decls::grant::roles;
use core_grant::GrantState;
use core_machine::{MachineClass, MachineId};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Version};
use core_pack::Verdict;
use core_people::acts::{Admitted, KIND_PERSON_ADMITTED};
use core_people::{PersonId, PersonKind};
use core_rows::scope::Moment;
use core_vault::{ActBody, RootedBy, SignedAct};
use std::collections::BTreeMap;
use std::time::Instant;

fn at(n: u64) -> Times {
    Times { recording: Moment(n), authority: Moment(n) }
}

fn args(store: StoreAt, keystore: Keystore, start: Start) -> OpenArgs {
    OpenArgs {
        store,
        keystore,
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start,
        first_person: "Ann".to_string(),
        times: at(1_000),
    }
}

fn opened(r: Result<Gate, Refusal>) -> Gate {
    match r {
        Ok(gate) => gate,
        Err(refusal) => panic!("the vault opens: {refusal}"),
    }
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

/// The rows of each table of the store, counted.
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

/// Every receipt the store holds, in the order of the commits that wrote them.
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

fn signer_public(gate: &Gate) -> PublicKeyOf {
    gate.signing_key.and_then(|k| gate.keystore.public(&k))
}
type PublicKeyOf = Option<core_secret::PublicKey>;

/// The standing the vault gives on this machine, in terms that do not depend on the random ids.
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

// ---------------------------------------------------------------------------------------------
// Start C, and the first commit row by row
// ---------------------------------------------------------------------------------------------

#[test]
fn va_12_start_c_opens_with_exactly_the_rows_of_the_first_commit_and_no_root() {
    let gate = open(Start::NoRootYet);
    let view = gate.store.snapshot();
    let rows = tables_with_rows(&gate);
    println!("START-C-ROWS {rows:?}");
    println!("START-C-SEQ {} verbs={} markers rebuild={}", gate.seq(), gate.verbs.len(), view.markers(&core_pack::WORK_REBUILD_VERB_TABLE).len());

    // The tables that hold rows are exactly the lines of step 2's first commit.
    let tables: Vec<&str> = rows.keys().map(String::as_str).collect();
    assert_eq!(
        tables,
        vec![
            "gate.local",                  // Gate: its local row
            "gate.receipt",                // Gate: receipt number one, its head
            "gate.receipt_line",           // Gate: its lines, one for each row above that travels (card T21)
            "gate.receipt_line_here",      // Gate: its lines for the rows that stay on this machine
            "grant.grant",                 // Grant: the default Grants (the first person's Owner Grant)
            "memory.entity",               // People: the first person; Project: the root project's entity
            "memory.erased_by_key",        // Memory: the row that says its erase marks are all found by key
            "memory.index.order",          // Memory: the order by time of the two entities (row hole-list-index)
            "memory.index.order.row",      // Memory: their entry lists, and the row that says the order is built
            "memory.index.row",            // Memory: the root project's entity, indexed by its own move
            "memory.index.words.document",
            "memory.index.words.posting",
            "pack.catalogue",              // Pack: the core's own catalogue row
            "project.in_force",            // Project: the root's state in force
            "project.revision",            // Project: the root's birth, unsigned
            "project.root",                // Project: which project is the root
            "setting.accepted",            // Setting: the keys whose default the vault accepted
            "setting.default",             // Setting: one row per key at its accepted default
            "store.copy",                  // Store: the storage id of this copy
        ],
        "{rows:?}"
    );
    assert_eq!(rows["store.copy"], 1);
    assert_eq!(rows["pack.catalogue"], 1);
    assert_eq!(rows["setting.default"], gate.tables.keys.iter().count());
    assert_eq!(rows["gate.receipt"], 1);
    assert_eq!(rows["gate.local"], 2, "the row of this copy, and the signing key this machine made before the first commit (card T26)");
    // One line for each row of the first commit that the receipt names: every row but the head, its lines and Memory's index entries.
    let named: usize = rows.iter().filter(|(table, _)| !table.starts_with("gate.receipt") && !table.starts_with("memory.index.")).map(|(_, n)| *n).sum();
    assert_eq!(rows["gate.receipt_line"] + rows["gate.receipt_line_here"], named);
    assert_eq!(rows["memory.entity"], 2, "the first person and the root project");
    // Schedule: the core's four jobs are deadlines an ask or a retry arms, none repeats by itself,
    // so `arm_jobs_in_force` gives no due row.
    assert!(gate.tables.jobs.iter().filter(|j| j.owner == core_pack::CORE).all(|j| !j.what.repeats_by_itself()));

    // No root: no row of Vault's, no signed act, no machine profile. The storage id names this copy; the signing
    // key made before the first commit names the machine, in the Gate and in the folded state alike (card T26).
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

    // The first person, an Owner by the first Grants; the role table among the Settings; the
    // root project with the first person on its board.
    let first = first_person(&gate);
    assert!(gate.folded.people.is_in(&first));
    assert_eq!(gate.folded.owners(), &[first]);
    assert!(view.get(&core_setting::default_row_key(&core_grant::KEY_ROLE_TABLE)).is_some(), "the role table's row");
    assert_eq!(gate.folded.role_value(), &core_grant::default_role_table());
    assert_eq!(core_project::read::root_project(&view), Some(core_project::moves::root_id(first)));

    // Receipt number one: the first commit, by the first person, under no Grant, signing nothing.
    let all = receipts(&gate);
    assert_eq!(all.len(), 1);
    let receipt = &all[0].1;
    assert_eq!((receipt.end, &receipt.verb), (ReceiptEnd::FirstCommit, &VERB_FIRST_COMMIT));
    assert_eq!(receipt.actor, Holder::person(first));
    assert!(receipt.under.is_empty() && receipt.acts.is_empty());
    let row = view.get(&crate::commit::receipt_key(&receipt.id)).expect("the receipt's row");
    assert_eq!((row.stamp.who, row.stamp.machine, row.stamp.basis), (first.0, gate.machine, receipt.id.0));

    // The table of verbs holds the core's verbs, each with its body.
    assert_eq!(gate.verbs.len(), crate::core_body::all().len());
    assert!(gate.verbs.iter().all(|r| matches!(r.body, VerbBody::Core(_))));
    assert_eq!(read_local(&view).map(|l| l.made_with), Some(MadeWith::NoRootYet));
}

/// An invited person comes in at the outside door before the vault has a root, and the door proves its machine first.
#[test]
fn a_machine_with_no_profile_proves_its_outside_door_with_the_key_that_names_it() {
    let gate = open(Start::NoRootYet);
    let signer = gate.ws_door_signer().expect("a signer for the outside door");
    assert_eq!(MachineId::of_key(&signer.public()).0, gate.machine);
}

// ---------------------------------------------------------------------------------------------
// Start A and start B
// ---------------------------------------------------------------------------------------------

#[test]
fn va_1_start_a_roots_the_vault_in_one_commit_with_its_id_the_first_acts_fingerprint() {
    let gate = open(Start::OwnersKey);
    let view = gate.store.snapshot();
    println!("START-A-ROWS {:?}", tables_with_rows(&gate));

    let identity = core_vault::log::identity(&view).expect("a rooted store holds the vault's id");
    let first_act = core_vault::log::act(&view, &identity.first.expect("the first act is here")).expect("it is in the log");
    assert_eq!(first_act.body.kind, core_vault::part::KIND_FIRST_ACT);
    assert_eq!(identity.vault, core_vault::vault_id_of(&first_act), "VA-1: the vault's id is the first act's fingerprint");
    assert_eq!(Some(first_act.body.signer), signer_public(&gate), "the owner's key, kept here, signed it");

    let s = standing(&gate);
    println!("START-A-STANDING {s:?}");
    assert!(s.rooted);
    assert_eq!(s.rooted_by, Some(RootedBy::OwnerKey));
    assert!(s.first_is_owner && s.first_holds_the_owner_role, "{s:?}");
    assert!(s.signer_speaks_for_first, "the first person is bound to the key that roots the vault");
    assert!(s.recovery_root, "the first way back in");
    assert_eq!(s.machines, vec![Some(MachineClass::Yours)]);
    assert!(s.this_machine_has_a_profile);
    assert_eq!(read_local(&view).and_then(|l| l.machine), Some(gate.machine));
    // The root project, sealed by the Owner in the rooting commit, still has its state in force.
    let root = core_project::moves::root_id(first_person(&gate));
    assert!(core_project::read_in_force(&view, root).is_some(), "the root project is sealed at the rooting");

    // Every act of the log counted, and all of them landed in ONE commit, under the rooting's receipt.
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
    println!("START-B-STANDING {s:?}");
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
    // The rooting seals the root project with our host's key for the first Owner: Project counts that one seal
    // by People's first admission, so the root project serves authority from the first commit on.
    let root = core_project::moves::root_id(first_person(&gate));
    assert!(core_project::read_in_force(&view, root).is_some(), "the root project of start B is in force");
}

// ---------------------------------------------------------------------------------------------
// The store on disk: a second open, a reopen
// ---------------------------------------------------------------------------------------------

/// Setting's notes: every later open writes the default rows of the keys new in this build;
/// Schedule's: it arms the jobs in force. A compiled pack that is not installed brings its key
/// (the key table is the build's) but none of its jobs runs here (PK-4).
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

// ---------------------------------------------------------------------------------------------
// A compiled pack, a later rooting, a machine that joins later
// ---------------------------------------------------------------------------------------------

struct Body {
    pin: core_pack_api::Pin,
}
impl CompiledBody for Body {
    fn pin(&self) -> core_pack_api::Pin {
        self.pin.clone()
    }
    fn call(&self, _: &Name, _: &ActContext, _: &dyn View, _: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Ok(Answer::default())
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A commit of a hand-made batch by the first person (the install verb's commit, cut short).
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
    a.bodies = vec![Arc::new(Body { pin: mail.pin() })];
    let mut gate = opened(Gate::open(a));
    assert!(gate.tables.verbs.get(&send).is_some(), "the build's declaration is in the tables");
    assert!(gate.tables.kinds.contains(&Name::new("mail.message")));
    assert!(gate.verbs.get(&send).is_none(), "a body with no install is inert");
    assert_eq!(gate.verbs.here_of(&mail.name), None);

    // The install: a pack that carries code lands as a candidate; its test passes; the marker
    // `pack.rebuild_verb_table` has the tables built again.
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
    println!("JOINING-ROWS {rows:?}");
    // Step 2, 4.5: "the first commit only as far as its own Store row"; Replica's restore into an
    // empty place asks a store of `store.copy` rows alone (gate-g6-6 mended: no receipt).
    assert_eq!(rows.keys().map(String::as_str).collect::<Vec<_>>(), vec!["store.copy"]);
    let view = gate.store.snapshot();
    assert!(read_local(&view).is_none());
    assert!(gate.folded.people.first_person().is_none());
    assert!(core_vault::log::identity(&view).is_none(), "it never makes a first signed act");
    assert_eq!(refused(gate.root(Start::OwnersKey, at(2_000))).word, words::NO_FIRST_PERSON);
    assert_eq!(gate.verbs.len(), crate::core_body::all().len(), "the table of verbs holds the core's verbs only");
}

// ---------------------------------------------------------------------------------------------
// What `open` costs on a store whose log holds N acts (run by hand: `--ignored`)
// ---------------------------------------------------------------------------------------------

/// Admits `n` persons, each by an act the Owner signs, in commits of `per_commit` acts.
fn admit_many(gate: &mut Gate, n: usize, per_commit: usize, times: Times) {
    let key = gate.signing_key.expect("the owner's key");
    let signer = gate.keystore.public(&key).expect("kept here");
    let vault = core_vault::log::identity(&gate.store.snapshot()).expect("rooted").vault;
    let mut made = 0;
    while made < n {
        let view = gate.store.snapshot();
        let mut seq = core_vault::log::signer_seq(&view, &signer).expect("the owner signed").last;
        let mut parents = core_vault::log::heads(&view);
        let mut acts = Vec::new();
        for _ in 0..per_commit.min(n - made) {
            made += 1;
            seq += 1;
            let a = Admitted {
                person: PersonId::of(&[b"admitted", &(made as u64).to_le_bytes()]),
                kind: PersonKind::Human,
                invitation: None,
                rooting: false,
                first: false,
            };
            let payload = postcard::to_allocvec(&a).expect("encodes");
            let body = ActBody { vault: Some(vault), kind: KIND_PERSON_ADMITTED, payload, signer, seq, parents, at: times.authority, actor: None };
            let act = SignedAct::sign(body, &gate.keystore, &key).expect("signed");
            parents = vec![act.id()];
            acts.push(act);
        }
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

// ---------------------------------------------------------------------------------------------
// Join B: start B's root project, and what `open` costs on 200 and 800 acts
// ---------------------------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------------------------
// Start B, sentence by sentence: what a signed-in Owner with no key can do, through the commit
// door, with acts signed by this machine's signing key (our host's). `call/sign.rs` `signer_for`
// still gives no acting key for him (`person_of_key(our host's key) == Some(owner)` is false), so
// these acts are signed by hand here; the fold is the one `call` would reach.
// ---------------------------------------------------------------------------------------------

/// Signs each draft with its key (this machine's keystore when `device` is `None`) as that key's
/// next act, each after the one before, the first over the log's heads.
fn sign_chain(gate: &Gate, drafts: Vec<(Option<(&Keystore, KeyHandle)>, Name, Vec<u8>)>, times: Times) -> Vec<SignedAct> {
    let view = gate.store.snapshot();
    let vault = core_vault::log::identity(&view).expect("a rooted vault").vault;
    let mut parents = core_vault::log::heads(&view);
    parents.sort();
    let mut seqs: BTreeMap<core_secret::PublicKey, u64> = BTreeMap::new();
    let mut out = Vec::new();
    for (device, kind, payload) in drafts {
        let (ks, key) = device.unwrap_or((&gate.keystore, gate.signing_key.expect("this machine's signing key")));
        let signer = ks.public(&key).expect("a key the keystore holds");
        let seq = seqs.entry(signer).or_insert_with(|| core_vault::log::signer_seq(&view, &signer).map_or(0, |s| s.last));
        *seq += 1;
        let body = ActBody { vault: Some(vault), kind, payload, signer, seq: *seq, parents, at: times.authority, actor: None };
        let act = SignedAct::sign(body, ks, &key).expect("the keystore signs");
        parents = vec![act.id()];
        out.push(act);
    }
    out
}

/// One commit of signed acts made here, as the first person's (the commit door folds them and
/// refuses the whole commit with the rule's word when one does not count).
fn commit_signed(gate: &mut Gate, what: &[u8], acts: Vec<SignedAct>, batch: Batch, times: Times) -> Result<(), Refusal> {
    let verb = acts.first().map(|a| a.body.kind.clone()).expect("one act at least");
    let mut plan = plan_of(CallId::of(&[b"start b", what]), verb, Holder::person(first_person(gate)), Origin::Host, ReceiptEnd::Applied, batch);
    plan.acts = acts;
    commit::commit_at(gate, plan, times).map(|_| ())
}

fn give_role(holder: Holder, role: Name) -> Vec<u8> {
    let give = core_grant::fold::Give {
        holder,
        role: Some(role),
        powers: Default::default(),
        reach: core_grant::Reach::Vault,
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    core_grant::fold::payload(&give)
}

fn admission(person: PersonId) -> Vec<u8> {
    let a = Admitted { person, kind: PersonKind::Human, invitation: None, rooting: false, first: false };
    postcard::to_allocvec(&a).expect("encodes")
}

/// The Owner of a hosted vault enrols his first key, made on a device of his own: our host enrols it, and the
/// key binds itself and sets the recovery root, in one commit. Gives the device's keystore and the key.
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

/// Start B, sentence 3: the Owner enrols his first key (our host enrols it; the key binds itself
/// and sets the recovery root, in one commit). After it, our
/// host's word no longer counts for owning: Grant refuses its give `grant.owner_key_required`,
/// and the same give signed by the Owner's new key counts.
#[test]
fn start_b_after_the_owners_first_key_our_hosts_word_no_longer_counts_for_owning() {
    let mut gate = open(Start::HostedFor { account: Id::of(PURPOSE_FRESH, &[b"the sign-up"]) });
    let (device, dh) = the_owners_first_key(&mut gate);
    assert!(gate.folded.people.owner_key_required(), "an owner key is bound");
    assert_eq!(gate.folded.vault.state(), core_vault::life::RootState::Rooted, "Vault's part: the account alone no longer vouches");
    // Our host's give for the Owner: refused whole, with Grant's word.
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

/// Card T23, the owner's addition, at the Gate's commit door on a hosted vault. The acts are signed by hand: no
/// door of the Gate lets a key on a person's own device sign an act yet. The Owner's change of a RISKY Setting,
/// signed in alone, is refused with the word that asks for the key; it passes with the key; and with the Setting
/// `people.sign_in_changes_risky_settings` on (and the account vouching again), the sign-in alone changes it.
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
    // Signed in alone: our host's key signs for the Owner, and the fold asks for more than a sign-in.
    let by_sign_in = sign_chain(&gate, vec![(None, core_setting::ACT_SET, set(&gate, RECOVERY_WAIT_MS, Value::Int(0)))], at(1_500));
    let refusal = refused(commit_signed(&mut gate, b"risky, signed in", by_sign_in, Batch::new(), at(1_500)));
    assert_eq!(refusal.word, core_people::words::OWNER_KEY_ASKED, "{refusal}");
    // With the key: the same change, signed by the Owner's own key, counts.
    let (device, key) = the_owners_first_key(&mut gate);
    let by_key = sign_chain(&gate, vec![(Some((&device, key)), core_setting::ACT_SET, set(&gate, RECOVERY_WAIT_MS, Value::Int(0)))], at(2_100));
    commit_signed(&mut gate, b"risky, by key", by_key, Batch::new(), at(2_100)).expect("the Owner's key changes the risky Setting");
    assert_eq!(wait_now(&gate), Some(SlotRead::Value(Value::Int(0))));
    // The Owner's key switches the Setting on and lets the account vouch again (People's switch, for the owner keys
    // it saw): from then on the sign-in alone changes a risky Setting.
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

/// Card T23, the door by which a key on a person's own device signs an act through `call` ("sign this first"), on
/// a hosted vault whose Owner holds a key (bound here by hand-signed acts: no verb binds a hosted Owner's first
/// key yet). The Owner's change of a risky Setting, proved by that key, is answered with the bytes to sign and
/// writes nothing; an act signed by another key, or over other bytes, is not taken; signed with the Owner's key
/// over exactly those bytes it lands, once, also when the call is told twice.
#[test]
fn the_owners_own_key_signs_a_risky_change_through_call_and_it_lands_once() {
    use crate::core_body::part_a::setting::{SET, SlotValue};
    use crate::tables::keys::RECOVERY_WAIT_MS;
    use crate::types::{CallAnswer, CallReq};
    use core_decls::setting::Value;
    use core_setting::{SettingPlace, SlotId, SlotRead};
    let mut gate = open(Start::HostedFor { account: Id::of(PURPOSE_FRESH, &[b"the sign-up"]) });
    let (device, key) = the_owners_first_key(&mut gate);
    let owner_key = device.public(&key).expect("the Owner's key");
    let wait_now = |gate: &Gate| gate.folded.setting.read(&SlotId { key: RECOVERY_WAIT_MS, place: SettingPlace::Vault }, &gate.tables.keys, &SlotRead::NoRow).map(|(read, _)| read);
    let before = wait_now(&gate);
    let call = CallId::of(&[b"the Owner's risky change, by the key on his device"]);
    let tell = |gate: &mut Gate, t: Times| {
        let message = gate.challenge_for(call, t).message();
        let presented = core_people::Presented::Key { key: owner_key, signature: device.sign(&key, core_people::proof::PURPOSE_CALLER_PROOF, &message).expect("the device signs the challenge") };
        let args = SlotValue { key: RECOVERY_WAIT_MS, place: SettingPlace::Vault, value: Value::Int(0) };
        let input = core_pack_api::ActInput { args: postcard::to_allocvec(&args).expect("encodes"), ..Default::default() }.encode();
        gate.call(CallReq { call, verb: SET, input, presented, for_whom: None, place: core_vault::log::log_place() }, t)
    };
    let asks_to_sign = |answer: &CallAnswer| matches!(answer, CallAnswer::Refused { refusal, receipt: None } if refusal.word == crate::words::SIGN_THIS_FIRST);
    // The readout, proved by `keys`' key `signer` over the challenge of the call at `t`.
    let read_as = |gate: &Gate, keys: &Keystore, signer: &core_secret::KeyHandle, t: Times| {
        let presented = core_people::Presented::Key { key: keys.public(signer).expect("a key"), signature: keys.sign(signer, core_people::proof::PURPOSE_CALLER_PROOF, &gate.challenge_for(call, t).message()).expect("signs") };
        gate.acts_to_sign(call, &presented, t)
    };

    // The first telling: the Gate keeps no key of his device. It answers "sign this first" and writes nothing.
    let seq = gate.seq();
    let first = tell(&mut gate, at(2_100));
    assert!(asks_to_sign(&first), "{first:?}");
    let frames = read_as(&gate, &device, &key, at(2_100));
    let [frame] = frames.as_slice() else { panic!("one act to sign: {frames:?}") };
    assert_eq!((&frame.kind, frame.signer, gate.seq()), (&core_setting::ACT_SET, owner_key, seq), "the Owner's own act, and nothing written");

    // The readout is the asking key's alone (M2-04): another key's proof, a proof over another moment's challenge,
    // and no key at all read nothing.
    let mut stranger = Keystore::in_memory();
    let strangers = stranger.generate();
    assert!(read_as(&gate, &stranger, &strangers, at(2_100)).is_empty(), "another key reads no frame of this call");
    let stale = core_people::Presented::Key { key: owner_key, signature: device.sign(&key, core_people::proof::PURPOSE_CALLER_PROOF, &gate.challenge_for(call, at(2_000)).message()).expect("signs") };
    assert!(gate.acts_to_sign(call, &stale, at(2_100)).is_empty(), "a proof over another challenge reads nothing");
    assert!(gate.acts_to_sign(call, &core_people::Presented::OneMachine, at(2_100)).is_empty(), "no key reads nothing");

    // A signature by another key, and the Owner's signature over other bytes: neither is taken.
    let by_another_key = SignedAct::sign(ActBody { signer: stranger.public(&strangers).expect("made"), ..frame.clone() }, &stranger, &strangers).expect("signs");
    let over_other_bytes = SignedAct::sign(ActBody { payload: [frame.payload.as_slice(), &[0]].concat(), ..frame.clone() }, &device, &key).expect("signs");
    for (not_taken, t) in [(by_another_key, at(2_101)), (over_other_bytes, at(2_102))] {
        gate.hand_signed_acts(call, vec![not_taken]);
        let answer = tell(&mut gate, t);
        assert!(asks_to_sign(&answer), "{answer:?}");
    }
    assert_eq!((gate.seq(), wait_now(&gate)), (seq, before.clone()), "nothing landed");

    // Signed by the Owner's key over exactly the bytes asked for: it lands.
    let signed = SignedAct::sign(frame.clone(), &device, &key).expect("the device signs the act");
    gate.hand_signed_acts(call, vec![signed.clone()]);
    let landed = tell(&mut gate, at(2_103));
    assert!(matches!(landed, CallAnswer::Done { .. }), "{landed:?}");
    assert_eq!(wait_now(&gate), Some(SlotRead::Value(Value::Int(0))), "the risky Setting changed");
    assert_eq!(gate.folded.vault.seq_of(&owner_key).map(|(_, last)| last), Some(signed.id()), "the act on the log is the one his device signed");

    // Told twice: the call's id answers its first answer, and nothing more is written or asked.
    let seq = gate.seq();
    gate.hand_signed_acts(call, vec![signed]);
    let again = tell(&mut gate, at(2_104));
    assert!(matches!(again, CallAnswer::Done { .. }), "{again:?}");
    assert_eq!((gate.seq(), read_as(&gate, &device, &key, at(2_104)).len()), (seq, 0), "landed once");
}

/// The encryption switch's join line C1, its second door: a Grant holder's loosening of the encryption policy is
/// refused in the policy's word. Bob holds a key of his own, the power to set, and the Owner's Grant that names
/// the key `vault.crypto_policy`. His act that states the next revision and changes nothing counts under that
/// Grant; his act that loosens the rule of the class "kept for years" (one classical part alone) is refused by
/// Secret's supplied check through `call`, and counts for nothing where it arrives signed; the policy in force
/// stays. The same loosening is the Owner's own to make.
#[test]
fn a_grant_holders_loosening_of_the_encryption_policy_is_refused_in_the_policys_word() {
    use crate::core_body::part_b::people::{INVITE, InviteArgs, Invited};
    use crate::types::{CallAnswer, CallReq};
    use crate::walk::crypto_policy::next_revision;
    use core_decls::setting::Value;
    use core_secret::policy::{KEY_CRYPTO_POLICY, Policy};
    use core_setting::{SettingActPayload, SettingPlace, SlotId, SlotRead, SlotWrite};
    let mut gate = open(Start::OwnersKey);
    let place = core_vault::log::log_place();
    // Bob is let in the real way: the Owner's link, and his own device's accept, which binds his key.
    let call = CallId::of(&[b"the Owner invites bob"]);
    let presented = gate.present_signing_key(call, at(1_100)).expect("the Owner's key is this machine's");
    let invite = InviteArgs { kind: PersonKind::Human, label: "Bob".into(), lasts: 86_400_000, by_link: true, asks_account: false };
    let input = core_pack_api::ActInput { args: postcard::to_allocvec(&invite).expect("encodes"), ..Default::default() }.encode();
    let CallAnswer::Done { output, .. } = gate.call(CallReq { call, verb: INVITE, input, presented, for_whom: None, place }, at(1_100)) else { panic!("the invite is done") };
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
    // Revision 3 with the rule of "kept for years" cut to its classical line alone: looser.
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
    // Asked alone, Secret's supplied check refuses exactly this change under a Grant and takes it from the Owner.
    let check = |signer| core_secret::policy::check(&[second.to_value()], Some(&looser), signer).err().map(|refusal| refusal.word);
    assert_eq!((check(core_decls::setting::ChangeSigner::UnderGrant), check(core_decls::setting::ChangeSigner::Owner)), (Some(core_secret::words::POLICY_GRANT_ONLY_TIGHTENS), None));
    // Through `call`, proved by his key: refused in the policy's word, with a receipt, before anything is signed.
    let call = CallId::of(&[b"bob loosens the rule through call"]);
    let message = gate.challenge_for(call, at(1_500)).message();
    let presented = core_people::Presented::Key { key: device.public(&bobs).expect("bob's key"), signature: device.sign(&bobs, core_people::proof::PURPOSE_CALLER_PROOF, &message).expect("his device signs the challenge") };
    let args = crate::core_body::part_a::setting::SlotValue { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault, value: looser.clone() };
    let input = core_pack_api::ActInput { args: postcard::to_allocvec(&args).expect("encodes"), ..Default::default() }.encode();
    let answer = gate.call(CallReq { call, verb: crate::core_body::part_a::setting::SET, input, presented, for_whom: None, place }, at(1_500));
    assert!(matches!(&answer, CallAnswer::Refused { refusal, receipt: Some(_) } if refusal.word == core_secret::words::POLICY_GRANT_ONLY_TIGHTENS), "{answer:?}");
    // Signed by his own key and handed to the commit door, as an act that arrives from another machine would be:
    // it is taken into the log and counts for nothing. The policy in force stays, settled.
    bob_states(&mut gate, b"bob's signed loosening arrives", &looser, 1_600).expect("an act that counts for nothing is still an act of the log");
    let now = gate.folded.setting.read(&slot, &gate.tables.keys, &SlotRead::NoRow);
    assert_eq!(now, Some((SlotRead::Value(second.to_value()), core_setting::SlotStanding::Settled)), "the loosening counts for nothing");
}

/// Finding F29 (M1 row 14: a vault outlives the code that wrote it). A vault written by a build that stated this
/// machine's receiving key alone holds no pin of the key its receipts are signed with: the Gate says its keys are not
/// both stated (`states_its_keys`, what the host asks before it states them), and stating them again publishes the
/// missing pin beside the receiving key that stands.
#[test]
fn a_vault_that_holds_the_receiving_key_without_the_pin_is_given_the_pin() {
    let mut gate = open(Start::OwnersKey);
    let me = MachineId(gate.machine);
    assert!(!gate.states_its_keys() && !gate.states_its_receiving_key(), "a vault born now states neither key at its first commit");

    // What a build from before the pin wrote: the receiving key, signed by this machine's own key, and nothing else.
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

#[test]
fn own_machine_key_and_ws_door_signer_across_gate_states() {
    let assert_same_machine_key = |gate: &Gate, label: &str| {
        let seq_before = gate.seq();
        let handle = gate
            .own_machine_key()
            .unwrap_or_else(|| panic!("{label}: own_machine_key must be Some"));
        let ws = gate
            .ws_door_signer()
            .unwrap_or_else(|| panic!("{label}: ws_door_signer must be Some"));
        let peer = gate
            .peer_signer()
            .unwrap_or_else(|| panic!("{label}: peer_signer must be Some"));
        let presented = gate
            .present_machine_key(
                CallId::of(&[b"own-machine-key-check", label.as_bytes()]),
                at(2_000),
            )
            .unwrap_or_else(|| panic!("{label}: present_machine_key must be Some"));
        let core_people::Presented::Key {
            key: presented_key, ..
        } = presented
        else {
            panic!("{label}: expected key proof");
        };
        let pub_key = gate.keystore.public(&handle).expect("handle held in keystore");
        assert_eq!(ws.public(), pub_key, "{label}: ws_door_signer uses own_machine_key");
        assert_eq!(peer.public(), pub_key, "{label}: peer_signer uses own_machine_key");
        assert_eq!(
            presented_key, pub_key,
            "{label}: present_machine_key uses own_machine_key"
        );
        assert_eq!(
            MachineId::of_key(&pub_key).0,
            gate.machine,
            "{label}: door key must hash to this machine's own id"
        );
        assert_eq!(
            gate.seq(),
            seq_before,
            "{label}: reading the door signer writes nothing to the store"
        );
        pub_key
    };

    // 1. Start A (OwnersKey): machine's own key, never the owner's root signing key.
    let mut owners = open(Start::OwnersKey);
    let owners_machine_key = assert_same_machine_key(&owners, "Start::OwnersKey");
    assert_ne!(
        Some(owners_machine_key),
        signer_public(&owners),
        "Start::OwnersKey: door must not prove with the Owner's key"
    );

    // 2. Start B (HostedFor): machine's own key, never the host's root key.
    let account = Id::of(PURPOSE_FRESH, &[b"hosted-door-signer-account"]);
    let hosted = open(Start::HostedFor { account });
    let hosted_machine_key = assert_same_machine_key(&hosted, "Start::HostedFor");
    assert_ne!(
        Some(hosted_machine_key),
        signer_public(&hosted),
        "Start::HostedFor: door must not prove with the host's key"
    );

    // 3. Start C (NoRootYet): fresh open, reopen on disk, and after rooting keep one key.
    let data = tempfile::tempdir().expect("data folder");
    let keys = tempfile::tempdir().expect("keys folder");
    let ks = Keystore::open(keys.path()).expect("keystore");
    let unrooted = opened(Gate::open(args(
        StoreAt::Folder(data.path().to_path_buf()),
        ks,
        Start::NoRootYet,
    )));
    assert!(!unrooted.folded.rooted);
    let unrooted_key = assert_same_machine_key(&unrooted, "Start::NoRootYet fresh");
    assert_eq!(
        Some(unrooted_key),
        super::read_machine_key(&unrooted.store.snapshot()),
        "Start::NoRootYet: key comes from the card-T26 machine_key row"
    );
    drop(unrooted);

    let ks_reopen = Keystore::open(keys.path()).expect("keystore reopen");
    let mut reopened = opened(Gate::open(args(
        StoreAt::Folder(data.path().to_path_buf()),
        ks_reopen,
        Start::NoRootYet,
    )));
    assert!(!reopened.folded.rooted);
    assert_eq!(
        assert_same_machine_key(&reopened, "Start::NoRootYet reopened"),
        unrooted_key,
        "reopen keeps the same machine key"
    );
    reopened
        .root(Start::OwnersKey, at(2_500))
        .expect("rooting unrooted vault");
    assert!(reopened.folded.rooted);
    assert_eq!(
        assert_same_machine_key(&reopened, "Start::NoRootYet after root"),
        unrooted_key,
        "rooting keeps the exact same machine key"
    );
    drop(reopened);

    // 4. Start::Joining before pairing: no machine key yet -> None, nothing written.
    let mut joining = open(Start::Joining);
    let joining_seq = joining.seq();
    assert!(joining.own_machine_key().is_none());
    assert!(joining.ws_door_signer().is_none());
    assert!(joining.peer_signer().is_none());
    assert_eq!(joining.seq(), joining_seq);

    // 5. Start::Joining after answer_pairing (before log arrives): proves with pairing key.
    let show_call = CallId::of(&[b"door-signer-show-link"]);
    let show_input = core_pack_api::ActInput {
        args: postcard::to_allocvec(&crate::core_body::part_b::machine::ShowLinkArgs {
            reach: core_grant::Reach::Vault,
            answer: None,
            temporary: None,
        })
        .expect("show link args"),
        ..Default::default()
    }
    .encode();
    let show_presented = owners
        .present_signing_key(show_call, at(3_000))
        .expect("owner key");
    let crate::types::CallAnswer::Done { output, .. } = owners.call(
        crate::types::CallReq {
            call: show_call,
            verb: crate::core_body::part_b::machine::SHOW_LINK,
            input: show_input,
            presented: show_presented,
            for_whom: None,
            place: core_vault::log::log_place(),
        },
        at(3_000),
    ) else {
        panic!("show_link must succeed");
    };
    let offer: core_machine::pairing::ChallengeBoundPin =
        postcard::from_bytes(&output).expect("ChallengeBoundPin decodes");
    joining
        .answer_pairing(&offer, at(3_001))
        .expect("joining answers pairing");
    let _ = assert_same_machine_key(&joining, "Start::Joining after answer_pairing");

    // 6. Missing key in keystore (even if another unrelated key is present): returns None in
    //    both unrooted and rooted vaults, never inventing a key or returning an unrelated key.
    let mut no_key_unrooted = open(Start::NoRootYet);
    let mut stranger_ks = Keystore::in_memory();
    let stranger_key = stranger_ks.generate();
    no_key_unrooted.keystore = stranger_ks;
    no_key_unrooted.signing_key = Some(stranger_key);
    assert!(
        no_key_unrooted.own_machine_key().is_none(),
        "missing machine key in unrooted keystore must return None, never an unrelated key"
    );
    assert!(no_key_unrooted.ws_door_signer().is_none());

    let mut no_key_rooted = open(Start::OwnersKey);
    let mut stranger_ks2 = Keystore::in_memory();
    let stranger_key2 = stranger_ks2.generate();
    no_key_rooted.keystore = stranger_ks2;
    no_key_rooted.signing_key = Some(stranger_key2);
    assert!(
        no_key_rooted.own_machine_key().is_none(),
        "missing machine key in rooted keystore must return None, never an unrelated key"
    );
    assert!(no_key_rooted.ws_door_signer().is_none());
}

#[test]
fn joining_copy_recovers_door_and_peer_signer_after_restart_before_log() {
    use crate::types::CallAnswer;
    let mut home = open(Start::OwnersKey);
    let place = core_vault::log::log_place();
    let link_call = CallId::of(&[b"show link for joining restart"]);
    let show_args = crate::core_body::part_b::machine::ShowLinkArgs {
        reach: core_grant::Reach::Vault,
        answer: Some(core_machine::pairing::LinkAnswer {
            owner: first_person(&home),
            class: MachineClass::Yours,
        }),
        temporary: None,
    };
    let input = core_pack_api::ActInput {
        args: postcard::to_allocvec(&show_args).expect("encodes"),
        ..core_pack_api::ActInput::default()
    }
    .encode();
    let presented = home
        .present_signing_key(link_call, at(1_100))
        .expect("owner key");
    let CallAnswer::Done { output, .. } = home.call(
        crate::types::CallReq {
            call: link_call,
            verb: crate::core_body::part_b::machine::SHOW_LINK,
            input,
            presented,
            for_whom: None,
            place,
        },
        at(1_100),
    ) else {
        panic!("machine.show_link must succeed");
    };
    let offer: core_machine::pairing::ChallengeBoundPin =
        postcard::from_bytes(&output).expect("offer decodes");

    let dir = tempfile::tempdir().expect("tempdir");
    let data = dir.path().join("data");
    let keys = dir.path().join("keys");
    let ks = Keystore::open(&keys).expect("open keystore");
    let mut joining = opened(Gate::open(args(StoreAt::Folder(data.clone()), ks, Start::Joining)));
    assert!(joining.ws_door_signer().is_none());
    assert!(joining.peer_signer().is_none());

    let answer = joining
        .answer_pairing(&offer, at(1_200))
        .expect("joining answers pairing");
    let answered_machine = joining.machine();
    let signer_before = joining.ws_door_signer().expect("door signer after answer_pairing");
    assert_eq!(MachineId::of_key(&signer_before.public()).0, answered_machine);
    assert_eq!(joining.machine_signer_key(), Some(signer_before.public()));
    assert_eq!(
        joining.peer_signer().expect("peer signer after answer_pairing").public(),
        signer_before.public()
    );
    assert_eq!(MachineId::of_key(&answer.key).0, answered_machine);
    drop(joining);

    // Reopen before any vault log arrives: door signer and peer signer recover from the saved key,
    // while admission rules stay unchanged (no caller is bound yet).
    let ks2 = Keystore::open(&keys).expect("reopen keystore");
    let reopened = opened(Gate::open(args(StoreAt::Folder(data), ks2, Start::Joining)));
    assert_eq!(reopened.machine(), answered_machine);
    assert!(!reopened.folded.rooted);
    let signer_after = reopened
        .ws_door_signer()
        .expect("door signer recovered after restart before log");
    assert_eq!(signer_after.public(), signer_before.public());
    assert_eq!(reopened.machine_signer_key(), Some(signer_before.public()));
    assert_eq!(
        reopened
            .peer_signer()
            .expect("peer signer recovered after restart before log")
            .public(),
        signer_before.public()
    );
    let mut caller_ks = Keystore::in_memory();
    let caller_h = caller_ks.generate();
    let caller_pub = caller_ks.public(&caller_h).unwrap();
    let probe_call = CallId::of(&[b"probe bind before log"]);
    let ch = reopened.challenge_for(probe_call, at(1_300));
    let binding = [0x55u8; 32];
    let sig = caller_ks
        .sign(
            &caller_h,
            core_people::proof::PURPOSE_SEALED_CALLER_PROOF,
            &ch.sealed_message(&binding),
        )
        .unwrap();
    let refusal = reopened
        .bind_key(
            probe_call,
            &core_people::Presented::SealedKey {
                key: caller_pub,
                signature: sig,
                channel_binding: binding,
            },
            at(1_300),
        )
        .unwrap_err();
    assert_eq!(refusal.word, core_people::words::KEY_NOT_BOUND);
}

#[test]
fn p02_fix_after_restart_skips_refused_try_and_commits_from_fresh_snapshots() {
    use core_base::fingerprint::Purpose;
    use core_grant::Reach;
    use core_replica::behind::{StoredBehind, move_copy, peer_copy};
    use core_replica::{BehindMove, BehindState};
    use core_run::{ClosedAs, NewWork, StartedUnder, TryId, TryState, WorkId, WorkKind};
    use std::collections::BTreeSet;

    fn land_batch(g: &mut Gate, tag: &[u8], batch: Batch, ms: u64) {
        let commit = crate::tick::CoreCommit::new(g, crate::tick::VERB_TICK, tag).batch(batch);
        crate::tick::land(g, commit, at(ms)).expect("setup commit lands");
    }

    fn inject_tries(g: &mut Gate, purpose: Purpose, ms: u64) -> (TryId, TryId, TryId) {
        let mut cands: Vec<WorkId> = (0u32..32)
            .map(|i| WorkId(Id::of(purpose, &[&i.to_be_bytes()])))
            .collect();
        cands.sort_by_key(|w| core_run::try_id_of(*w, 1, MachineId(g.machine), 1).0.to_stored());
        let (bad_work, root_work, child_work) = (cands[0], cands[1], cands[2]);
        let here = run_here(g, at(ms));
        let holder = crate::tick::due::worker(g);
        let named: BTreeSet<MachineId> = [MachineId(g.machine)].into_iter().collect();

        let claim_one = |g: &mut Gate, work: WorkId, root: Option<WorkId>, tag: &[u8], ts: u64| {
            let new = NewWork {
                work,
                kind: WorkKind::new(crate::effect::rows::KIND_SEND_WORK),
                place: vault_place(),
                paid: false,
                named: named.clone(),
                root,
                started_under: StartedUnder {
                    act: work.0,
                    grant: None,
                },
                parent: None,
            };
            let (tr, batch) =
                core_run::enqueue(&g.store.snapshot(), &here, new, 60_000).expect("enqueue");
            land_batch(g, &[tag, b"_enq"].concat(), batch, ts);
            let batch = core_run::claim(&g.store.snapshot(), &here, tr, holder, 60_000, None)
                .expect("claim");
            land_batch(g, &[tag, b"_clm"].concat(), batch, ts + 1);
            tr
        };

        let t_bad = claim_one(g, bad_work, None, b"bad", ms);
        let t_root = claim_one(g, root_work, None, b"root", ms + 2);
        let t_child = claim_one(g, child_work, Some(root_work), b"child", ms + 4);
        assert!(t_bad.0.to_stored() < t_root.0.to_stored());
        assert!(t_root.0.to_stored() < t_child.0.to_stored());

        // Delete bad_work's work row while leaving t_bad open so recover_after_restart
        // refuses t_bad with NO_SUCH_WORK (not FENCE_STOOD_DOWN).
        let bad_key = core_run::work_key(bad_work);
        let ver = g
            .store
            .snapshot()
            .get(&bad_key)
            .expect("bad work stored")
            .version();
        let drop_bad = Batch::new()
            .expect(bad_key.clone(), Expected::Version(ver))
            .delete(bad_key);
        land_batch(g, b"drop_bad_work", drop_bad, ms + 6);
        (t_bad, t_root, t_child)
    }

    // 1. Sole-machine Home reopen: skips refused t_bad and commits both t_root and t_child
    //    (which share root_work's row version) from fresh snapshots.
    let home_dir = tempfile::tempdir().expect("home tempdir");
    let open_home = |ms: u64, start: Start| {
        OpenArgs::new(
            StoreAt::Folder(home_dir.path().join("data")),
            Keystore::open(&home_dir.path().join("keys")).expect("keystore"),
            at(ms),
        )
        .start(start)
        .first_person("Owner")
        .open()
    };
    let mut g = opened(open_home(1, Start::OwnersKey));
    let (t_bad, t_root, t_child) = inject_tries(&mut g, Purpose::new("test.p02_sole"), 10);
    drop(g);

    let g = open_home(50, Start::NoRootYet).expect("sole home opens despite refused try");
    assert_eq!(g.reconnect_state().phase, crate::ReconnectPhase::Ready);
    assert!(g.reconnect_state().reclaimed_after_restart);
    let view = g.store.snapshot();
    assert_eq!(
        core_run::read_try(&view, t_bad).expect("t_bad").state(),
        TryState::Claimed
    );
    for tr in [t_root, t_child] {
        let row = core_run::read_try(&view, tr).expect("recovered try");
        assert_eq!(row.state(), TryState::Closed);
        assert_eq!(row.closed_as(), Some(&ClosedAs::Lapsed));
    }
    let ready: BTreeSet<TryId> = core_run::ready(&view)
        .into_iter()
        .filter_map(|id| core_run::read_try(&view, id).and_then(|t| t.goes_on_from()))
        .collect();
    assert_eq!(ready, [t_root, t_child].into_iter().collect());

    // 2. Multi-machine copy: reaches and stays Ready through reconnect_and_replay despite
    //    a refused try and two shared-root recoverable tries.
    let leaf_dir = tempfile::tempdir().expect("leaf tempdir");
    let open_leaf = |ms: u64| {
        OpenArgs::new(
            StoreAt::Folder(leaf_dir.path().join("data")),
            Keystore::open(&leaf_dir.path().join("keys")).expect("leaf keystore"),
            at(ms),
        )
        .start(Start::Joining)
        .first_person("Owner")
        .open()
        .expect("leaf opens")
    };
    let mut home = opened(
        OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), at(1))
            .start(Start::OwnersKey)
            .first_person("Owner")
            .open(),
    );
    let mut leaf = open_leaf(2);
    let link_args = crate::core_body::part_b::machine::ShowLinkArgs {
        reach: Reach::Vault,
        answer: None,
        temporary: None,
    };
    let link_call = CallId::of(&[b"p02_pair_link"]);
    let link_presented = home.present_signing_key(link_call, at(3)).expect("sign");
    let crate::CallAnswer::Done { output, .. } = home.call(
        crate::CallReq {
            call: link_call,
            verb: crate::core_body::part_b::machine::SHOW_LINK,
            presented: link_presented,
            input: core_pack_api::ActInput {
                args: postcard::to_allocvec(&link_args).expect("encode"),
                ..Default::default()
            }
            .encode(),
            for_whom: None,
            place: core_vault::log::log_place(),
        },
        at(3),
    ) else {
        panic!("show_link must succeed");
    };
    let answer = leaf
        .answer_pairing(&postcard::from_bytes(&output).expect("offer"), at(4))
        .expect("answer pairing");
    let redeem_call = CallId::of(&[b"p02_pair_redeem"]);
    let redeem_presented = home.present_signing_key(redeem_call, at(5)).expect("sign");
    assert!(matches!(
        home.call(
            crate::CallReq {
                call: redeem_call,
                verb: crate::core_body::part_b::machine::REDEEM,
                presented: redeem_presented,
                input: core_pack_api::ActInput {
                    args: postcard::to_allocvec(&answer).expect("encode"),
                    ..Default::default()
                }
                .encode(),
                for_whom: None,
                place: core_vault::log::log_place(),
            },
            at(5),
        ),
        crate::CallAnswer::Done { .. }
    ));
    crate::receive::exchange(&mut home, &mut leaf, at(6));

    let (lt_bad, lt_root, lt_child) = inject_tries(&mut leaf, Purpose::new("test.p02_leaf"), 10);
    drop(leaf);

    let mut leaf = open_leaf(50);
    assert_eq!(leaf.reconnect_state().phase, crate::ReconnectPhase::Fenced);
    let peer = MachineId(home.machine);
    let exchange = crate::ReconnectExchange {
        peer,
        home_term: 1,
        cut: Id::of(Purpose::new("test.p02_leaf"), &[b"cut"]),
        exchange_id: Id::of(Purpose::new("test.p02_leaf"), &[b"exchange"]),
        authenticated_at: Moment(60),
        expires_at: Some(Moment(160)),
    };
    let by = match peer_copy(&leaf.store.snapshot(), peer).state {
        StoredBehind::NotFilled => BehindMove::Fill,
        StoredBehind::CaughtUp => BehindMove::Change,
        other => panic!("unexpected peer copy state: {other:?}"),
    };
    let behind = move_copy(&leaf.store.snapshot(), peer, by, BehindState::Behind, None)
        .expect("mark behind");
    land_batch(&mut leaf, b"cmp_behind", behind, 60);
    let cmp = core_replica::exchanged(
        &leaf.store.snapshot(),
        peer,
        exchange.cut,
        exchange.cut,
        exchange.authenticated_at,
    )
    .expect("exchanged");
    land_batch(&mut leaf, b"cmp_done", cmp, 60);
    leaf.set_authority_snapshot(crate::AuthoritySnapshot {
        home_term: exchange.home_term,
        contact_generation: 60,
        state: crate::HomeLinkState::Handed,
        executor_epoch: 2,
        account_epoch: 3,
        expires_at: exchange.expires_at,
    });

    let report = leaf
        .reconnect_and_replay(exchange, vec![], at(60), None, false)
        .expect("multi-machine reconnect stays Ready despite refused try");
    assert_eq!(report.phase, crate::ReconnectPhase::Ready, "{report:?}");
    assert_eq!(report.reclaimed_tries, 2);
    assert_eq!(leaf.reconnect_state().phase, crate::ReconnectPhase::Ready);
    assert!(leaf.reconnect_state().reclaimed_after_restart);
    let view = leaf.store.snapshot();
    assert_eq!(
        core_run::read_try(&view, lt_bad).expect("lt_bad").state(),
        TryState::Claimed
    );
    let leaf_ready: BTreeSet<TryId> = core_run::ready(&view)
        .into_iter()
        .filter_map(|id| core_run::read_try(&view, id).and_then(|t| t.goes_on_from()))
        .collect();
    assert_eq!(leaf_ready, [lt_root, lt_child].into_iter().collect());
}

fn p02_land_batch(g: &mut Gate, tag: &[u8], batch: Batch, ms: u64) {
    let commit = crate::tick::CoreCommit::new(g, crate::tick::VERB_TICK, tag).batch(batch);
    crate::tick::land(g, commit, at(ms)).expect("setup commit lands");
}

fn p02_pair_home_and_leaf(home: &mut Gate, leaf: &mut Gate, ms: u64) {
    use core_grant::Reach;
    let link_args = crate::core_body::part_b::machine::ShowLinkArgs {
        reach: Reach::Vault,
        answer: None,
        temporary: None,
    };
    let link_call = CallId::of(&[b"p02_clean_pair_link", &ms.to_le_bytes()]);
    let link_presented = home.present_signing_key(link_call, at(ms)).expect("sign");
    let crate::CallAnswer::Done { output, .. } = home.call(
        crate::CallReq {
            call: link_call,
            verb: crate::core_body::part_b::machine::SHOW_LINK,
            presented: link_presented,
            input: core_pack_api::ActInput {
                args: postcard::to_allocvec(&link_args).expect("encode"),
                ..Default::default()
            }
            .encode(),
            for_whom: None,
            place: core_vault::log::log_place(),
        },
        at(ms),
    ) else {
        panic!("show_link must succeed");
    };
    let answer = leaf
        .answer_pairing(&postcard::from_bytes(&output).expect("offer"), at(ms + 1))
        .expect("answer pairing");
    let redeem_call = CallId::of(&[b"p02_clean_pair_redeem", &ms.to_le_bytes()]);
    let redeem_presented = home
        .present_signing_key(redeem_call, at(ms + 2))
        .expect("sign");
    assert!(matches!(
        home.call(
            crate::CallReq {
                call: redeem_call,
                verb: crate::core_body::part_b::machine::REDEEM,
                presented: redeem_presented,
                input: core_pack_api::ActInput {
                    args: postcard::to_allocvec(&answer).expect("encode"),
                    ..Default::default()
                }
                .encode(),
                for_whom: None,
                place: core_vault::log::log_place(),
            },
            at(ms + 2),
        ),
        crate::CallAnswer::Done { .. }
    ));
    crate::receive::exchange(home, leaf, at(ms + 3));
}

fn p02_compare_peer(g: &mut Gate, e: crate::ReconnectExchange, tag: &[u8]) {
    use core_replica::behind::{StoredBehind, move_copy, peer_copy};
    use core_replica::{BehindMove, BehindState};
    let by = match peer_copy(&g.store.snapshot(), e.peer).state {
        StoredBehind::NotFilled => Some(BehindMove::Fill),
        StoredBehind::CaughtUp => Some(BehindMove::Change),
        StoredBehind::Behind => None,
        other => panic!("unexpected peer copy state: {other:?}"),
    };
    if let Some(by) = by {
        let behind = move_copy(&g.store.snapshot(), e.peer, by, BehindState::Behind, None)
            .expect("mark behind");
        p02_land_batch(g, &[tag, b"_behind"].concat(), behind, e.authenticated_at.0);
    }
    let cmp = core_replica::exchanged(
        &g.store.snapshot(),
        e.peer,
        e.cut,
        e.cut,
        e.authenticated_at,
    )
    .expect("exchanged");
    p02_land_batch(g, &[tag, b"_done"].concat(), cmp, e.authenticated_at.0);
}

#[test]
fn p02_clean_paired_home_reopen_without_fence_or_open_tries_allows_home_jobs() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CountingHomeJobBody {
        pin: core_pack_api::Pin,
        job: Name,
        runs: Arc<AtomicUsize>,
    }
    impl CompiledBody for CountingHomeJobBody {
        fn pin(&self) -> core_pack_api::Pin {
            self.pin.clone()
        }
        fn call(
            &self,
            name: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if name == &self.job {
                self.runs.fetch_add(1, Ordering::SeqCst);
            }
            Ok(Answer::default())
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    let pack_name = Name::new("homejob");
    let job_name = Name::new("homejob.pulse");
    let form_name = Name::new("homejob.unit");
    let mut decl = Declaration::new(pack_name, Version::new(1, 0, 0));
    decl.body = core_pack_api::BodyForm::Compiled;
    decl.verbs = vec![core_pack_api::VerbDecl::read(
        job_name.clone(),
        form_name.clone(),
        form_name,
    )];
    decl.jobs = vec![
        core_decls::schedule::JobDecl::new(
            job_name.clone(),
            core_decls::schedule::When::Every { period_ms: 100 },
        )
        .on_the_home_machine()
        .may_be_taken_again()
        .under_power(job_name.clone()),
    ];
    decl.grant_asked.powers.insert(job_name.clone());

    let runs = Arc::new(AtomicUsize::new(0));
    let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(CountingHomeJobBody {
        pin: decl.pin(),
        job: job_name,
        runs: runs.clone(),
    });

    let home_dir = tempfile::tempdir().expect("home tempdir");
    let leaf_dir = tempfile::tempdir().expect("leaf tempdir");
    let open_home = |ms: u64, start: Start| {
        opened(
            OpenArgs::new(
                StoreAt::Folder(home_dir.path().join("data")),
                Keystore::open(&home_dir.path().join("keys")).expect("home keystore"),
                at(ms),
            )
            .compiled(vec![decl.clone()])
            .bodies(vec![body.clone()])
            .start(start)
            .first_person("Owner")
            .open(),
        )
    };
    let open_leaf = |ms: u64| {
        opened(
            OpenArgs::new(
                StoreAt::Folder(leaf_dir.path().join("data")),
                Keystore::open(&leaf_dir.path().join("keys")).expect("leaf keystore"),
                at(ms),
            )
            .start(Start::Joining)
            .first_person("Owner")
            .open(),
        )
    };

    let mut home = open_home(1_000, Start::OwnersKey);
    let install_call = CallId::of(&[b"p02_clean_homejob_install"]);
    let install_presented = home
        .present_signing_key(install_call, at(1_010))
        .expect("owner signing key");
    let installed = home.call(
        crate::CallReq {
            call: install_call,
            verb: core_pack::verbs::INSTALL,
            presented: install_presented,
            input: core_pack_api::ActInput {
                args: decl.encode(),
                ..Default::default()
            }
            .encode(),
            for_whom: None,
            place: core_vault::log::log_place(),
        },
        at(1_010),
    );
    assert!(
        matches!(installed, crate::CallAnswer::Done { .. }),
        "pack.install must succeed: {installed:?}"
    );
    let boot_tick = home.tick(at(1_020), crate::tick::TickBudget::default());
    assert!(boot_tick.refused.is_empty(), "{:?}", boot_tick.refused);

    let mut leaf = open_leaf(1_030);
    p02_pair_home_and_leaf(&mut home, &mut leaf, 1_040);
    assert!(!sole_local_copy(&home));
    assert!(core_run::open_tries(&home.store.snapshot()).is_empty());
    let before = runs.load(Ordering::SeqCst);

    // Clean paired Home reopen: no saved reconnect fence and 0 open tries.
    drop(home);
    let mut home = open_home(2_000, Start::NoRootYet);
    assert!(!sole_local_copy(&home));
    assert!(clean_paired_home_reopen(&home));
    assert_eq!(home.reconnect_state().phase, crate::ReconnectPhase::Ready);
    assert_eq!(home.reconnect_state().reason, None);
    assert!(home.may_act_now(at(2_000), None).is_ok());

    let report = home.tick(at(2_000), crate::tick::TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(
        runs.load(Ordering::SeqCst) > before,
        "local HomeMachine job must run after clean paired Home reopen"
    );

    // No reconnect progress record was persisted, so a second clean reopen stays Ready.
    let before_second = runs.load(Ordering::SeqCst);
    drop(home);
    let mut home = open_home(3_000, Start::NoRootYet);
    assert_eq!(home.reconnect_state().phase, crate::ReconnectPhase::Ready);
    assert!(home.may_act_now(at(3_000), None).is_ok());
    let second = home.tick(at(3_000), crate::tick::TickBudget::default());
    assert!(second.refused.is_empty(), "{:?}", second.refused);
    assert!(runs.load(Ordering::SeqCst) > before_second);

    // A paired non-Home leaf with 0 open tries and no saved reconnect fence stays Fenced.
    drop(leaf);
    let mut leaf = open_leaf(3_100);
    assert!(!clean_paired_home_reopen(&leaf));
    assert_eq!(leaf.reconnect_state().phase, crate::ReconnectPhase::Fenced);
    assert!(leaf.may_act_now(at(3_100), None).is_err());
}

#[test]
fn p02_paired_home_reopen_with_saved_fence_or_open_try_stays_fenced() {
    use core_base::fingerprint::Purpose;
    use core_run::{NewPackWork, StartedUnder, TryState};

    let open_home = |dir: &tempfile::TempDir, ms: u64, start: Start| {
        opened(
            OpenArgs::new(
                StoreAt::Folder(dir.path().join("data")),
                Keystore::open(&dir.path().join("keys")).expect("home keystore"),
                at(ms),
            )
            .start(start)
            .first_person("Owner")
            .open(),
        )
    };
    let open_leaf = |dir: &tempfile::TempDir, ms: u64| {
        opened(
            OpenArgs::new(
                StoreAt::Folder(dir.path().join("data")),
                Keystore::open(&dir.path().join("keys")).expect("leaf keystore"),
                at(ms),
            )
            .start(Start::Joining)
            .first_person("Owner")
            .open(),
        )
    };

    // (a) A paired Home with 0 open tries and a saved reconnect fence stays Fenced on reopen
    //     and `may_act_now` fails until `reconnect_and_replay` completes.
    {
        let home_dir = tempfile::tempdir().expect("home tempdir");
        let leaf_dir = tempfile::tempdir().expect("leaf tempdir");
        let mut home = open_home(&home_dir, 1, Start::OwnersKey);
        let mut leaf = open_leaf(&leaf_dir, 2);
        p02_pair_home_and_leaf(&mut home, &mut leaf, 3);
        assert!(!sole_local_copy(&home));
        assert!(core_run::open_tries(&home.store.snapshot()).is_empty());

        home.rotate_reconnect_fence(crate::ReconnectBlockReason::RestartFenced);
        drop(home);

        let mut home = open_home(&home_dir, 100, Start::NoRootYet);
        assert!(core_run::open_tries(&home.store.snapshot()).is_empty());
        assert_eq!(home.reconnect_state().phase, crate::ReconnectPhase::Fenced);
        assert!(home.may_act_now(at(100), None).is_err());

        let exchange = crate::ReconnectExchange {
            peer: MachineId(leaf.machine),
            home_term: 1,
            cut: Id::of(Purpose::new("test.p02_saved_fence"), &[b"cut"]),
            exchange_id: Id::of(Purpose::new("test.p02_saved_fence"), &[b"exchange"]),
            authenticated_at: Moment(102),
            expires_at: Some(Moment(202)),
        };
        p02_compare_peer(&mut home, exchange, b"saved_fence_cmp");
        let report = home
            .reconnect_and_replay(exchange, vec![], at(102), None, false)
            .expect("reconnect succeeds");
        assert_eq!(report.phase, crate::ReconnectPhase::Ready, "{report:?}");
        assert_eq!(home.reconnect_state().phase, crate::ReconnectPhase::Ready);
        assert!(home.may_act_now(at(102), None).is_ok());
    }

    // (b) A paired Home with no saved reconnect fence and an interrupted open earlier-boot try
    //     stays Fenced on reopen and `may_act_now` fails until `reconnect_and_replay` completes.
    {
        let home_dir = tempfile::tempdir().expect("home tempdir");
        let leaf_dir = tempfile::tempdir().expect("leaf tempdir");
        let mut home = open_home(&home_dir, 1, Start::OwnersKey);
        let mut leaf = open_leaf(&leaf_dir, 2);
        p02_pair_home_and_leaf(&mut home, &mut leaf, 3);
        assert!(!sole_local_copy(&home));

        let here = run_here(&home, at(12));
        let pack = Name::new("notes");
        let kind = Name::new("notes.index");
        let new = NewPackWork {
            pack: &pack,
            kind: &kind,
            may_be_taken_again: true,
            tried_again_on: &[],
            key: b"p02_open_try",
            bytes: &[],
            place: core_vault::log::log_place(),
            started_under: StartedUnder {
                act: Id::of(Purpose::new("test.p02_open_try"), &[b"act"]),
                grant: None,
            },
            asker: None,
            started_by: None,
        };
        let work = core_run::pack_work_id(new.pack, new.kind, new.key);
        let batch =
            core_run::enqueue_pack_work(&home.store.snapshot(), &here, new, 60).expect("enqueue");
        p02_land_batch(&mut home, b"p02_open_try_enq", batch, 12);
        let view = home.store.snapshot();
        let tr = core_run::open_try_of(&view, work)
            .expect("open try exists")
            .id();
        let holder = crate::tick::due::worker(&home);
        let batch = core_run::claim_and_start(&view, &here, tr, holder, 60, true, None)
            .expect("claim and start");
        p02_land_batch(&mut home, b"p02_open_try_start", batch, 13);
        drop(home);

        let mut home = open_home(&home_dir, 100, Start::NoRootYet);
        assert!(!sole_local_copy(&home));
        assert!(!clean_paired_home_reopen(&home));
        assert_eq!(home.reconnect_state().phase, crate::ReconnectPhase::Fenced);
        assert!(!home.reconnect_state().reclaimed_after_restart);
        assert!(home.may_act_now(at(100), None).is_err());
        assert_eq!(
            core_run::read_try(&home.store.snapshot(), tr)
                .expect("try still present")
                .state(),
            TryState::Running
        );

        let exchange = crate::ReconnectExchange {
            peer: MachineId(leaf.machine),
            home_term: 1,
            cut: Id::of(Purpose::new("test.p02_open_try"), &[b"cut"]),
            exchange_id: Id::of(Purpose::new("test.p02_open_try"), &[b"exchange"]),
            authenticated_at: Moment(102),
            expires_at: Some(Moment(202)),
        };
        p02_compare_peer(&mut home, exchange, b"open_try_cmp");
        let report = home
            .reconnect_and_replay(exchange, vec![], at(102), None, false)
            .expect("reconnect succeeds");
        assert_eq!(report.phase, crate::ReconnectPhase::Ready, "{report:?}");
        assert_eq!(report.reclaimed_tries, 1);
        assert_eq!(home.reconnect_state().phase, crate::ReconnectPhase::Ready);
        assert!(home.reconnect_state().reclaimed_after_restart);
        assert!(home.may_act_now(at(102), None).is_ok());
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
        let encode_b64 = |bytes: &[u8]| -> String {
            const TABLE: &[u8; 64] =
                b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut out = String::new();
            for chunk in bytes.chunks(3) {
                let b0 = u32::from(chunk[0]);
                let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
                let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
                let n = (b0 << 16) | (b1 << 8) | b2;
                out.push(TABLE[((n >> 18) & 63) as usize] as char);
                out.push(TABLE[((n >> 12) & 63) as usize] as char);
                out.push(if chunk.len() > 1 {
                    TABLE[((n >> 6) & 63) as usize] as char
                } else {
                    '='
                });
                out.push(if chunk.len() > 2 {
                    TABLE[(n & 63) as usize] as char
                } else {
                    '='
                });
            }
            out
        };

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
        let input = core_pack_api::ActInput {
            args: postcard::to_allocvec(&put_args).expect("put args encode"),
            ..Default::default()
        }
        .encode();
        let call = CallId::of(&[b"put-settled-secret"]);
        let presented = gate
            .present_signing_key(call, at(2_000))
            .expect("owner key is on this machine");
        let answer = gate.call(
            crate::types::CallReq {
                call,
                verb: crate::core_body::part_b::secret::PUT,
                input,
                presented,
                for_whom: None,
                place: core_vault::log::log_place(),
            },
            at(2_000),
        );
        assert!(
            matches!(answer, crate::types::CallAnswer::Done { .. }),
            "secret.put succeeded: {answer:?}"
        );

        let swept = crate::tick::deposits::sweep(&mut gate).expect("deposit sweeps");
        assert_eq!(swept.kept, 1, "settled the committed put deposit");
        assert!(gate.keystore.pending_deposits().is_empty());
        drop(gate);

        // Reopen the Gate from disk with no new deposit.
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

        let b64 = encode_b64(SECRET_VAL);
        let b64_blob = format!("payload:{b64}");
        // Rehydrated prefixes classify base64 as TaintedLive immediately, both with custody and
        // even without passing custody (proving Gate::open itself populated in-memory prefixes).
        assert_eq!(
            reopened
                .keystore
                .classify_blob_taint(b64_blob.as_bytes(), &custody, None),
            core_secret::BlobTaint::TaintedLive,
        );
        assert_eq!(
            reopened
                .keystore
                .classify_blob_taint(b64_blob.as_bytes(), &[], None),
            core_secret::BlobTaint::TaintedLive,
        );
        assert_ne!(
            reopened.keystore.mask_known_values(&b64_blob),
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
