//! End-to-end Gate tests for Objective 20 row `owner-key-access-log`:
//! migrating `memory.owner_access` to `CoreFacts::owner_access()` under
//! `memory.owner_open.owner_access` while preserving named-holder access,
//! closed-empty responses, held-word isolation, and zero notice/ask side effects.
//!
//! Since the row `owner-reads-write-no-access-record` the Owner's reads write no record: the matrix
//! of who may read the log is held on records that stood before (`Env::record_stood`).

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{
    Author, Mode, ModeRow, Reply, Subject, TABLE_ASK, WORK_NOTICE, Whom, classes::REVERSIBLE_WORK,
};
use core_decls::grant::{
    GrantId, GrantKind, Holder, Reach, owner_open_key, owner_open_setting_basis, pack_holder,
    powers,
};
use core_decls::setting::{SlotValue, Value};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::commit::{commit_at, read_receipt};
use core_gate::core_body::part_a::memory::{
    OWNER_ACCESS as VERB_MEMORY_OWNER_ACCESS, PUT_RECORD as VERB_MEMORY_PUT_RECORD, PutRecordInput,
    READ_ROW as VERB_MEMORY_READ_ROW, SeenRow,
};
use core_gate::core_body::part_b::{
    checkin::{AnswerArgs, ModeChange, OpenAskSeen},
    people::{InviteArgs, Invited},
};
use core_gate::open::{OpenArgs, Start, StoreAt, plan_of, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Origin, Ports, Receipt, ReceiptEnd, Times};
use core_grant::fold::{Give, TakeBack};
use core_grant::judge::setting_key_power;
use core_memory::shapes::record_id;
use core_memory::stored::Body;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome,
    HookPoint, InnerCall, Pin, VerbDecl, Version,
};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::memory::{
    OwnerAccess, OwnerAct, RecordBody, Source, TABLE_HOLDERS, TABLE_OWNER_ACCESS, TABLE_RECORD,
    Writer, WriterClass, record_key,
};
use core_rows::scope::{Moment, Place};
use core_rows::store::{KindDecl, ReaderRule, RowKey, Shape, View};
use core_secret::{KeyHandle, Keystore};
use core_setting::{ReadAt, SettingPlace};
use core_vault::SignedAct;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Arc;

const PACK: Name = Name::new("access_log_probe");
const KIND_HELD_NOTE: Name = Name::new("access_log_probe.held_note");
const KIND_OPEN_NOTE: Name = Name::new("access_log_probe.open_note");
const VERB_NESTED_ACCESS_LOG: Name = Name::new("access_log_probe.nested_access_log");
const TEST_P: Purpose = Purpose::new("test.owner_key_access_log");

#[derive(Clone, Copy, Debug)]
enum QueryForm {
    AllRows,
    RowA,
    RowB,
}

impl QueryForm {
    const ALL: [Self; 3] = [Self::AllRows, Self::RowA, Self::RowB];

    fn arg(self, row_a: &RowKey, row_b: &RowKey) -> Option<RowKey> {
        match self {
            Self::AllRows => None,
            Self::RowA => Some(row_a.clone()),
            Self::RowB => Some(row_b.clone()),
        }
    }
}

fn fixture_decl() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![
        KindDecl {
            readers: ReaderRule::Holders,
            ..KindDecl::new(KIND_HELD_NOTE, TABLE_RECORD, Shape::Record)
        },
        KindDecl::new(KIND_OPEN_NOTE, TABLE_RECORD, Shape::Record),
    ];
    d.verbs = vec![VerbDecl::read(
        VERB_NESTED_ACCESS_LOG,
        Name::new("access_log_probe.ask"),
        Name::new("access_log_probe.records"),
    )];
    d.grant_asked.powers.insert(powers::READ);
    d
}

struct ProbeBody(Pin);

impl CompiledBody for ProbeBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input).expect("frame decodes");
        if *name == VERB_NESTED_ACCESS_LOG {
            let nested_in = ActInput {
                args: frame.args,
                ..ActInput::default()
            }
            .encode();
            return match core.call_verb(&VERB_MEMORY_OWNER_ACCESS, &nested_in) {
                InnerCall::Done(output) => Ok(Answer {
                    output,
                    ..Answer::default()
                }),
                InnerCall::Refused(r) => Err(r),
                other => panic!("unexpected nested memory.owner_access reply: {other:?}"),
            };
        }
        Err(Refusal::new(
            Name::new("access_log_probe.unknown"),
            "unknown probe verb",
        ))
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

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn world(label: &str) -> Place {
    Place::whole_world(Id::of(TEST_P, &[label.as_bytes()]))
}

struct Device {
    id: PersonId,
    keys: Keystore,
    key: KeyHandle,
}

impl Device {
    fn holder(&self) -> Holder {
        Holder::person(self.id)
    }

    fn present(&self, gate: &Gate, call: CallId, t: Times) -> Presented {
        let message = gate.challenge_for(call, t).message();
        let pub_key = self.keys.public(&self.key).expect("public key");
        let signature = self
            .keys
            .sign(
                &self.key,
                core_people::proof::PURPOSE_CALLER_PROOF,
                &message,
            )
            .expect("signs challenge");
        Presented::Key {
            key: pub_key,
            signature,
        }
    }
}

struct Env {
    gate: Gate,
    owner_id: PersonId,
    clock: u64,
}

