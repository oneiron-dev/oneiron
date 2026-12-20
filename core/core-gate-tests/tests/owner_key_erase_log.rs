//! End-to-end tests for `owner-key-erase-log`: detaching `checkin.erase_entries` from the
//! Check-in actor Owner bit onto `CoreFacts::owner_access()` (`checkin.owner_open.erase_entries`),
//! preserving oldest-first then key ordering, pre-ledger closed empty read, and untouched Owner
//! counting for answers, mode rows, erasure, and veto.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{
    AskId, AskState, Author, DAY_MS, EraseEntry, Erased, Mode, ModeRow, ProofKind, Reply, Subject,
    TABLE_ACTIVITY, Whom, classes::REVERSIBLE_WORK, effects as checkin_effects, erase_entry_key,
    keys::VETO_WINDOW_MS, mode_row_id, read_ask, read_erase_entries, read_mode_rows, record_erase,
    words as checkin_words,
};
use core_decls::grant::{
    GrantId, GrantKind, Holder, OwnerAccess, Reach, owner_open_key, owner_open_setting_basis,
    pack_holder, powers,
};
use core_decls::setting::{CompareRule, PlaceKind, SetBy, SlotValue, Value, ValueType};
use core_gate::call::invitee::accept_on_own_proof;
use core_gate::call::{HandedValue, read_held};
use core_gate::commit::{commit_at, read_receipt};
use core_gate::core_body::part_a::memory::{self, PutRecordInput};
use core_gate::core_body::part_b::checkin::{
    ANSWER, AnswerArgs, AskArgs, ERASE_ENTRIES, ModeChange, OBJECT, WRITE_MODE_ROW,
};
use core_gate::core_body::part_b::people::{InviteArgs, Invited};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{
    ActHeader, CallAnswer, CallId, CallReq, Gate, Origin, Ports, Receipt, ReceiptEnd, Times,
};
use core_gate_bodies::core_body;
use core_gate_read::types::{CommitPlan, CoreFacts};
use core_grant::fold::{Give, TakeBack};
use core_grant::{is_owner, judge::is_owner_grant, owners, setting_key_power};
use core_memory::shapes::KIND_RECORD;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome,
    HookPoint, InnerCall, Pin, PlaceFrom, VerbDecl, Version,
};
use core_people::HowProved;
use core_people::proof::Presented;
use core_people::{PersonId, PersonKind};
use core_rows::memory::Source;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Row, RowKey, View};
use core_scope::ScopeValue;
use core_secret::{KeyHandle, Keystore};
use core_setting::{ReadAt, SettingPlace, value_in_force};
use core_vault::{SignedAct, log::log_place};
use serde::Serialize;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::Arc;

const TEST_P: Purpose = Purpose::new("test.owner_key_erase_log");
const PACK: Name = Name::new("erase_log_probe");
const VERB_NESTED_ERASE_LOG: Name = Name::new("erase_log_probe.nested_erase_entries");

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn world(label: &str) -> Place {
    Place::whole_world(Id::of(TEST_P, &[label.as_bytes()]))
}

fn probe_decl() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![VerbDecl::read(
        VERB_NESTED_ERASE_LOG,
        Name::new("erase_log_probe.nothing"),
        Name::new("erase_log_probe.entries"),
    )];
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
        _input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if *name == VERB_NESTED_ERASE_LOG {
            let empty = ActInput::default().encode();
            return match core.call_verb(&ERASE_ENTRIES, &empty) {
                InnerCall::Done(output) => Ok(Answer {
                    output,
                    ..Answer::default()
                }),
                InnerCall::Refused(r) => Err(r),
                other => panic!("unexpected nested reply: {other:?}"),
            };
        }
        Err(Refusal::new(
            Name::new("erase_log_probe.unknown"),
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

struct CountingView<'a> {
    inner: &'a dyn View,
    gets: Cell<usize>,
    scans: Cell<usize>,
}

impl<'a> CountingView<'a> {
    fn new(inner: &'a dyn View) -> Self {
        Self {
            inner,
            gets: Cell::new(0),
            scans: Cell::new(0),
        }
    }
}

impl View for CountingView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.gets.set(self.gets.get() + 1);
        self.inner.get(key)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.scans.set(self.scans.get() + 1);
        self.inner.scan(table, prefix)
    }

    fn seq(&self) -> u64 {
        self.inner.seq()
    }
}

struct Device {
    id: PersonId,
    keys: Keystore,
    key: KeyHandle,
}

