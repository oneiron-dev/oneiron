//! The Owner reads and writes what another member holds, and no read or write of anyone leaves a
//! `memory.owner_access` record, nor a receipt line that names one (row
//! `owner-reads-write-no-access-record`). Through the real Gate, the case measured on the house
//! vault: a member holds 25 tasks and other entities beside them, and the Owner lists the tasks
//! again and again. A list walks the whole entity table, so before the row each call left one
//! record, and one line of its receipt, for EVERY entity another person holds.
//!
//! The pack `tasks` here is a stand-in, for no crate of the core names a pack: its kind is read by
//! its holders, and its `tasks.list` reads as the tasks pack's own walk does (`Rows::walk`), by
//! Memory's filtered read of the entity table at the act's place.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::{Give, GrantKind, Holder, Reach, powers, roles};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::commit::{ReceiptLine, commit_at};
use core_gate::core_body::part_a::memory::{
    ARCHIVE, DELETE, EDIT_DOCUMENT, EditDocumentInput, KindSelection, OWNER_ACCESS, PUT_ENTITY,
    PutEntityInput, READ_BY_KIND, READ_DOCUMENT, READ_ROW, RESTORE, SeenRow,
};
use core_gate::core_body::part_b::grant::{GIVE, RoleArgs};
use core_gate::core_body::part_b::people::{INVITE, InviteArgs, Invited};
use core_gate::core_body::part_b::replica::EXPORT;
use core_gate::kinds::{TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE};
use core_gate::open::{OpenArgs, Start, StoreAt, plan_of, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Origin, Ports, ReceiptEnd, Times};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome,
    HookPoint, Pin, PlaceFrom, VerbDecl, Version,
};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::memory::{
    EntityBody, EntityId, Filter, Holders, OwnerAccess, OwnerAct, Source, TABLE_ENTITY,
    TABLE_OWNER_ACCESS,
};
use core_rows::scope::{Moment, Place};
use core_rows::store::{DocumentForm, KindDecl, ReaderRule, RowKey, Shape, View};
use core_secret::{KeyHandle, Keystore};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::sync::Arc;

const TASK: Name = Name::new("tasks.task");
const TASKS_LIST: Name = Name::new("tasks.list");
const PAGE: Name = Name::new("diary.page");
/// The tasks the member holds, as measured, and the entities of another pack she holds beside them.
const TASKS_HELD: usize = 25;
const PAGES_HELD: usize = 7;

/// Entities by their key, each with its label.
type Labelled = BTreeMap<RowKey, String>;

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn home() -> Place {
    let purpose = Purpose::new("test.owner_reads_no_access_record");
    Place::whole_world(Id::of(purpose, &[b"home"]))
}