impl Env {
    fn new() -> Self {
        let decl = fixture_decl();
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(ProbeBody(decl.pin()));
        let gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: vec![decl.clone()],
            bodies: vec![body],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Mira".into(),
            times: at(1_000),
        })
        .expect("gate opens");
        let owner_id = gate.first_person().expect("first person");
        let mut env = Self {
            gate,
            owner_id,
            clock: 1_100,
        };
        env.owner_done_raw(Name::new("pack.install"), decl.encode(), vault_place());
        let report = env.tick();
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        env
    }

    fn next_time(&mut self) -> Times {
        self.clock += 100;
        at(self.clock)
    }

    fn tick(&mut self) -> core_gate::tick::TickReport {
        let t = self.next_time();
        self.gate.tick(t, TickBudget::default())
    }

    fn owner_grant_id(&self) -> GrantId {
        self.gate
            .folded
            .grant
            .standing_of(&Holder::person(self.owner_id))
            .into_iter()
            .find(|g| core_grant::judge::is_owner_grant(g))
            .expect("owner standing grant")
            .id
    }

    fn owner_call_framed(
        &mut self,
        label: &str,
        verb: Name,
        frame: ActInput,
        place: Place,
        t: Times,
    ) -> CallAnswer {
        let call = CallId::of(&[label.as_bytes(), verb.as_str().as_bytes()]);
        let presented = self
            .gate
            .present_signing_key(call, t)
            .unwrap_or(Presented::OneMachine);
        self.gate.call(
            CallReq {
                call,
                verb,
                input: frame.encode(),
                presented,
                for_whom: None,
                place,
            },
            t,
        )
    }

    fn owner_done_raw(&mut self, verb: Name, args: Vec<u8>, place: Place) -> (Vec<u8>, Receipt) {
        let t = self.next_time();
        let label = format!("owner-{}-{}", verb, t.recording.0);
        let frame = ActInput {
            args,
            ..ActInput::default()
        };
        match self.owner_call_framed(&label, verb, frame, place, t) {
            CallAnswer::Done { output, receipt } => (output, receipt),
            other => panic!("expected owner Done, got {other:?}"),
        }
    }

    fn owner_done<A: Serialize>(
        &mut self,
        verb: Name,
        args: &A,
        place: Place,
    ) -> (Vec<u8>, Receipt) {
        let bytes = postcard::to_allocvec(args).expect("encodes");
        self.owner_done_raw(verb, bytes, place)
    }

    fn device_call_framed(
        &mut self,
        who: &Device,
        call: CallId,
        verb: Name,
        frame: ActInput,
        place: Place,
        for_whom: Option<Holder>,
        t: Times,
    ) -> CallAnswer {
        let mut req = CallReq {
            call,
            verb,
            input: frame.encode(),
            presented: who.present(&self.gate, call, t),
            for_whom,
            place,
        };
        let first = self.gate.call(req.clone(), t);
        if let CallAnswer::Refused { refusal, .. } = &first
            && refusal.word == core_gate::words::SIGN_THIS_FIRST
        {
            let frames = self.gate.acts_to_sign(call, &req.presented, t);
            let signed: Vec<SignedAct> = frames
                .into_iter()
                .map(|f| SignedAct::sign(f, &who.keys, &who.key).expect("device signs"))
                .collect();
            self.gate.hand_signed_acts(call, signed);
            req.presented = who.present(&self.gate, call, t);
            return self.gate.call(req, t);
        }
        first
    }

    fn device_call<A: Serialize>(
        &mut self,
        who: &Device,
        verb: Name,
        args: &A,
        place: Place,
        for_whom: Option<Holder>,
    ) -> CallAnswer {
        let t = self.next_time();
        let call = CallId::of(&[
            who.id.0.as_bytes(),
            verb.as_str().as_bytes(),
            &t.recording.0.to_le_bytes(),
        ]);
        let frame = ActInput {
            args: postcard::to_allocvec(args).expect("encodes"),
            ..ActInput::default()
        };
        self.device_call_framed(who, call, verb, frame, place, for_whom, t)
    }

    fn device_call_at_input_place<A: Serialize>(
        &mut self,
        who: &Device,
        verb: Name,
        args: &A,
        place: Place,
    ) -> CallAnswer {
        let t = self.next_time();
        let call = CallId::of(&[
            who.id.0.as_bytes(),
            verb.as_str().as_bytes(),
            &t.recording.0.to_le_bytes(),
        ]);
        let frame = ActInput {
            place: Some(place),
            args: postcard::to_allocvec(args).expect("encodes"),
            ..ActInput::default()
        };
        self.device_call_framed(who, call, verb, frame, place, None, t)
    }

    fn invite_person(&mut self, label: &str, kind: PersonKind) -> Device {
        let invite = InviteArgs {
            kind,
            label: label.into(),
            lasts: 86_400_000,
            by_link: true,
            asks_account: false,
        };
        let (raw, _) = self.owner_done(Name::new("people.invite"), &invite, vault_place());
        let handed: HandedValue = postcard::from_bytes(&raw).expect("handed");
        let invited: Invited = postcard::from_bytes(&handed.answer).expect("invited");
        let secret: [u8; 32] = handed.value.as_slice().try_into().expect("secret");
        let mut keys = Keystore::in_memory();
        let key = keys.generate();
        let t = self.next_time();
        let ans = accept_on_own_proof(
            &mut self.gate,
            &keys,
            &key,
            invited.invitation,
            secret,
            &format!("join-{label}"),
            vault_place(),
            t,
        )
        .expect("accepts");
        assert!(matches!(ans, CallAnswer::Done { .. }), "{ans:?}");
        Device {
            id: invited.person,
            keys,
            key,
        }
    }

    fn set_mode(&mut self, person: PersonId, mode: Mode) {
        let whom = Whom::Person(person);
        let author = Author::PolicyHolder(self.owner_id);
        let about = Subject::Class(REVERSIBLE_WORK);
        let row = ModeRow {
            id: core_checkin::mode_row_id(&about, &Reach::Vault, &whom, &author),
            about,
            at: Reach::Vault,
            whom,
            mode,
            author,
        };
        self.owner_done(
            Name::new("checkin.write_mode_row"),
            &ModeChange::Put(row),
            vault_place(),
        );
    }

    fn give(
        &mut self,
        giver: Option<&Device>,
        holder: Holder,
        powers_list: &[Name],
        reach: Reach,
        kind: GrantKind,
    ) -> GrantId {
        let give = Give {
            holder,
            role: None,
            powers: powers_list.iter().cloned().collect(),
            reach,
            kind,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        let (_, receipt) = match giver {
            None => self.owner_done(Name::new("grant.give"), &give, vault_place()),
            Some(dev) => {
                let t = self.next_time();
                let call = CallId::of(&[
                    dev.id.0.as_bytes(),
                    b"grant.give",
                    &t.recording.0.to_le_bytes(),
                ]);
                let frame = ActInput {
                    args: postcard::to_allocvec(&give).expect("encodes"),
                    ..ActInput::default()
                };
                match self.device_call_framed(
                    dev,
                    call,
                    Name::new("grant.give"),
                    frame.clone(),
                    vault_place(),
                    None,
                    t,
                ) {
                    CallAnswer::Done { output, receipt } => (output, receipt),
                    CallAnswer::Held { .. } => {
                        self.approve_one_open_ask_no_tick();
                        let t2 = self.next_time();
                        let done = match self.device_call_framed(
                            dev,
                            call,
                            Name::new("grant.give"),
                            frame,
                            vault_place(),
                            None,
                            t2,
                        ) {
                            CallAnswer::Done { output, receipt } => (output, receipt),
                            other => panic!("expected resumed grant.give Done, got {other:?}"),
                        };
                        let _ = self.tick();
                        done
                    }
                    other => panic!("expected grant.give Done or Held, got {other:?}"),
                }
            }
        };
        match receipt.acts.first() {
            Some(act_id) => GrantId::of(&[&act_id.0.to_stored()]),
            None => GrantId::of(&[&receipt.call.0.to_stored()]),
        }
    }

    fn take_back(&mut self, grant: GrantId) {
        self.owner_done(
            Name::new("grant.take_back"),
            &TakeBack { grant },
            vault_place(),
        );
    }

    fn approve_one_open_ask_no_tick(&mut self) {
        let (raw, _) = self.owner_done(Name::new("checkin.open_asks"), &(), vault_place());
        let asks: Vec<OpenAskSeen> = postcard::from_bytes(&raw).expect("open asks");
        assert_eq!(asks.len(), 1, "expected one open ask, got {asks:?}");
        let ans = AnswerArgs {
            ask: asks[0].ask,
            reply: Reply::ApproveOnce,
            proof: core_checkin::ProofKind::HolderKey,
            effect: asks[0].effect,
        };
        self.owner_done(Name::new("checkin.answer"), &ans, vault_place());
    }

    fn confirm_one_open_ask(&mut self) {
        self.approve_one_open_ask_no_tick();
        let report = self.tick();
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }

    fn owner_set_key(&mut self, key: Name, value: Value) {
        let slot = SlotValue {
            key,
            place: SettingPlace::Vault,
            value,
        };
        let t = self.next_time();
        let label = format!("set-{}", t.recording.0);
        let frame = ActInput {
            args: postcard::to_allocvec(&slot).expect("encodes"),
            ..ActInput::default()
        };
        match self.owner_call_framed(&label, Name::new("setting.set"), frame, vault_place(), t) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => self.confirm_one_open_ask(),
            other => panic!("unexpected setting.set: {other:?}"),
        }
    }

    fn put_record(
        &mut self,
        who: &Device,
        kind: Name,
        origin: &[u8],
        text: &str,
        place: Place,
    ) -> RowKey {
        let input = PutRecordInput {
            kind: kind.clone(),
            text: text.into(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: 0,
            written_from: Vec::new(),
            origin: origin.to_vec(),
        };
        let ans = self.device_call_at_input_place(who, VERB_MEMORY_PUT_RECORD, &input, place);
        let CallAnswer::Done { output, .. } = ans else {
            panic!("put_record failed: {ans:?}");
        };
        let key: RowKey = postcard::from_bytes(&output).expect("row key");
        assert_eq!(key, record_key(record_id(&kind, origin)));
        key
    }

    /// A record of an Owner's read as a standing vault keeps it (the Gate writes none now): it lands
    /// by the Gate's own commit in the Owner's name, and names the call of the receipt handed back.
    fn record_stood(&mut self, row: &RowKey, place: Place) -> Receipt {
        let t = self.next_time();
        let call = CallId::of(&[b"a read recorded before", &t.recording.0.to_be_bytes()]);
        let record = OwnerAccess {
            row: row.clone(),
            act: OwnerAct::Read,
            at: t.recording,
            call: call.0,
        };
        let step = core_memory::owner_access_step(&record, place);
        let owner = Holder::person(self.owner_id);
        let (verb, end) = (VERB_MEMORY_READ_ROW, ReceiptEnd::Applied);
        let plan = plan_of(call, verb, owner, Origin::Host, end, step);
        let landed = commit_at(&mut self.gate, plan, t);
        landed.expect("the record lands").receipt
    }

    fn table_scan_records(&self, row: Option<&RowKey>) -> Vec<OwnerAccess> {
        let snap = self.gate.store.snapshot();
        let via_helper = core_memory::owner_access_of(&snap, row);
        let via_raw_scan: Vec<OwnerAccess> = snap
            .scan(&TABLE_OWNER_ACCESS, b"")
            .into_iter()
            .filter_map(|(_, stored)| stored.body::<OwnerAccess>())
            .filter(|rec| row.is_none_or(|target| rec.row == *target))
            .collect();
        assert_eq!(
            via_helper, via_raw_scan,
            "core_memory::owner_access_of must match direct TABLE_OWNER_ACCESS scan in key order"
        );
        via_helper
    }

    fn notice_and_ask_counts(&self) -> (usize, usize) {
        let snap = self.gate.store.snapshot();
        (
            snap.markers(&WORK_NOTICE).len(),
            snap.scan(&TABLE_ASK, b"").len(),
        )
    }

    fn setting_bool_in_force(&self, key: &Name) -> bool {
        let snap = self.gate.store.snapshot();
        let in_force =
            core_setting::value_in_force(&snap, &self.gate.tables.keys, key, &ReadAt::vault())
                .expect("setting value in force");
        match in_force.value {
            Value::Bool(b) => b,
            other => panic!("expected Bool setting value for {key}, got {other:?}"),
        }
    }

    fn assert_read_row_miss(&mut self, who: &Device, row: &RowKey, place: Place) {
        let ans = self.device_call(who, VERB_MEMORY_READ_ROW, row, place, None);
        let CallAnswer::Done { output, .. } = ans else {
            panic!("memory.read_row should answer Done(None), got {ans:?}");
        };
        let seen: Option<SeenRow> = postcard::from_bytes(&output).expect("Option<SeenRow>");
        assert!(
            seen.is_none(),
            "opening memory.owner_access must never reveal held words via memory.read_row"
        );
    }

    fn assert_stored_receipt(
        &self,
        receipt: &Receipt,
        expected_actor: Holder,
        expected_for_whom: Holder,
        expected_verb: &Name,
        expected_under: &[Id],
    ) {
        let snap = self.gate.store.snapshot();
        let stored = read_receipt(&snap, &receipt.id).expect("stored receipt");
        assert_eq!(
            &stored, receipt,
            "committed receipt matches returned receipt"
        );
        assert_eq!(stored.verb, *expected_verb);
        assert_eq!(stored.actor, expected_actor);
        assert_eq!(stored.for_whom, expected_for_whom);
        assert_eq!(stored.end, ReceiptEnd::Applied);
        assert_eq!(stored.word, None);
        assert_eq!(stored.under, expected_under);
    }
}

