//! `open` on stores in memory and in folders (`tempfile`): the three starts, a machine that joins
//! later, a second open, a reopen, a compiled pack that is inert until installed, a rooting made
//! later. Named after step 3's VA ids (1.4) where they fit.

use super::*;
use crate::fold::{FoldOutcome, fold_run};

mod crypto_switch; // the encryption switch joined: the policy read at a seal, a seal parked, the inventory's question
mod switch_drill; // the switch's first test, steps 0 to 2, and the three verbs of a key record
mod switch_signatures; // the switch's piece 11: a policy act signed format 2, a receipt signed by the machine
mod close_drops; // the close names what it drops: a close of the window that drops a live capsule needs the call to name it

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

fn assert_same_folded(x: &Folded, y: &Folded) {
    assert_eq!(x.vault, y.vault);
    assert_eq!(x.people, y.people);
    assert_eq!(x.grant, y.grant);
    assert_eq!(x.machine, y.machine);
    assert_eq!(x.setting, y.setting);
    assert_eq!(x.secret, y.secret);
    assert_eq!(x.copies, y.copies);
    assert_eq!(x.rooted, y.rooted);
    assert_eq!(x.order(), y.order());
    assert_eq!(x.owners(), y.owners());
    assert_eq!(x.role_value(), y.role_value());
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

/// ST-1 at the Gate: a second open of the same folder while the first is open is refused, and
/// writes nothing. Since `open` asks Secret's `file_key_for_folder` (gate-g6-2), the refusal comes
/// before the Store's writer lock: this machine's keystore is held by the first open
/// (`secret.keystore_locked`), and another keystore does not keep the folder's file key
/// (`secret.file_key_unknown`). The Store's own lock (`store.writer_locked`) is its crate's test.
#[test]
fn st_1_a_second_open_of_the_same_folder_is_refused() {
    let dir = tempfile::tempdir().expect("a folder");
    let keys = tempfile::tempdir().expect("a folder");
    let folder = dir.path().join("vault");
    let ks = Keystore::open(keys.path()).expect("the keystore opens");
    let first = opened(Gate::open(args(StoreAt::Folder(folder.clone()), ks, Start::OwnersKey)));
    let seq = first.seq();
    let held = Keystore::open(keys.path()).err().map(|r| r.word);
    assert_eq!(held, Some(core_secret::words::KEYSTORE_LOCKED), "this machine's keystore is the first open's");
    let r = refused(Gate::open(args(StoreAt::Folder(folder.clone()), Keystore::in_memory(), Start::OwnersKey)));
    assert_eq!(r.word, core_secret::words::FILE_KEY_UNKNOWN, "{r}");
    assert_eq!(first.seq(), seq, "nothing was written");
    drop(first);
}

#[test]
fn va_9_a_vault_opened_again_folds_to_the_state_it_had_when_it_closed() {
    let dir = tempfile::tempdir().expect("a folder");
    let keys = tempfile::tempdir().expect("a folder");
    let folder = dir.path().join("vault");
    let (folded, verbs, machine, signer, seq, rows) = {
        let ks = Keystore::open(keys.path()).expect("the keystore opens");
        let gate = opened(Gate::open(args(StoreAt::Folder(folder.clone()), ks, Start::OwnersKey)));
        (gate.folded.clone(), gate.verbs.len(), gate.machine, signer_public(&gate), gate.seq(), tables_with_rows(&gate))
    };
    let ks = Keystore::open(keys.path()).expect("the keystore opens again");
    // The start is used only on an empty store.
    let again = opened(Gate::open(args(StoreAt::Folder(folder.clone()), ks, Start::NoRootYet)));
    println!("REOPEN seq before={seq} after={} acts={}", again.seq(), again.folded.order().len());
    assert_same_folded(&folded, &again.folded);
    assert_eq!(again.verbs.len(), verbs);
    assert_eq!(again.machine, machine, "this machine is the one the rooting gave a profile");
    assert_eq!(signer_public(&again), signer, "the owner's key is found again in the keystore");
    assert_eq!(tables_with_rows(&again), rows, "a plain open writes no row");
    assert_eq!(again.folded.store_seq, again.seq());
    let report = again.open_report().expect("the report");
    assert_eq!(report.core_row, CoreRow::Same);
    assert!(report.rooted && report.left_out.is_empty() && report.unreadable.is_empty());
    assert_eq!(report.made_with, Some(MadeWith::OwnersKey));
}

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
fn va_12_a_vault_of_start_c_rooted_later_stands_as_one_of_start_a() {
    let mut c = open(Start::NoRootYet);
    let first = first_person(&c);
    assert_eq!(refused(c.root(Start::NoRootYet, at(2_000))).word, words::START_ROOTS_NOTHING);
    assert_eq!(refused(c.root(Start::Joining, at(2_000))).word, words::START_ROOTS_NOTHING);
    let seq = c.seq();
    let receipt = c.root(Start::OwnersKey, at(2_000)).expect("the rooting lands");
    assert_eq!(c.seq(), seq + 1, "the rooting is one commit");
    assert_eq!((receipt.verb.clone(), receipt.actor, receipt.end), (VERB_ROOTING, Holder::person(first), ReceiptEnd::Applied));
    println!("ROOTING-RECEIPT changed={} acts={}", receipt.changed.len(), receipt.acts.len());
    let a = open(Start::OwnersKey);
    assert_eq!(standing(&c), standing(&a));
    assert_eq!(first_person(&c), first, "the rooting keeps the person the rows hold");
    assert_eq!(refused(c.root(Start::OwnersKey, at(2_001))).word, words::ALREADY_ROOTED);
    assert!(core_project::read_in_force(&c.store.snapshot(), core_project::moves::root_id(first)).is_some());
    // The rows of the one machine: the first commit's Grant rows stay beside the rooted ones
    // (Grant's `rewrite_rows` never deletes, NOTES-G4).
    println!("ROOTED-LATER-ROWS {:?}", tables_with_rows(&c));
}

#[test]
fn va_12_the_rooting_signs_one_batch_act_for_the_setting_rows_the_one_machine_holds() {
    let mut c = open(Start::NoRootYet);
    let key = crate::tables::keys::FEED_RETENTION_MS;
    let day = core_decls::setting::Value::Int(24 * 60 * 60 * 1000);
    let b = core_setting::set(&c.store.snapshot(), &c.tables.keys, &key, core_setting::SettingPlace::Vault, day.clone())
        .expect("a value at the vault");
    commit_rows(&mut c, b"setting", b, at(1_500));
    c.root(Start::OwnersKey, at(2_000)).expect("the rooting lands");
    let view = c.store.snapshot();
    let kinds: Vec<Name> = c.folded.order().iter().filter_map(|id| core_vault::log::act(&view, id)).map(|a| a.body.kind).collect();
    println!("ROOTING-ACTS {kinds:?}");
    assert_eq!(kinds.last(), Some(&core_setting::ACT_BATCH), "the Setting rows that travel, as one batch act");

    let read = core_setting::value_in_force(&view, &c.tables.keys, &key, &core_setting::ReadAt::vault()).expect("in force");
    assert_eq!(read.value, day);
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

/// The rooting goes through the commit door: its one receipt lists every act it appended, and the
/// first machine has, from it, a Grant to hold the whole vault and the residence of a full copy.
#[test]
fn the_rooting_lands_through_the_door_and_gives_the_first_machine_its_grant_and_its_level() {
    for start in [Start::OwnersKey, Start::HostedFor { account: Id::of(PURPOSE_FRESH, &[b"an account"]) }] {
        let gate = open(start);
        let view = gate.store.snapshot();
        let rooting = receipts(&gate).into_iter().map(|(_, r)| r).find(|r| r.verb == VERB_ROOTING).expect("the rooting's receipt");
        let acts: Vec<core_vault::ActId> = gate.folded.order().to_vec();
        assert_eq!(rooting.acts.len(), acts.len(), "the receipt lists the acts it appended");
        assert_eq!(rooting.acts.iter().copied().collect::<std::collections::BTreeSet<_>>(), acts.iter().copied().collect());
        let me = core_machine::MachineId(gate.machine);
        let holds: Vec<_> = gate.folded.grant.standing_of(&Holder::machine(gate.machine));
        assert!(
            holds.iter().any(|g| g.powers.contains(&core_machine::powers::HOLD) && g.reach == core_grant::Reach::Vault),
            "the first machine holds the vault: {holds:?}"
        );
        let level = core_setting::value_in_force(
            &view,
            &gate.tables.keys,
            &core_machine::KEY_RESIDENCE,
            &core_setting::ReadAt { machine: Some(me.0), ..core_setting::ReadAt::default() },
        )
        .expect("the residence in force");
        assert_eq!(level.value, core_machine::ResidenceLevel::FullCopy.value(), "the home is a full copy");
        // The first commit's Grant rows that the fold does not hold are gone: every Grant row is a view.
        for (_, row) in view.scan(&core_grant::rows::TABLE_GRANT, b"") {
            let row: core_grant::rows::GrantRow = row.read().expect("a Grant row reads");
            let id = match &row {
                core_grant::rows::GrantRow::Vault { grant, .. } => grant.id,
                core_grant::rows::GrantRow::OwnData { grant, .. } => grant.id,
            };
            assert!(gate.folded.grant.grant(&id).is_some() || gate.folded.grant.own_data_grant(&id).is_some(), "a Grant row of the fold");
        }
        println!("ROOTING-THROUGH-THE-DOOR acts={} changed={}", rooting.acts.len(), rooting.changed.len());
    }
}

/// A source of fresh bytes that a test can foresee: what `open` draws is the host's.
struct Foreseen;
impl FreshSource for Foreseen {
    fn draw(&self, usage: &[u8]) -> [u8; 32] {
        *Id::of(PURPOSE_FRESH, &[b"foreseen", usage]).as_bytes()
    }
}

#[test]
fn open_takes_what_open_args_lack_from_beside_it_and_a_struct_literal_still_builds() {
    // The builder with the extras: the source of fresh bytes, an agent as the first person, our
    // host's key handed in.
    let mut ks = Keystore::in_memory();
    let host = ks.generate();
    let host_pub = ks.public(&host).expect("the key just made");
    let account = Id::of(PURPOSE_FRESH, &[b"an account"]);
    let gate = OpenArgs::new(StoreAt::InMemory, ks, at(1_000))
        .start(Start::HostedFor { account })
        .first_person("Ada")
        .fresh(std::sync::Arc::new(Foreseen))
        .first_person_kind(PersonKind::Agent)
        .host_key(host)
        .open()
        .unwrap_or_else(|r| panic!("the vault opens: {r}"));
    let first = first_person(&gate);
    assert_eq!(first, PersonId(Id::of(PURPOSE_FIRST_PERSON, &[&Foreseen.draw(b"first person")])), "the first person's id is drawn from the host's source");
    assert_eq!(core_rows::store::read_storage_id(&gate.store.snapshot()), Some(Id::of(PURPOSE_STORAGE_ID, &[&Foreseen.draw(b"storage id")])));
    assert_eq!(core_people::person::read_person(&gate.store.snapshot(), &first).map(|p| p.kind), Some(PersonKind::Agent), "the first Owner may be an agent");
    assert_eq!(gate.folded.vault.root().map(|r| r.key), Some(host_pub), "start B roots on the host key handed in");
    // A recovery root the keystore already holds (start A).
    let mut ks = Keystore::in_memory();
    let (kit, second) = (ks.generate(), ks.generate());
    let (kit_pub, second_pub) = (ks.public(&kit).expect("the key just made"), ks.public(&second).expect("the key just made"));
    let gate = OpenArgs::new(StoreAt::InMemory, ks, at(1_000))
        .start(Start::OwnersKey)
        .recovery_root(RecoveryRoot::Held { root: kit, second })
        .open()
        .unwrap_or_else(|r| panic!("the vault opens: {r}"));
    assert_eq!(gate.folded.people.recovery_root_of(&first_person(&gate)), Some(kit_pub));
    // Card T24: the recovery root names both of its keys, and the second is a key somebody holds.
    assert_eq!(gate.folded.people.kit_anchor_of(&first_person(&gate)), Some(second_pub));
    // A key handed in that the keystore does not hold refuses the open.
    let stranger = Keystore::in_memory().generate();
    let r = refused(OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), at(1_000)).start(Start::OwnersKey).recovery_root(RecoveryRoot::Held { root: stranger, second: stranger }).open());
    assert_eq!(r.word, crate::words::NO_KEY_HERE);
    // The struct literal of the other builders still builds and opens.
    let literal = args(StoreAt::InMemory, Keystore::in_memory(), Start::NoRootYet);
    opened(Gate::open(literal));
}