/// A pack with one kind of entity that only its holders read, as a private note is.
fn declared(pack: Name, kind: Name, verbs: Vec<VerbDecl>) -> Declaration {
    let document = Some(DocumentForm::Text);
    let held = KindDecl::new(kind, TABLE_ENTITY, Shape::Entity { document });
    let mut d = Declaration::new(pack, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![held.read_by(ReaderRule::Holders)];
    d.verbs = verbs;
    d.grant_asked.powers.insert(powers::READ);
    d
}

fn packs() -> [Declaration; 2] {
    let form = Name::new("tasks.form");
    let list = VerbDecl::read(TASKS_LIST, form.clone(), form);
    [
        declared(Name::new("tasks"), TASK, vec![list]),
        declared(Name::new("diary"), PAGE, Vec::new()),
    ]
}

/// The body of a stand-in pack. The one verb of the two is `tasks.list`.
struct StandIn(Pin);

impl CompiledBody for StandIn {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        _: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        assert_eq!(*name, TASKS_LIST, "the stand-ins have one verb");
        let filter = Filter {
            kinds: vec![TASK],
            inside: Some(cx.place),
            ..Filter::default()
        };
        let tasks = core.memory().read_rows(view, &TABLE_ENTITY, &filter, 0);
        let listed = labelled(tasks.into_iter().map(|seen| SeenRow {
            key: seen.key,
            row: seen.row,
        }));
        Ok(Answer {
            output: postcard::to_allocvec(&listed).expect("the list encodes"),
            ..Answer::default()
        })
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

/// The rows by their key, each with its label. A row given twice fails: the map would hide it.
fn labelled(rows: impl IntoIterator<Item = SeenRow>) -> Labelled {
    let mut listed = Labelled::new();
    for seen in rows {
        let body: EntityBody = seen.row.read().expect("an entity's body reads");
        let twice = listed.insert(seen.key, body.label);
        assert_eq!(twice, None, "a row is given twice");
    }
    listed
}

/// A member let in with the member's role at home and the power to list the tasks.
struct Member {
    person: PersonId,
    device: Keystore,
    key: KeyHandle,
}

impl Member {
    fn proves(&self, gate: &Gate, call: CallId, times: Times) -> Presented {
        let message = gate.challenge_for(call, times).message();
        let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
        let signature = self.device.sign(&self.key, purpose, &message);
        Presented::Key {
            key: self.device.public(&self.key).expect("the device's key"),
            signature: signature.expect("the device signs"),
        }
    }
}

/// What the store holds of the Owner's access log: its records, and the receipt lines that name
/// one, of those that stay on this machine and of those that travel.
#[derive(Debug, PartialEq, Eq)]
struct Logged {
    records: usize,
    lines_here: usize,
    lines: usize,
}

const NOTHING_LOGGED: Logged = Logged {
    records: 0,
    lines_here: 0,
    lines: 0,
};

struct Vault {
    gate: Gate,
    clock: u64,
}

impl Vault {
    /// A rooted vault with both packs installed.
    fn open() -> Vault {
        let body =
            |d: &Declaration| -> Arc<dyn CompiledBody + Send + Sync> { Arc::new(StandIn(d.pin())) };
        let gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: packs().to_vec(),
            bodies: packs().iter().map(body).collect(),
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".into(),
            times: at(1_000),
        });
        let mut vault = Vault {
            gate: gate.expect("the vault opens"),
            clock: 1_000,
        };
        for pack in packs() {
            let installed = vault.call(
                None,
                &core_pack::verbs::INSTALL,
                pack.encode(),
                vault_place(),
            );
            assert!(
                matches!(installed, CallAnswer::Done { .. }),
                "{installed:?}"
            );
        }
        let ticked = vault.later();
        let report = vault.gate.tick(ticked, TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        vault
    }

    /// The next moment, later than every one before.
    fn later(&mut self) -> Times {
        self.clock += 10;
        at(self.clock)
    }

    /// An act of `who` (`None`: the Owner) at `place`.
    fn call(
        &mut self,
        who: Option<&Member>,
        verb: &Name,
        args: Vec<u8>,
        place: Place,
    ) -> CallAnswer {
        let times = self.later();
        let call = CallId::of(&[verb.as_str().as_bytes(), &self.clock.to_le_bytes()]);
        let owners = self.gate.present_signing_key(call, times);
        let presented = match who {
            Some(member) => member.proves(&self.gate, call, times),
            None => owners.expect("this machine keeps the Owner's key"),
        };
        let declared = &self.gate.tables.verbs.get(verb).expect("a verb").decl;
        let input = ActInput {
            place: (declared.place == PlaceFrom::Input).then_some(place),
            args,
            ..ActInput::default()
        };
        let req = CallReq {
            call,
            verb: verb.clone(),
            input: input.encode(),
            presented,
            for_whom: None,
            place,
        };
        self.gate.call(req, times)
    }

    /// The bytes a done act of `who` answers.
    fn output(
        &mut self,
        who: Option<&Member>,
        verb: &Name,
        args: &impl Serialize,
        place: Place,
    ) -> Vec<u8> {
        let args = postcard::to_allocvec(args).expect("the input encodes");
        match self.call(who, verb, args, place) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("{verb} was not done: {other:?}"),
        }
    }

    fn done<T: DeserializeOwned>(
        &mut self,
        who: Option<&Member>,
        verb: &Name,
        args: &impl Serialize,
        place: Place,
    ) -> T {
        postcard::from_bytes(&self.output(who, verb, args, place)).expect("the answer's form")
    }

    fn let_in(&mut self, label: &str) -> Member {
        let invite = InviteArgs {
            kind: PersonKind::Human,
            label: label.into(),
            lasts: 86_400_000,
            by_link: true,
            asks_account: false,
        };
        let handed: HandedValue = self.done(None, &INVITE, &invite, vault_place());
        let invited: Invited = postcard::from_bytes(&handed.answer).expect("the invitation");
        let secret: [u8; 32] = handed.value.as_slice().try_into().expect("the secret");
        let mut device = Keystore::in_memory();
        let key = device.generate();
        let times = self.later();
        let joined = accept_on_own_proof(
            &mut self.gate,
            &device,
            &key,
            invited.invitation,
            secret,
            label,
            vault_place(),
            times,
        );
        assert!(
            matches!(joined, Ok(CallAnswer::Done { .. })),
            "{label} joins: {joined:?}"
        );
        let holder = Holder::person(invited.person);
        let role = RoleArgs {
            holder,
            role: roles::MEMBER,
            reach: Reach::At(home()),
        };
        self.output(None, &Name::new("grant.give_role"), &role, home());
        let lists = Give {
            holder,
            role: None,
            powers: [TASKS_LIST].into_iter().collect(),
            reach: Reach::At(home()),
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        self.output(None, &GIVE, &lists, home());
        Member {
            person: invited.person,
            device,
            key,
        }
    }

    /// `count` entities of `kind` that `member` writes at home, each held by her alone.
    fn held_by(&mut self, member: &Member, kind: &Name, count: usize) -> Labelled {
        let write = |number: usize| {
            let label = format!("{kind} {number}");
            let entity = PutEntityInput {
                kind: kind.clone(),
                origin: format!("origin {number}").into_bytes(),
                label: label.clone(),
                fields: BTreeMap::new(),
                level: 0,
                written_from: Vec::new(),
            };
            let key: RowKey = self.done(Some(member), &PUT_ENTITY, &entity, home());
            let holders = core_memory::holders_of(&self.gate.store.snapshot(), &key);
            let hers = Holders::of_writer(member.person.0);
            assert_eq!(holders, Some(hers), "{label} is held by its writer alone");
            (key, label)
        };
        (0..count).map(write).collect()
    }

    /// One record of the Owner's read of `row` as a Gate before the row left it, through the commit
    /// door by the step Memory still makes for one: a vault that stood before holds such rows.
    fn logged_before(&mut self, row: &RowKey) -> OwnerAccess {
        let times = self.later();
        let call = CallId::of(&[b"a read an earlier Gate logged"]);
        let record = OwnerAccess {
            row: row.clone(),
            act: OwnerAct::Read,
            at: times.recording,
            call: call.0,
        };
        let owner = Holder::person(self.gate.first_person().expect("a rooted vault"));
        let step = core_memory::owner_access_step(&record, home());
        let plan = plan_of(
            call,
            READ_ROW,
            owner,
            Origin::Host,
            ReceiptEnd::Applied,
            step,
        );
        commit_at(&mut self.gate, plan, times).expect("the record lands");
        record
    }

    fn logged(&self) -> Logged {
        let store = self.gate.store.snapshot();
        let naming_a_record = |table: &Name| {
            let lines = store.scan(table, b"");
            assert!(
                !lines.is_empty(),
                "{table} holds lines of this vault's acts"
            );
            let line = |row: &core_rows::store::Row| row.read::<ReceiptLine>().expect("a line");
            let named = lines.iter().map(|(_, row)| line(row).key.table);
            named.filter(|table| *table == TABLE_OWNER_ACCESS).count()
        };
        Logged {
            records: store.scan(&TABLE_OWNER_ACCESS, b"").len(),
            lines_here: naming_a_record(&TABLE_RECEIPT_LINE_HERE),
            lines: naming_a_record(&TABLE_RECEIPT_LINE),
        }
    }
}

/// The house vault's case. The Owner is given every held task by each list, the same bytes each
/// time, and every held row by the ordinary reads; another member is still given none of them.
#[test]
fn the_owner_lists_a_members_held_tasks_again_and_again_and_no_access_record_is_written() {
    let mut vault = Vault::open();
    let (ann, ben) = (vault.let_in("Ann"), vault.let_in("Ben"));
    let tasks = vault.held_by(&ann, &TASK, TASKS_HELD);
    let pages = vault.held_by(&ann, &PAGE, PAGES_HELD);

    let first = vault.output(None, &TASKS_LIST, &(), home());
    let listed: Labelled = postcard::from_bytes(&first).expect("the list");
    assert_eq!(listed.len(), TASKS_HELD);
    assert_eq!(listed, tasks, "the Owner is given every task Ann holds");
    for _ in 0..5 {
        let again = vault.output(None, &TASKS_LIST, &(), home());
        assert_eq!(again, first, "each list answers the same bytes");
    }
    assert_eq!(
        vault.logged(),
        NOTHING_LOGGED,
        "after the Owner's six lists"
    );

    // The first answer of the list by kind and of each row, whole: the second round is held to it.
    let mut first_list = None;
    let mut first_rows = BTreeMap::new();
    for _ in 0..2 {
        let kind = KindSelection {
            kind: PAGE,
            limit: 0,
        };
        let list = vault.output(None, &READ_BY_KIND, &kind, home());
        let rows: Vec<SeenRow> = postcard::from_bytes(&list).expect("the list by kind");
        assert_eq!(rows.len(), PAGES_HELD, "each page Ann holds, listed once");
        assert_eq!(labelled(rows), pages, "every page Ann holds, by its kind");
        let first = first_list.get_or_insert_with(|| list.clone());
        assert_eq!(list, *first, "each list by kind answers the same bytes");
        for (key, label) in tasks.iter().chain(&pages) {
            let read = vault.output(None, &READ_ROW, key, home());
            let row: Option<SeenRow> = postcard::from_bytes(&read).expect("the row");
            let one = Labelled::from([(key.clone(), label.clone())]);
            assert_eq!(labelled(row), one, "the Owner reads {label}");
            let first = first_rows.entry(key).or_insert_with(|| read.clone());
            assert_eq!(read, *first, "each read of {label} answers the same bytes");
        }
    }
    assert_eq!(
        vault.logged(),
        NOTHING_LOGGED,
        "after the Owner's ordinary reads"
    );

    let to_ann: Labelled = vault.done(Some(&ann), &TASKS_LIST, &(), home());
    assert_eq!(to_ann, tasks, "the holder lists her own tasks");
    let to_ben: Labelled = vault.done(Some(&ben), &TASKS_LIST, &(), home());
    assert_eq!(to_ben, Labelled::new(), "another member is given none");
    assert_eq!(vault.logged(), NOTHING_LOGGED, "after the members' lists");
}

/// The Owner's writes of rows another member holds land as before (an edit, an archive and its
/// restore, a delete), and so does his export, which gives every held row of the vault.
#[test]
fn the_owner_edits_archives_deletes_and_exports_held_rows_and_no_access_record_is_written() {
    let mut vault = Vault::open();
    let ann = vault.let_in("Ann");
    let tasks = vault.held_by(&ann, &TASK, 3);
    let pages = vault.held_by(&ann, &PAGE, 1);

    let page = pages.keys().next().expect("one page");
    let entity = EntityId(Id::from_stored(&page.key).expect("an entity's id"));
    let edit = EditDocumentInput {
        entity,
        offset: 0,
        remove: 0,
        insert: "Seen by the Owner.".into(),
        source: Source::UserStated,
        written_from: Vec::new(),
    };
    vault.output(None, &EDIT_DOCUMENT, &edit, home());
    let text: Option<String> = vault.done(Some(&ann), &READ_DOCUMENT, &entity, home());
    assert_eq!(text, Some(edit.insert), "Ann reads the Owner's edit");
    assert_eq!(vault.logged(), NOTHING_LOGGED, "after the Owner's edit");

    let (task, _) = tasks.first_key_value().expect("three tasks");
    let mut the_others = tasks.clone();
    the_others.remove(task);
    let listed = |vault: &mut Vault| -> Labelled { vault.done(None, &TASKS_LIST, &(), home()) };
    vault.output(None, &ARCHIVE, task, home());
    assert_eq!(
        listed(&mut vault),
        the_others,
        "an archived task is listed no more"
    );
    vault.output(None, &RESTORE, task, home());
    assert_eq!(listed(&mut vault), tasks, "a restored task is listed again");
    vault.output(None, &DELETE, task, home());
    assert_eq!(listed(&mut vault), the_others, "a deleted task is gone");
    let to_ann: Labelled = vault.done(Some(&ann), &TASKS_LIST, &(), home());
    assert_eq!(to_ann, the_others, "and gone for its holder");
    assert_eq!(
        vault.logged(),
        NOTHING_LOGGED,
        "after the archive, the restore and the delete"
    );

    let files: BTreeMap<String, Vec<u8>> = vault.done(None, &EXPORT, &(), vault_place());
    for (kind, held) in [(TASK, &the_others), (PAGE, &pages)] {
        let file = files.get(&format!("kinds/{kind}.jsonl"));
        let rows = std::str::from_utf8(file.expect("the kind's file")).expect("text");
        let given = |key: &RowKey| {
            let hex: String = key.key.iter().map(|byte| format!("{byte:02x}")).collect();
            rows.contains(&format!("\"key\":\"{hex}\""))
        };
        assert!(held.keys().all(given), "the export gives every held {kind}");
        assert_eq!(rows.lines().count(), held.len(), "and no other {kind}");
    }
    assert_eq!(vault.logged(), NOTHING_LOGGED, "after the Owner's export");
}

/// A vault that stood before keeps the records it holds: the Owner's reads add none to them and
/// change none, and the row's holder is still given them by `memory.owner_access`, nobody else.
/// The one record that stands also shows that the counts above see a record where there is one.
#[test]
fn a_record_that_stood_before_is_kept_and_read_and_the_owners_reads_add_none_to_it() {
    let mut vault = Vault::open();
    let (ann, ben) = (vault.let_in("Ann"), vault.let_in("Ben"));
    let tasks = vault.held_by(&ann, &TASK, 3);
    let (task, _) = tasks.first_key_value().expect("three tasks");
    let record = vault.logged_before(task);
    let one = Logged {
        records: 1,
        lines_here: 1,
        lines: 0,
    };
    assert_eq!(
        vault.logged(),
        one,
        "one record, and one line that names it"
    );

    for _ in 0..3 {
        let listed: Labelled = vault.done(None, &TASKS_LIST, &(), home());
        assert_eq!(listed, tasks, "the Owner is given every task Ann holds");
        let row: Option<SeenRow> = vault.done(None, &READ_ROW, task, home());
        assert!(row.is_some(), "and the task the record names");
    }
    assert_eq!(vault.logged(), one, "the Owner's reads add no record");
    let every = None::<RowKey>;
    let to_ann: Vec<OwnerAccess> = vault.done(Some(&ann), &OWNER_ACCESS, &every, home());
    assert_eq!(to_ann, [record], "the holder reads the record as it was");
    let to_ben: Vec<OwnerAccess> = vault.done(Some(&ben), &OWNER_ACCESS, &every, home());
    assert_eq!(to_ben, [], "another member is given no record");
}
