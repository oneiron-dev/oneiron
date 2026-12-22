//! A vault that stood before the Owner's reads stopped being recorded holds a `memory.owner_access`
//! record, and a line of a receipt that names it, for every held row each of those reads gave.
//! Opened under a build that writes none, it lets them go on its tick, a page a tick, and the tick
//! that takes the last one out compacts the store at once (row
//! `standing-access-rows-leave-the-store`). Through the real Gate, on vaults in a folder, since the
//! size of the image on the disk is what the row is about.
//!
//! The packs here are stand-ins, for no crate of the core names a pack: `notes` and `tasks` hold the
//! members' rows, `tags` and `digest` hear of notes and records, each one more reader of the feed.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, Reach, powers, roles};
use core_decls::schedule::JobDecl;
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::commit::{ReceiptLine, TABLE_RECEIPT_SIGNATURE, commit_at};
use core_gate::core_body::part_a::memory::{
    DELETE, PUT_ENTITY, PUT_RECORD, PutEntityInput, PutRecordInput, READ_BY_KIND,
};
use core_gate::core_body::part_b::grant::RoleArgs;
use core_gate::core_body::part_b::people::{INVITE, InviteArgs, Invited};
use core_gate::core_body::part_b::replica::EXPORT;
use core_gate::kinds::{
    TABLE_HEARD, TABLE_RECEIPT, TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE, WORK_STANDING_ACCESS,
};
use core_gate::open::{FORMAT_STAMP, OpenArgs, Start, StoreAt, plan_of, vault_place};
use core_gate::tick::{TickBudget, TickReport};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Origin, Ports, ReceiptEnd, Times};
use core_machine::MachineId;
use core_memory::Body;
use core_memory::shapes::KIND_RECORD;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, Pin, PlaceFrom, Undo, VerbDecl, Version,
};
use core_people::{PersonKind, Presented};
use core_rows::conversation::{ConversationId, SessionId, TABLE_TURN, TurnBody, TurnId, turn_key};
use core_rows::memory::{OwnerAccess, OwnerAct, Source, TABLE_ENTITY, TABLE_OWNER_ACCESS};
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{
    Batch, Change, DocumentForm, Draft, KindDecl, ReaderRule, Row, RowKey, Shape, Stamp, View,
    WholeView,
};
use core_secret::{KeyHandle, Keystore};
use core_store::{Store, WriteHandle};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tempfile::TempDir;

const NOTE: Name = Name::new("notes.note");
const TASK: Name = Name::new("tasks.task");
/// What a read of another person's diary leaves for its author: a record of its own, not the Owner's.
const READ_RECORD: Name = Name::new("notes.read_record");
const DIARY_READ: Name = Name::new("notes.diary.read");
const TAKE_TURNS: Name = Name::new("chat.take_turns");
/// No tick takes out more rows than this.
const MOST_A_TICK: usize = 4_096;

/// The rows read are counted for the whole process, so these tests run one at a time.
fn alone() -> MutexGuard<'static, ()> {
    static ALONE: Mutex<()> = Mutex::new(());
    ALONE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn id(name: &str) -> Id {
    let purpose = Purpose::new("test.standing_access_rows_cleanup");
    Id::of(purpose, &[name.as_bytes()])
}

fn home() -> Place {
    Place::whole_world(id("home"))
}