#[test]
fn a_joining_copy_answers_a_pairing_with_its_own_key_and_a_vault_of_its_own_answers_none() {
    let mut a = open(Start::OwnersKey);
    let mut b = open(Start::Joining);
    let pin = core_vault::checkpoint::PairingPin {
        vault: a.folded.vault.vault().expect("rooted"),
        checkpoint: None,
        quorum: core_vault::checkpoint::QuorumPolicy::owner_roots([a.folded.vault.root().expect("a root").key]),
    };
    let challenge = core_base::fingerprint::file_hash(b"a challenge");
    let (link, batch) = core_machine::pairing::show_link(
        &a.store.snapshot(),
        &a.folded.machine,
        MachineId(a.machine),
        challenge,
        pin,
        core_grant::Reach::Vault,
        None,
        None,
        Moment(1_001),
        vault_place(),
    )
    .expect("a link");
    commit_rows(&mut a, b"link", batch, at(1_001));
    let offer = link.offer();
    let seq = b.seq();
    let answer = b.answer_pairing(&offer, at(1_002)).expect("the joining copy answers");
    assert_eq!(b.seq(), seq + 1, "one commit");
    assert_eq!(MachineId(b.machine), MachineId::of_key(&answer.key), "this machine is named by its own key from now on");
    let view = b.store.snapshot();
    assert_eq!(core_vault::log::identity(&view).map(|i| i.vault), Some(offer.pin.vault), "the vault's id from the pin");
    let local = read_local(&view).expect("the local row");
    assert_eq!((local.made_with, local.machine, local.pairing.as_ref()), (MadeWith::Joining, Some(b.machine), Some(&offer)));
    assert_eq!(refused(b.root(Start::OwnersKey, at(1_003))).word, words::ALREADY_ROOTED);
    // Answered again (the first answer lost on its way): the same key, the same machine.
    let again = b.answer_pairing(&offer, at(1_003)).expect("answered again");
    assert_eq!(again.key, answer.key);
    // A host that runs on a phone says so, and the class is in the answer this machine signs, under the same key.
    let phone = b.answer_pairing_as(&offer, core_machine::DeviceClass::Phone, at(1_003)).expect("answered as a phone");
    assert_eq!((answer.device, phone.device, phone.key), (core_machine::DeviceClass::Computer, core_machine::DeviceClass::Phone, answer.key));
    assert_ne!(phone.possession, answer.possession, "the class is inside the signed statement");
    // A vault of its own answers no pairing.
    assert_eq!(refused(a.answer_pairing(&offer, at(1_004))).word, words::NOT_A_JOINING_COPY);
    assert_eq!(refused(open(Start::NoRootYet).answer_pairing(&offer, at(1_004))).word, words::NOT_A_JOINING_COPY);
}