impl Device {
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
    owner_grant: GrantId,
    clock: u64,
}

impl Env {
    fn new() -> Self {
        let decl = probe_decl();
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(ProbeBody(decl.pin()));
        let gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: vec![decl.clone()],
            bodies: vec![body],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Ann".into(),
            times: at(1_000),
        })
        .expect("gate opens");
        let owner_id = gate.first_person().expect("first person");
        let owner_grant = gate
            .folded
            .grant
            .standing_of(&Holder::person(owner_id))
            .into_iter()
            .find(|g| is_owner_grant(g))
            .expect("initial owner grant")
            .id;
        let mut env = Self {
            gate,
            owner_id,
            owner_grant,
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

    fn encoded_input(&self, verb: &Name, args: Vec<u8>, place: Place) -> Vec<u8> {
        let input_place = self
            .gate
            .tables
            .verbs
            .get(verb)
            .is_some_and(|v| v.decl.place == PlaceFrom::Input)
            .then_some(place);
        ActInput {
            args,
            place: input_place,
            ..ActInput::default()
        }
        .encode()
    }

    fn owner_call_at(
        &mut self,
        label: &str,
        verb: Name,
        args: Vec<u8>,
        place: Place,
        t: Times,
    ) -> CallAnswer {
        let call = CallId::of(&[label.as_bytes(), verb.as_str().as_bytes()]);
        let presented = self
            .gate
            .present_signing_key(call, t)
            .expect("owner key presented");
        let input = self.encoded_input(&verb, args, place);
        self.gate.call(
            CallReq {
                call,
                verb,
                input,
                presented,
                for_whom: None,
                place,
            },
            t,
        )
    }

    fn owner_call<A: Serialize>(&mut self, verb: Name, args: &A, place: Place) -> CallAnswer {
        let t = self.next_time();
        let label = format!("owner-{}-{}", verb, t.recording.0);
        let bytes = postcard::to_allocvec(args).expect("encodes");
        self.owner_call_at(&label, verb, bytes, place, t)
    }

    fn owner_done_raw(&mut self, verb: Name, args: Vec<u8>, place: Place) -> (Vec<u8>, Receipt) {
        let t = self.next_time();
        let label = format!("owner-{}-{}", verb, t.recording.0);
        match self.owner_call_at(&label, verb.clone(), args, place, t) {
            CallAnswer::Done { output, receipt } => (output, receipt),
            other => panic!("expected owner Done for {verb}, got {other:?}"),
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

    fn device_call_with_id(
        &mut self,
        who: &Device,
        call: CallId,
        verb: Name,
        args: Vec<u8>,
        place: Place,
        for_whom: Option<Holder>,
        t: Times,
    ) -> CallAnswer {
        let input = self.encoded_input(&verb, args, place);
        let mut req = CallReq {
            call,
            verb,
            input,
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
                .map(|frame| SignedAct::sign(frame, &who.keys, &who.key).expect("device signs"))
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
        let bytes = postcard::to_allocvec(args).expect("encodes");
        self.device_call_with_id(who, call, verb, bytes, place, for_whom, t)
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

    fn give(
        &mut self,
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
        let (_, receipt) = self.owner_done(Name::new("grant.give"), &give, vault_place());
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

    fn set_mode(&mut self, person: PersonId, mode: Mode) {
        let whom = Whom::Person(person);
        let author = Author::PolicyHolder(self.owner_id);
        let about = Subject::Class(REVERSIBLE_WORK);
        let row = ModeRow {
            id: mode_row_id(&about, &Reach::Vault, &whom, &author),
            about,
            at: Reach::Vault,
            whom,
            mode,
            author,
        };
        self.owner_done(WRITE_MODE_ROW, &ModeChange::Put(row), vault_place());
    }

    fn confirm_held(&mut self, held: core_gate::HeldId) {
        let (held_act, _) = read_held(&self.gate.store.snapshot(), &held).expect("held act exists");
        let ans = AnswerArgs {
            ask: held_act.ask,
            reply: Reply::ApproveOnce,
            proof: ProofKind::HolderKey,
            effect: held_act.effect,
        };
        self.owner_done(ANSWER, &ans, held_act.place);
        let report = self.tick();
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }

    fn owner_set_key(&mut self, key: Name, value: Value) {
        let slot = SlotValue {
            key,
            place: SettingPlace::Vault,
            value,
        };
        match self.owner_call(Name::new("setting.set"), &slot, vault_place()) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { held, .. } => self.confirm_held(held),
            other => panic!("unexpected setting.set: {other:?}"),
        }
    }

    fn make_owner(&mut self, person: PersonId) {
        match self.owner_call(
            Name::new("grant.make_owner"),
            &Holder::person(person),
            vault_place(),
        ) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { held, .. } => self.confirm_held(held),
            other => panic!("unexpected make_owner: {other:?}"),
        }
    }

    fn put_record(&mut self, place: Place, text: &str, origin_tag: &str) -> RowKey {
        let input = PutRecordInput {
            kind: KIND_RECORD,
            text: text.into(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: 0,
            written_from: Vec::new(),
            origin: origin_tag.as_bytes().to_vec(),
        };
        let (raw, _) = self.owner_done(memory::PUT_RECORD, &input, place);
        postcard::from_bytes(&raw).expect("put_record row key")
    }

    fn owner_erase_record(&mut self, place: Place, row: &RowKey) {
        match self.owner_call(memory::ERASE, row, place) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { held, .. } => self.confirm_held(held),
            other => panic!("unexpected memory.erase: {other:?}"),
        }
    }

    fn seed_same_moment_erase_entries(&mut self, at_ms: u64) -> (EraseEntry, EraseEntry) {
        let act_a = Id::of(TEST_P, &[b"tie-break-act-a"]);
        let act_b = Id::of(TEST_P, &[b"tie-break-act-b"]);
        let entry_a = EraseEntry {
            by: Holder::person(self.owner_id),
            verb: memory::ERASE,
            at: Moment(at_ms),
            what: Erased::Row(RowKey::new(TABLE_ACTIVITY, b"row-a".to_vec())),
        };
        let entry_b = EraseEntry {
            by: Holder::person(self.owner_id),
            verb: memory::ERASE,
            at: Moment(at_ms),
            what: Erased::Row(RowKey::new(TABLE_ACTIVITY, b"row-b".to_vec())),
        };
        // Insert in reverse key order so read_erase_entries must sort by key at equal `at`.
        let key_a = erase_entry_key(act_a);
        let key_b = erase_entry_key(act_b);
        let (first_act, first_entry, second_act, second_entry) = if key_a.key < key_b.key {
            (act_b, entry_b.clone(), act_a, entry_a.clone())
        } else {
            (act_a, entry_a.clone(), act_b, entry_b.clone())
        };
        let batch = record_erase(&first_entry, first_act, None, log_place()).and(record_erase(
            &second_entry,
            second_act,
            None,
            log_place(),
        ));
        let t = self.next_time();
        commit_at(
            &mut self.gate,
            CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[b"seed-tie-erase", &t.recording.0.to_le_bytes()]),
                    verb: memory::ERASE,
                    actor: Holder::person(self.owner_id),
                    for_whom: Holder::person(self.owner_id),
                    place: log_place(),
                    under: Vec::new(),
                    origin: Origin::Host,
                    proved: Some(HowProved::OwnKey),
                },
                end: ReceiptEnd::Applied,
                word: None,
                batch,
                arrived: Vec::new(),
                acts: Vec::new(),
                clear: Vec::new(),
                keep_answer: None,
            },
            t,
        )
        .expect("seed tie-break erase entries commit");
        if key_a.key < key_b.key {
            (entry_a, entry_b)
        } else {
            (entry_b, entry_a)
        }
    }

    fn read_key_in_force(&self, key: &Name) -> Value {
        value_in_force(
            &self.gate.store.snapshot(),
            &self.gate.tables.keys,
            key,
            &ReadAt::vault(),
        )
        .expect("value_in_force")
        .value
    }
}