/// A pack with one kind of entity that only its holders read, and no verb.
fn declared(pack: Name, entity: Name, tables: Vec<KindDecl>) -> Declaration {
    let document = Some(DocumentForm::Text);
    let held = KindDecl::new(entity, TABLE_ENTITY, Shape::Entity { document });
    let mut d = Declaration::new(pack, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![held.read_by(ReaderRule::Holders)];
    d.kinds.extend(tables);
    d.grant_asked.powers.insert(powers::READ);
    d
}

fn packs() -> [Declaration; 2] {
    let read_record = KindDecl::new(READ_RECORD, READ_RECORD, Shape::Table);
    [
        declared(Name::new("notes"), NOTE, vec![read_record]),
        declared(Name::new("tasks"), TASK, Vec::new()),
    ]
}

/// A pack that hears of every note and record, and has no part but the entry that does.
fn a_hearer(pack: Name) -> Declaration {
    let own = |name: &str| Name::parse(&format!("{pack}.{name}")).expect("a name");
    let (heard, form, keep) = (own("heard"), own("form"), own("keep"));
    let class = core_checkin::classes::STANDING_GRANT_WORK;
    let effects = std::slice::from_ref(&keep);
    let entry = VerbDecl::write(
        heard.clone(),
        form.clone(),
        form,
        class,
        Undo::Unstated,
        effects,
    );
    let mut d = Declaration::new(pack, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.hears = vec![NOTE, KIND_RECORD];
    d.verbs = vec![VerbDecl {
        callers: Callers::CoreOnly,
        ..entry
    }];
    d.effects = vec![EffectDecl {
        name: keep,
        guarded: false,
    }];
    d.jobs = vec![JobDecl::hearing(heard).under_power(powers::WORK)];
    d.grant_asked.powers.extend([powers::WORK, powers::READ]);
    d
}

fn hearers() -> [Declaration; 2] {
    [Name::new("tags"), Name::new("digest")].map(a_hearer)
}

/// The body of a stand-in pack.
struct StandIn(Pin);

impl CompiledBody for StandIn {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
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

/// A member let in with the member's role at home.
struct Member {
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

/// How many records of the Owner's reads stand, and how many lines of receipts name one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Standing {
    records: usize,
    lines: usize,
}

const NONE: Standing = Standing {
    records: 0,
    lines: 0,
};

impl Standing {
    fn rows(&self) -> usize {
        self.records + self.lines
    }
}

fn names_a_record(key: &RowKey, row: &Row) -> bool {
    [TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE].contains(&key.table)
        && row.read::<ReceiptLine>().expect("a line").key.table == TABLE_OWNER_ACCESS
}

/// The one image file of a store: its name, which is another for each image, and its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Image {
    name: String,
    bytes: u64,
}

/// Every row of a store that is no record and names none, with the commit that wrote it.
type Others = BTreeMap<RowKey, (Row, Option<u64>)>;

/// A closed vault: its folder, and the moment it was left at.
struct Files {
    folder: TempDir,
    clock: u64,
}

impl Files {
    fn new() -> Files {
        let folder = tempfile::tempdir().expect("a folder");
        Files {
            folder,
            clock: 1_000,
        }
    }

    fn store(&self) -> PathBuf {
        self.folder.path().join("vault")
    }

    fn keys(&self) -> Keystore {
        Keystore::open(&self.folder.path().join("keys")).expect("the keystore opens")
    }

    /// The vault opened by this build, before its first tick.
    fn open(self) -> Vault {
        self.open_by(Start::OwnersKey)
    }

    fn open_by(mut self, start: Start) -> Vault {
        self.clock += 10;
        let body =
            |d: &Declaration| -> Arc<dyn CompiledBody + Send + Sync> { Arc::new(StandIn(d.pin())) };
        let compiled = [packs(), hearers()].concat();
        let gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(self.store()),
            keystore: self.keys(),
            bodies: compiled.iter().map(body).collect(),
            compiled,
            ports: Ports::default(),
            start,
            first_person: "Owner".into(),
            times: at(self.clock),
        });
        Vault {
            gate: gate.expect("the vault opens"),
            files: self,
        }
    }

    /// The closed store, opened below the Gate, and written as the Gate has it written.
    fn below_the_gate(&self) -> (Store, WriteHandle) {
        let key = self.keys().file_key_for_folder(&self.store());
        let (_, key) = key.expect("the store's key");
        let opened = Store::open(&self.store(), key, FORMAT_STAMP);
        let (store, mut write) = opened.expect("the store opens");
        write.keep_compressed(true);
        (store, write)
    }

    /// The closed store written whole as one image, as a vault that stood for long holds its rows.
    fn compacted(self) -> Files {
        let (_, mut write) = self.below_the_gate();
        write.compact().expect("the image is written");
        self
    }

    /// The closed vault as a tick leaves it that is stopped right after the commit that takes the
    /// last page out: no such row stands, and the compaction behind them is owed.
    fn stopped_before_the_compaction(self) -> Files {
        let (store, mut write) = self.below_the_gate();
        let moment = store.snapshot();
        let mut page = Batch::new().owe(WORK_STANDING_ACCESS, Vec::new());
        for (key, row) in WholeView::raw_rows(&moment) {
            if key.table == TABLE_OWNER_ACCESS || names_a_record(key, row) {
                page = page.delete(key.clone());
            }
        }
        let this = id("this machine");
        let stamp = Stamp {
            who: this,
            when: Moment(self.clock),
            basis: this,
            machine: this,
        };
        let page = write.apply(Change::from_batch(page, &stamp));
        page.expect("the last page is taken out");
        self
    }

    fn image(&self) -> Image {
        let files = std::fs::read_dir(self.store()).expect("the store's folder");
        let named = files.map(|file| {
            let file = file.expect("a file");
            let name = file.file_name().into_string().expect("a name");
            let bytes = file.metadata().expect("its size").len();
            Image { name, bytes }
        });
        let mut images = named.filter(|file| file.name.starts_with("oneiron.image."));
        let image = images.next().expect("the store has an image");
        assert_eq!(images.next(), None, "and no other");
        image
    }

    fn journal(&self) -> u64 {
        let journal = std::fs::metadata(self.store().join("oneiron.journal"));
        journal.expect("the journal").len()
    }
}