/// RN-9 at open: a try a worker of an earlier boot of this machine held, with no end, is handled
/// as a lease that is over, in a commit of its own with a receipt.
#[test]
fn rn_9_a_later_open_lapses_the_tries_an_earlier_boot_held() {
    let dir = tempfile::tempdir().expect("a folder");
    let keys = tempfile::tempdir().expect("a folder");
    let folder = dir.path().join("vault");
    let boot = {
        let ks = Keystore::open(keys.path()).expect("the keystore opens");
        let mut gate = opened(Gate::open(args(StoreAt::Folder(folder.clone()), ks, Start::NoRootYet)));
        let here = run_here(&gate, at(1_100));
        let new = core_run::NewWork {
            work: core_run::WorkId::of(&[b"a piece of work"]),
            kind: core_run::WorkKind::new(Name::new("gate.trial_work")),
            place: vault_place(),
            paid: false,
            named: [MachineId(gate.machine)].into_iter().collect(),
            root: None,
            started_under: core_run::StartedUnder { act: Id::of(PURPOSE_FRESH, &[b"an act"]), grant: None },
            parent: None,
        };
        let (try_id, b) = core_run::enqueue(&gate.store.snapshot(), &here, new, 60_000).expect("the work is queued");
        commit_rows(&mut gate, b"enqueue", b, at(1_100));
        let worker = core_run::Holder::worker(MachineId(gate.machine), Id::of(PURPOSE_FRESH, &[b"a worker"]), gate.boot);
        let b = core_run::claim(&gate.store.snapshot(), &here, try_id, worker, 60_000, None).expect("the try is claimed");
        commit_rows(&mut gate, b"claim", b, at(1_101));
        assert_eq!(core_run::after_restart(&gate.store.snapshot(), &here, Id::of(PURPOSE_FRESH, &[b"another boot"])).len(), 1);
        gate.boot
    };
    let ks = Keystore::open(keys.path()).expect("the keystore opens again");
    let again = opened(Gate::open(args(StoreAt::Folder(folder.clone()), ks, Start::NoRootYet)));
    assert_ne!(again.boot, boot, "a new boot");
    let left = core_run::after_restart(&again.store.snapshot(), &run_here(&again, at(1_200)), again.boot);
    assert!(left.is_empty(), "no try of an earlier boot is left open: {}", left.len());
    assert!(receipts(&again).iter().any(|(_, r)| r.verb == VERB_AFTER_RESTART), "the lapse has its receipt");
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
        gate.folded = after;
        gate.folded.store_seq = done.committed.seq;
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

/// The rooting of start B seals the root project with our host's key for the first Owner, so the root project
/// is in force from the first commit. Our host's key seals for the first Owner only while its word counts for
/// owning (People's one answer of whom a key proves, card T23): once the Owner has enrolled his first key, a seal
/// signed with our host's key is refused `project.key_not_signers`.
#[test]
fn start_b_cannot_seal_its_root_project_with_our_hosts_key_under_projects_rule() {
    let mut gate = open(Start::HostedFor { account: Id::of(PURPOSE_FRESH, &[b"the sign-up"]) });
    let host = gate.signing_key.expect("our host's key, which rooted the vault");
    let first = first_person(&gate);
    let seal_by_our_host = |gate: &Gate| {
        let read = gate.read_state(at(3_000));
        let view = &read.snapshot;
        let root = core_project::read::root_project(view).expect("the root project's row");
        assert!(core_project::read::read_in_force(view, root).is_some(), "the root project is in force");
        let handed = core_project::Handed::new(&read.folded.people, read.folded.owners().iter().copied(), true)
            .with_rooting(read.folded.rooting(), read.folded.people.first_admission());
        let body = core_project::moves::draft_seal(view, root, Moment(3_000), &handed).expect("a seal is drafted");
        let signed = core_project::SignedRevision::sign(body, first, &gate.keystore, &host).expect("our host's key signs");
        core_project::moves::seal(view, &signed, &handed).map(|_| ())
    };
    assert_eq!(gate.folded.vault.rooted_by(), Some(RootedBy::OurHost));
    seal_by_our_host(&gate).expect("while our host's word counts for owning, its key seals for the first Owner");
    the_owners_first_key(&mut gate);
    let refusal = seal_by_our_host(&gate).expect_err("after the Owner's first key, Project refuses our host's seal");
    assert_eq!(refusal.word, core_project::words::KEY_NOT_SIGNERS, "{refusal}");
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

/// Start B, sentence 1: the signed-in Owner admits a person and gives them a role. Our host's
/// acts count as the first person's (Grant's `person_signing`, ARCH-0095 3: "On a hosted vault
/// with no owner key the managed node's word is the owner's for every act except making a proof").
#[test]
fn start_b_the_signed_in_owner_admits_a_person_and_gives_a_role_by_acts_our_host_signs() {
    let mut gate = open(Start::HostedFor { account: Id::of(PURPOSE_FRESH, &[b"the sign-up"]) });
    let p2 = PersonId::of(&[b"start b", b"second"]);
    let acts = sign_chain(
        &gate,
        vec![(None, KIND_PERSON_ADMITTED, admission(p2)), (None, core_grant::fold::act_kinds::GIVE, give_role(Holder::person(p2), roles::MEMBER))],
        at(2_000),
    );
    commit_signed(&mut gate, b"role", acts.clone(), Batch::new(), at(2_000)).expect("both acts count");
    let view = gate.store.snapshot();
    for act in &acts {
        assert_eq!(core_vault::log::verdict(&view, &act.id()), Some(core_vault::log::Verdict::Counted));
    }
    assert!(gate.folded.people.is_in(&p2));
    let held = gate.folded.grant.standing_of(&Holder::person(p2));
    assert!(held.iter().any(|g| g.role == Some(roles::MEMBER)), "the Member role is given: {held:?}");
    let giver = core_grant::person_signing(&gate.folded.grant, &gate.folded.people, &gate.folded.rooting(), &acts[1].body.signer);
    assert_eq!(giver.ok(), Some(first_person(&gate)), "our host's act is the first person's");
}

/// The Owner of a hosted vault enrols his first key, made on a device of his own: our host enrols it, and the
/// key binds itself and sets the recovery root, in one commit. Gives the device's keystore and the key.
fn the_owners_first_key(gate: &mut Gate) -> (Keystore, KeyHandle) {
    let first = first_person(gate);
    let vault = gate.folded.vault.vault();
    let mut device = Keystore::in_memory();
    let (dh, rh) = (device.generate(), device.generate());
    let (dk, rk) = (device.public(&dh).expect("made"), device.public(&rh).expect("made"));
    use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
    let poss = |h: &KeyHandle, k, class| device.sign(h, PURPOSE_KEY_POSSESSION, &possession_message(vault, first, k, class)).expect("signs");
    let f = core_people::start::first_owner_key_hosted(
        &gate.folded.people,
        first,
        dk,
        poss(&dh, dk, KeyClass::Device),
        rk,
        poss(&rh, rk, KeyClass::RecoveryRoot),
    )
    .expect("People drafts the first owner key");
    let acts = sign_chain(
        gate,
        vec![
            (None, f.enrol.kind, f.enrol.payload),
            (Some((&device, dh)), f.bind.kind, f.bind.payload),
            (Some((&device, dh)), f.recovery_root.kind, f.recovery_root.payload),
        ],
        at(2_000),
    );
    commit_signed(gate, b"first key", acts, Batch::new(), at(2_000)).expect("the first owner key lands");
    (device, dh)
}

/// Start B, sentence 3: the Owner enrols his first key (our host enrols it; the key binds itself
/// and sets the recovery root, in one commit: People's `first_owner_key_hosted`). After it, our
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

/// GA-10b: a copy opened with `Start::Joining` has NOT joined: it holds its storage id only, until
/// its pairing is answered and it has taken the vault's log in; so it says at that open and at
/// every open after (the sentence of the walk's `ga_10_a_joining_copy_says_it_has_not_joined`).
#[test]
fn ga_10_b_a_copy_opened_to_join_has_not_joined_until_it_has_taken_the_log_in() {
    let dir = tempfile::tempdir().expect("a folder");
    let keys = tempfile::tempdir().expect("a folder");
    let folder = dir.path().join("vault");
    {
        let ks = Keystore::open(keys.path()).expect("the keystore opens");
        let gate = opened(Gate::open(args(StoreAt::Folder(folder.clone()), ks, Start::Joining)));
        assert!(!gate.copy.joined, "not joined at its first open");
        assert!(!gate.open_report().expect("the report").joined);
    }
    let ks = Keystore::open(keys.path()).expect("the keystore opens again");
    let again = opened(Gate::open(args(StoreAt::Folder(folder), ks, Start::NoRootYet)));
    assert!(core_vault::log::identity(&again.store.snapshot()).is_none(), "no log was taken in");
    assert!(!again.copy.joined, "still not joined when opened again");
    // A vault made here is joined at once.
    assert!(open(Start::NoRootYet).copy.joined);
}

/// Card T26, "a machine has two names": the signing key a machine makes before its first commit is the key the
/// rooting gives its profile, so the machine's name after a rooting is the name of the key it held from the start.
#[test]
fn t26_the_rooting_names_the_machine_by_the_signing_key_made_before_the_first_commit() {
    let mut gate = open(Start::NoRootYet);
    let made = super::read_machine_key(&gate.store.snapshot()).expect("the first commit keeps the machine's key");
    assert!(gate.keystore.holds(&core_secret::KeyHandle(made.id())), "the keystore holds it");
    gate.root(Start::OwnersKey, at(50)).expect("the vault is rooted");
    assert_eq!(gate.machine, core_machine::MachineId::of_key(&made).0, "the rooting made no second key for this machine");
    assert_eq!(gate.folded.machine.record(&core_machine::MachineId(gate.machine)).map(|r| r.key), Some(made));
}

/// Card T26: where the rooting makes this machine's signing key itself (the store names none, or names one the
/// keystore here does not hold), it writes the key's row in its own commit. Opened again, the row names the key
/// of this machine's profile and the keystore holds it.
#[test]
fn t26_a_rooting_that_makes_the_machines_key_writes_its_row_and_a_reopen_reads_it() {
    for names_a_key_not_held in [false, true] {
        let (dir, keys) = (tempfile::tempdir().expect("a folder"), tempfile::tempdir().expect("a folder"));
        let folder = dir.path().join("vault");
        let machine = {
            let ks = Keystore::open(keys.path()).expect("the keystore opens");
            let mut gate = opened(Gate::open(args(StoreAt::Folder(folder.clone()), ks, Start::NoRootYet)));
            let view = gate.store.snapshot();
            let row = super::machine_key_row();
            let held = view.get(&row).expect("the first commit's row");
            let lost = if names_a_key_not_held {
                let mut other = Keystore::in_memory();
                let key = other.generate();
                super::machine_key_batch(&view, &other.public(&key).expect("its public half"))
            } else {
                Batch::new().expect(row.clone(), Expected::Version(held.version())).delete(row)
            };
            commit_rows(&mut gate, b"the machine's key is lost", lost, at(1_100));
            gate.root(Start::OwnersKey, at(1_200)).expect("the vault is rooted");
            gate.machine
        };
        let ks = Keystore::open(keys.path()).expect("the keystore opens again");
        let again = opened(Gate::open(args(StoreAt::Folder(folder), ks, Start::NoRootYet)));
        let key = super::read_machine_key(&again.store.snapshot()).expect("the rooting wrote the row of the key it made");
        assert_eq!(MachineId::of_key(&key).0, machine, "the row names the key of the machine's profile (a key not held before: {names_a_key_not_held})");
        assert_eq!(again.machine, machine);
        assert!(again.keystore.holds(&KeyHandle(key.id())), "and the keystore holds it");
        assert_eq!(again.folded.machine.record(&MachineId(machine)).map(|r| r.key), Some(key));
    }
}

/// A vault in a folder whose Setting `key` was set to false at the vault, closed and opened again.
fn opened_again_with_the_setting_off(key: &Name) -> (Gate, [tempfile::TempDir; 2]) {
    let (dir, keys) = (tempfile::tempdir().expect("a folder"), tempfile::tempdir().expect("a folder"));
    let folder = dir.path().join("vault");
    {
        let ks = Keystore::open(keys.path()).expect("the keystore opens");
        let mut gate = opened(Gate::open(args(StoreAt::Folder(folder.clone()), ks, Start::NoRootYet)));
        assert!(gate.writer.handle.relaxed().is_none(), "every constraint is in force by default");
        let off = core_setting::set(&gate.store.snapshot(), &gate.tables.keys, key, core_setting::SettingPlace::Vault, core_decls::setting::Value::Bool(false)).expect("a set");
        commit_rows(&mut gate, b"a constraint of the store off", off, at(1_100));
    }
    let ks = Keystore::open(keys.path()).expect("the keystore opens again");
    (opened(Gate::open(args(StoreAt::Folder(folder), ks, Start::NoRootYet))), [dir, keys])
}

/// The Store's Settings at `open`: the risky Setting that refuses a stale change, set off and the vault opened
/// again, is handed to the Store by the open itself. The Store answers as set: it names the one constraint as
/// relaxed, and a change whose expectation does not hold lands.
#[test]
fn a_store_opened_again_with_refuse_a_stale_change_off_takes_a_change_whose_expectation_does_not_hold() {
    let key = core_store::KEY_REFUSE_A_STALE_CHANGE;
    let (mut again, _folders) = opened_again_with_the_setting_off(&key);
    assert_eq!(again.writer.handle.relaxed().keys(), vec![key], "handed at open, before any commit of this open");
    let local = read_local(&again.store.snapshot()).expect("the local row");
    let stale = Batch::new().expect(local_key(), Expected::Absent).put(Draft::of(local_key(), crate::kinds::KIND_LOCAL, vault_place(), &local));
    commit_rows(&mut again, b"an expectation that does not hold", stale, at(1_300));
}

/// The Store's Settings at `open`: the risky Setting that refuses a marker's token used twice, set off and the
/// vault opened again, is handed to the Store by the open itself, and the Store names that one constraint relaxed.
#[test]
fn a_store_opened_again_with_refuse_a_token_used_twice_off_holds_that_constraint_relaxed() {
    let key = core_store::KEY_REFUSE_A_TOKEN_USED_TWICE;
    let (again, _folders) = opened_again_with_the_setting_off(&key);
    let relaxed = again.writer.handle.relaxed();
    assert_eq!(relaxed.keys(), vec![key], "handed at open, before any commit of this open");
    assert!(relaxed.token_used_twice && !relaxed.stale_change && !relaxed.second_reader);
}

/// The fold's line BGF-4 (card T26), "one signing key names the machine": a vault with no root, opened again,
/// names its one machine by the key it made before its first commit, in the Gate and in the folded state alike,
/// and the rooting gives that same name its profile.
#[test]
fn t26_a_vault_with_no_root_opened_again_names_its_one_machine_by_its_signing_key_before_a_rooting_and_after() {
    let (dir, keys) = (tempfile::tempdir().expect("a folder"), tempfile::tempdir().expect("a folder"));
    let folder = dir.path().join("vault");
    let made = {
        let ks = Keystore::open(keys.path()).expect("the keystore opens");
        opened(Gate::open(args(StoreAt::Folder(folder.clone()), ks, Start::NoRootYet))).machine
    };
    let ks = Keystore::open(keys.path()).expect("the keystore opens again");
    let mut again = opened(Gate::open(args(StoreAt::Folder(folder), ks, Start::NoRootYet)));
    let key = super::read_machine_key(&again.store.snapshot()).expect("the machine's signing key");
    let name = MachineId::of_key(&key);
    assert_eq!((made, again.machine), (name.0, name.0), "the Gate's own name is the key's, at the first open and at the next");
    assert_ne!(name.0, again.copy.storage, "the storage id names the copy, not the machine");
    assert_eq!(again.folded.machine.the_one_machine(), Some(name), "the fold at open names the one machine by the key");
    assert_eq!(again.folded.machine.home(), Some(name), "and it is the home");
    again.root(Start::OwnersKey, at(2_000)).expect("the vault is rooted");
    assert_eq!(again.machine, name.0, "the rooting gives the same name its profile");
    assert_eq!(again.folded.machine.record(&name).map(|r| r.key), Some(key));
}

/// Card T23, join line D13: an owning act outside Grant asks a proof at owner grade. While a hosted vault has held
/// no owner key the first Owner's sign-in is that proof; once the Owner holds a key, the same sign-in asks the
/// vault's end and is refused with People's word that names the owner key, before any wait.
#[test]
fn an_owner_signed_in_asks_the_vaults_end_only_while_the_vault_has_held_no_owner_key() {
    use crate::core_body::part_b::vault::DELETE;
    let ask = |gate: &mut Gate, t: Times| {
        let call = CallId::of(&[b"the vault's end, asked by a sign-in"]);
        let presented = gate.vouch_for_sign_in(&gate.challenge_for(call, t), first_person(gate), Id::of(PURPOSE_FRESH, &[b"the sign-up"])).expect("our host vouches on a hosted vault");
        gate.call(crate::types::CallReq { call, verb: DELETE, input: core_pack_api::ActInput::default().encode(), presented, for_whom: None, place: core_vault::log::log_place() }, t)
    };
    let not_owner_grade = |answer: &crate::types::CallAnswer| matches!(answer, crate::types::CallAnswer::Refused { refusal, .. } if refusal.word == core_people::words::NOT_OWNER_GRADE);
    let mut before = open(Start::HostedFor { account: Id::of(PURPOSE_FRESH, &[b"the sign-up"]) });
    let asked = ask(&mut before, at(2_000));
    assert!(!not_owner_grade(&asked), "with no owner key the sign-in is the Owner's own proof: {asked:?}");
    let mut gate = open(Start::HostedFor { account: Id::of(PURPOSE_FRESH, &[b"the sign-up"]) });
    the_owners_first_key(&mut gate);
    let asked = ask(&mut gate, at(3_000));
    assert!(not_owner_grade(&asked), "once the Owner holds a key, his sign-in asks no end of the vault: {asked:?}");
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

/// The second reading's fold test of card T23. The fold takes the rooting's own acts out of the check that asks
/// for the key: the acts of the root's key with no batch of Setting's by that key among their ancestors. That
/// rests on every later act of the key having the batch among its ancestors. Here our host's key signs, after the
/// rooting, a change of a risky Setting whose parents are from BEFORE the rooting's batch (the vault's first act
/// alone), with the signer's next number: it counts for nothing, by Vault's own word, so no act can name its
/// way back into the rooting.
#[test]
fn a_host_key_act_that_names_parents_from_before_the_rootings_batch_counts_for_nothing() {
    use core_setting::{SettingActPayload, SettingPlace, SlotId, SlotWrite};
    use crate::tables::keys::RECOVERY_WAIT_MS;
    let mut gate = open(Start::HostedFor { account: Id::of(PURPOSE_FRESH, &[b"the sign-up"]) });
    let view = gate.store.snapshot();
    let key = gate.signing_key.expect("our host's key");
    let signer = gate.keystore.public(&key).expect("held");
    let first_act = gate.folded.vault.first().expect("a rooted vault");
    let seen_before = gate.folded.setting.heads(&SlotId { key: RECOVERY_WAIT_MS, place: SettingPlace::Vault });
    let payload = SettingActPayload { writes: vec![SlotWrite::set(RECOVERY_WAIT_MS, SettingPlace::Vault, &core_decls::setting::Value::Int(0), seen_before.clone())] }.encode();
    let seq = core_vault::log::signer_seq(&view, &signer).expect("the rooting's signer").last + 1;
    let body = ActBody { vault: Some(core_vault::log::identity(&view).expect("a rooted vault").vault), kind: core_setting::ACT_SET, payload, signer, seq, parents: vec![first_act], at: at(1_500).authority, actor: None };
    let act = SignedAct::sign(body, &gate.keystore, &key).expect("the keystore signs");
    let refusal = refused(commit_signed(&mut gate, b"risky, from before the batch", vec![act], Batch::new(), at(1_500)));
    assert_eq!(refusal.word, core_vault::words::SEQUENCE_OFF_CHAIN, "{refusal}");
    assert_eq!(gate.folded.setting.heads(&SlotId { key: RECOVERY_WAIT_MS, place: SettingPlace::Vault }), seen_before, "the risky Setting is as it was");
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

/// A hosted vault with Mia in it: invited by a link that asks for an account, accepted on our host's vouch (she
/// holds no key), and given the power to set a Setting by the Owner (a give our host's key signs for him).
fn hosted_with_a_member_by_account() -> (Gate, PersonId) {
    use crate::core_body::part_b::people::{ACCEPT_INVITE, AcceptArgs, AcceptWith, INVITE, InviteArgs, Invited};
    use crate::types::{CallAnswer, CallReq};
    let mut gate = open(Start::HostedFor { account: Id::of(PURPOSE_FRESH, &[b"the sign-up"]) });
    let place = core_vault::log::log_place();
    let frame = |args: Vec<u8>| core_pack_api::ActInput { args, ..Default::default() }.encode();
    let call = CallId::of(&[b"the Owner invites her"]);
    let presented = gate.vouch_for_sign_in(&gate.challenge_for(call, at(1_100)), first_person(&gate), Id::of(PURPOSE_FRESH, &[b"the sign-up"])).expect("our host vouches for the Owner's sign-in");
    let invite = InviteArgs { kind: PersonKind::Human, label: "Mia".into(), lasts: 86_400_000, by_link: true, asks_account: true };
    let answer = gate.call(CallReq { call, verb: INVITE, input: frame(postcard::to_allocvec(&invite).expect("encodes")), presented, for_whom: None, place }, at(1_100));
    let CallAnswer::Done { output, .. } = answer else { panic!("the invite: {answer:?}") };
    let handed: crate::call::HandedValue = postcard::from_bytes(&output).expect("the link");
    let invited: Invited = postcard::from_bytes(&handed.answer).expect("the invitation");
    let secret: [u8; 32] = handed.value.as_slice().try_into().expect("a link's secret");
    let (call, account) = (CallId::of(&[b"she accepts, signed in"]), Id::of(PURPOSE_FRESH, &[b"her account at our host"]));
    let presented = gate.vouch_for_invitee_sign_in(&gate.challenge_for(call, at(1_200)), &invited.invitation, invited.person, account).expect("our host vouches");
    let accept = AcceptArgs { invitation: invited.invitation, secret, with: AcceptWith::Account { subject: account } };
    let answer = gate.call(CallReq { call, verb: ACCEPT_INVITE, input: frame(postcard::to_allocvec(&accept).expect("encodes")), presented, for_whom: None, place }, at(1_200));
    assert!(matches!(answer, CallAnswer::Done { .. }), "the accept: {answer:?}");
    let give = core_grant::fold::Give::new(Holder::person(invited.person), None, [core_setting::ACT_SET].into_iter().collect(), core_grant::Reach::Vault, core_grant::GrantKind::Ordinary);
    let acts = sign_chain(&gate, vec![(None, core_grant::act_kinds::GIVE, core_grant::fold::payload(&give))], at(1_300));
    commit_signed(&mut gate, b"she may set a Setting", acts, Batch::new(), at(1_300)).expect("the Owner's give");
    (gate, invited.person)
}

/// Card T23, "a member put out is nobody from the put-out's moment on", in both orders of arrival, at the Gate's
/// fold on a hosted start. Two acts of ONE moment (each names the same heads, neither the other): an act this
/// machine's key signs for Mia, who signed in (a normal Setting, under the power the Owner gave her), and the
/// Owner's put-out of her. Whichever arrives first, the answer is one: she is out, and her act counts for nothing.
#[test]
fn a_put_out_and_an_act_made_for_the_member_at_one_moment_give_one_answer_in_both_orders_of_arrival() {
    use crate::tables::keys::KEEP_WHAT_WAS_SENT;
    use core_decls::setting::Value;
    use core_setting::{SettingActPayload, SettingPlace, SlotId, SlotRead, SlotWrite};
    let slot = SlotId { key: KEEP_WHAT_WAS_SENT, place: SettingPlace::Vault };
    let ends_after = |arrives: &[usize]| {
        let (mut gate, mia) = hosted_with_a_member_by_account();
        let view = gate.store.snapshot();
        let vault = core_vault::log::identity(&view).expect("a rooted vault").vault;
        let mut heads = core_vault::log::heads(&view);
        heads.sort();
        let next = |key: &core_secret::PublicKey| core_vault::log::signer_seq(&view, key).map_or(0, |s| s.last) + 1;
        let (host, machine_key) = (gate.signing_key.expect("our host's key"), read_machine_key(&view).expect("this machine's key"));
        let host_key = gate.keystore.public(&host).expect("held");
        assert_ne!(host_key, machine_key, "the machine signs for a person who signed in with a key of its own");
        let set = SettingActPayload { writes: vec![SlotWrite::set(KEEP_WHAT_WAS_SENT, SettingPlace::Vault, &Value::Bool(true), gate.folded.setting.heads(&slot))] }.encode();
        let hers = ActBody { vault: Some(vault), kind: core_setting::ACT_SET, payload: set, signer: machine_key, seq: next(&machine_key), parents: heads.clone(), at: Moment(1_400), actor: Some(mia.0) };
        let put_out = postcard::to_allocvec(&core_people::acts::PutOut { person: mia, how: core_people::acts::PutOutHow::Remove }).expect("encodes");
        let owners = ActBody { vault: Some(vault), kind: core_people::acts::KIND_PERSON_PUT_OUT, payload: put_out, signer: host_key, seq: next(&host_key), parents: heads, at: Moment(1_400), actor: None };
        let acts = [
            SignedAct::sign(hers, &gate.keystore, &KeyHandle(machine_key.id())).expect("this machine signs for her"),
            SignedAct::sign(owners, &gate.keystore, &host).expect("our host signs the Owner's put-out"),
        ];
        drop(view);
        let landed: Vec<Option<Name>> = arrives.iter().zip([b"arrives first".as_slice(), b"arrives second"]).map(|(n, what)| commit_signed(&mut gate, what, vec![acts[*n].clone()], Batch::new(), at(1_500)).err().map(|refusal| refusal.word)).collect();
        assert!(landed.iter().all(Option::is_none), "each act is taken into the log as it arrives ({arrives:?}): {landed:?}");
        (gate.folded.people.is_in(&mia), gate.folded.setting.read(&slot, &gate.tables.keys, &SlotRead::NoRow).map(|(read, _)| read))
    };
    // Her act alone counts: she is in, and the Setting reads as she set it.
    assert_eq!(ends_after(&[0]), (true, Some(SlotRead::Value(Value::Bool(true)))), "with no put-out her act counts");
    let (her_act_first, the_put_out_first) = (ends_after(&[0, 1]), ends_after(&[1, 0]));
    assert_eq!(her_act_first, the_put_out_first, "one answer in both orders of arrival");
    assert!(!her_act_first.0, "she is out");
    assert_ne!(her_act_first.1, Some(SlotRead::Value(Value::Bool(true))), "her act of the put-out's moment counts for nothing");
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
