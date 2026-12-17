//! A pack's record kind that turns `Holders` and back by a declaration-only upgrade, through the
//! production Gate alone (`Gate::open`, `Gate::call`) on a vault in a folder: the word sums move
//! that kind's records out of the open facet, and back, in the moment of the Owner's
//! `pack.accept_upgrade`, never before it. A build that links a new declaration changes no kind
//! until the Owner accepts it, a narrowing as a widening; a running Gate whose build still links
//! the older declaration refiles at the accept; a pack that is not compiled in refiles the same
//! way. Each step is read on the word sums (`View::word_index`) of the snapshot taken right after
//! it and through `memory.search`, as the Owner and as an outsider who may read.
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::{Holder, powers};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::core_body::part_a::memory::{
    PUT_RECORD, PutRecordInput, SEARCH, SearchHit, SearchQuery,
};
use core_gate::core_body::part_b::people::{InviteArgs, Invited};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Receipt, Times};
use core_grant::fold::Give;
use core_grant::{GrantKind, Reach};
use core_memory::index::term_id;
use core_pack::PackState;
use core_pack::verbs::{ACCEPT_UPGRADE, INSTALL};
use core_pack_api::{ActInput, BodyForm, Declaration, PlaceFrom, Version};
use core_people::{PersonKind, Presented};
use core_rows::memory::{Source, TABLE_RECORD};
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{KindDecl, ReaderRule, RowKey, Shape, View};
use core_secret::{KeyHandle, Keystore};
use std::cell::Cell;

/// The test's pack: its sightings stay open; its margin notes turn `Holders` and back.
const FIELDBOOK: Name = Name::new("fieldbook");
const SIGHTING: Name = Name::new("fieldbook.sighting");
const MARGIN: Name = Name::new("fieldbook.margin");
/// The word every record of the sample holds.
const TERM: &str = "kingfisher";

const FIRST: Version = Version::new(1, 0, 0);
const NARROWED: Version = Version::new(1, 1, 0);
const WIDENED: Version = Version::new(1, 2, 0);

/// The fieldbook at `version`: two kinds of record whose words the word index holds; the
/// sightings declare no reader, the margin notes are read by `margin`.
fn fieldbook(version: Version, margin: ReaderRule) -> Declaration {
    let mut d = Declaration::new(FIELDBOOK, version);
    d.body = BodyForm::Compiled;
    for (name, readers) in [(SIGHTING, ReaderRule::Undeclared), (MARGIN, margin)] {
        let mut kind = KindDecl::new(name, TABLE_RECORD, Shape::Record).read_by(readers);
        kind.indexed.words = true;
        d.kinds.push(kind);
    }
    d
}

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

/// The world the records are kept in and the outsider may read.
fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.word_sums_e2e"), &[b"home"]))
}

/// A vault in a folder that a host opens again and again under the build it runs, and a clock
/// that only goes on.
struct Vault {
    dir: tempfile::TempDir,
    clock: Cell<u64>,
}

impl Vault {
    fn new() -> Vault {
        Vault {
            dir: tempfile::tempdir().expect("a temporary folder"),
            clock: Cell::new(1_000),
        }
    }

    /// The next moment, later than every one before.
    fn next(&self) -> u64 {
        self.clock.set(self.clock.get() + 10);
        self.clock.get()
    }

    /// `Gate::open` of the folder as a host opens it, with the Owner's key (start A: the first
    /// open roots the vault), under a build that compiles in `compiled`.
    fn open(&self, compiled: Vec<Declaration>) -> Gate {
        let keys = self.dir.path().join("keys");
        let args = OpenArgs {
            store: StoreAt::Folder(self.dir.path().join("vault")),
            keystore: Keystore::open(&keys).expect("the keystore opens"),
            compiled,
            bodies: Vec::new(),
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".to_string(),
            times: at(self.next()),
        };
        Gate::open(args).unwrap_or_else(|refusal| panic!("the vault opens: {refusal}"))
    }
}