struct Vault {
    gate: Gate,
    files: Files,
}

impl Vault {
    /// A rooted vault with the packs that hold rows installed.
    fn new() -> Vault {
        let mut vault = Files::new().open();
        vault.install(packs());
        vault
    }

    /// Installs `packs`; the tick behind it is a part of an install.
    fn install(&mut self, packs: [Declaration; 2]) {
        for pack in packs {
            let install = &core_pack::verbs::INSTALL;
            let installed = self.call(None, install, pack.encode(), vault_place());
            assert!(
                matches!(installed, CallAnswer::Done { .. }),
                "{installed:?}"
            );
        }
        self.tick();
    }

    fn close(self) -> Files {
        self.files
    }

    /// The next moment, later than every one before.
    fn later(&mut self) -> Times {
        self.files.clock += 10;
        at(self.files.clock)
    }

    fn tick(&mut self) -> TickReport {
        let times = self.later();
        let report = self.gate.tick(times, TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        report
    }

    /// Ticks as a host does: again at once for as long as the tick says `more`.
    fn tick_to_rest(&mut self) -> usize {
        (1..1_000)
            .find(|_| !self.tick().more)
            .expect("the ticks come to rest")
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
        let call = self.new_call(verb);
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

    fn new_call(&self, verb: &Name) -> CallId {
        CallId::of(&[verb.as_str().as_bytes(), &self.files.clock.to_le_bytes()])
    }

    fn done<T: DeserializeOwned>(
        &mut self,
        who: Option<&Member>,
        verb: &Name,
        args: &impl Serialize,
        place: Place,
    ) -> T {
        let args = postcard::to_allocvec(args).expect("the input encodes");
        match self.call(who, verb, args, place) {
            CallAnswer::Done { output, .. } => {
                postcard::from_bytes(&output).expect("the answer's form")
            }
            other => panic!("{verb} was not done: {other:?}"),
        }
    }

    /// One commit of an act of the Owner by `verb` that leaves these rows, through the commit door.
    fn landed(&mut self, verb: Name, rows: impl FnOnce(CallId, Moment) -> Batch) {
        let times = self.later();
        let call = self.new_call(&verb);
        let owner = Holder::person(self.gate.first_person().expect("a rooted vault"));
        let batch = rows(call, times.recording);
        let plan = plan_of(call, verb, owner, Origin::Host, ReceiptEnd::Applied, batch);
        commit_at(&mut self.gate, plan, times).expect("the act lands");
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
        let role = RoleArgs {
            holder: Holder::person(invited.person),
            role: roles::MEMBER,
            reach: Reach::At(home()),
        };
        let args = postcard::to_allocvec(&role).expect("the input encodes");
        let given = self.call(None, &Name::new("grant.give_role"), args, home());
        assert!(matches!(given, CallAnswer::Done { .. }), "{given:?}");
        Member { device, key }
    }

    /// An entity of `kind` that `member` writes at home and holds alone.
    fn held_by(&mut self, member: &Member, kind: &Name, number: usize) -> RowKey {
        let entity = PutEntityInput {
            kind: kind.clone(),
            origin: format!("origin {number}").into_bytes(),
            label: format!("{kind} {number}"),
            fields: BTreeMap::new(),
            level: 0,
            written_from: Vec::new(),
        };
        self.done(Some(member), &PUT_ENTITY, &entity, home())
    }

    /// The Owner's read of `held` as a build before the row left it: a receipt with a record, and
    /// a line that names it, for each row the read gave. A build of today leaves the receipt alone.
    fn read_and_recorded(&mut self, held: &[RowKey], recorded: bool) {
        self.landed(READ_BY_KIND, |call, at| {
            let given = held.iter().filter(|_| recorded);
            given.fold(Batch::new(), |batch, row| {
                let record = OwnerAccess {
                    row: row.clone(),
                    act: OwnerAct::Read,
                    at,
                    call: call.0,
                };
                batch.and(core_memory::owner_access_step(&record, home()))
            })
        });
    }

    /// Ticks until no record and no line that names one stands, and gives how many ticks it took:
    /// at each a page at most leaves and the host is told to tick again at once, and the store is
    /// compacted at the tick that takes the last row out, and at none before it.
    fn tick_until_none_stands(&mut self) -> usize {
        let image = self.files.image();
        let mut left = self.standing();
        assert_ne!(left, NONE, "rows stand");
        for ticks in 1..1_000 {
            let more = self.tick().more;
            let stands = self.standing();
            let taken_out = left.rows() - stands.rows();
            assert!(taken_out <= MOST_A_TICK, "{taken_out} rows in one tick");
            if stands == NONE {
                let written = self.files.image();
                assert_ne!(written.name, image.name, "the last tick compacted");
                return ticks;
            }
            assert!(more, "the host is told to tick again at once");
            assert_eq!(self.files.image(), image, "no image while a row stands");
            left = stands;
        }
        panic!("after 1,000 ticks {left:?} stands");
    }

    /// Three ticks more write nothing: no commit, no image, no record of the journal.
    fn stays_at_rest(&mut self) {
        let written = |vault: &Vault| {
            let files = &vault.files;
            (vault.gate.seq(), files.image(), files.journal())
        };
        let stood = written(self);
        for _ in 0..3 {
            assert!(!self.tick().more, "nothing is left to do");
            assert_eq!(written(self), stood, "a tick at rest writes nothing");
        }
    }

    /// The rows one tick reads from the store.
    fn rows_read_by_a_tick(&mut self) -> u64 {
        let before = core_store::rows_read();
        self.tick();
        core_store::rows_read() - before
    }

    fn standing(&self) -> Standing {
        let store = self.gate.store.snapshot();
        let mut standing = NONE;
        for (key, row) in WholeView::raw_rows(&store) {
            standing.records += usize::from(key.table == TABLE_OWNER_ACCESS);
            standing.lines += usize::from(names_a_record(key, row));
        }
        standing
    }

    fn others(&self) -> Others {
        let store = self.gate.store.snapshot();
        WholeView::raw_rows(&store)
            .filter(|(key, row)| key.table != TABLE_OWNER_ACCESS && !names_a_record(key, row))
            .map(|(key, row)| (key.clone(), (row.clone(), store.written_at(key))))
            .collect()
    }

    /// Every other row that stood before still stands, byte for byte, as the commit that wrote it
    /// left it; and what is new is the Gate's own receipts, one for each commit since.
    fn every_other_row_is_as_it_was(&self, before: &Others, commit: u64) {
        let after = self.others();
        for (key, stood) in before {
            assert_eq!(after.get(key), Some(stood), "a row of {}", key.table);
        }
        let new = after.keys().filter(|key| !before.contains_key(key));
        let new: Vec<Name> = new.map(|key| key.table.clone()).collect();
        let of = |table: Name| new.iter().filter(|new| **new == table).count();
        let commits = usize::try_from(self.gate.seq() - commit).expect("a count");
        assert_eq!(of(TABLE_RECEIPT), commits, "a receipt for each commit");
        assert_eq!(of(TABLE_RECEIPT_SIGNATURE), commits, "and its signature");
        assert_eq!(new.len(), commits * 2, "and no other row: {new:?}");
    }

    /// How many rows the packs that hear were told of, each pack for itself.
    fn told(&self) -> usize {
        let store = self.gate.store.snapshot();
        store.scan(&TABLE_HEARD, b"").len()
    }

    fn owes_the_compaction(&self) -> bool {
        !self.gate.store.markers(&WORK_STANDING_ACCESS).is_empty()
    }
}

/// A turn of the Owner's own conversation, with a few lines of text.
fn turn(number: usize, author: Id, at: Moment) -> Draft {
    let conversation = ConversationId::of(&[b"the Owner's own"]);
    let body = TurnBody {
        conversation,
        session: SessionId::of(&[b"today"]),
        author,
        at,
        follows: None,
        thread: None,
        text: format!("What was said in turn {number}. ").repeat(30),
        level: level::PRIVATE,
        kept: Vec::new(),
    };
    let key = turn_key(conversation, TurnId::of(&[&number.to_le_bytes()]));
    Draft::in_form(key, TABLE_TURN, home(), &body).expect("a turn encodes")
}

/// A vault lived in: Ann holds `held` notes and as many tasks, the Owner has a conversation and has
/// read her diary, and has read every row she holds `reads` times. With `recorded` each of those
/// reads left a record for each row it gave, as builds before the row did. The packs that hear came
/// last; the tick behind their install is the only one, so most of the feed of it all is unread.
fn lived_in(held: usize, reads: usize, recorded: bool) -> Vault {
    let mut vault = Vault::new();
    let ann = vault.let_in("Ann");
    let mut hers = Vec::new();
    for number in 0..held {
        hers.push(vault.held_by(&ann, &NOTE, number));
        hers.push(vault.held_by(&ann, &TASK, number));
    }
    for day in 0..20 {
        vault.landed(TAKE_TURNS, |_, at| {
            let turns = (0..held).map(|n| turn(day * held + n, id("owner"), at));
            turns.fold(Batch::new(), Batch::put)
        });
        vault.landed(DIARY_READ, |call, _| {
            let key = RowKey::by_id(READ_RECORD, call.0);
            Batch::new().put(Draft::of(key, READ_RECORD, home(), &"a reason".to_string()))
        });
    }
    for _ in 0..reads {
        vault.read_and_recorded(&hers, recorded);
    }
    let every = held * 2 * reads * usize::from(recorded);
    let left = Standing {
        records: every,
        lines: every,
    };
    assert_eq!(vault.standing(), left, "a record and a line for each");
    vault.install(hearers());
    vault
}

/// The row's own case: 50,000 records and the 50,000 lines that name them, beside ordinary rows,
/// against a twin that lived the same days and whose reads left none. Both came to rest under the
/// Gate they lived in before they are opened again. Nothing here asks for a compaction once the
/// vault is open: the tick that takes the last row out makes it.
#[test]
fn fifty_thousand_records_and_their_lines_leave_a_page_a_tick_and_the_last_tick_compacts() {
    let _alone = alone();
    let opened_again = |recorded| {
        let mut vault = lived_in(100, 250, recorded);
        vault.tick_to_rest();
        vault.close().compacted().open()
    };
    let (mut twin, mut vault) = (opened_again(false), opened_again(true));
    let stood = Standing {
        records: 50_000,
        lines: 50_000,
    };
    assert_eq!(vault.standing(), stood);
    let (before, commit) = (vault.others(), vault.gate.seq());
    let tables: BTreeSet<&Name> = before.keys().map(|key| &key.table).collect();
    let grants = core_grant::rows::TABLE_GRANT;
    for table in [&TABLE_ENTITY, &TABLE_TURN, &READ_RECORD, &grants] {
        assert!(tables.contains(table), "ordinary rows of {table} stand");
    }
    for table in [TABLE_RECEIPT, TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE] {
        assert!(tables.contains(&table), "ordinary rows of {table} stand");
    }
    let old = vault.files.image();

    let ticks = vault.tick_until_none_stands();
    let (image, twins) = (vault.files.image(), twin.files.image());
    assert!(ticks > 1, "a tick takes out a page, not all of them");
    assert!(image.bytes < old.bytes, "{image:?} after {old:?}");
    let apart = image.bytes.abs_diff(twins.bytes);
    assert!(apart * 10 <= twins.bytes, "{image:?} beside {twins:?}");
    assert!(!vault.owes_the_compaction());
    vault.every_other_row_is_as_it_was(&before, commit);
    // A commit leaves its receipt for good. Three read the feed here, and none of them commits for a
    // page that left: a page is one commit, and the end is two.
    let commits = usize::try_from(vault.gate.seq() - commit).expect("a count");
    assert!(commits <= ticks + 2, "{commits} commits in {ticks} ticks");

    vault.stays_at_rest();
    twin.stays_at_rest();
    let (read, twin_read) = (vault.rows_read_by_a_tick(), twin.rows_read_by_a_tick());
    assert_eq!(read, twin_read, "a tick at rest reads no row more for them");
}

/// A stop loses no row and no work: halfway, the next open goes on with what is left; between the
/// last row and the compaction behind it, the next open compacts, once. The first vault is opened
/// with more of its feed unread than its rows are pages: what is unread is read first, or the feed
/// of the pages would be in the image that the last tick writes.
#[test]
fn a_vault_stopped_halfway_goes_on_and_one_stopped_before_its_compaction_compacts_once_opened() {
    let _alone = alone();
    let mut vault = lived_in(10, 500, true).close().compacted().open();
    let (before, commit) = (vault.others(), vault.gate.seq());
    let all = vault.standing();
    while vault.standing() == all {
        assert!(vault.tick().more);
    }
    let left = vault.standing();
    assert_ne!(left, NONE, "it is stopped halfway");
    let mut vault = vault.close().open();
    assert_eq!(vault.standing(), left);
    vault.tick_until_none_stands();
    assert!(!vault.owes_the_compaction(), "no feed is in the image");
    vault.every_other_row_is_as_it_was(&before, commit);
    vault.stays_at_rest();

    let files = lived_in(2, 10, true).close().compacted();
    let old = files.image();
    let mut vault = files.stopped_before_the_compaction().open();
    assert_eq!((vault.standing(), vault.files.image()), (NONE, old.clone()));
    vault.tick_to_rest();
    assert_ne!(vault.files.image().name, old.name, "it compacted");
    assert!(!vault.owes_the_compaction());
    vault.stays_at_rest();
}

/// The Owner deletes a held row while its records are leaving: they go with the row, as ever, and
/// the delete's receipt names none of them, for the lines were looked through before.
#[test]
fn a_held_row_deleted_while_its_records_leave_takes_them_along_and_leaves_no_line_that_names_one() {
    let _alone = alone();
    let mut vault = lived_in(10, 250, true).close().compacted().open();
    while vault.standing().lines > 0 {
        assert!(vault.tick().more);
    }
    let left = vault.standing();
    let store = vault.gate.store.snapshot();
    let (_, first) = store
        .scan_range(&TABLE_OWNER_ACCESS, b"", None, 1)
        .pop()
        .expect("records are left when the lines are gone");
    let held = first.body::<OwnerAccess>().expect("a record").row;
    let () = vault.done(None, &DELETE, &held, home());
    let stands = vault.standing();
    assert!(stands.records < left.records, "its records went with it");
    assert_eq!(stands.lines, 0, "and no line names one of them");
    vault.tick_until_none_stands();
    vault.stays_at_rest();
}

/// A paired machine that is behind holds the feed, and the feed names every row that left. The
/// image is written at once all the same, with that feed in it, and once more when the machine
/// caught up; not at the ticks between, and not after.
#[test]
fn a_paired_machine_that_is_behind_has_the_image_written_once_more_when_it_caught_up() {
    let _alone = alone();
    let mut vault = lived_in(10, 250, true).close().compacted().open();
    let laptop = MachineId(id("laptop"));
    let (applied, now) = (vault.gate.seq(), vault.later().recording);
    vault.gate.hold_feed_for(laptop, Some(applied), now);
    vault.tick_until_none_stands();
    let with_the_feed = vault.files.image();
    assert!(vault.owes_the_compaction(), "the feed is in the image");
    vault.stays_at_rest();

    let (applied, now) = (vault.gate.seq(), vault.later().recording);
    vault.gate.hold_feed_for(laptop, Some(applied), now);
    vault.tick();
    let image = vault.files.image();
    let of_the_feed = with_the_feed.bytes - image.bytes;
    assert!(of_the_feed > 10_000 * 10, "the feed named 10,000 rows");
    assert!(!vault.owes_the_compaction());
    vault.stays_at_rest();
}

/// The packs that hear pass the pages with no commit of their own, and pass nothing else: each is
/// told of a record that is written between two pages.
#[test]
fn a_pack_that_hears_is_told_of_a_record_written_while_the_old_ones_leave() {
    let _alone = alone();
    let mut vault = lived_in(10, 250, true).close().compacted().open();
    let all = vault.standing();
    while vault.standing() == all {
        assert!(vault.tick().more);
    }
    assert_ne!(vault.standing(), NONE, "more pages are to leave");
    assert_eq!(vault.told(), 0);
    let written = PutRecordInput {
        kind: KIND_RECORD,
        text: "What the packs are told of.".into(),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level: 0,
        written_from: Vec::new(),
        origin: b"between two pages".to_vec(),
    };
    let _: RowKey = vault.done(None, &PUT_RECORD, &written, home());
    vault.tick_until_none_stands();
    vault.tick_to_rest();
    assert_eq!(vault.told(), hearers().len(), "each is told of it once");
}

/// No call waits for a page: while a line waits at the door, none leaves.
#[test]
fn a_line_that_waits_at_the_door_is_answered_before_the_next_page_leaves() {
    let _alone = alone();
    let mut vault = lived_in(10, 250, true).close().compacted().open();
    let line = Arc::new(AtomicBool::new(false));
    vault.gate.yield_to_door(Some(line.clone()));
    let all = vault.standing();
    while vault.standing() == all {
        assert!(vault.tick().more);
    }
    let left = vault.standing();
    line.store(true, Ordering::SeqCst);
    for _ in 0..3 {
        assert!(vault.tick().more, "the work is still owed");
        assert_eq!(vault.standing(), left, "the line goes first");
    }
    line.store(false, Ordering::SeqCst);
    vault.tick_until_none_stands();
}

/// The Owner's archive of a vault that stood before carries its records and their lines. Brought
/// into an empty copy they leave as they do after an open.
#[test]
fn the_records_that_come_in_with_an_archive_leave_too() {
    let _alone = alone();
    let mut old = lived_in(2, 10, true);
    let files: BTreeMap<String, Vec<u8>> = old.done(None, &EXPORT, &(), vault_place());
    let mut copy = Files::new();
    copy.clock = old.files.clock;
    let mut copy = copy.open_by(Start::Joining);
    let times = copy.later();
    let call = CallId::of(&[b"bring the archive in"]);
    let key = old.gate.signing_key.expect("the Owner's key");
    let message = copy.gate.challenge_for(call, times).message();
    let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
    let signature = old.gate.keystore.sign(&key, purpose, &message);
    let owner = Presented::Key {
        key: old.gate.keystore.public(&key).expect("the Owner's key"),
        signature: signature.expect("it signs"),
    };
    let came = copy.gate.bring_in_archive(files, call, &owner, times);
    came.expect("the archive comes in");
    assert_eq!(copy.standing().records, old.standing().records);
    assert!(copy.standing().lines >= old.standing().lines);
    let (before, commit) = (copy.others(), copy.gate.seq());
    copy.tick_to_rest();
    assert_eq!(copy.standing(), NONE);
    assert!(!copy.owes_the_compaction());
    let after = copy.others();
    let kept = |table: Name| before.keys().filter(move |key| key.table == table);
    for key in kept(TABLE_ENTITY)
        .chain(kept(TABLE_TURN))
        .chain(kept(READ_RECORD))
    {
        assert_eq!(after.get(key), before.get(key), "a row of {}", key.table);
    }
    assert!(copy.gate.seq() > commit);
}