fn check_decl_and_key(env: &Env, key: &Name) {
    let decl = env
        .gate
        .tables
        .keys
        .get(key)
        .expect("checkin.owner_open.erase_entries key is declared");
    assert_eq!(decl.value_type, ValueType::Bool);
    assert_eq!(decl.default, Value::Bool(false));
    assert_eq!(decl.strictest, Value::Bool(false));
    assert_eq!(decl.rule, CompareRule::FalseIsStricter);
    assert_eq!(decl.set_by, SetBy::Risky);
    assert_eq!(decl.places, vec![PlaceKind::Vault]);
    assert_eq!(env.read_key_in_force(key), Value::Bool(false));

    let verb_row = env
        .gate
        .tables
        .verbs
        .get(&ERASE_ENTRIES)
        .expect("checkin.erase_entries verb is registered");
    assert_eq!(verb_row.decl.place, PlaceFrom::Call);
}

fn check_direct_body_before_ledger_access(
    env: &Env,
    non_owner: PersonId,
    expected: &[EraseEntry],
    expected_bytes: &[u8],
) {
    let verb = core_body::all()
        .into_iter()
        .find(|v| v.decl.name == ERASE_ENTRIES)
        .expect("checkin.erase_entries core verb");
    let snap = env.gate.store.snapshot();
    let empty_bytes = postcard::to_allocvec(&Vec::<EraseEntry>::new()).expect("empty vec encodes");

    let mk_cx = |who: PersonId, tag: &[u8]| ActContext {
        actor: Holder::person(who),
        for_whom: Holder::person(who),
        place: vault_place(),
        settings: BTreeMap::new(),
        at: Moment(env.clock),
        act: Id::of(TEST_P, &[tag]),
        scope: ScopeValue::nothing(who.0, Moment(env.clock)),
    };

    let run_with = |who: PersonId, tag: &[u8], decision: OwnerAccess| {
        let counting = CountingView::new(&snap);
        let facts = CoreFacts {
            folded: &env.gate.folded,
            tables: &env.gate.tables,
            machine: env.gate.machine,
            copy: env.gate.copy,
            times: at(env.clock),
            signer: None,
            large_bytes_of: &|key| snap.blobs_of_row(key),
            called_by: None,
            parent_fields: &[],
            children_in_vault: &|key, field| core_memory::children_of(&snap, key, field),
            owner_access_of: &|| decision,
        };
        let ans = (verb.run)(
            &mk_cx(who, tag),
            &counting,
            &postcard::to_allocvec(&()).expect("() encodes"),
            &facts,
        )
        .expect("erase_entries core body succeeds");
        assert!(ans.batch.is_empty());
        assert!(ans.acts.is_empty());
        (ans.output, counting.gets.get(), counting.scans.get())
    };

    // Closed MUST return empty Vec before touching the ledger, even when cx.actor IS an Owner!
    let (closed_out, closed_gets, closed_scans) =
        run_with(env.owner_id, b"closed-owner", OwnerAccess::Closed);
    assert_eq!(closed_out, empty_bytes);
    assert_eq!(closed_gets, 0, "closed path must not get from view");
    assert_eq!(
        closed_scans, 0,
        "closed path must return before ledger scan"
    );

    // Open decisions MUST read the ledger and preserve exact ordering, even for a non-Owner actor.
    let named = OwnerAccess::Named {
        grant: GrantId::of(&[b"synthetic-open-grant"]),
        giver: env.owner_id,
    };
    for (tag, decision) in [
        (&b"open-direct"[..], OwnerAccess::Direct),
        (&b"open-named"[..], named),
        (&b"open-setting"[..], OwnerAccess::SettingOpen),
    ] {
        let (out, _, scans) = run_with(non_owner, tag, decision);
        assert_eq!(out, expected_bytes);
        assert_eq!(
            postcard::from_bytes::<Vec<EraseEntry>>(&out).expect("entries decode"),
            expected
        );
        assert!(scans >= 1, "open path reads checkin.activity ledger");
    }
}