/// The request of `verb` at `place`; its frame names the place when the verb takes it from there.
fn request(gate: &Gate, ms: u64, verb: &Name, args: Vec<u8>, place: Place) -> CallReq {
    let entry = gate.tables.verbs.get(verb).expect("a verb in force");
    let frame = ActInput {
        place: (entry.decl.place == PlaceFrom::Input).then_some(place),
        args,
        ..ActInput::default()
    };
    CallReq {
        call: CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]),
        verb: verb.clone(),
        input: frame.encode(),
        presented: Presented::OneMachine,
        for_whom: None,
        place,
    }
}

/// The Owner's call, proved by the key this machine keeps for the Owner.
fn as_owner(
    gate: &mut Gate,
    vault: &Vault,
    verb: &Name,
    args: Vec<u8>,
    place: Place,
) -> CallAnswer {
    let ms = vault.next();
    let mut req = request(gate, ms, verb, args, place);
    req.presented = gate
        .present_signing_key(req.call, at(ms))
        .expect("this machine keeps the Owner's key");
    gate.call(req, at(ms))
}

fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    match answer {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("the act was not done: {other:?}"),
    }
}

fn decoded<T: serde::de::DeserializeOwned>(answer: CallAnswer) -> T {
    postcard::from_bytes(&done(answer).0).expect("the answer's form")
}

fn sorted(mut rows: Vec<RowKey>) -> Vec<RowKey> {
    rows.sort();
    rows
}

/// A person the Owner invited and gave the power to read at home, with their own device's key.
struct Outsider {
    device: Keystore,
    key: KeyHandle,
}

impl Outsider {
    /// Invited by a link, joined on their own device's proof, given a Grant to read at home.
    fn admitted(gate: &mut Gate, vault: &Vault) -> Outsider {
        let invite = InviteArgs {
            kind: PersonKind::Human,
            label: "Outsider".into(),
            lasts: 86_400_000,
            by_link: true,
            asks_account: false,
        };
        let invite = postcard::to_allocvec(&invite).expect("the invitation encodes");
        let people_invite = Name::new("people.invite");
        let handed: HandedValue =
            decoded(as_owner(gate, vault, &people_invite, invite, vault_place()));
        let invited: Invited = postcard::from_bytes(&handed.answer).expect("the invitation");
        let secret: [u8; 32] = handed.value.as_slice().try_into().expect("a link's secret");
        let mut device = Keystore::in_memory();
        let key = device.generate();
        let ms = vault.next();
        let invitation = invited.invitation;
        let joined = accept_on_own_proof(
            gate,
            &device,
            &key,
            invitation,
            secret,
            "joins",
            vault_place(),
            at(ms),
        );
        done(joined.expect("the accept is prepared"));
        let give = Give {
            holder: Holder::person(invited.person),
            role: None,
            powers: [powers::READ].into_iter().collect(),
            reach: Reach::At(home()),
            kind: GrantKind::Ordinary,
            line_maxima: Default::default(),
            widens: None,
        };
        let give = postcard::to_allocvec(&give).expect("the Grant encodes");
        done(as_owner(
            gate,
            vault,
            &Name::new("grant.give"),
            give,
            vault_place(),
        ));
        Outsider { device, key }
    }

    /// The outsider's call, proved by the key of their own device.
    fn call(
        &self,
        gate: &mut Gate,
        vault: &Vault,
        verb: &Name,
        args: Vec<u8>,
        place: Place,
    ) -> CallAnswer {
        let ms = vault.next();
        let mut req = request(gate, ms, verb, args, place);
        let message = gate.challenge_for(req.call, at(ms)).message();
        let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
        let signature = self
            .device
            .sign(&self.key, purpose, &message)
            .expect("the device signs");
        let key = self.device.public(&self.key).expect("the device's key");
        req.presented = Presented::Key { key, signature };
        gate.call(req, at(ms))
    }
}