fn empty_records_bytes() -> Vec<u8> {
    postcard::to_allocvec(&Vec::<OwnerAccess>::new()).expect("empty records encode")
}

fn decode_records(bytes: &[u8]) -> Vec<OwnerAccess> {
    postcard::from_bytes(bytes).expect("Vec<OwnerAccess>")
}

/// `raw`, the answer of a `memory.read_row`, gives the held note at `row` as `holder` wrote it: the
/// key asked for, the holder's name on it and the holder's own words. Another's note fails here.
fn assert_given_note(raw: &[u8], row: &RowKey, holder: &Device, text: &str, place: Place) {
    let seen: Option<SeenRow> = postcard::from_bytes(raw).expect("Option<SeenRow>");
    let seen = seen.expect("the held row is given");
    let written = RecordBody {
        text: text.into(),
        fields: BTreeMap::new(),
        writer: Writer {
            id: holder.id.0,
            class: WriterClass::Human,
        },
        source: Source::UserStated,
        level: 0,
    };
    assert_eq!(seen.key, *row, "the row asked for is given");
    assert_eq!(seen.row.kind, KIND_HELD_NOTE, "a held note is given");
    assert_eq!(seen.row.place, place, "the note is given at its place");
    assert_eq!(seen.row.stamp.who, holder.id.0, "its holder wrote it");
    let given = seen.row.body::<RecordBody>();
    assert_eq!(given, Some(written), "the note is given as written");
}

