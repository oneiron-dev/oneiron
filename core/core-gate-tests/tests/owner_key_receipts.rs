//! End-to-end Gate tests for Objective 20 row `owner-key-receipts`:
//! migrating `vault.receipts` to `CoreFacts::owner_access()` under
//! `vault.owner_open.receipts`, covering legacy and counted filter wire forms,
//! Change One (risky Setting true/false), Change Two (exact empty twin bytes when closed),
//! Named Grant and take-back, wrong giver, sibling key separation, nested isolation,
//! direct agent access, combined Grant by-Grant deduplication, `size: Some(0)` validation
//! before opening checks, and indexed vs cut/non-indexed views.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{
    Author, Mode, ModeRow, Reply, Subject, Whom,
    classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK},
};
use core_decls::grant::{
    GrantId, GrantKind, Holder, OwnerAccess, Reach, owner_open_key, owner_open_setting_basis,
    pack_holder, powers,
};
use core_decls::schedule::JobDecl;
use core_decls::setting::{SlotValue, Value};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::commit::read_receipt;
use core_gate::core_body::part_a::memory::{PUT_RECORD as VERB_MEMORY_PUT_RECORD, PutRecordInput};
use core_gate::core_body::part_b::{
    checkin::{AnswerArgs, ModeChange, OpenAskSeen},
    people::{InviteArgs, Invited},
    vault::{
        Did, READ as VERB_VAULT_READ, RECEIPT_BY_TIME, RECEIPTS as VERB_VAULT_RECEIPTS,
        ReceiptsAsk, ReceiptsByGrantAsk, ReceiptsCountedPage, ReceiptsCursor, ReceiptsFilterAsk,
        ReceiptsOrder, ReceiptsPage, ReceiptsRecordAsk, VaultSeen, receipts as vault_receipts_body,
    },
    words::INPUT_UNREADABLE,
};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Receipt, ReceiptEnd, Times};
use core_gate_read::types::CoreFacts;
use core_grant::fold::{Give, TakeBack};
use core_grant::judge::setting_key_power;
use core_memory::shapes::{KIND_RECORD, record_id};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version,
};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::memory::{Source, record_key};
use core_rows::replica::CopyState;
use core_rows::scope::{Moment, Place, ScopeValue};
use core_rows::store::{KindDecl, Row, RowIndex, RowKey, Shape, View};
use core_secret::{KeyHandle, Keystore};
use core_setting::{ReadAt, SettingPlace};
use core_store::Snapshot;
use core_vault::SignedAct;
use serde::Serialize;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::Arc;

const PACK: Name = Name::new("receipts_probe");
const VERB_NESTED_RECEIPTS: Name = Name::new("receipts_probe.nested_receipts");
const VERB_PROBE_HEARD: Name = Name::new("receipts_probe.heard");
const TEST_P: Purpose = Purpose::new("test.owner_key_receipts");