/// The Owner's `pack.install`: with Pack's hold of code off (its default) the fieldbook is active
/// at once.
fn install(gate: &mut Gate, vault: &Vault, decl: &Declaration) {
    done(as_owner(
        gate,
        vault,
        &INSTALL,
        decl.encode(),
        vault_place(),
    ));
    assert_eq!(in_force(gate, vault), (PackState::Active, decl.version));
}

/// The Owner's `pack.accept_upgrade` of `decl`: ONE commit, after which the table of kinds the
/// Store is handed takes no number. Gives that commit's number.
fn accept(gate: &mut Gate, vault: &Vault, decl: &Declaration) -> u64 {
    let before = gate.seq();
    let (_, receipt) = done(as_owner(
        gate,
        vault,
        &ACCEPT_UPGRADE,
        decl.encode(),
        vault_place(),
    ));
    assert_eq!(receipt.verb, ACCEPT_UPGRADE);
    assert_eq!(gate.seq(), before + 1, "the accept is one commit");
    assert_eq!(in_force(gate, vault), (PackState::Active, decl.version));
    gate.seq()
}

/// The state of the fieldbook's catalogue row and the version of its pin in force.
fn in_force(gate: &Gate, vault: &Vault) -> (PackState, Version) {
    let read = gate.read_state(at(vault.next()));
    let found = core_pack::read_row(&read.snapshot, &FIELDBOOK).expect("the catalogue reads");
    let (_, row) = found.expect("the fieldbook is installed");
    (
        row.state,
        row.pin_in_force().expect("a pin in force").version,
    )
}

/// The packs `Gate::changed_packs` names: each with the version in force and the one linked.
fn changed(gate: &Gate) -> Vec<(Name, Version, Version)> {
    let changed = gate.changed_packs().into_iter();
    changed.map(|c| (c.pack, c.in_force, c.linked)).collect()
}

/// The records the tests search, each naming the term, kept by the Owner at home through
/// `memory.put_record`: sightings (their kind stays open) and margin notes (theirs turns).
struct Sample {
    sightings: Vec<RowKey>,
    margins: Vec<RowKey>,
}

impl Sample {
    fn written(gate: &mut Gate, vault: &Vault) -> Sample {
        let sightings = [
            "a kingfisher on the willow by the weir",
            "the kingfisher dived twice at first light",
        ];
        let margins = [
            "kingfisher nest under the bank, keep it quiet",
            "the kingfisher came back to the bank at dusk",
        ];
        let sightings = sightings.map(|text| put(gate, vault, &SIGHTING, text));
        let margins = margins.map(|text| put(gate, vault, &MARGIN, text));
        Sample {
            sightings: sorted(sightings.to_vec()),
            margins: sorted(margins.to_vec()),
        }
    }

    fn all(&self) -> Vec<RowKey> {
        sorted([self.sightings.clone(), self.margins.clone()].concat())
    }
}