#[test]
fn owner_key_access_log() {
    let mut env = Env::new();
    let home = world("home");
    let key = owner_open_key(VERB_MEMORY_OWNER_ACCESS.as_str()).expect("owner_open key");
    assert_eq!(key, Name::new("memory.owner_open.owner_access"));
    let open_power = setting_key_power(&key).expect("setting key power");
    assert_eq!(
        open_power,
        Name::new("setting.key.memory.owner_open.owner_access")
    );
    let sibling_key = owner_open_key("vault.receipts").expect("sibling key");
    let sibling_power = setting_key_power(&sibling_key).expect("sibling power");
    let setting_basis = owner_open_setting_basis(&key);
    let empty_bytes = empty_records_bytes();

    // Default value of K is false (Owner-only).
    assert!(
        !env.setting_bool_in_force(&key),
        "memory.owner_open.owner_access defaults to false"
    );

    // Pack needs ordinary READ power for nested call tests.
    env.give(
        None,
        pack_holder(&PACK),
        &[powers::READ],
        Reach::Vault,
        GrantKind::Ordinary,
    );

    // Invite two distinct holders (Nadia, Tomas), an unrelated reader (Clara),
    // a non-Owner delegate (Marek), and an eligible Agent (Scout).
    let nadia = env.invite_person("Nadia", PersonKind::Human);
    let tomas = env.invite_person("Tomas", PersonKind::Human);
    let clara = env.invite_person("Clara", PersonKind::Human);
    let marek = env.invite_person("Marek", PersonKind::Human);
    let scout = env.invite_person("Scout", PersonKind::Agent);
    for dev in [&nadia, &tomas, &clara, &marek, &scout] {
        env.set_mode(dev.id, Mode::NeverAsk);
    }

    let nadia_ord = env.give(
        None,
        nadia.holder(),
        &[powers::READ, powers::WORK, VERB_NESTED_ACCESS_LOG],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let _tomas_ord = env.give(
        None,
        tomas.holder(),
        &[powers::READ, powers::WORK],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let clara_ord = env.give(
        None,
        clara.holder(),
        &[
            powers::READ,
            VERB_NESTED_ACCESS_LOG,
            Name::new("setting.set"),
        ],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let scout_ord = env.give(
        None,
        scout.holder(),
        &[powers::READ],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let _marek_ord = env.give(
        None,
        marek.holder(),
        &[powers::GIVE, open_power.clone()],
        Reach::Vault,
        GrantKind::Ordinary,
    );

    // Holders write two distinct held rows, plus one public row to prove ordinary read power stands.
    let row_a = env.put_record(
        &nadia,
        KIND_HELD_NOTE,
        b"held-note-a",
        "Nadia private diary words",
        home,
    );
    let row_b = env.put_record(
        &tomas,
        KIND_HELD_NOTE,
        b"held-note-b",
        "Tomas private journal words",
        home,
    );
    let open_row = env.put_record(
        &nadia,
        KIND_OPEN_NOTE,
        b"open-note-1",
        "shared room notice",
        home,
    );
    assert_ne!(row_a, row_b);

    // Verify TABLE_HOLDERS records Nadia as holder of row_a and Tomas as holder of row_b.
    {
        let snap = env.gate.store.snapshot();
        assert!(!snap.scan(&TABLE_HOLDERS, b"").is_empty());
        let h_a = core_memory::holders_of(&snap, &row_a).expect("row_a holders");
        let h_b = core_memory::holders_of(&snap, &row_b).expect("row_b holders");
        assert!(h_a.names_person(nadia.id.0));
        assert!(!h_a.names_person(tomas.id.0));
        assert!(!h_a.names_person(clara.id.0));
        assert!(h_b.names_person(tomas.id.0));
        assert!(!h_b.names_person(nadia.id.0));
    }

    // Owner reads BOTH held rows via memory.read_row -> both are given, no TABLE_OWNER_ACCESS record.
    let (raw_owner_a, _) = env.owner_done(VERB_MEMORY_READ_ROW, &row_a, home);
    assert!(
        postcard::from_bytes::<Option<SeenRow>>(&raw_owner_a)
            .expect("seen row a")
            .is_some()
    );
    let nadias_words = "Nadia private diary words";
    assert_given_note(&raw_owner_a, &row_a, &nadia, nadias_words, home);
    let (raw_owner_b, _) = env.owner_done(VERB_MEMORY_READ_ROW, &row_b, home);
    assert!(
        postcard::from_bytes::<Option<SeenRow>>(&raw_owner_b)
            .expect("seen row b")
            .is_some()
    );
    let tomass_words = "Tomas private journal words";
    assert_given_note(&raw_owner_b, &row_b, &tomas, tomass_words, home);

    assert_eq!(
        env.table_scan_records(None),
        Vec::new(),
        "the Owner's reads write no access record"
    );

    // The log of a standing vault: one record per held row, written before.
    let rec_owner_a = env.record_stood(&row_a, home);
    let rec_owner_b = env.record_stood(&row_b, home);
    let initial_all = env.table_scan_records(None);
    assert_eq!(initial_all.len(), 2, "one access record per held row");
    assert!(
        initial_all
            .iter()
            .any(|r| r.row == row_a && r.act == OwnerAct::Read && r.call == rec_owner_a.call.0)
    );
    assert!(
        initial_all
            .iter()
            .any(|r| r.row == row_b && r.act == OwnerAct::Read && r.call == rec_owner_b.call.0)
    );

    // -------------------------------------------------------------------------
    // Matrix 1: Owner direct -> original result and identity, no named Grant slot.
    // -------------------------------------------------------------------------
    let owner_grant = env.owner_grant_id();
    for form in QueryForm::ALL {
        let arg = form.arg(&row_a, &row_b);
        let expected = env.table_scan_records(arg.as_ref());
        let (notices_before, asks_before) = env.notice_and_ask_counts();
        let (out, receipt) = env.owner_done(VERB_MEMORY_OWNER_ACCESS, &arg, home);
        let got = decode_records(&out);
        assert_eq!(got, expected, "Owner direct query {form:?}");
        if matches!(form, QueryForm::AllRows) {
            let mut rows_seen: Vec<RowKey> = got.iter().map(|r| r.row.clone()).collect();
            rows_seen.dedup();
            assert!(rows_seen.contains(&row_a) && rows_seen.contains(&row_b));
        } else {
            assert!(!got.is_empty(), "single-row Owner query hits");
        }
        env.assert_stored_receipt(
            &receipt,
            Holder::person(env.owner_id),
            Holder::person(env.owner_id),
            &VERB_MEMORY_OWNER_ACCESS,
            &[owner_grant.0],
        );
        assert_eq!(
            env.notice_and_ask_counts(),
            (notices_before, asks_before),
            "memory.owner_access never issues a notice or ask"
        );
    }

    // -------------------------------------------------------------------------
    // Matrix 2: Closed (no K, no Grant):
    //   - unrelated reader Clara gets exact encoded [] on ALL forms;
    //   - holder Nadia gets ONLY row_a on None & Some(row_a), and [] on Some(row_b);
    //   - agent acting for holder Nadia gets ONLY row_a (for_whom subset preserved);
    //   - non-Owner cannot set risky key K = true.
    // -------------------------------------------------------------------------
    for form in QueryForm::ALL {
        let arg = form.arg(&row_a, &row_b);
        let (notices_before, asks_before) = env.notice_and_ask_counts();
        let CallAnswer::Done { output, receipt } =
            env.device_call(&clara, VERB_MEMORY_OWNER_ACCESS, &arg, home, None)
        else {
            panic!("clara closed {form:?}");
        };
        assert_eq!(
            output, empty_bytes,
            "unrelated reader gets exact encoded [] when closed ({form:?})"
        );
        env.assert_stored_receipt(
            &receipt,
            clara.holder(),
            clara.holder(),
            &VERB_MEMORY_OWNER_ACCESS,
            &[clara_ord.0],
        );
        assert_eq!(env.notice_and_ask_counts(), (notices_before, asks_before));
    }

    // Holder Nadia (closed): sees only own row_a on None & Some(row_a), empty on Some(row_b).
    let expected_a_only = env.table_scan_records(Some(&row_a));
    assert!(!expected_a_only.is_empty());
    for (form, expected) in [
        (QueryForm::AllRows, expected_a_only.clone()),
        (QueryForm::RowA, expected_a_only.clone()),
        (QueryForm::RowB, Vec::new()),
    ] {
        let arg = form.arg(&row_a, &row_b);
        let CallAnswer::Done { output, receipt } =
            env.device_call(&nadia, VERB_MEMORY_OWNER_ACCESS, &arg, home, None)
        else {
            panic!("nadia holder closed {form:?}");
        };
        assert_eq!(
            decode_records(&output),
            expected,
            "holder subset when closed ({form:?})"
        );
        env.assert_stored_receipt(
            &receipt,
            nadia.holder(),
            nadia.holder(),
            &VERB_MEMORY_OWNER_ACCESS,
            &[nadia_ord.0],
        );
    }

    // Agent acting for holder Nadia (`for_whom: Some(nadia.holder())`) sees Nadia's held row only.
    {
        let CallAnswer::Done { output, .. } = env.device_call(
            &scout,
            VERB_MEMORY_OWNER_ACCESS,
            &None::<RowKey>,
            home,
            Some(nadia.holder()),
        ) else {
            panic!("scout acting for nadia");
        };
        assert_eq!(
            decode_records(&output),
            expected_a_only,
            "agent acting for holder retains named-holder subset"
        );
    }

    // Non-Owner attempting to set risky key K = true is refused.
    let clara_set = env.device_call(
        &clara,
        Name::new("setting.set"),
        &SlotValue {
            key: key.clone(),
            place: SettingPlace::Vault,
            value: Value::Bool(true),
        },
        vault_place(),
        None,
    );
    match clara_set {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, core_setting::words::RISKY_NEEDS_OWNER);
        }
        other => panic!("non-Owner setting K = true must be refused, got {other:?}"),
    }

    // -------------------------------------------------------------------------
    // Matrix 4 (tested before granting): Distinct non-Owner attempting to grant
    // `setting.key.<K>` stays closed.
    // -------------------------------------------------------------------------
    let _marek_grant = env.give(
        Some(&marek),
        clara.holder(),
        std::slice::from_ref(&open_power),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    for form in QueryForm::ALL {
        let arg = form.arg(&row_a, &row_b);
        let CallAnswer::Done { output, receipt } =
            env.device_call(&clara, VERB_MEMORY_OWNER_ACCESS, &arg, home, None)
        else {
            panic!("clara after non-Owner grant {form:?}");
        };
        assert_eq!(
            output, empty_bytes,
            "non-Owner Grant of setting.key.<K> must stay closed ({form:?})"
        );
        env.assert_stored_receipt(
            &receipt,
            clara.holder(),
            clara.holder(),
            &VERB_MEMORY_OWNER_ACCESS,
            &[clara_ord.0],
        );
    }

    // -------------------------------------------------------------------------
    // Matrix 3: Separate direct Owner Grant naming `setting.key.<K>` ->
    //   - Clara sees records of BOTH held rows in key order on None,
    //     and hits on Some(row_a) / Some(row_b);
    //   - Stored receipt attributes Clara, verb, and exact [clara_ord, clara_open];
    //   - Does NOT reveal held words via memory.read_row (no expanded ScopeValue);
    //   - Does NOT issue notices or asks, and does NOT append new log rows;
    //   - Nested call through pack body stays closed (directness);
    //   - Live table scan reflects newly added Owner access records dynamically.
    // -------------------------------------------------------------------------
    let clara_open = env.give(
        None,
        clara.holder(),
        std::slice::from_ref(&open_power),
        Reach::Vault,
        GrantKind::Ordinary,
    );

    let table_before_clara = env.table_scan_records(None);
    for form in QueryForm::ALL {
        let arg = form.arg(&row_a, &row_b);
        let expected = env.table_scan_records(arg.as_ref());
        let (notices_before, asks_before) = env.notice_and_ask_counts();
        let CallAnswer::Done { output, receipt } =
            env.device_call(&clara, VERB_MEMORY_OWNER_ACCESS, &arg, home, None)
        else {
            panic!("clara with direct Owner Grant {form:?}");
        };
        let got = decode_records(&output);
        assert_eq!(got, expected, "Named Grant log projection ({form:?})");
        if matches!(form, QueryForm::AllRows) {
            assert!(got.iter().any(|r| r.row == row_a));
            assert!(got.iter().any(|r| r.row == row_b));
        } else {
            assert!(!got.is_empty());
        }
        env.assert_stored_receipt(
            &receipt,
            clara.holder(),
            clara.holder(),
            &VERB_MEMORY_OWNER_ACCESS,
            &[clara_ord.0, clara_open.0],
        );
        assert_eq!(env.notice_and_ask_counts(), (notices_before, asks_before));
    }
    assert_eq!(
        env.table_scan_records(None),
        table_before_clara,
        "non-Owner reading the access log under Grant does not append new access records"
    );

    // Held words stay closed (no expanded ScopeValue).
    env.assert_read_row_miss(&clara, &row_a, home);
    env.assert_read_row_miss(&clara, &row_b, home);

    // Owner reads row_a once more -> the log stays as it was.
    let (raw_owner_a2, _) = env.owner_done(VERB_MEMORY_READ_ROW, &row_a, home);
    assert_eq!(raw_owner_a2, raw_owner_a, "the Owner is given the same row");
    assert_given_note(&raw_owner_a2, &row_a, &nadia, nadias_words, home);
    assert_eq!(
        env.table_scan_records(None),
        table_before_clara,
        "the Owner's further read appends no access record"
    );

    // Dynamic table scan proof: one more record in the log -> Clara sees it immediately.
    let rec_owner_a2 = env.record_stood(&row_a, home);
    let updated_all = env.table_scan_records(None);
    assert!(
        updated_all
            .iter()
            .any(|r| r.row == row_a && r.call == rec_owner_a2.call.0),
        "new access record present in TABLE_OWNER_ACCESS"
    );
    let CallAnswer::Done {
        output: live_out,
        receipt: live_rcpt,
    } = env.device_call(
        &clara,
        VERB_MEMORY_OWNER_ACCESS,
        &None::<RowKey>,
        home,
        None,
    )
    else {
        panic!("clara live scan");
    };
    assert_eq!(decode_records(&live_out), updated_all);
    env.assert_stored_receipt(
        &live_rcpt,
        clara.holder(),
        clara.holder(),
        &VERB_MEMORY_OWNER_ACCESS,
        &[clara_ord.0, clara_open.0],
    );

    // Nested call isolation under Named Grant (K = false):
    //   - Clara's nested call stays closed ([]),
    //   - Nadia's nested call still sees Nadia's own held row_a only.
    {
        let CallAnswer::Done { output, .. } =
            env.device_call(&clara, VERB_NESTED_ACCESS_LOG, &None::<RowKey>, home, None)
        else {
            panic!("clara nested under Grant");
        };
        assert_eq!(
            output, empty_bytes,
            "nested pack call must not inherit direct Named Grant opening"
        );
        let expected_nadia = env.table_scan_records(Some(&row_a));
        let CallAnswer::Done { output, .. } =
            env.device_call(&nadia, VERB_NESTED_ACCESS_LOG, &None::<RowKey>, home, None)
        else {
            panic!("nadia nested closed");
        };
        assert_eq!(
            decode_records(&output),
            expected_nadia,
            "holder's nested pack call retains named-holder subset"
        );
    }

    // -------------------------------------------------------------------------
    // Matrix 5: Owner takes back the Grant once -> fresh call closes while
    // ordinary `memory.read` power still stands.
    // -------------------------------------------------------------------------
    env.take_back(clara_open);
    for form in QueryForm::ALL {
        let arg = form.arg(&row_a, &row_b);
        let CallAnswer::Done { output, receipt } =
            env.device_call(&clara, VERB_MEMORY_OWNER_ACCESS, &arg, home, None)
        else {
            panic!("clara after take_back {form:?}");
        };
        assert_eq!(
            output, empty_bytes,
            "taking back Grant closes access log ({form:?})"
        );
        env.assert_stored_receipt(
            &receipt,
            clara.holder(),
            clara.holder(),
            &VERB_MEMORY_OWNER_ACCESS,
            &[clara_ord.0],
        );
    }
    // Ordinary read power still stands for non-held rows.
    let CallAnswer::Done {
        output: open_out, ..
    } = env.device_call(&clara, VERB_MEMORY_READ_ROW, &open_row, home, None)
    else {
        panic!("clara ordinary read_row after take_back");
    };
    assert!(
        postcard::from_bytes::<Option<SeenRow>>(&open_out)
            .expect("seen open row")
            .is_some(),
        "ordinary memory.read power still stands after opening Grant take-back"
    );

    // -------------------------------------------------------------------------
    // Agent direct with Named Grant (eligible person, still no held words).
    // -------------------------------------------------------------------------
    let scout_open = env.give(
        None,
        scout.holder(),
        std::slice::from_ref(&open_power),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    for form in QueryForm::ALL {
        let arg = form.arg(&row_a, &row_b);
        let expected = env.table_scan_records(arg.as_ref());
        let CallAnswer::Done { output, receipt } =
            env.device_call(&scout, VERB_MEMORY_OWNER_ACCESS, &arg, home, None)
        else {
            panic!("scout with Named Grant {form:?}");
        };
        assert_eq!(decode_records(&output), expected);
        env.assert_stored_receipt(
            &receipt,
            scout.holder(),
            scout.holder(),
            &VERB_MEMORY_OWNER_ACCESS,
            &[scout_ord.0, scout_open.0],
        );
    }
    env.assert_read_row_miss(&scout, &row_a, home);
    env.take_back(scout_open);
    let CallAnswer::Done { output, .. } = env.device_call(
        &scout,
        VERB_MEMORY_OWNER_ACCESS,
        &None::<RowKey>,
        home,
        None,
    ) else {
        panic!("scout after take_back");
    };
    assert_eq!(output, empty_bytes);

    // -------------------------------------------------------------------------
    // Matrix 7a: Sibling key separation (`vault.owner_open.receipts` Grant +
    // setting true must NOT open `memory.owner_access`).
    // -------------------------------------------------------------------------
    let clara_sibling = env.give(
        None,
        clara.holder(),
        std::slice::from_ref(&sibling_power),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    env.owner_set_key(sibling_key.clone(), Value::Bool(true));
    assert!(env.setting_bool_in_force(&sibling_key));
    for form in QueryForm::ALL {
        let arg = form.arg(&row_a, &row_b);
        let CallAnswer::Done { output, receipt } =
            env.device_call(&clara, VERB_MEMORY_OWNER_ACCESS, &arg, home, None)
        else {
            panic!("clara with sibling key {form:?}");
        };
        assert_eq!(
            output, empty_bytes,
            "sibling owner_open key must not open memory.owner_access ({form:?})"
        );
        env.assert_stored_receipt(
            &receipt,
            clara.holder(),
            clara.holder(),
            &VERB_MEMORY_OWNER_ACCESS,
            &[clara_ord.0],
        );
    }
    env.owner_set_key(sibling_key, Value::Bool(false));
    env.take_back(clara_sibling);

    // -------------------------------------------------------------------------
    // Matrix 6 (Change One): Setting `K = true` opens `memory.owner_access` for
    // eligible callers with ordinary power, recording `owner_open_setting_basis`,
    // without opening held words or issuing notices, and preserves holder self-read
    // without consuming the Setting basis. Setting `K = false` closes it again.
    // -------------------------------------------------------------------------
    env.owner_set_key(key.clone(), Value::Bool(true));
    assert!(env.setting_bool_in_force(&key));

    for form in QueryForm::ALL {
        let arg = form.arg(&row_a, &row_b);
        let expected = env.table_scan_records(arg.as_ref());
        let (notices_before, asks_before) = env.notice_and_ask_counts();
        let CallAnswer::Done { output, receipt } =
            env.device_call(&clara, VERB_MEMORY_OWNER_ACCESS, &arg, home, None)
        else {
            panic!("clara with K = true {form:?}");
        };
        assert_eq!(
            decode_records(&output),
            expected,
            "SettingOpen log projection ({form:?})"
        );
        env.assert_stored_receipt(
            &receipt,
            clara.holder(),
            clara.holder(),
            &VERB_MEMORY_OWNER_ACCESS,
            &[clara_ord.0, setting_basis],
        );
        assert_eq!(env.notice_and_ask_counts(), (notices_before, asks_before));
    }
    // Held words stay closed under K = true.
    env.assert_read_row_miss(&clara, &row_a, home);
    env.assert_read_row_miss(&clara, &row_b, home);

    // Holder Nadia querying ONLY own row_a under K = true does NOT stamp Setting basis;
    // querying None (includes Tomas's row_b) records Setting basis and returns both.
    {
        let expected_a = env.table_scan_records(Some(&row_a));
        let CallAnswer::Done { output, receipt } = env.device_call(
            &nadia,
            VERB_MEMORY_OWNER_ACCESS,
            &Some(row_a.clone()),
            home,
            None,
        ) else {
            panic!("nadia own row under K = true");
        };
        assert_eq!(decode_records(&output), expected_a);
        env.assert_stored_receipt(
            &receipt,
            nadia.holder(),
            nadia.holder(),
            &VERB_MEMORY_OWNER_ACCESS,
            &[nadia_ord.0],
        );

        let expected_all = env.table_scan_records(None);
        let CallAnswer::Done { output, receipt } = env.device_call(
            &nadia,
            VERB_MEMORY_OWNER_ACCESS,
            &None::<RowKey>,
            home,
            None,
        ) else {
            panic!("nadia all rows under K = true");
        };
        assert_eq!(decode_records(&output), expected_all);
        env.assert_stored_receipt(
            &receipt,
            nadia.holder(),
            nadia.holder(),
            &VERB_MEMORY_OWNER_ACCESS,
            &[nadia_ord.0, setting_basis],
        );
    }

    // Eligible direct Agent also succeeds under K = true with Setting basis.
    {
        let expected_all = env.table_scan_records(None);
        let CallAnswer::Done { output, receipt } = env.device_call(
            &scout,
            VERB_MEMORY_OWNER_ACCESS,
            &None::<RowKey>,
            home,
            None,
        ) else {
            panic!("scout under K = true");
        };
        assert_eq!(decode_records(&output), expected_all);
        env.assert_stored_receipt(
            &receipt,
            scout.holder(),
            scout.holder(),
            &VERB_MEMORY_OWNER_ACCESS,
            &[scout_ord.0, setting_basis],
        );
    }

    // Nested pack call succeeds under K = true (SettingOpen applies once ordinary Grants stand).
    {
        let expected_all = env.table_scan_records(None);
        let CallAnswer::Done { output, .. } =
            env.device_call(&clara, VERB_NESTED_ACCESS_LOG, &None::<RowKey>, home, None)
        else {
            panic!("clara nested under K = true");
        };
        assert_eq!(decode_records(&output), expected_all);
    }

    // Setting K back to false closes the Owner branch again; holder keeps own row only.
    env.owner_set_key(key.clone(), Value::Bool(false));
    assert!(!env.setting_bool_in_force(&key));

    for form in QueryForm::ALL {
        let arg = form.arg(&row_a, &row_b);
        let CallAnswer::Done { output, receipt } =
            env.device_call(&clara, VERB_MEMORY_OWNER_ACCESS, &arg, home, None)
        else {
            panic!("clara after K = false {form:?}");
        };
        assert_eq!(
            output, empty_bytes,
            "setting K back to false closes unrelated reader ({form:?})"
        );
        env.assert_stored_receipt(
            &receipt,
            clara.holder(),
            clara.holder(),
            &VERB_MEMORY_OWNER_ACCESS,
            &[clara_ord.0],
        );
    }

    let expected_a_after = env.table_scan_records(Some(&row_a));
    for (form, expected) in [
        (QueryForm::AllRows, expected_a_after.clone()),
        (QueryForm::RowA, expected_a_after),
        (QueryForm::RowB, Vec::new()),
    ] {
        let arg = form.arg(&row_a, &row_b);
        let CallAnswer::Done { output, receipt } =
            env.device_call(&nadia, VERB_MEMORY_OWNER_ACCESS, &arg, home, None)
        else {
            panic!("nadia after K = false {form:?}");
        };
        assert_eq!(decode_records(&output), expected);
        env.assert_stored_receipt(
            &receipt,
            nadia.holder(),
            nadia.holder(),
            &VERB_MEMORY_OWNER_ACCESS,
            &[nadia_ord.0],
        );
    }
}