fn fixture_decl() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(
        Name::new("receipts_probe.log"),
        Name::new("receipts_probe.log"),
        Shape::Table,
    )];
    d.effects = vec![EffectDecl {
        name: Name::new("receipts_probe.keep"),
        guarded: false,
    }];
    d.hears = vec![KIND_RECORD];
    let heard = VerbDecl::write(
        VERB_PROBE_HEARD,
        Name::new("receipts_probe.heard_in"),
        Name::new("receipts_probe.heard_out"),
        STANDING_GRANT_WORK,
        Undo::Unstated,
        &[Name::new("receipts_probe.keep")],
    );
    d.verbs = vec![
        VerbDecl::read(
            VERB_NESTED_RECEIPTS,
            Name::new("receipts_probe.ask"),
            Name::new("receipts_probe.page"),
        ),
        VerbDecl {
            callers: Callers::CoreOnly,
            ..heard
        },
    ];
    d.jobs = vec![JobDecl::hearing(VERB_PROBE_HEARD).under_power(powers::WORK)];
    d.grant_asked.powers.extend([powers::READ, powers::WORK]);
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
        if *name == VERB_PROBE_HEARD {
            return Ok(Answer::default());
        }
        let frame: ActInput = postcard::from_bytes(input).expect("frame decodes");
        if *name == VERB_NESTED_RECEIPTS {
            let nested_in = ActInput {
                args: frame.args,
                ..ActInput::default()
            }
            .encode();
            return match core.call_verb(&VERB_VAULT_RECEIPTS, &nested_in) {
                InnerCall::Done(output) => Ok(Answer {
                    output,
                    ..Answer::default()
                }),
                InnerCall::Refused(r) => Err(r),
                other => panic!("unexpected nested vault.receipts reply: {other:?}"),
            };
        }
        Err(Refusal::new(
            Name::new("receipts_probe.unknown"),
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
    fn new(install_probe: bool) -> Self {
        let decl = fixture_decl();
        let (compiled, bodies): (Vec<Declaration>, Vec<Arc<dyn CompiledBody + Send + Sync>>) =
            if install_probe {
                (vec![decl.clone()], vec![Arc::new(ProbeBody(decl.pin()))])
            } else {
                (Vec::new(), Vec::new())
            };
        let gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled,
            bodies,
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Sora".into(),
            times: at(1_000),
        })
        .expect("gate opens");
        let owner_id = gate.first_person().expect("first person");
        let mut env = Self {
            gate,
            owner_id,
            clock: 1_100,
        };
        if install_probe {
            env.owner_done_raw(Name::new("pack.install"), decl.encode(), vault_place());
            let report = env.tick();
            assert!(report.refused.is_empty(), "{:?}", report.refused);
        }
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

    fn owner_holder(&self) -> Holder {
        Holder::person(self.owner_id)
    }

    fn owner_grant_id(&self) -> GrantId {
        self.gate
            .folded
            .grant
            .standing_of(&self.owner_holder())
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

    fn owner_call<A: Serialize>(&mut self, verb: Name, args: &A, place: Place) -> CallAnswer {
        let t = self.next_time();
        let label = format!("owner-{}-{}", verb, t.recording.0);
        let frame = ActInput {
            args: postcard::to_allocvec(args).expect("encodes"),
            ..ActInput::default()
        };
        self.owner_call_framed(&label, verb, frame, place, t)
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

    fn owner_put_record(&mut self, origin: &[u8], text: &str, place: Place) -> Receipt {
        let input = PutRecordInput {
            kind: KIND_RECORD,
            text: text.into(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: 0,
            written_from: Vec::new(),
            origin: origin.to_vec(),
        };
        let t = self.next_time();
        let label = format!("owner-put-{}", t.recording.0);
        let frame = ActInput {
            place: Some(place),
            args: postcard::to_allocvec(&input).expect("encodes"),
            ..ActInput::default()
        };
        match self.owner_call_framed(&label, VERB_MEMORY_PUT_RECORD, frame, place, t) {
            CallAnswer::Done { output, receipt } => {
                let key: RowKey = postcard::from_bytes(&output).expect("row key");
                assert_eq!(key, record_key(record_id(&KIND_RECORD, origin)));
                receipt
            }
            other => panic!("owner put_record failed: {other:?}"),
        }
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

    fn device_call_raw(
        &mut self,
        who: &Device,
        verb: Name,
        raw_args: Vec<u8>,
        place: Place,
    ) -> CallAnswer {
        let t = self.next_time();
        let call = CallId::of(&[
            who.id.0.as_bytes(),
            verb.as_str().as_bytes(),
            &t.recording.0.to_le_bytes(),
        ]);
        let frame = ActInput {
            args: raw_args,
            ..ActInput::default()
        };
        self.device_call_framed(who, call, verb, frame, place, None, t)
    }

    fn device_put_record(
        &mut self,
        who: &Device,
        origin: &[u8],
        text: &str,
        place: Place,
    ) -> Receipt {
        let input = PutRecordInput {
            kind: KIND_RECORD,
            text: text.into(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: 0,
            written_from: Vec::new(),
            origin: origin.to_vec(),
        };
        let t = self.next_time();
        let call = CallId::of(&[
            who.id.0.as_bytes(),
            VERB_MEMORY_PUT_RECORD.as_str().as_bytes(),
            &t.recording.0.to_le_bytes(),
        ]);
        let frame = ActInput {
            place: Some(place),
            args: postcard::to_allocvec(&input).expect("encodes"),
            ..ActInput::default()
        };
        match self.device_call_framed(who, call, VERB_MEMORY_PUT_RECORD, frame, place, None, t) {
            CallAnswer::Done { output, receipt } => {
                let key: RowKey = postcard::from_bytes(&output).expect("row key");
                assert_eq!(key, record_key(record_id(&KIND_RECORD, origin)));
                receipt
            }
            other => panic!("device put_record failed: {other:?}"),
        }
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

    fn assert_stored_receipt(
        &self,
        receipt: &Receipt,
        expected_actor: Holder,
        expected_for_whom: Holder,
        expected_verb: &Name,
        expected_end: ReceiptEnd,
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
        assert_eq!(stored.end, expected_end);
        assert_eq!(stored.under, expected_under);
    }

    fn assert_vault_read_works(&mut self, who: &Device) {
        let CallAnswer::Done { output, .. } =
            self.device_call(who, VERB_VAULT_READ, &(), vault_place(), None)
        else {
            panic!("ordinary vault.read must still stand");
        };
        let seen: VaultSeen = postcard::from_bytes(&output).expect("VaultSeen decodes");
        assert!(seen.vault.is_some());
    }
}

/// Counts every `View` read/scan call; `expose_index = false` simulates a cut/non-indexed view
/// (`indexed_range` returns `None`) so `record_filter::collect_page` must fall back to `scan_page`.
struct CountingView<'a> {
    snap: &'a Snapshot,
    expose_index: bool,
    reads: Cell<usize>,
    indexed_hits: Cell<usize>,
}

impl<'a> CountingView<'a> {
    fn new(snap: &'a Snapshot, expose_index: bool) -> Self {
        Self {
            snap,
            expose_index,
            reads: Cell::new(0),
            indexed_hits: Cell::new(0),
        }
    }

    fn reads(&self) -> usize {
        self.reads.get()
    }

    fn indexed_hits(&self) -> usize {
        self.indexed_hits.get()
    }
}

impl View for CountingView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.reads.set(self.reads.get() + 1);
        self.snap.get(key)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.reads.set(self.reads.get() + 1);
        self.snap.scan(table, prefix)
    }

    fn seq(&self) -> u64 {
        self.snap.seq()
    }

    fn indexed(&self, index: &RowIndex, key: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
        self.reads.set(self.reads.get() + 1);
        if self.expose_index {
            self.snap.indexed(index, key)
        } else {
            None
        }
    }

    fn indexed_range(
        &self,
        index: &Name,
        lo: &[u8],
        hi: Option<&[u8]>,
        limit: usize,
        newest: bool,
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        self.reads.set(self.reads.get() + 1);
        if !self.expose_index {
            return None;
        }
        let hit = self.snap.indexed_range(index, lo, hi, limit, newest);
        if hit.is_some() && *index == RECEIPT_BY_TIME {
            self.indexed_hits.set(self.indexed_hits.get() + 1);
        }
        hit
    }

    fn scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        self.reads.set(self.reads.get() + 1);
        self.snap.scan_range(table, from, to, limit)
    }
}

fn filter_ask(
    from: Moment,
    to: Moment,
    order: ReceiptsOrder,
    size: Option<usize>,
    after: Option<ReceiptsCursor>,
) -> ReceiptsFilterAsk {
    ReceiptsFilterAsk {
        from,
        to,
        after,
        under: None,
        order,
        size,
        acts_only: Some(false),
        actor: None,
        non_applied: None,
    }
}

fn assert_strict_order(
    page: &[core_gate::core_body::part_b::vault::ReceiptListed],
    order: ReceiptsOrder,
) {
    for pair in page.windows(2) {
        let a = (pair[0].at, pair[0].receipt);
        let b = (pair[1].at, pair[1].receipt);
        match order {
            ReceiptsOrder::Oldest => {
                assert!(a < b, "expected ascending (at, receipt): {a:?} vs {b:?}")
            }
            ReceiptsOrder::Newest => {
                assert!(a > b, "expected descending (at, receipt): {a:?} vs {b:?}")
            }
        }
    }
}

fn run_body_on_view<A: Serialize>(
    env: &Env,
    actor: Holder,
    view: &dyn View,
    ask: &A,
    access: OwnerAccess,
) -> (Result<Vec<u8>, Refusal>, usize) {
    let mut settings = BTreeMap::new();
    settings.insert(core_grant::KEY_ROLE_TABLE, core_grant::default_role_table());
    let now = Moment(env.clock);
    let cx = ActContext {
        actor,
        for_whom: actor,
        place: vault_place(),
        settings,
        at: now,
        act: Id::of(TEST_P, &[b"direct-view-check"]),
        scope: ScopeValue::nothing(actor.id, now),
    };
    let owner_calls = Cell::new(0usize);
    let owner_access_of = || {
        owner_calls.set(owner_calls.get() + 1);
        access
    };
    let facts = CoreFacts {
        folded: &env.gate.folded,
        tables: &env.gate.tables,
        machine: env.gate.machine,
        copy: CopyState {
            storage: env.gate.machine,
            joined: true,
        },
        times: at(env.clock),
        signer: None,
        large_bytes_of: &|_| Vec::new(),
        called_by: None,
        parent_fields: &[],
        children_in_vault: &|_, _| Vec::new(),
        owner_access_of: &owner_access_of,
    };
    let frame = ActInput {
        args: postcard::to_allocvec(ask).expect("encodes ask"),
        ..ActInput::default()
    }
    .encode();
    let res = vault_receipts_body(&cx, view, &frame, &facts).map(|ans| ans.output);
    (res, owner_calls.get())
}

#[test]
fn owner_key_receipts() {
    let mut env = Env::new(true);
    let home = world("home");

    // Verify key, power, sibling key, and default setting value.
    let key = owner_open_key(VERB_VAULT_RECEIPTS.as_str()).expect("vault.receipts owner_open key");
    assert_eq!(key, Name::new("vault.owner_open.receipts"));
    let open_power = setting_key_power(&key).expect("setting key power");
    assert_eq!(
        open_power,
        Name::new("setting.key.vault.owner_open.receipts")
    );
    let sibling_key = owner_open_key("memory.owner_access").expect("sibling key");
    assert_eq!(sibling_key, Name::new("memory.owner_open.owner_access"));
    let sibling_power = setting_key_power(&sibling_key).expect("sibling power");
    let setting_basis = owner_open_setting_basis(&key);
    assert!(
        !env.setting_bool_in_force(&key),
        "vault.owner_open.receipts defaults to false"
    );

    // Grant probe pack ordinary READ + WORK so nested calls and hearing jobs can run.
    env.give(
        None,
        pack_holder(&PACK),
        &[powers::READ, powers::WORK],
        Reach::Vault,
        GrantKind::Ordinary,
    );

    // Invite non-Owner human P (`lin`), non-Owner giver (`dara`), eligible direct Agent (`scout`),
    // and combined-Grant caller (`tavi`).
    let lin = env.invite_person("Lin", PersonKind::Human);
    let dara = env.invite_person("Dara", PersonKind::Human);
    let scout = env.invite_person("Scout", PersonKind::Agent);
    let tavi = env.invite_person("Tavi", PersonKind::Human);
    for dev in [&lin, &dara, &scout, &tavi] {
        env.set_mode(dev.id, Mode::NeverAsk);
    }

    let lin_ord = env.give(
        None,
        lin.holder(),
        &[
            powers::READ,
            powers::WORK,
            VERB_NESTED_RECEIPTS,
            Name::new("setting.set"),
        ],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let _dara_ord = env.give(
        None,
        dara.holder(),
        &[powers::GIVE, open_power.clone()],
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
    let tavi_combined = env.give(
        None,
        tavi.holder(),
        &[powers::READ, open_power.clone()],
        Reach::Vault,
        GrantKind::Ordinary,
    );

    // Seed a bounded stretch `[seed_from, seed_to]` containing:
    //   - Owner act (`Did::Act`, Applied),
    //   - hearing tick upkeep (`gate.tick` / `gate.hear`),
    //   - non-Owner `lin` act (`Did::Act`, Applied),
    //   - Owner read (`vault.read`, `Did::Read`, Applied),
    //   - non-Owner `lin` read (`vault.read`, `Did::Read`, Applied),
    //   - non-Owner `lin` refused risky `setting.set` (`ReceiptEnd::Refused`, `RISKY_NEEDS_OWNER`).
    let seed_from = Moment(env.clock + 50);
    let seeded_owner_act = env.owner_put_record(b"seed-owner-1", "owner seeded entry", home);
    let _ = env.tick();
    let seeded_lin_act = env.device_put_record(&lin, b"seed-lin-1", "lin seeded entry", home);
    let _ = env.tick();
    let (_, seeded_owner_read) = env.owner_done(VERB_VAULT_READ, &(), vault_place());
    let CallAnswer::Done {
        receipt: seeded_lin_read,
        ..
    } = env.device_call(&lin, VERB_VAULT_READ, &(), vault_place(), None)
    else {
        panic!("lin vault.read seed");
    };
    let lin_risky_refusal = env.device_call(
        &lin,
        Name::new("setting.set"),
        &SlotValue {
            key: key.clone(),
            place: SettingPlace::Vault,
            value: Value::Bool(true),
        },
        vault_place(),
        None,
    );
    let seeded_refused_receipt = match lin_risky_refusal {
        CallAnswer::Refused { refusal, receipt } => {
            assert_eq!(refusal.word, core_setting::words::RISKY_NEEDS_OWNER);
            receipt.expect("refused risky setting call stores a receipt")
        }
        other => panic!("non-Owner setting risky key must be refused, got {other:?}"),
    };
    assert!(
        !env.setting_bool_in_force(&key),
        "failed non-Owner setting.set leaves vault.owner_open.receipts false"
    );
    let seed_to = Moment(env.clock + 50);
    // Advance clock past `seed_to` so later calls never mutate `[seed_from, seed_to]`.
    let _ = env.next_time();

    // Build an empty twin vault with ZERO receipts inside `[seed_from, seed_to]` to capture
    // authoritative byte-for-byte empty wire answers for legacy and counted asks.
    let mut twin = Env::new(false);
    let twin_lin = twin.invite_person("Lin", PersonKind::Human);
    twin.set_mode(twin_lin.id, Mode::NeverAsk);
    twin.give(
        None,
        twin_lin.holder(),
        &[powers::READ],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    assert!(
        twin.clock < seed_from.0,
        "twin setup ends before seeded stretch so twin has zero receipts in [seed_from, seed_to]"
    );
    twin.clock = seed_to.0 + 500;

    let legacy_full_ask = ReceiptsAsk {
        from: seed_from,
        to: seed_to,
        after: None,
    };
    let legacy_oldest_p1_ask = ReceiptsRecordAsk {
        from: seed_from,
        to: seed_to,
        after: None,
        under: None,
        order: ReceiptsOrder::Oldest,
        size: Some(2),
    };
    let legacy_newest_p1_ask = ReceiptsRecordAsk {
        from: seed_from,
        to: seed_to,
        after: None,
        under: None,
        order: ReceiptsOrder::Newest,
        size: Some(2),
    };
    let counted_full_ask = filter_ask(seed_from, seed_to, ReceiptsOrder::Oldest, None, None);
    let counted_p1_ask = filter_ask(seed_from, seed_to, ReceiptsOrder::Oldest, Some(2), None);
    let counted_acts_only_ask = ReceiptsFilterAsk {
        acts_only: Some(true),
        ..counted_full_ask.clone()
    };
    let counted_lin_actor_ask = ReceiptsFilterAsk {
        acts_only: None,
        actor: Some(lin.holder()),
        ..counted_full_ask.clone()
    };
    let counted_non_applied_ask = ReceiptsFilterAsk {
        acts_only: None,
        non_applied: Some(true),
        ..counted_full_ask.clone()
    };

    let (twin_empty_legacy_bytes, _) =
        twin.owner_done(VERB_VAULT_RECEIPTS, &legacy_full_ask, vault_place());
    let (twin_empty_counted_bytes, _) =
        twin.owner_done(VERB_VAULT_RECEIPTS, &counted_full_ask, vault_place());
    assert_eq!(
        twin_empty_legacy_bytes,
        postcard::to_allocvec(&ReceiptsPage {
            receipts: Vec::new(),
            next: None,
        })
        .expect("empty legacy page encodes"),
        "twin empty legacy bytes match ReceiptsPage {{ receipts: [], next: None }}"
    );
    assert_eq!(
        twin_empty_counted_bytes,
        postcard::to_allocvec(&ReceiptsCountedPage {
            receipts: Vec::new(),
            next: None,
            upkeep: Some(0),
        })
        .expect("empty counted page encodes"),
        "twin empty counted bytes match ReceiptsCountedPage {{ receipts: [], next: None, upkeep: Some(0) }}"
    );

    // -------------------------------------------------------------------------
    // 1. Direct Owner: legacy + counted asks, oldest & newest order, real `next`
    //    cursor pagination, upkeep counts, and stored receipt with no opening slot.
    // -------------------------------------------------------------------------
    let owner_grant = env.owner_grant_id();
    let (owner_legacy_bytes, owner_legacy_rcpt) =
        env.owner_done(VERB_VAULT_RECEIPTS, &legacy_full_ask, vault_place());
    let owner_legacy_page: ReceiptsPage =
        postcard::from_bytes(&owner_legacy_bytes).expect("owner legacy page");
    assert_strict_order(&owner_legacy_page.receipts, ReceiptsOrder::Oldest);
    assert_eq!(owner_legacy_page.next, None);
    for expected_id in [
        seeded_owner_act.id,
        seeded_lin_act.id,
        seeded_owner_read.id,
        seeded_lin_read.id,
        seeded_refused_receipt.id,
    ] {
        assert!(
            owner_legacy_page
                .receipts
                .iter()
                .any(|r| r.receipt == expected_id),
            "owner legacy page includes seeded receipt {expected_id:?}"
        );
    }
    env.assert_stored_receipt(
        &owner_legacy_rcpt,
        env.owner_holder(),
        env.owner_holder(),
        &VERB_VAULT_RECEIPTS,
        ReceiptEnd::Applied,
        &[owner_grant.0],
    );

    // Owner oldest pagination (`size: Some(2)`) with real `next` cursor.
    let (owner_oldest_p1_bytes, _) =
        env.owner_done(VERB_VAULT_RECEIPTS, &legacy_oldest_p1_ask, vault_place());
    let owner_oldest_p1: ReceiptsPage =
        postcard::from_bytes(&owner_oldest_p1_bytes).expect("owner oldest p1");
    assert_eq!(owner_oldest_p1.receipts.len(), 2);
    assert_strict_order(&owner_oldest_p1.receipts, ReceiptsOrder::Oldest);
    let oldest_cursor = owner_oldest_p1
        .next
        .expect("bounded oldest page returns real next cursor");
    let (owner_oldest_p2_bytes, _) = env.owner_done(
        VERB_VAULT_RECEIPTS,
        &ReceiptsRecordAsk {
            after: Some(oldest_cursor),
            ..legacy_oldest_p1_ask.clone()
        },
        vault_place(),
    );
    let owner_oldest_p2: ReceiptsPage =
        postcard::from_bytes(&owner_oldest_p2_bytes).expect("owner oldest p2");
    assert!(!owner_oldest_p2.receipts.is_empty());
    assert_eq!(
        owner_oldest_p1.receipts,
        owner_legacy_page.receipts[..2],
        "first oldest page matches prefix of full stretch"
    );
    assert_eq!(
        owner_oldest_p2.receipts[0], owner_legacy_page.receipts[2],
        "cursor resumes cleanly without duplicate or gap"
    );

    // Owner newest/reversed pagination (`size: Some(2)`) with real `next` cursor.
    let (owner_newest_p1_bytes, _) =
        env.owner_done(VERB_VAULT_RECEIPTS, &legacy_newest_p1_ask, vault_place());
    let owner_newest_p1: ReceiptsPage =
        postcard::from_bytes(&owner_newest_p1_bytes).expect("owner newest p1");
    assert_eq!(owner_newest_p1.receipts.len(), 2);
    assert_strict_order(&owner_newest_p1.receipts, ReceiptsOrder::Newest);
    let newest_cursor = owner_newest_p1
        .next
        .expect("bounded newest page returns real next cursor");
    let mut reversed_expected = owner_legacy_page.receipts.clone();
    reversed_expected.reverse();
    assert_eq!(
        owner_newest_p1.receipts,
        reversed_expected[..2],
        "newest page reverses (at, receipt) order"
    );
    let (owner_newest_p2_bytes, _) = env.owner_done(
        VERB_VAULT_RECEIPTS,
        &ReceiptsRecordAsk {
            after: Some(newest_cursor),
            ..legacy_newest_p1_ask.clone()
        },
        vault_place(),
    );
    let owner_newest_p2: ReceiptsPage =
        postcard::from_bytes(&owner_newest_p2_bytes).expect("owner newest p2");
    assert_eq!(owner_newest_p2.receipts[0], reversed_expected[2]);

    // Owner counted filter asks (`acts_only`, `actor`, `non_applied`, `upkeep > 0`, `next`).
    let (owner_counted_bytes, owner_counted_rcpt) =
        env.owner_done(VERB_VAULT_RECEIPTS, &counted_full_ask, vault_place());
    let owner_counted_page: ReceiptsCountedPage =
        postcard::from_bytes(&owner_counted_bytes).expect("owner counted page");
    assert!(
        owner_counted_page.upkeep.is_some_and(|u| u > 0),
        "seeded stretch has real gate.tick/gate.hear upkeep counted: {owner_counted_page:?}"
    );
    assert!(!owner_counted_page.receipts.is_empty());
    env.assert_stored_receipt(
        &owner_counted_rcpt,
        env.owner_holder(),
        env.owner_holder(),
        &VERB_VAULT_RECEIPTS,
        ReceiptEnd::Applied,
        &[owner_grant.0],
    );

    let (owner_counted_p1_bytes, _) =
        env.owner_done(VERB_VAULT_RECEIPTS, &counted_p1_ask, vault_place());
    let owner_counted_p1: ReceiptsCountedPage =
        postcard::from_bytes(&owner_counted_p1_bytes).expect("owner counted p1");
    assert_eq!(owner_counted_p1.receipts.len(), 2);
    assert!(
        owner_counted_p1.next.is_some(),
        "bounded counted page returns real next cursor"
    );

    let (owner_acts_bytes, _) =
        env.owner_done(VERB_VAULT_RECEIPTS, &counted_acts_only_ask, vault_place());
    let owner_acts_page: ReceiptsCountedPage =
        postcard::from_bytes(&owner_acts_bytes).expect("owner acts_only page");
    assert!(!owner_acts_page.receipts.is_empty());
    assert!(
        owner_acts_page.receipts.iter().all(|r| r.did == Did::Act),
        "acts_only returns only Did::Act receipts"
    );

    let (owner_lin_actor_bytes, _) =
        env.owner_done(VERB_VAULT_RECEIPTS, &counted_lin_actor_ask, vault_place());
    let owner_lin_actor_page: ReceiptsCountedPage =
        postcard::from_bytes(&owner_lin_actor_bytes).expect("owner actor page");
    assert!(!owner_lin_actor_page.receipts.is_empty());
    assert!(
        owner_lin_actor_page
            .receipts
            .iter()
            .all(|r| r.actor == lin.holder()),
        "actor filter keeps only Lin's receipts"
    );

    let (owner_non_applied_bytes, _) =
        env.owner_done(VERB_VAULT_RECEIPTS, &counted_non_applied_ask, vault_place());
    let owner_non_applied_page: ReceiptsCountedPage =
        postcard::from_bytes(&owner_non_applied_bytes).expect("owner non_applied page");
    assert!(
        owner_non_applied_page
            .receipts
            .iter()
            .any(|r| r.receipt == seeded_refused_receipt.id && r.end == ReceiptEnd::Refused),
        "non_applied returns seeded refused receipt"
    );

    // Owner bad `size: Some(0)` refuses with INPUT_UNREADABLE.
    let bad_record_ask = ReceiptsRecordAsk {
        size: Some(0),
        ..legacy_oldest_p1_ask.clone()
    };
    let bad_filter_ask = ReceiptsFilterAsk {
        size: Some(0),
        ..counted_full_ask.clone()
    };
    for ans in [
        env.owner_call(VERB_VAULT_RECEIPTS, &bad_record_ask, vault_place()),
        env.owner_call(VERB_VAULT_RECEIPTS, &bad_filter_ask, vault_place()),
    ] {
        match ans {
            CallAnswer::Refused { refusal, .. } => assert_eq!(refusal.word, INPUT_UNREADABLE),
            other => panic!("owner size=0 must refuse INPUT_UNREADABLE, got {other:?}"),
        }
    }

    // -------------------------------------------------------------------------
    // 2. Closed non-Owner (`lin`) with ordinary `powers::READ`, no K:
    //    exact empty twin bytes for BOTH legacy and counted asks (no upkeep/cursor/head leak),
    //    ordinary `vault.read` stands, and `size: Some(0)` fails identically.
    // -------------------------------------------------------------------------
    for (label, bytes, receipt) in [
        ("legacy_full", {
            let CallAnswer::Done { output, receipt } = env.device_call(
                &lin,
                VERB_VAULT_RECEIPTS,
                &legacy_full_ask,
                vault_place(),
                None,
            ) else {
                panic!("lin closed legacy_full");
            };
            (output, receipt)
        }),
        ("legacy_newest", {
            let CallAnswer::Done { output, receipt } = env.device_call(
                &lin,
                VERB_VAULT_RECEIPTS,
                &legacy_newest_p1_ask,
                vault_place(),
                None,
            ) else {
                panic!("lin closed legacy_newest");
            };
            (output, receipt)
        }),
    ]
    .into_iter()
    .map(|(l, (b, r))| (l, b, r))
    {
        assert_eq!(
            bytes, twin_empty_legacy_bytes,
            "closed non-Owner legacy ({label}) matches empty twin byte-for-byte"
        );
        env.assert_stored_receipt(
            &receipt,
            lin.holder(),
            lin.holder(),
            &VERB_VAULT_RECEIPTS,
            ReceiptEnd::Applied,
            &[lin_ord.0],
        );
    }

    for (label, ask) in [
        ("counted_full", &counted_full_ask),
        ("counted_p1", &counted_p1_ask),
        ("counted_acts_only", &counted_acts_only_ask),
        ("counted_actor", &counted_lin_actor_ask),
        ("counted_non_applied", &counted_non_applied_ask),
    ] {
        let CallAnswer::Done { output, receipt } =
            env.device_call(&lin, VERB_VAULT_RECEIPTS, ask, vault_place(), None)
        else {
            panic!("lin closed {label}");
        };
        assert_eq!(
            output, twin_empty_counted_bytes,
            "closed non-Owner counted ({label}) matches empty twin byte-for-byte (upkeep=Some(0), no leak)"
        );
        env.assert_stored_receipt(
            &receipt,
            lin.holder(),
            lin.holder(),
            &VERB_VAULT_RECEIPTS,
            ReceiptEnd::Applied,
            &[lin_ord.0],
        );
    }
    env.assert_vault_read_works(&lin);

    // Closed non-Owner bad `size: Some(0)` and unreadable bytes refuse identically with INPUT_UNREADABLE.
    for ans in [
        env.device_call(
            &lin,
            VERB_VAULT_RECEIPTS,
            &bad_record_ask,
            vault_place(),
            None,
        ),
        env.device_call(
            &lin,
            VERB_VAULT_RECEIPTS,
            &bad_filter_ask,
            vault_place(),
            None,
        ),
        env.device_call_raw(&lin, VERB_VAULT_RECEIPTS, vec![0xFF, 0xFF], vault_place()),
    ] {
        match ans {
            CallAnswer::Refused { refusal, receipt } => {
                assert_eq!(refusal.word, INPUT_UNREADABLE);
                let receipt = receipt.expect("refused bad ask stores a receipt");
                env.assert_stored_receipt(
                    &receipt,
                    lin.holder(),
                    lin.holder(),
                    &VERB_VAULT_RECEIPTS,
                    ReceiptEnd::Refused,
                    &[lin_ord.0],
                );
            }
            other => panic!("closed bad input/size=0 must refuse INPUT_UNREADABLE, got {other:?}"),
        }
    }

    // -------------------------------------------------------------------------
    // 4. Wrong giver: distinct live non-Owner (`dara`) granting `setting.key.<K>`
    //    to `lin` keeps `lin` completely closed on both legacy and counted asks.
    // -------------------------------------------------------------------------
    let _dara_non_owner_grant = env.give(
        Some(&dara),
        lin.holder(),
        std::slice::from_ref(&open_power),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    {
        let CallAnswer::Done { output, receipt } = env.device_call(
            &lin,
            VERB_VAULT_RECEIPTS,
            &legacy_full_ask,
            vault_place(),
            None,
        ) else {
            panic!("lin after wrong giver legacy");
        };
        assert_eq!(
            output, twin_empty_legacy_bytes,
            "non-Owner Grant of setting.key.<K> stays closed (legacy)"
        );
        env.assert_stored_receipt(
            &receipt,
            lin.holder(),
            lin.holder(),
            &VERB_VAULT_RECEIPTS,
            ReceiptEnd::Applied,
            &[lin_ord.0],
        );

        let CallAnswer::Done { output, receipt } = env.device_call(
            &lin,
            VERB_VAULT_RECEIPTS,
            &counted_full_ask,
            vault_place(),
            None,
        ) else {
            panic!("lin after wrong giver counted");
        };
        assert_eq!(
            output, twin_empty_counted_bytes,
            "non-Owner Grant of setting.key.<K> stays closed (counted)"
        );
        env.assert_stored_receipt(
            &receipt,
            lin.holder(),
            lin.holder(),
            &VERB_VAULT_RECEIPTS,
            ReceiptEnd::Applied,
            &[lin_ord.0],
        );
    }

    // -------------------------------------------------------------------------
    // 3. Separate direct Owner Grant `G` (`lin_open`) naming `setting.key.<K>`:
    //    opens BOTH legacy and counted filter asks, returns seeded heads + real
    //    `next` cursor + upkeep, and records `[lin_ord, lin_open]` on stored receipt.
    // -------------------------------------------------------------------------
    let lin_open = env.give(
        None,
        lin.holder(),
        std::slice::from_ref(&open_power),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    assert_ne!(lin_open, lin_ord);

    let CallAnswer::Done {
        output: lin_named_legacy_bytes,
        receipt: lin_named_legacy_rcpt,
    } = env.device_call(
        &lin,
        VERB_VAULT_RECEIPTS,
        &legacy_full_ask,
        vault_place(),
        None,
    )
    else {
        panic!("lin Named Grant legacy_full");
    };
    assert_eq!(
        lin_named_legacy_bytes, owner_legacy_bytes,
        "Named Grant legacy page matches Owner byte-for-byte"
    );
    env.assert_stored_receipt(
        &lin_named_legacy_rcpt,
        lin.holder(),
        lin.holder(),
        &VERB_VAULT_RECEIPTS,
        ReceiptEnd::Applied,
        &[lin_ord.0, lin_open.0],
    );

    // Named Grant reversed pagination & real `next` cursor.
    let CallAnswer::Done {
        output: lin_named_newest_p1_bytes,
        receipt: lin_named_newest_rcpt,
    } = env.device_call(
        &lin,
        VERB_VAULT_RECEIPTS,
        &legacy_newest_p1_ask,
        vault_place(),
        None,
    )
    else {
        panic!("lin Named Grant legacy_newest_p1");
    };
    assert_eq!(lin_named_newest_p1_bytes, owner_newest_p1_bytes);
    env.assert_stored_receipt(
        &lin_named_newest_rcpt,
        lin.holder(),
        lin.holder(),
        &VERB_VAULT_RECEIPTS,
        ReceiptEnd::Applied,
        &[lin_ord.0, lin_open.0],
    );

    // Named Grant counted filter ask (with real `next` cursor and upkeep > 0).
    let CallAnswer::Done {
        output: lin_named_counted_bytes,
        receipt: lin_named_counted_rcpt,
    } = env.device_call(
        &lin,
        VERB_VAULT_RECEIPTS,
        &counted_full_ask,
        vault_place(),
        None,
    )
    else {
        panic!("lin Named Grant counted_full");
    };
    assert_eq!(
        lin_named_counted_bytes, owner_counted_bytes,
        "Named Grant counted page matches Owner byte-for-byte"
    );
    env.assert_stored_receipt(
        &lin_named_counted_rcpt,
        lin.holder(),
        lin.holder(),
        &VERB_VAULT_RECEIPTS,
        ReceiptEnd::Applied,
        &[lin_ord.0, lin_open.0],
    );

    let CallAnswer::Done {
        output: lin_named_counted_p1_bytes,
        receipt: lin_named_counted_p1_rcpt,
    } = env.device_call(
        &lin,
        VERB_VAULT_RECEIPTS,
        &counted_p1_ask,
        vault_place(),
        None,
    )
    else {
        panic!("lin Named Grant counted_p1");
    };
    assert_eq!(lin_named_counted_p1_bytes, owner_counted_p1_bytes);
    env.assert_stored_receipt(
        &lin_named_counted_p1_rcpt,
        lin.holder(),
        lin.holder(),
        &VERB_VAULT_RECEIPTS,
        ReceiptEnd::Applied,
        &[lin_ord.0, lin_open.0],
    );

    // Bad `size: Some(0)` under open Named Grant refuses INPUT_UNREADABLE before owner_access check
    // (so the refused receipt records only `[lin_ord.0]`, never stamping `lin_open.0`).
    match env.device_call(
        &lin,
        VERB_VAULT_RECEIPTS,
        &bad_filter_ask,
        vault_place(),
        None,
    ) {
        CallAnswer::Refused { refusal, receipt } => {
            assert_eq!(refusal.word, INPUT_UNREADABLE);
            let receipt = receipt.expect("refused bad ask stores a receipt");
            env.assert_stored_receipt(
                &receipt,
                lin.holder(),
                lin.holder(),
                &VERB_VAULT_RECEIPTS,
                ReceiptEnd::Refused,
                &[lin_ord.0],
            );
        }
        other => panic!("open Named Grant size=0 must refuse INPUT_UNREADABLE, got {other:?}"),
    }

    // -------------------------------------------------------------------------
    // 7a. Nested isolation under Named Grant (`K = false`):
    //     nested pack call carrying `lin` stays closed on both legacy and counted asks.
    // -------------------------------------------------------------------------
    {
        let CallAnswer::Done { output, .. } = env.device_call(
            &lin,
            VERB_NESTED_RECEIPTS,
            &legacy_full_ask,
            vault_place(),
            None,
        ) else {
            panic!("lin nested legacy under Named Grant");
        };
        assert_eq!(
            output, twin_empty_legacy_bytes,
            "nested call carrying opened actor stays closed under Named Grant (legacy)"
        );

        let CallAnswer::Done { output, .. } = env.device_call(
            &lin,
            VERB_NESTED_RECEIPTS,
            &counted_full_ask,
            vault_place(),
            None,
        ) else {
            panic!("lin nested counted under Named Grant");
        };
        assert_eq!(
            output, twin_empty_counted_bytes,
            "nested call carrying opened actor stays closed under Named Grant (counted)"
        );
    }

    // -------------------------------------------------------------------------
    // 5. Take-back: Owner takes back `lin_open` once -> fresh calls close while
    //    ordinary read power still stands and prior receipts remain attributed.
    // -------------------------------------------------------------------------
    env.take_back(lin_open);
    {
        let CallAnswer::Done { output, receipt } = env.device_call(
            &lin,
            VERB_VAULT_RECEIPTS,
            &legacy_full_ask,
            vault_place(),
            None,
        ) else {
            panic!("lin after take_back legacy");
        };
        assert_eq!(
            output, twin_empty_legacy_bytes,
            "taking back opening Grant closes fresh legacy calls"
        );
        env.assert_stored_receipt(
            &receipt,
            lin.holder(),
            lin.holder(),
            &VERB_VAULT_RECEIPTS,
            ReceiptEnd::Applied,
            &[lin_ord.0],
        );

        let CallAnswer::Done { output, receipt } = env.device_call(
            &lin,
            VERB_VAULT_RECEIPTS,
            &counted_full_ask,
            vault_place(),
            None,
        ) else {
            panic!("lin after take_back counted");
        };
        assert_eq!(
            output, twin_empty_counted_bytes,
            "taking back opening Grant closes fresh counted calls"
        );
        env.assert_stored_receipt(
            &receipt,
            lin.holder(),
            lin.holder(),
            &VERB_VAULT_RECEIPTS,
            ReceiptEnd::Applied,
            &[lin_ord.0],
        );
    }
    env.assert_vault_read_works(&lin);
    // Prior committed receipts still attribute `lin` and `lin_open`.
    env.assert_stored_receipt(
        &lin_named_legacy_rcpt,
        lin.holder(),
        lin.holder(),
        &VERB_VAULT_RECEIPTS,
        ReceiptEnd::Applied,
        &[lin_ord.0, lin_open.0],
    );
    env.assert_stored_receipt(
        &lin_named_counted_rcpt,
        lin.holder(),
        lin.holder(),
        &VERB_VAULT_RECEIPTS,
        ReceiptEnd::Applied,
        &[lin_ord.0, lin_open.0],
    );

    // -------------------------------------------------------------------------
    // 7b. Sibling key separation: granting `setting.key.memory.owner_open.owner_access`
    //     and setting `memory.owner_open.owner_access = true` does NOT open `vault.receipts`.
    // -------------------------------------------------------------------------
    let lin_sibling = env.give(
        None,
        lin.holder(),
        std::slice::from_ref(&sibling_power),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    env.owner_set_key(sibling_key.clone(), Value::Bool(true));
    assert!(env.setting_bool_in_force(&sibling_key));
    {
        let CallAnswer::Done { output, receipt } = env.device_call(
            &lin,
            VERB_VAULT_RECEIPTS,
            &legacy_full_ask,
            vault_place(),
            None,
        ) else {
            panic!("lin sibling key legacy");
        };
        assert_eq!(
            output, twin_empty_legacy_bytes,
            "sibling owner_open key must not open vault.receipts (legacy)"
        );
        env.assert_stored_receipt(
            &receipt,
            lin.holder(),
            lin.holder(),
            &VERB_VAULT_RECEIPTS,
            ReceiptEnd::Applied,
            &[lin_ord.0],
        );

        let CallAnswer::Done { output, receipt } = env.device_call(
            &lin,
            VERB_VAULT_RECEIPTS,
            &counted_full_ask,
            vault_place(),
            None,
        ) else {
            panic!("lin sibling key counted");
        };
        assert_eq!(
            output, twin_empty_counted_bytes,
            "sibling owner_open key must not open vault.receipts (counted)"
        );
        env.assert_stored_receipt(
            &receipt,
            lin.holder(),
            lin.holder(),
            &VERB_VAULT_RECEIPTS,
            ReceiptEnd::Applied,
            &[lin_ord.0],
        );
    }
    env.owner_set_key(sibling_key, Value::Bool(false));
    env.take_back(lin_sibling);

    // -------------------------------------------------------------------------
    // 6. Setting `K = true` / `false` (Change One):
    //    Owner sets `vault.owner_open.receipts = true` -> eligible callers with
    //    ordinary read power succeed on legacy + counted asks with Setting basis
    //    recorded; setting `false` closes it again.
    // -------------------------------------------------------------------------
    env.owner_set_key(key.clone(), Value::Bool(true));
    assert!(env.setting_bool_in_force(&key));

    {
        let CallAnswer::Done { output, receipt } = env.device_call(
            &lin,
            VERB_VAULT_RECEIPTS,
            &legacy_full_ask,
            vault_place(),
            None,
        ) else {
            panic!("lin SettingOpen legacy");
        };
        assert_eq!(output, owner_legacy_bytes);
        env.assert_stored_receipt(
            &receipt,
            lin.holder(),
            lin.holder(),
            &VERB_VAULT_RECEIPTS,
            ReceiptEnd::Applied,
            &[lin_ord.0, setting_basis],
        );

        let CallAnswer::Done { output, receipt } = env.device_call(
            &lin,
            VERB_VAULT_RECEIPTS,
            &counted_full_ask,
            vault_place(),
            None,
        ) else {
            panic!("lin SettingOpen counted");
        };
        assert_eq!(output, owner_counted_bytes);
        env.assert_stored_receipt(
            &receipt,
            lin.holder(),
            lin.holder(),
            &VERB_VAULT_RECEIPTS,
            ReceiptEnd::Applied,
            &[lin_ord.0, setting_basis],
        );

        let CallAnswer::Done { output, receipt } = env.device_call(
            &scout,
            VERB_VAULT_RECEIPTS,
            &counted_p1_ask,
            vault_place(),
            None,
        ) else {
            panic!("scout SettingOpen counted_p1");
        };
        assert_eq!(output, owner_counted_p1_bytes);
        env.assert_stored_receipt(
            &receipt,
            scout.holder(),
            scout.holder(),
            &VERB_VAULT_RECEIPTS,
            ReceiptEnd::Applied,
            &[scout_ord.0, setting_basis],
        );

        // Bad `size: Some(0)` under K = true refuses identically before owner_access check.
        match env.device_call(
            &lin,
            VERB_VAULT_RECEIPTS,
            &bad_record_ask,
            vault_place(),
            None,
        ) {
            CallAnswer::Refused { refusal, receipt } => {
                assert_eq!(refusal.word, INPUT_UNREADABLE);
                let receipt = receipt.expect("refused bad ask stores a receipt");
                env.assert_stored_receipt(
                    &receipt,
                    lin.holder(),
                    lin.holder(),
                    &VERB_VAULT_RECEIPTS,
                    ReceiptEnd::Refused,
                    &[lin_ord.0],
                );
            }
            other => panic!("SettingOpen size=0 must refuse INPUT_UNREADABLE, got {other:?}"),
        }
    }

    env.owner_set_key(key.clone(), Value::Bool(false));
    assert!(!env.setting_bool_in_force(&key));

    {
        let CallAnswer::Done { output, receipt } = env.device_call(
            &lin,
            VERB_VAULT_RECEIPTS,
            &legacy_full_ask,
            vault_place(),
            None,
        ) else {
            panic!("lin after K=false legacy");
        };
        assert_eq!(
            output, twin_empty_legacy_bytes,
            "setting K = false closes legacy calls again"
        );
        env.assert_stored_receipt(
            &receipt,
            lin.holder(),
            lin.holder(),
            &VERB_VAULT_RECEIPTS,
            ReceiptEnd::Applied,
            &[lin_ord.0],
        );

        let CallAnswer::Done { output, receipt } = env.device_call(
            &lin,
            VERB_VAULT_RECEIPTS,
            &counted_full_ask,
            vault_place(),
            None,
        ) else {
            panic!("lin after K=false counted");
        };
        assert_eq!(
            output, twin_empty_counted_bytes,
            "setting K = false closes counted calls again"
        );
        env.assert_stored_receipt(
            &receipt,
            lin.holder(),
            lin.holder(),
            &VERB_VAULT_RECEIPTS,
            ReceiptEnd::Applied,
            &[lin_ord.0],
        );
    }

    // -------------------------------------------------------------------------
    // 7c. Eligible direct Agent (`scout`) under its own direct Owner Grant:
    //     closed without K, opens with `[scout_ord, scout_open]` under `scout_open`,
    //     and closes again after take-back.
    // -------------------------------------------------------------------------
    {
        let CallAnswer::Done { output, receipt } = env.device_call(
            &scout,
            VERB_VAULT_RECEIPTS,
            &counted_full_ask,
            vault_place(),
            None,
        ) else {
            panic!("scout closed counted");
        };
        assert_eq!(output, twin_empty_counted_bytes);
        env.assert_stored_receipt(
            &receipt,
            scout.holder(),
            scout.holder(),
            &VERB_VAULT_RECEIPTS,
            ReceiptEnd::Applied,
            &[scout_ord.0],
        );
    }
    let scout_open = env.give(
        None,
        scout.holder(),
        std::slice::from_ref(&open_power),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    {
        let CallAnswer::Done { output, receipt } = env.device_call(
            &scout,
            VERB_VAULT_RECEIPTS,
            &legacy_full_ask,
            vault_place(),
            None,
        ) else {
            panic!("scout Named Grant legacy");
        };
        assert_eq!(output, owner_legacy_bytes);
        env.assert_stored_receipt(
            &receipt,
            scout.holder(),
            scout.holder(),
            &VERB_VAULT_RECEIPTS,
            ReceiptEnd::Applied,
            &[scout_ord.0, scout_open.0],
        );

        let CallAnswer::Done { output, receipt } = env.device_call(
            &scout,
            VERB_VAULT_RECEIPTS,
            &counted_full_ask,
            vault_place(),
            None,
        ) else {
            panic!("scout Named Grant counted");
        };
        assert_eq!(output, owner_counted_bytes);
        env.assert_stored_receipt(
            &receipt,
            scout.holder(),
            scout.holder(),
            &VERB_VAULT_RECEIPTS,
            ReceiptEnd::Applied,
            &[scout_ord.0, scout_open.0],
        );
    }
    env.take_back(scout_open);
    {
        let CallAnswer::Done { output, receipt } = env.device_call(
            &scout,
            VERB_VAULT_RECEIPTS,
            &legacy_full_ask,
            vault_place(),
            None,
        ) else {
            panic!("scout after take_back");
        };
        assert_eq!(output, twin_empty_legacy_bytes);
        env.assert_stored_receipt(
            &receipt,
            scout.holder(),
            scout.holder(),
            &VERB_VAULT_RECEIPTS,
            ReceiptEnd::Applied,
            &[scout_ord.0],
        );
    }

    // -------------------------------------------------------------------------
    // 7d. Combined Grant (`tavi_combined` carrying both `powers::READ` and `K`):
    //     keeps both ordinary and opening bases identifiable (`[id, id]`) and
    //     returns the receipt ONCE in a by-Grant (`under`) page.
    // -------------------------------------------------------------------------
    let CallAnswer::Done {
        output: tavi_legacy_bytes,
        receipt: tavi_legacy_rcpt,
    } = env.device_call(
        &tavi,
        VERB_VAULT_RECEIPTS,
        &legacy_full_ask,
        vault_place(),
        None,
    )
    else {
        panic!("tavi combined Grant legacy");
    };
    assert_eq!(tavi_legacy_bytes, owner_legacy_bytes);
    env.assert_stored_receipt(
        &tavi_legacy_rcpt,
        tavi.holder(),
        tavi.holder(),
        &VERB_VAULT_RECEIPTS,
        ReceiptEnd::Applied,
        &[tavi_combined.0, tavi_combined.0],
    );

    let by_grant_legacy_ask = ReceiptsByGrantAsk {
        from: Moment(0),
        to: Moment(u64::MAX),
        after: None,
        under: Some(tavi_combined.0),
    };
    let (owner_by_grant_bytes, _) =
        env.owner_done(VERB_VAULT_RECEIPTS, &by_grant_legacy_ask, vault_place());
    let owner_by_grant_page: ReceiptsPage =
        postcard::from_bytes(&owner_by_grant_bytes).expect("by-grant legacy page");
    assert_eq!(
        owner_by_grant_page
            .receipts
            .iter()
            .filter(|r| r.receipt == tavi_legacy_rcpt.id)
            .count(),
        1,
        "combined-Grant receipt with [G, G] appears exactly once in legacy by-Grant page"
    );

    let by_grant_counted_ask = ReceiptsFilterAsk {
        from: Moment(0),
        to: Moment(u64::MAX),
        after: None,
        under: Some(tavi_combined.0),
        order: ReceiptsOrder::Oldest,
        size: None,
        acts_only: Some(false),
        actor: None,
        non_applied: None,
    };
    let CallAnswer::Done {
        output: tavi_by_grant_counted_bytes,
        receipt: tavi_by_grant_counted_rcpt,
    } = env.device_call(
        &tavi,
        VERB_VAULT_RECEIPTS,
        &by_grant_counted_ask,
        vault_place(),
        None,
    )
    else {
        panic!("tavi combined Grant counted by-Grant");
    };
    let tavi_by_grant_counted: ReceiptsCountedPage =
        postcard::from_bytes(&tavi_by_grant_counted_bytes).expect("by-grant counted page");
    assert_eq!(
        tavi_by_grant_counted
            .receipts
            .iter()
            .filter(|r| r.receipt == tavi_legacy_rcpt.id)
            .count(),
        1,
        "combined-Grant receipt with [G, G] appears exactly once in counted by-Grant page"
    );
    env.assert_stored_receipt(
        &tavi_by_grant_counted_rcpt,
        tavi.holder(),
        tavi.holder(),
        &VERB_VAULT_RECEIPTS,
        ReceiptEnd::Applied,
        &[tavi_combined.0, tavi_combined.0],
    );

    // -------------------------------------------------------------------------
    // 7e. Whole-snapshot indexed view vs cut/non-indexed view (`scan_page` fallback):
    //     - Closed performs ZERO view reads/scans on BOTH indexed and non-indexed views
    //       and returns exact empty twin bytes (legacy & counted);
    //     - Direct, Named, and SettingOpen return byte-for-byte identical pages on both
    //       indexed (`gate.receipt_by_time`) and non-indexed/cut views;
    //     - `size: Some(0)` fails BEFORE consulting `facts.owner_access()` (0 calls, 0 reads).
    // -------------------------------------------------------------------------
    let snap = env.gate.store.snapshot();
    for expose_index in [true, false] {
        // Closed: legacy + counted -> zero reads, exact twin empty bytes.
        for (ask_kind, is_counted) in [("legacy", false), ("counted", true)] {
            let view = CountingView::new(&snap, expose_index);
            let (res, owner_calls) = if is_counted {
                run_body_on_view(
                    &env,
                    lin.holder(),
                    &view,
                    &counted_full_ask,
                    OwnerAccess::Closed,
                )
            } else {
                run_body_on_view(
                    &env,
                    lin.holder(),
                    &view,
                    &legacy_full_ask,
                    OwnerAccess::Closed,
                )
            };
            let out = res.expect("closed view call succeeds with empty page");
            assert_eq!(owner_calls, 1, "owner_access consulted once");
            assert_eq!(
                view.reads(),
                0,
                "closed vault.receipts must scan zero rows (expose_index={expose_index}, {ask_kind})"
            );
            assert_eq!(
                out,
                if is_counted {
                    twin_empty_counted_bytes.clone()
                } else {
                    twin_empty_legacy_bytes.clone()
                },
                "closed view bytes match empty twin (expose_index={expose_index}, {ask_kind})"
            );
        }

        // Open (`Direct`, `Named`, `SettingOpen`): indexed & cut/non-indexed agree byte-for-byte
        // with the real Gate's Owner pages (legacy, reversed, and counted).
        for access in [
            OwnerAccess::Direct,
            OwnerAccess::Named {
                grant: lin_open,
                giver: env.owner_id,
            },
            OwnerAccess::SettingOpen,
        ] {
            let view_legacy = CountingView::new(&snap, expose_index);
            let (out_legacy, calls_legacy) =
                run_body_on_view(&env, lin.holder(), &view_legacy, &legacy_full_ask, access);
            assert_eq!(calls_legacy, 1);
            assert_eq!(out_legacy.expect("open legacy"), owner_legacy_bytes);
            assert!(view_legacy.reads() > 0);
            assert_eq!(view_legacy.indexed_hits() > 0, expose_index);

            let view_newest = CountingView::new(&snap, expose_index);
            let (out_newest, calls_newest) = run_body_on_view(
                &env,
                lin.holder(),
                &view_newest,
                &legacy_newest_p1_ask,
                access,
            );
            assert_eq!(calls_newest, 1);
            assert_eq!(out_newest.expect("open newest"), owner_newest_p1_bytes);
            assert_eq!(view_newest.indexed_hits() > 0, expose_index);

            let view_counted = CountingView::new(&snap, expose_index);
            let (out_counted, calls_counted) =
                run_body_on_view(&env, lin.holder(), &view_counted, &counted_full_ask, access);
            assert_eq!(calls_counted, 1);
            assert_eq!(out_counted.expect("open counted"), owner_counted_bytes);
            assert_eq!(view_counted.indexed_hits() > 0, expose_index);
        }

        // Bad `size: Some(0)` refuses BEFORE consulting `facts.owner_access()` and BEFORE any scan.
        for access in [OwnerAccess::Closed, OwnerAccess::Direct] {
            let view = CountingView::new(&snap, expose_index);
            let (res, owner_calls) =
                run_body_on_view(&env, lin.holder(), &view, &bad_filter_ask, access);
            let refusal = res.expect_err("size=0 refuses");
            assert_eq!(refusal.word, INPUT_UNREADABLE);
            assert_eq!(
                owner_calls, 0,
                "decode & page_size validation must run before facts.owner_access()"
            );
            assert_eq!(view.reads(), 0, "size=0 must perform zero view reads");
        }
    }
}