fn assert_stored_receipt(env: &Env, receipt: &Receipt) {
    let snap = env.gate.store.snapshot();
    let stored = read_receipt(&snap, &receipt.id).expect("receipt stored in vault");
    assert_eq!(&stored, receipt);
}

fn assert_erase_read_closed(env: &mut Env, who: &Device, ord_grant: GrantId) {
    let empty_bytes = postcard::to_allocvec(&Vec::<EraseEntry>::new()).expect("empty vec");
    let CallAnswer::Done { output, receipt } =
        env.device_call(who, ERASE_ENTRIES, &(), vault_place(), None)
    else {
        panic!("closed erase_entries call must be Done/Applied");
    };
    assert_eq!(output, empty_bytes);
    assert_eq!(
        postcard::from_bytes::<Vec<EraseEntry>>(&output).expect("empty decode"),
        Vec::<EraseEntry>::new()
    );
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert_eq!(receipt.actor, Holder::person(who.id));
    assert_eq!(receipt.for_whom, Holder::person(who.id));
    assert_eq!(receipt.verb, ERASE_ENTRIES);
    assert_eq!(receipt.under, vec![ord_grant.0]);
    assert_stored_receipt(env, &receipt);
}

fn assert_erase_read_open(
    env: &mut Env,
    who: &Device,
    ord_grant: GrantId,
    trailing_basis: Id,
    expected: &[EraseEntry],
    expected_bytes: &[u8],
) {
    let CallAnswer::Done { output, receipt } =
        env.device_call(who, ERASE_ENTRIES, &(), vault_place(), None)
    else {
        panic!("opened erase_entries call must be Done/Applied");
    };
    assert_eq!(output, expected_bytes);
    assert_eq!(
        postcard::from_bytes::<Vec<EraseEntry>>(&output).expect("entries decode"),
        expected
    );
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert_eq!(receipt.actor, Holder::person(who.id));
    assert_eq!(receipt.for_whom, Holder::person(who.id));
    assert_eq!(receipt.verb, ERASE_ENTRIES);
    assert_eq!(receipt.under, vec![ord_grant.0, trailing_basis]);
    assert_stored_receipt(env, &receipt);
}