/// The Owner keeps a record of `kind` at home; its key.
fn put(gate: &mut Gate, vault: &Vault, kind: &Name, text: &str) -> RowKey {
    let record = PutRecordInput {
        kind: kind.clone(),
        text: text.to_string(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: Vec::new(),
    };
    let args = postcard::to_allocvec(&record).expect("the record encodes");
    decoded(as_owner(gate, vault, &PUT_RECORD, args, home()))
}

/// The rows whose postings of the term the word sums file in an open facet (held by no one,
/// nothing individual), then in every other facet.
fn filed(view: &dyn View) -> [Vec<RowKey>; 2] {
    let index = view
        .word_index()
        .expect("a whole snapshot has its word sums");
    let term = term_id(TERM);
    let mut sides: [Vec<RowKey>; 2] = Default::default();
    for (facet, counts) in index.facets() {
        let side = &mut sides[usize::from(facet.held_by.is_some() || facet.individual)];
        for run in counts.runs(&term) {
            side.extend(run.rows.map(|(_, row)| row.clone()));
        }
    }
    sides.map(sorted)
}

/// The records `memory.search` finds for the term at home: as the Owner, then as the outsider.
fn found(gate: &mut Gate, vault: &Vault, outsider: &Outsider) -> [Vec<RowKey>; 2] {
    let query = SearchQuery {
        words: Some(TERM.to_string()),
        vector: None,
        tables: vec![TABLE_RECORD],
        limit: 0,
    };
    let args = postcard::to_allocvec(&query).expect("the query encodes");
    let by_owner = as_owner(gate, vault, &SEARCH, args.clone(), home());
    let by_outsider = outsider.call(gate, vault, &SEARCH, args, home());
    [by_owner, by_outsider].map(|answer| {
        let hits: Vec<SearchHit> = decoded(answer);
        sorted(hits.into_iter().map(|hit| hit.key).collect())
    })
}

/// Where a step leaves the margin notes.
#[derive(Clone, Copy, Debug)]
enum Margins {
    /// Their kind declares no reader: their words are in an open facet, and both readers find them.
    Open,
    /// Their kind is read by its holders and no holders list names anyone (they were written
    /// before): their words are out of the open facets, and neither reader's search finds them.
    Held,
}

/// What a step leaves, read on the snapshot taken right after it, at the commit `seq`, then
/// through `memory.search` as the Owner and as the outsider, then in the Gate's table of kinds.
fn check(
    gate: &mut Gate,
    vault: &Vault,
    who: &Outsider,
    sample: &Sample,
    margins: Margins,
    seq: u64,
    step: &str,
) {
    let read = gate.read_state(at(vault.next()));
    assert_eq!(read.snapshot.seq(), seq, "{step}: the moment read");
    let (readers, open, held) = match margins {
        Margins::Open => (ReaderRule::Undeclared, sample.all(), Vec::new()),
        Margins::Held => (
            ReaderRule::Holders,
            sample.sightings.clone(),
            sample.margins.clone(),
        ),
    };
    assert_eq!(
        filed(&read.snapshot),
        [open.clone(), held],
        "{step}: the word sums"
    );
    let [by_owner, by_outsider] = found(gate, vault, who);
    assert_eq!(by_owner, open, "{step}: the Owner's memory.search");
    assert_eq!(by_outsider, open, "{step}: the outsider's memory.search");
    let rule = gate.tables.kinds.get(&MARGIN).map(|kind| kind.readers);
    assert_eq!(
        rule,
        Some(readers),
        "{step}: the margin notes' kind in force"
    );
}

/// Step 1 of the row: the build of a compiled pack links a narrowed declaration, then a widened
/// one; each comes into force, and refiles, only at the Owner's `pack.accept_upgrade`.
#[test]
fn a_compiled_packs_new_build_refiles_only_at_the_owners_accept_narrowing_then_widening() {
    let vault = Vault::new();
    let first = fieldbook(FIRST, ReaderRule::Undeclared);
    let mut gate = vault.open(vec![first.clone()]);
    install(&mut gate, &vault, &first);
    let outsider = Outsider::admitted(&mut gate, &vault);
    let sample = Sample::written(&mut gate, &vault);
    let seq = gate.seq();
    check(
        &mut gate,
        &vault,
        &outsider,
        &sample,
        Margins::Open,
        seq,
        "the first declaration",
    );
    drop(gate);

    // A build that links the narrowed declaration: changed, and nothing refiled before the accept.
    let narrowed = fieldbook(NARROWED, ReaderRule::Holders);
    let mut gate = vault.open(vec![narrowed.clone()]);
    assert_eq!(changed(&gate), [(FIELDBOOK, FIRST, NARROWED)]);
    let seq = gate.seq();
    check(
        &mut gate,
        &vault,
        &outsider,
        &sample,
        Margins::Open,
        seq,
        "the narrowed build",
    );
    let seq = accept(&mut gate, &vault, &narrowed);
    assert_eq!(changed(&gate), []);
    check(
        &mut gate,
        &vault,
        &outsider,
        &sample,
        Margins::Held,
        seq,
        "the narrowing accepted",
    );
    drop(gate);

    // Opened again under the same build: the journal's replay keeps the refiled facets.
    let mut gate = vault.open(vec![narrowed]);
    assert_eq!(changed(&gate), []);
    let seq = gate.seq();
    check(
        &mut gate,
        &vault,
        &outsider,
        &sample,
        Margins::Held,
        seq,
        "the narrowing reopened",
    );
    drop(gate);

    // A build that links the widened declaration: changed, and no held row leaks into an open
    // facet before the accept.
    let widened = fieldbook(WIDENED, ReaderRule::Undeclared);
    let mut gate = vault.open(vec![widened.clone()]);
    assert_eq!(changed(&gate), [(FIELDBOOK, NARROWED, WIDENED)]);
    let seq = gate.seq();
    check(
        &mut gate,
        &vault,
        &outsider,
        &sample,
        Margins::Held,
        seq,
        "the widened build",
    );
    let seq = accept(&mut gate, &vault, &widened);
    assert_eq!(changed(&gate), []);
    check(
        &mut gate,
        &vault,
        &outsider,
        &sample,
        Margins::Open,
        seq,
        "the widening accepted",
    );
}

/// Step 2 of the row: the Owner accepts the narrowed declaration on a Gate that runs on, its
/// build still linking the first one.
#[test]
fn a_running_gate_whose_build_links_the_older_declaration_refiles_at_the_owners_accept() {
    let vault = Vault::new();
    let first = fieldbook(FIRST, ReaderRule::Undeclared);
    let mut gate = vault.open(vec![first.clone()]);
    install(&mut gate, &vault, &first);
    let outsider = Outsider::admitted(&mut gate, &vault);
    let sample = Sample::written(&mut gate, &vault);
    let seq = gate.seq();
    check(
        &mut gate,
        &vault,
        &outsider,
        &sample,
        Margins::Open,
        seq,
        "the first declaration",
    );

    let narrowed = fieldbook(NARROWED, ReaderRule::Holders);
    let seq = accept(&mut gate, &vault, &narrowed);
    assert_eq!(
        changed(&gate),
        [(FIELDBOOK, NARROWED, FIRST)],
        "the build links the first"
    );
    check(
        &mut gate,
        &vault,
        &outsider,
        &sample,
        Margins::Held,
        seq,
        "accepted on the running Gate",
    );
}

/// Step 3 of the row: a pack that is not compiled in, installed and upgraded through `Gate::call`
/// alone, narrowed and then widened.
#[test]
fn an_installed_pack_that_is_not_compiled_in_refiles_at_each_accept() {
    let vault = Vault::new();
    let mut gate = vault.open(Vec::new());
    install(&mut gate, &vault, &fieldbook(FIRST, ReaderRule::Undeclared));
    let outsider = Outsider::admitted(&mut gate, &vault);
    let sample = Sample::written(&mut gate, &vault);
    let seq = gate.seq();
    check(
        &mut gate,
        &vault,
        &outsider,
        &sample,
        Margins::Open,
        seq,
        "the first declaration",
    );

    let seq = accept(&mut gate, &vault, &fieldbook(NARROWED, ReaderRule::Holders));
    check(
        &mut gate,
        &vault,
        &outsider,
        &sample,
        Margins::Held,
        seq,
        "the narrowing accepted",
    );
    let seq = accept(
        &mut gate,
        &vault,
        &fieldbook(WIDENED, ReaderRule::Undeclared),
    );
    check(
        &mut gate,
        &vault,
        &outsider,
        &sample,
        Margins::Open,
        seq,
        "the widening accepted",
    );
}