fn check_checkin_owner_counting_unchanged(env: &mut Env, bob: &Device, carol: &Device, w: Place) {
    // Mode rows: Bob holding the erase_entries opening cannot write an OwnerLoosening row.
    let mode_rows_before = read_mode_rows(&env.gate.store.snapshot()).rows;
    let about = Subject::Effect(checkin_effects::ERASE);
    let at_w = Reach::At(w);
    let whom = Whom::Everyone;
    let author = Author::OwnerLoosening(bob.id);
    let loosening = ModeRow {
        id: mode_row_id(&about, &at_w, &whom, &author),
        about,
        at: at_w,
        whom,
        mode: Mode::AskWhenUnsure,
        author,
    };
    let mode_ans = env.device_call(bob, WRITE_MODE_ROW, &ModeChange::Put(loosening), w, None);
    match mode_ans {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, checkin_words::OWNER_ONLY);
        }
        CallAnswer::Held { held, .. } => {
            let (held_act, _) =
                read_held(&env.gate.store.snapshot(), &held).expect("held act for write_mode_row");
            let approve = AnswerArgs {
                ask: held_act.ask,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: held_act.effect,
            };
            env.owner_done(ANSWER, &approve, w);
            let report = env.tick();
            let refused_owner_only = report.receipts.iter().any(|r| {
                r.verb == WRITE_MODE_ROW
                    && r.end == ReceiptEnd::Refused
                    && r.word.as_ref() == Some(&checkin_words::OWNER_ONLY)
            }) || report
                .refused
                .iter()
                .any(|r| r.word == checkin_words::OWNER_ONLY);
            assert!(
                refused_owner_only,
                "resumed non-Owner write_mode_row must refuse with OWNER_ONLY: receipts={:?} refused={:?}",
                report.receipts, report.refused
            );
        }
        other => panic!("expected Refused or Held->OWNER_ONLY for write_mode_row, got {other:?}"),
    }
    assert_eq!(
        read_mode_rows(&env.gate.store.snapshot()).rows,
        mode_rows_before,
        "mode rows unchanged after non-Owner loosening refusal"
    );

    // Erasure & answers with 1 real Owner + VETO_WINDOW_MS = DAY_MS:
    // Bob is NOT counted as a second Owner (no veto window) and cannot answer Owners-rung asks.
    env.owner_set_key(VETO_WINDOW_MS, Value::Int(DAY_MS));
    let rec_single = env.put_record(w, "single-owner-erase", "orig-single");
    let CallAnswer::Held { held, .. } = env.owner_call(memory::ERASE, &rec_single, w) else {
        panic!("expected Held for single-owner erase");
    };
    let (held_act, _) =
        read_held(&env.gate.store.snapshot(), &held).expect("held act for single-owner erase");
    let (ask_single, _) =
        read_ask(&env.gate.store.snapshot(), held_act.ask).expect("ask row for single-owner erase");
    assert_eq!(
        ask_single.proof.window_ms, None,
        "non-Owner opening does NOT increase the Owner count for erase veto windows"
    );
    let bob_answer = AnswerArgs {
        ask: held_act.ask,
        reply: Reply::ApproveOnce,
        proof: ProofKind::HolderKey,
        effect: held_act.effect,
    };
    match env.device_call(bob, ANSWER, &bob_answer, w, None) {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, checkin_words::NOT_ON_RUNG);
        }
        other => panic!("expected NOT_ON_RUNG for non-Owner answer, got {other:?}"),
    }
    // Real Owner settles the erase cleanly.
    let owner_answer = AnswerArgs {
        ask: held_act.ask,
        reply: Reply::ApproveOnce,
        proof: ProofKind::HolderKey,
        effect: held_act.effect,
    };
    env.owner_done(ANSWER, &owner_answer, w);
    let report = env.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);

    // Promote Carol to second real Owner: now Owners == 2, erase opens a veto window.
    env.make_owner(carol.id);
    let live_owners = owners(&env.gate.folded.grant, &env.gate.folded.people);
    assert_eq!(live_owners.len(), 2);
    assert!(live_owners.contains(&env.owner_id));
    assert!(live_owners.contains(&carol.id));
    assert!(!live_owners.contains(&bob.id));

    let rec_two = env.put_record(w, "two-owner-erase", "orig-two");
    let CallAnswer::Held { held: held2, .. } = env.owner_call(memory::ERASE, &rec_two, w) else {
        panic!("expected Held for two-owner erase");
    };
    let (held_act2, _) =
        read_held(&env.gate.store.snapshot(), &held2).expect("held act for two-owner erase");
    let ask_id: AskId = held_act2.ask;
    let (ask_before, _) =
        read_ask(&env.gate.store.snapshot(), ask_id).expect("ask row for two-owner erase");
    assert_eq!(ask_before.proof.window_ms, Some(DAY_MS as u64));
    assert!(!ask_before.window_passed);

    // Bob (holding erase_entries opening Grant AND checkin.object power) cannot veto!
    match env.device_call(bob, OBJECT, &AskArgs { ask: ask_id }, w, None) {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, checkin_words::NOT_AN_OWNER);
        }
        other => panic!("expected NOT_AN_OWNER for non-Owner object, got {other:?}"),
    }
    let (ask_after_bob, _) =
        read_ask(&env.gate.store.snapshot(), ask_id).expect("ask row unchanged after bob object");
    assert_eq!(ask_after_bob, ask_before);

    // Real second Owner Carol CAN veto, holding the ask by objection.
    let CallAnswer::Done { .. } = env.device_call(carol, OBJECT, &AskArgs { ask: ask_id }, w, None)
    else {
        panic!("expected Done for second Owner object");
    };
    let (ask_after_carol, _) =
        read_ask(&env.gate.store.snapshot(), ask_id).expect("ask row after carol object");
    assert_eq!(ask_after_carol.state, AskState::HeldByObjection);
    assert!(ask_after_carol.objections.contains(&carol.id));
    assert!(!ask_after_carol.objections.contains(&bob.id));
}

#[test]
fn owner_key_erase_log() {
    let mut env = Env::new();
    let w = world("erase-log-world");
    let key = owner_open_key(ERASE_ENTRIES.as_str()).expect("checkin.owner_open.erase_entries");
    assert_eq!(key.as_str(), "checkin.owner_open.erase_entries");
    let open_power = setting_key_power(&key).expect("setting.key.checkin.owner_open.erase_entries");
    let setting_basis = owner_open_setting_basis(&key);

    check_decl_and_key(&env, &key);

    // Seed real erase entries across distinct moments plus two entries sharing the same moment
    // to prove oldest-first, then erase_entry_key(act) tie-breaking.
    let rec1 = env.put_record(w, "first record", "orig-1");
    env.owner_erase_record(w, &rec1);
    let tie_moment = env.clock + 50;
    let (tie_first, tie_second) = env.seed_same_moment_erase_entries(tie_moment);
    env.clock = tie_moment + 200;
    let rec2 = env.put_record(w, "later record", "orig-2");
    env.owner_erase_record(w, &rec2);

    let expected = read_erase_entries(&env.gate.store.snapshot());
    assert_eq!(expected.len(), 4, "two real erases + two tie-break erases");
    assert_eq!(expected[0].what, Erased::Row(rec1));
    assert_eq!(expected[1], tie_first);
    assert_eq!(expected[2], tie_second);
    assert_eq!(expected[3].what, Erased::Row(rec2));
    assert!(expected.windows(2).all(|pair| pair[0].at <= pair[1].at));
    let expected_bytes = postcard::to_allocvec(&expected).expect("expected entries encode");
    let empty_bytes = postcard::to_allocvec(&Vec::<EraseEntry>::new()).expect("empty vec encodes");

    // 1. Owner direct -> original result, exact bytes, no trailing opening slot.
    let (owner_out, owner_rec) = env.owner_done(ERASE_ENTRIES, &(), vault_place());
    assert_eq!(owner_out, expected_bytes);
    assert_eq!(
        postcard::from_bytes::<Vec<EraseEntry>>(&owner_out).expect("owner entries"),
        expected
    );
    assert_eq!(owner_rec.end, ReceiptEnd::Applied);
    assert_eq!(owner_rec.actor, Holder::person(env.owner_id));
    assert_eq!(owner_rec.verb, ERASE_ENTRIES);
    assert_eq!(owner_rec.under, vec![env.owner_grant.0]);
    assert_stored_receipt(&env, &owner_rec);

    // Invite fixtures: human Bob, agent Scout, distinct non-Owner Carol, and Dan.
    let bob = env.invite_person("Bob", PersonKind::Human);
    let scout = env.invite_person("Scout", PersonKind::Agent);
    let carol = env.invite_person("Carol", PersonKind::Human);
    let dan = env.invite_person("Dan", PersonKind::Human);
    for who in [bob.id, scout.id, carol.id, dan.id] {
        env.set_mode(who, Mode::NeverAsk);
    }

    // Direct body test: closed returns empty Vec before touching ledger (even for Owner actor).
    check_direct_body_before_ledger_access(&env, bob.id, &expected, &expected_bytes);

    let bob_ord = env.give(
        Holder::person(bob.id),
        &[
            powers::READ,
            WRITE_MODE_ROW,
            ANSWER,
            OBJECT,
            VERB_NESTED_ERASE_LOG,
        ],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let scout_ord = env.give(
        Holder::person(scout.id),
        &[powers::READ],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let dan_ord = env.give(
        Holder::person(dan.id),
        &[powers::READ],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    env.give(
        Holder::person(carol.id),
        &[powers::READ, powers::GIVE, open_power.clone()],
        Reach::Vault,
        GrantKind::Ordinary,
    );

    // 2. Eligible non-Owners (human + agent) with ordinary powers::READ, no K -> closed.
    for (who, ord) in [(&bob, bob_ord), (&scout, scout_ord)] {
        assert_erase_read_closed(&mut env, who, ord);
    }

    // 3. Table-driven: separate direct Owner Grant naming setting.key.checkin.owner_open.erase_entries.
    let mut open_grants = Vec::new();
    for (who, ord) in [(&bob, bob_ord), (&scout, scout_ord)] {
        let open_grant = env.give(
            Holder::person(who.id),
            &[open_power.clone()],
            Reach::Vault,
            GrantKind::Ordinary,
        );
        assert_erase_read_open(&mut env, who, ord, open_grant.0, &expected, &expected_bytes);
        assert!(
            !is_owner(who.id, &env.gate.folded.grant, &env.gate.folded.people),
            "opening Grant records authority, never Owner identity"
        );
        // Non-self `for_whom` stays closed even with a direct opening Grant.
        let non_self = env.device_call(
            who,
            ERASE_ENTRIES,
            &(),
            vault_place(),
            Some(Holder::person(env.owner_id)),
        );
        if let CallAnswer::Done { output, receipt } = non_self {
            assert_eq!(output, empty_bytes);
            assert_eq!(receipt.end, ReceiptEnd::Applied);
        }
        open_grants.push((who, ord, open_grant));
    }

    // 4. Distinct non-Owner (Carol) granting setting.key.checkin.owner_open.erase_entries to Dan:
    // even once the non-Owner Grant lands in GrantPart, strict Owner provenance keeps Dan closed.
    let carol_give = Give {
        holder: Holder::person(dan.id),
        role: None,
        powers: [open_power.clone()].into_iter().collect(),
        reach: Reach::Vault,
        kind: GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    let t_carol = env.next_time();
    let carol_call_id = CallId::of(&[b"carol-non-owner-give", &t_carol.recording.0.to_le_bytes()]);
    let carol_args = postcard::to_allocvec(&carol_give).expect("carol give encodes");
    match env.device_call_with_id(
        &carol,
        carol_call_id,
        Name::new("grant.give"),
        carol_args.clone(),
        vault_place(),
        None,
        t_carol,
    ) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { held, .. } => {
            let (held_act, _) = read_held(&env.gate.store.snapshot(), &held).expect("carol held");
            let approve = AnswerArgs {
                ask: held_act.ask,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: held_act.effect,
            };
            env.owner_done(ANSWER, &approve, held_act.place);
            let t_resume = env.next_time();
            let resumed = env.device_call_with_id(
                &carol,
                carol_call_id,
                Name::new("grant.give"),
                carol_args,
                vault_place(),
                None,
                t_resume,
            );
            assert!(
                matches!(resumed, CallAnswer::Done { .. }),
                "expected Carol non-Owner grant.give to land, got {resumed:?}"
            );
            let _ = env.tick();
        }
        other => panic!("unexpected Carol grant.give: {other:?}"),
    }
    assert!(
        env.gate
            .folded
            .grant
            .standing_of(&Holder::person(dan.id))
            .iter()
            .any(|g| g.powers.contains(&open_power)),
        "Dan holds Carol's non-Owner Grant naming the opening power"
    );
    assert_erase_read_closed(&mut env, &dan, dan_ord);

    // 5. Owner takes back each opening Grant once -> fresh calls close while ordinary power stands.
    for (who, ord, open_grant) in open_grants {
        env.take_back(open_grant);
        assert_erase_read_closed(&mut env, who, ord);
    }

    // 6. Change One: setting checkin.owner_open.erase_entries = true opens for eligible callers
    // with Setting basis; setting back to false closes again.
    env.owner_set_key(key.clone(), Value::Bool(true));
    assert_eq!(env.read_key_in_force(&key), Value::Bool(true));
    for (who, ord) in [(&bob, bob_ord), (&scout, scout_ord)] {
        assert_erase_read_open(
            &mut env,
            who,
            ord,
            setting_basis,
            &expected,
            &expected_bytes,
        );
    }
    // Owner direct still uses Direct with no trailing Setting basis slot.
    let (owner_out_open, owner_rec_open) = env.owner_done(ERASE_ENTRIES, &(), vault_place());
    assert_eq!(owner_out_open, expected_bytes);
    assert_eq!(owner_rec_open.under, vec![env.owner_grant.0]);

    env.owner_set_key(key.clone(), Value::Bool(false));
    assert_eq!(env.read_key_in_force(&key), Value::Bool(false));
    for (who, ord) in [(&bob, bob_ord), (&scout, scout_ord)] {
        assert_erase_read_closed(&mut env, who, ord);
    }

    // 7a. Sibling key separation: vault.owner_open.receipts and memory.owner_open.owner_access
    // granted AND set true do NOT open checkin.erase_entries.
    let sib_receipts = Name::new("vault.owner_open.receipts");
    let sib_memory = Name::new("memory.owner_open.owner_access");
    env.give(
        Holder::person(bob.id),
        &[
            setting_key_power(&sib_receipts).expect("sib receipts power"),
            setting_key_power(&sib_memory).expect("sib memory power"),
        ],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    env.owner_set_key(sib_receipts, Value::Bool(true));
    env.owner_set_key(sib_memory, Value::Bool(true));
    assert_erase_read_closed(&mut env, &bob, bob_ord);

    // 7b. Nested call isolation: pack verb calling checkin.erase_entries stays closed for both
    // Owner and Bob holding a direct Named opening Grant while K = false.
    env.give(
        pack_holder(&PACK),
        &[powers::READ],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let bob_open_nested = env.give(
        Holder::person(bob.id),
        &[open_power.clone()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (owner_nested, _) = env.owner_done(VERB_NESTED_ERASE_LOG, &(), vault_place());
    assert_eq!(owner_nested, empty_bytes, "nested Owner call stays closed");
    let CallAnswer::Done {
        output: bob_nested, ..
    } = env.device_call(&bob, VERB_NESTED_ERASE_LOG, &(), vault_place(), None)
    else {
        panic!("nested Bob call should return Done");
    };
    assert_eq!(
        bob_nested, empty_bytes,
        "nested call with Named opening Grant stays closed"
    );
    // Direct call by Bob with the same live opening Grant still succeeds.
    assert_erase_read_open(
        &mut env,
        &bob,
        bob_ord,
        bob_open_nested.0,
        &expected,
        &expected_bytes,
    );

    // 7c. Check-in Owner counting for answers, mode rows, erasure, and veto is unchanged even
    // while Bob holds the live erase_entries opening Grant.
    check_checkin_owner_counting_unchanged(&mut env, &bob, &carol, w);

    // Fresh erase read after the additional real single-owner erase still reports all 5 entries
    // in exact oldest-first then key order for Bob via his live Named opening Grant.
    let updated = read_erase_entries(&env.gate.store.snapshot());
    assert_eq!(updated.len(), 5);
    let updated_bytes = postcard::to_allocvec(&updated).expect("updated entries encode");
    assert_erase_read_open(
        &mut env,
        &bob,
        bob_ord,
        bob_open_nested.0,
        &updated,
        &updated_bytes,
    );
}
