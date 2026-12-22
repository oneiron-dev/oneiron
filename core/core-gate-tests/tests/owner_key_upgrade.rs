//! Row `owner-key-upgrade`: `pack.accept_upgrade` uses `CoreFacts::owner_access()` in `accepted`
//! for both `reaches` and the run, keyed by `pack.owner_open.accept_upgrade`.
//!
//! Covers the full Objective-20 matrix (including Change One risky Setting open/close),
//! actual-installer `give_in_force` without synthetic Owner give rights, `reaches` / Check-in
//! ask and revocation-while-held, linked body activation, sibling key separation, nested call
//! isolation, agent eligibility, read-back, and journal replay across reopen.

use core_base::register::{Name, Refusal};
use core_checkin::{
    Author, Mode, ModeRow, ProofKind, Reply, Subject, Whom, classes::REVERSIBLE_WORK,
};
use core_decls::grant::{
    GrantId, GrantKind, Holder, Reach, owner_open_key, owner_open_setting_basis, pack_holder,
    powers,
};
use core_decls::setting::{SlotValue, Value};
use core_gate::call::HandedValue;
use core_gate::call::invitee::accept_on_own_proof;
use core_gate::commit::read_receipt;
use core_gate::core_body::part_a::pack::{
    CatalogueAnswer, LIST_VERBS, Nothing, OpeningListed, VerbListed,
};
use core_gate::core_body::part_b::checkin::{AnswerArgs, ModeChange, OpenAskSeen};
use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_gate::core_body::part_b::people::{InviteArgs, Invited};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Receipt, ReceiptEnd, Times};
use core_grant::Giver;
use core_grant::fold::{Give, TakeBack};
use core_grant::judge::{is_owner, is_owner_grant, setting_key_power};
use core_machine::MachineId;
use core_machine::acts::AgentNamed;
use core_pack::verbs::{ACCEPT_UPGRADE, INSTALL};
use core_pack::words::{DECLARATION_UNREADABLE, UPGRADE_WAITS, VERSION_NOT_NEWER};
use core_pack::{CatalogueRow, PackState};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, InnerCall, Pin, PlaceFrom, Undo, VerbDecl, Version,
};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::scope::{Moment, Place};
use core_rows::store::View;
use core_secret::{KeyHandle, Keystore};
use core_setting::SettingPlace;
use core_vault::SignedAct;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Arc;

const LANTERN: Name = Name::new("lantern");
const LANTERN_PING: Name = Name::new("lantern.ping");
const RELAY: Name = Name::new("relay");
const RELAY_TRY_ACCEPT: Name = Name::new("relay.try_accept");
const RELAY_EFFECT: Name = Name::new("relay.try");

const V1: Version = Version::new(1, 0, 0);
const V2: Version = Version::new(2, 0, 0);
const V3: Version = Version::new(3, 0, 0);
const V4: Version = Version::new(4, 0, 0);
const V5: Version = Version::new(5, 0, 0);

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn accept_key() -> Name {
    owner_open_key(ACCEPT_UPGRADE.as_str()).expect("pack.accept_upgrade has an owner_open key")
}

fn accept_key_power() -> Name {
    setting_key_power(&accept_key()).expect("pack.owner_open.accept_upgrade has a setting power")
}

fn lantern_decl(version: Version, extra_powers: &[Name]) -> Declaration {
    let mut d = Declaration::new(LANTERN, version);
    d.body = BodyForm::Compiled;
    d.grant_asked.powers.insert(powers::READ);
    for power in extra_powers {
        d.grant_asked.powers.insert(power.clone());
    }
    d.verbs.push(VerbDecl {
        power: LANTERN_PING,
        place: PlaceFrom::Call,
        ..VerbDecl::read(
            LANTERN_PING,
            Name::new("lantern.nothing"),
            Name::new("lantern.version"),
        )
    });
    d
}

struct LanternBody(Pin);

impl CompiledBody for LanternBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        assert_eq!(name, &LANTERN_PING);
        Ok(Answer {
            output: postcard::to_allocvec(&self.0.version).expect("version encodes"),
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

fn relay_decl() -> Declaration {
    let mut d = Declaration::new(RELAY, V1);
    d.body = BodyForm::Compiled;
    d.effects.push(EffectDecl {
        name: RELAY_EFFECT,
        guarded: false,
    });
    d.verbs.push(VerbDecl::write(
        RELAY_TRY_ACCEPT,
        Name::new("relay.decl_bytes"),
        Name::new("relay.refusal_word"),
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[RELAY_EFFECT],
    ));
    d
}

struct RelayBody(Pin);

impl CompiledBody for RelayBody {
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
        assert_eq!(name, &RELAY_TRY_ACCEPT);
        let frame: ActInput = postcard::from_bytes(input).expect("relay frame decodes");
        let inner = ActInput {
            args: frame.args,
            ..ActInput::default()
        }
        .encode();
        let outcome: Option<Name> = match core.call_verb(&ACCEPT_UPGRADE, &inner) {
            InnerCall::Done(_) => None,
            InnerCall::Refused(refusal) => Some(refusal.word),
            _ => Some(Name::new("relay.unexpected_waits")),
        };
        Ok(Answer {
            output: postcard::to_allocvec(&outcome).expect("outcome encodes"),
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

struct Device {
    id: PersonId,
    keys: Keystore,
    key: KeyHandle,
}

impl Device {
    fn present(&self, gate: &Gate, call: CallId, t: Times) -> Presented {
        let msg = gate.challenge_for(call, t).message();
        let sig = self
            .keys
            .sign(&self.key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
            .expect("device signs challenge");
        let key = self.keys.public(&self.key).expect("device public key");
        Presented::Key {
            key,
            signature: sig,
        }
    }
}

struct Env {
    dir: tempfile::TempDir,
    gate: Gate,
    owner_id: PersonId,
    owner_grant: GrantId,
    clock: u64,
}

impl Env {
    fn new(compiled: Vec<Declaration>, bodies: Vec<Arc<dyn CompiledBody + Send + Sync>>) -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let gate = Self::open_in(&dir, compiled, bodies, 1_000);
        let owner_id = gate.first_person().expect("first person");
        let owner_grant = gate
            .folded
            .grant
            .standing_of(&Holder::person(owner_id))
            .into_iter()
            .find(|g| is_owner_grant(g))
            .expect("owner grant")
            .id;
        Self {
            dir,
            gate,
            owner_id,
            owner_grant,
            clock: 1_100,
        }
    }

    fn open_in(
        dir: &tempfile::TempDir,
        compiled: Vec<Declaration>,
        bodies: Vec<Arc<dyn CompiledBody + Send + Sync>>,
        ms: u64,
    ) -> Gate {
        let keys = dir.path().join("keys");
        Gate::open(OpenArgs {
            store: StoreAt::Folder(dir.path().join("vault")),
            keystore: Keystore::open(&keys).expect("keystore opens"),
            compiled,
            bodies,
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".to_string(),
            times: at(ms),
        })
        .unwrap_or_else(|r| panic!("Gate::open failed: {r}"))
    }

    fn reopen(
        &mut self,
        compiled: Vec<Declaration>,
        bodies: Vec<Arc<dyn CompiledBody + Send + Sync>>,
    ) {
        self.clock += 100;
        let t = self.clock;
        let placeholder = tempfile::tempdir().expect("placeholder");
        let old = std::mem::replace(
            &mut self.gate,
            Self::open_in(&placeholder, vec![], vec![], t),
        );
        drop(old);
        self.gate = Self::open_in(&self.dir, compiled, bodies, t);
    }

    fn reopen_lantern(&mut self, decl: &Declaration) {
        self.reopen(vec![decl.clone()], vec![Arc::new(LanternBody(decl.pin()))]);
    }

    fn next_time(&mut self) -> Times {
        self.clock += 100;
        at(self.clock)
    }

    fn tick(&mut self) -> core_gate::tick::TickReport {
        let t = self.next_time();
        self.gate.tick(t, TickBudget::default())
    }

    fn req(
        &self,
        call: CallId,
        verb: Name,
        args: Vec<u8>,
        place: Place,
        for_whom: Option<Holder>,
    ) -> CallReq {
        let entry = self.gate.tables.verbs.get(&verb).expect("verb in force");
        let frame = ActInput {
            place: (entry.decl.place == PlaceFrom::Input).then_some(place),
            args,
            ..ActInput::default()
        };
        CallReq {
            call,
            verb,
            input: frame.encode(),
            presented: Presented::OneMachine,
            for_whom,
            place,
        }
    }

    fn owner_call_raw(
        &mut self,
        verb: Name,
        args: Vec<u8>,
        place: Place,
        for_whom: Option<Holder>,
    ) -> CallAnswer {
        let t = self.next_time();
        let call = CallId::of(&[
            b"owner",
            verb.as_str().as_bytes(),
            &t.recording.0.to_le_bytes(),
        ]);
        let mut req = self.req(call, verb, args, place, for_whom);
        req.presented = self
            .gate
            .present_signing_key(req.call, t)
            .expect("owner signing key");
        self.gate.call(req, t)
    }

    fn owner_done_raw(&mut self, verb: Name, args: Vec<u8>, place: Place) -> (Vec<u8>, Receipt) {
        match self.owner_call_raw(verb.clone(), args, place, None) {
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
        let mut req = self.req(call, verb, args, place, for_whom);
        let mut signed: Vec<SignedAct> = Vec::new();
        for _ in 0..4 {
            req.presented = who.present(&self.gate, call, t);
            if !signed.is_empty() {
                self.gate.hand_signed_acts(call, signed.clone());
            }
            let ans = self.gate.call(req.clone(), t);
            if let CallAnswer::Refused { refusal, .. } = &ans
                && refusal.word == core_gate::words::SIGN_THIS_FIRST
            {
                let frames = self.gate.acts_to_sign(call, &req.presented, t);
                assert!(
                    !frames.is_empty(),
                    "SIGN_THIS_FIRST must yield drafts to sign"
                );
                for frame in frames {
                    let act = SignedAct::sign(frame, &who.keys, &who.key).expect("device signs");
                    if !signed.iter().any(|k| k.id() == act.id()) {
                        signed.push(act);
                    }
                }
                continue;
            }
            return ans;
        }
        panic!("too many SIGN_THIS_FIRST rounds")
    }

    fn device_call_raw(
        &mut self,
        who: &Device,
        verb: Name,
        args: Vec<u8>,
        place: Place,
        for_whom: Option<Holder>,
    ) -> (CallId, CallAnswer) {
        let t = self.next_time();
        let call = CallId::of(&[
            who.id.0.as_bytes(),
            verb.as_str().as_bytes(),
            &t.recording.0.to_le_bytes(),
        ]);
        let ans = self.device_call_with_id(who, call, verb, args, place, for_whom, t);
        (call, ans)
    }

    fn device_call<A: Serialize>(
        &mut self,
        who: &Device,
        verb: Name,
        args: &A,
        place: Place,
    ) -> CallAnswer {
        let bytes = postcard::to_allocvec(args).expect("encodes");
        self.device_call_raw(who, verb, bytes, place, None).1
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
        let secret: [u8; 32] = handed.value.as_slice().try_into().expect("link secret");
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
        .expect("accepts invite");
        assert!(matches!(ans, CallAnswer::Done { .. }), "{ans:?}");
        Device {
            id: invited.person,
            keys,
            key,
        }
    }

    fn name_agent_here(&mut self, agent: PersonId) {
        let args = AgentNamed {
            agent,
            machine: MachineId(self.gate.machine()),
            moved_from: None,
        };
        match self.owner_call_raw(
            NAME_AGENT,
            postcard::to_allocvec(&args).expect("encodes"),
            vault_place(),
            None,
        ) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => self.confirm_one_open_ask(),
            other => panic!("unexpected machine.name_agent: {other:?}"),
        }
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
                let bytes = postcard::to_allocvec(&give).expect("encodes");
                match self.device_call_with_id(
                    dev,
                    call,
                    Name::new("grant.give"),
                    bytes.clone(),
                    vault_place(),
                    None,
                    t,
                ) {
                    CallAnswer::Done { output, receipt } => (output, receipt),
                    CallAnswer::Held { .. } => {
                        self.approve_one_open_ask_no_tick();
                        let t2 = self.next_time();
                        let done = match self.device_call_with_id(
                            dev,
                            call,
                            Name::new("grant.give"),
                            bytes,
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

    fn owner_set_key(&mut self, key: Name, value: Value) {
        let slot = SlotValue {
            key,
            place: SettingPlace::Vault,
            value,
        };
        let bytes = postcard::to_allocvec(&slot).expect("encodes");
        match self.owner_call_raw(Name::new("setting.set"), bytes, vault_place(), None) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => self.confirm_one_open_ask(),
            other => panic!("unexpected setting.set: {other:?}"),
        }
    }

    fn set_mode(&mut self, person: PersonId, about: Subject, mode: Mode) {
        let whom = Whom::Person(person);
        let author = Author::PolicyHolder(self.owner_id);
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

    fn open_asks(&mut self) -> Vec<OpenAskSeen> {
        let (raw, _) = self.owner_done(Name::new("checkin.open_asks"), &(), vault_place());
        postcard::from_bytes(&raw).expect("open asks")
    }

    fn approve_one_open_ask_no_tick(&mut self) {
        let asks = self.open_asks();
        assert_eq!(asks.len(), 1, "expected one open ask, got {asks:?}");
        let ans = AnswerArgs {
            ask: asks[0].ask,
            reply: Reply::ApproveOnce,
            proof: ProofKind::HolderKey,
            effect: asks[0].effect,
        };
        self.owner_done(Name::new("checkin.answer"), &ans, vault_place());
    }

    fn confirm_one_open_ask(&mut self) {
        self.approve_one_open_ask_no_tick();
        let report = self.tick();
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }

    fn install_pack(&mut self, decl: &Declaration) {
        self.owner_done_raw(INSTALL, decl.encode(), vault_place());
        let report = self.tick();
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }

    fn lantern_row(&mut self) -> CatalogueRow {
        let t = self.next_time();
        let read = self.gate.read_state(t);
        core_pack::read_row(&read.snapshot, &LANTERN)
            .expect("catalogue reads")
            .expect("lantern installed")
            .1
    }

    fn lantern_in_force(&mut self) -> (PackState, Version) {
        let row = self.lantern_row();
        (row.state, row.pin_in_force().expect("pin in force").version)
    }

    fn changed_packs(&self) -> Vec<(Name, Version, Version)> {
        self.gate
            .changed_packs()
            .into_iter()
            .map(|c| (c.pack, c.in_force, c.linked))
            .collect()
    }

    fn lantern_grants(&self) -> Vec<(GrantId, Giver, Vec<Name>)> {
        self.gate
            .folded
            .grant
            .standing_of(&pack_holder(&LANTERN))
            .into_iter()
            .map(|g| (g.id, g.giver, g.powers.iter().cloned().collect()))
            .collect()
    }

    fn ping_as(&mut self, who: Option<&Device>) -> CallAnswer {
        let bytes = postcard::to_allocvec(&Nothing).expect("encodes");
        match who {
            None => self.owner_call_raw(LANTERN_PING, bytes, vault_place(), None),
            Some(dev) => {
                self.device_call_raw(dev, LANTERN_PING, bytes, vault_place(), None)
                    .1
            }
        }
    }

    fn accept_opening_listed(&mut self, who: Option<&Device>) -> (bool, Option<OpeningListed>) {
        let ans = match who {
            None => self.owner_call_raw(
                LIST_VERBS,
                postcard::to_allocvec(&Nothing).expect("encodes"),
                vault_place(),
                None,
            ),
            Some(dev) => self.device_call(dev, LIST_VERBS, &Nothing, vault_place()),
        };
        let (raw, _) = expect_done(ans, "pack.list_verbs");
        let verbs: Vec<VerbListed> = postcard::from_bytes(&raw).expect("verbs decode");
        let entry = verbs
            .into_iter()
            .find(|v| v.name == ACCEPT_UPGRADE)
            .expect("pack.accept_upgrade listed");
        (entry.granted, entry.opening)
    }

    fn stored_receipt(&mut self, id: core_gate::ReceiptId) -> Receipt {
        let t = self.next_time();
        let read = self.gate.read_state(t);
        read_receipt(&read.snapshot, &id).expect("stored receipt readable")
    }
}

fn expect_done(ans: CallAnswer, label: &str) -> (Vec<u8>, Receipt) {
    match ans {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("{label}: expected Done, got {other:?}"),
    }
}

fn expect_refused(
    ans: CallAnswer,
    expected_word: &Name,
    label: &str,
) -> (Refusal, Option<Receipt>) {
    match ans {
        CallAnswer::Refused { refusal, receipt } => {
            assert_eq!(
                &refusal.word, expected_word,
                "{label}: unexpected refusal {refusal:?}"
            );
            (refusal, receipt)
        }
        other => panic!("{label}: expected Refused({expected_word}), got {other:?}"),
    }
}

fn assert_ping_version(env: &mut Env, who: Option<&Device>, expected: Version, label: &str) {
    let (raw, _) = expect_done(env.ping_as(who), label);
    let version: Version = postcard::from_bytes(&raw).expect("version decodes");
    assert_eq!(version, expected, "{label}: linked body version");
}

fn assert_ping_not_here(env: &mut Env, who: Option<&Device>, label: &str) {
    expect_refused(
        env.ping_as(who),
        &core_gate::words::NOT_AVAILABLE_HERE,
        label,
    );
}

fn check_owner_direct() {
    let v1 = lantern_decl(V1, &[]);
    let v2 = lantern_decl(V2, &[]);
    let mut env = Env::new(vec![v1.clone()], vec![Arc::new(LanternBody(v1.pin()))]);
    env.install_pack(&v1);
    let member = env.invite_person("Member", PersonKind::Human);
    env.give(
        None,
        Holder::person(member.id),
        &[LANTERN_PING],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    assert_ping_version(&mut env, Some(&member), V1, "v1 callable before upgrade");
    let v1_grants = env.lantern_grants();
    assert_eq!(v1_grants.len(), 1, "v1 pack grant exists");
    let v1_grant_id = v1_grants[0].0;

    // Reopen linking v2: changed_packs names lantern and linked body is not callable yet.
    env.reopen_lantern(&v2);
    assert_eq!(env.changed_packs(), vec![(LANTERN, V1, V2)]);
    assert_ping_not_here(&mut env, Some(&member), "v2 waits before owner accept");
    assert_eq!(
        env.accept_opening_listed(None),
        (
            true,
            Some(OpeningListed {
                key: accept_key(),
                opened: true,
            })
        )
    );

    // Unreadable bytes stay refused with pack.declaration_unreadable.
    expect_refused(
        env.owner_call_raw(ACCEPT_UPGRADE, vec![1, 2, 3], vault_place(), None),
        &DECLARATION_UNREADABLE,
        "owner unreadable declaration",
    );

    // Owner direct accept moves pin once with no named grant slot in receipt.under.
    let seq_before = env.gate.seq();
    let (raw, receipt) = expect_done(
        env.owner_call_raw(ACCEPT_UPGRADE, v2.encode(), vault_place(), None),
        "owner direct accept_upgrade",
    );
    assert_eq!(
        env.gate.seq(),
        seq_before + 1,
        "accept_upgrade is one commit"
    );
    let answer: CatalogueAnswer = postcard::from_bytes(&raw).expect("catalogue answer");
    assert_eq!(
        answer.row.as_ref().and_then(|r| r.pin_in_force()),
        Some(v2.pin())
    );
    assert!(answer.give_asked.is_empty());
    assert!(answer.waits.is_empty());
    assert!(answer.warnings.is_empty());
    assert!(answer.widening.is_some());
    assert_eq!(receipt.actor, Holder::person(env.owner_id));
    assert_eq!(receipt.for_whom, Holder::person(env.owner_id));
    assert_eq!(receipt.verb, ACCEPT_UPGRADE);
    assert_eq!(receipt.under, vec![env.owner_grant.0]);
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert_eq!(receipt.acts.len(), 1);
    assert_eq!(env.stored_receipt(receipt.id), receipt);

    assert_eq!(env.changed_packs(), vec![]);
    assert_eq!(env.lantern_in_force(), (PackState::Active, V2));
    assert_ping_version(
        &mut env,
        Some(&member),
        V2,
        "v2 callable after owner accept",
    );
    let row = env.lantern_row();
    assert!(
        core_pack::grant_counts(&row, v1_grant_id.0),
        "old grant counts under v2"
    );

    // Same-version re-accept refuses with pack.version_not_newer.
    expect_refused(
        env.owner_call_raw(ACCEPT_UPGRADE, v2.encode(), vault_place(), None),
        &VERSION_NOT_NEWER,
        "owner same version",
    );

    // Reopen (journal replay / fold_pack) preserves pin, verb callability, and receipt.
    env.reopen_lantern(&v2);
    assert_eq!(env.changed_packs(), vec![]);
    assert_eq!(env.lantern_in_force(), (PackState::Active, V2));
    assert_ping_version(&mut env, Some(&member), V2, "v2 callable after reopen");
    assert_eq!(env.stored_receipt(receipt.id), receipt);
}

fn check_non_owner_matrix_and_setting_open() {
    let v1 = lantern_decl(V1, &[]);
    let v2 = lantern_decl(V2, &[]);
    let v3 = lantern_decl(V3, &[powers::WORK]);
    let v4 = lantern_decl(V4, &[powers::WORK]);
    let v5 = lantern_decl(V5, &[powers::WORK]);

    let mut env = Env::new(vec![v1.clone()], vec![Arc::new(LanternBody(v1.pin()))]);
    env.install_pack(&v1);
    let v1_grant_id = env.lantern_grants()[0].0;
    let alder = env.invite_person("Alder", PersonKind::Human);
    let cedar = env.invite_person("Cedar", PersonKind::Human);
    let alder_ordinary = env.give(
        None,
        Holder::person(alder.id),
        &[ACCEPT_UPGRADE, LANTERN_PING, powers::READ],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    env.set_mode(alder.id, Subject::Class(REVERSIBLE_WORK), Mode::NeverAsk);

    env.reopen_lantern(&v2);
    assert_eq!(env.changed_packs(), vec![(LANTERN, V1, V2)]);
    assert_ping_not_here(&mut env, Some(&alder), "v2 waits before alder accept");

    // 2. Eligible non-Owner with ordinary power, no K -> closed (UPGRADE_WAITS), old pin and grant remain.
    assert_eq!(
        env.accept_opening_listed(Some(&alder)),
        (
            true,
            Some(OpeningListed {
                key: accept_key(),
                opened: false,
            })
        )
    );
    expect_refused(
        env.device_call_raw(&alder, ACCEPT_UPGRADE, vec![9, 8, 7], vault_place(), None)
            .1,
        &DECLARATION_UNREADABLE,
        "closed non-owner unreadable bytes",
    );
    let (closed_refusal, _) = expect_refused(
        env.device_call_raw(&alder, ACCEPT_UPGRADE, v2.encode(), vault_place(), None)
            .1,
        &UPGRADE_WAITS,
        "non-owner closed",
    );
    assert!(
        !closed_refusal.why.contains("setting.key."),
        "closed refusal leaks no grant power: {}",
        closed_refusal.why
    );
    assert_eq!(env.lantern_in_force(), (PackState::Active, V1));
    assert!(
        core_pack::grant_counts(&env.lantern_row(), v1_grant_id.0),
        "old grant remains valid under v1"
    );
    assert_ping_not_here(
        &mut env,
        Some(&alder),
        "v2 still unavailable after closed refusal",
    );
    assert!(env.open_asks().is_empty(), "closed call opens no ask");

    // Sibling key separation: granting & setting vault.owner_open.receipts does not open pack.accept_upgrade.
    let sibling_key = owner_open_key("vault.receipts").expect("sibling key");
    let sibling_power = setting_key_power(&sibling_key).expect("sibling power");
    env.give(
        None,
        Holder::person(alder.id),
        &[sibling_power],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    env.owner_set_key(sibling_key, Value::Bool(true));
    expect_refused(
        env.device_call_raw(&alder, ACCEPT_UPGRADE, v2.encode(), vault_place(), None)
            .1,
        &UPGRADE_WAITS,
        "sibling key separation",
    );
    assert_eq!(env.lantern_in_force(), (PackState::Active, V1));

    // 4. Distinct non-Owner (Cedar) attempting to grant setting.key.pack.owner_open.accept_upgrade -> closed.
    env.give(
        None,
        Holder::person(cedar.id),
        &[powers::GIVE, accept_key_power()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    env.give(
        Some(&cedar),
        Holder::person(alder.id),
        &[accept_key_power()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    expect_refused(
        env.device_call_raw(&alder, ACCEPT_UPGRADE, v2.encode(), vault_place(), None)
            .1,
        &UPGRADE_WAITS,
        "non-owner onward grant does not open",
    );
    assert_eq!(env.lantern_in_force(), (PackState::Active, V1));

    // 3a. Direct Owner Grant naming setting.key.pack.owner_open.accept_upgrade -> succeeds for pin with no extra powers.
    let opening = env.give(
        None,
        Holder::person(alder.id),
        &[accept_key_power()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    assert_eq!(
        env.accept_opening_listed(Some(&alder)),
        (
            true,
            Some(OpeningListed {
                key: accept_key(),
                opened: true,
            })
        )
    );
    let (raw, receipt_named) = expect_done(
        env.device_call_raw(&alder, ACCEPT_UPGRADE, v2.encode(), vault_place(), None)
            .1,
        "alder named grant accept v2",
    );
    let ans_v2: CatalogueAnswer = postcard::from_bytes(&raw).expect("catalogue answer v2");
    assert_eq!(
        ans_v2.row.as_ref().and_then(|r| r.pin_in_force()),
        Some(v2.pin())
    );
    assert!(ans_v2.give_asked.is_empty());
    assert!(ans_v2.waits.is_empty());
    assert!(ans_v2.warnings.is_empty());
    assert_eq!(receipt_named.actor, Holder::person(alder.id));
    assert_eq!(receipt_named.for_whom, Holder::person(alder.id));
    assert_eq!(receipt_named.verb, ACCEPT_UPGRADE);
    assert_eq!(receipt_named.under, vec![alder_ordinary.0, opening.0]);
    assert_eq!(receipt_named.end, ReceiptEnd::Applied);
    assert_eq!(receipt_named.acts.len(), 1);
    assert!(!is_owner(
        alder.id,
        &env.gate.folded.grant,
        &env.gate.folded.people
    ));
    assert_eq!(env.stored_receipt(receipt_named.id), receipt_named);
    assert_eq!(env.changed_packs(), vec![]);
    assert_ping_version(&mut env, Some(&alder), V2, "v2 callable after alder accept");
    assert!(core_pack::grant_counts(&env.lantern_row(), v1_grant_id.0));

    // Same-version re-accept under opening still refuses pack.version_not_newer.
    expect_refused(
        env.device_call_raw(&alder, ACCEPT_UPGRADE, v2.encode(), vault_place(), None)
            .1,
        &VERSION_NOT_NEWER,
        "alder same version",
    );

    // Reopen verifies fold_pack accepts Alder's signed ACT_INSTALL and receipt persists.
    env.reopen_lantern(&v2);
    assert_eq!(env.lantern_in_force(), (PackState::Active, V2));
    assert_ping_version(&mut env, Some(&alder), V2, "v2 callable after reopen");
    assert_eq!(env.stored_receipt(receipt_named.id), receipt_named);

    // 3b. Actual installer carried (NO synthetic Owner give rights): v3 widens grant_asked with memory.write,
    // Alder lacks grant.give -> pin moves to v3, give_asked == [memory.write], pack does NOT receive memory.write.
    env.reopen_lantern(&v3);
    assert_eq!(env.changed_packs(), vec![(LANTERN, V2, V3)]);
    let (raw, receipt_v3) = expect_done(
        env.device_call_raw(&alder, ACCEPT_UPGRADE, v3.encode(), vault_place(), None)
            .1,
        "alder named grant accept v3 without grant.give",
    );
    let ans_v3: CatalogueAnswer = postcard::from_bytes(&raw).expect("catalogue answer v3");
    assert_eq!(
        ans_v3.row.as_ref().and_then(|r| r.pin_in_force()),
        Some(v3.pin())
    );
    assert_eq!(ans_v3.give_asked, vec![powers::WORK]);
    assert!(
        ans_v3
            .widening
            .as_ref()
            .is_some_and(|w| w.powers.contains(&powers::WORK)),
        "widening records memory.write"
    );
    assert_eq!(receipt_v3.actor, Holder::person(alder.id));
    assert_eq!(receipt_v3.under, vec![alder_ordinary.0, opening.0]);
    assert_eq!(
        receipt_v3.acts.len(),
        1,
        "only ACT_INSTALL, no synthetic GIVE"
    );
    assert_eq!(
        env.lantern_grants().len(),
        1,
        "pack did not gain memory.write"
    );
    assert!(core_pack::grant_counts(&env.lantern_row(), v1_grant_id.0));
    assert_ping_version(&mut env, Some(&alder), V3, "v3 callable after alder accept");

    // 5. Owner takes back the opening Grant once -> fresh call closes while ordinary power stands.
    env.reopen_lantern(&v4);
    env.take_back(opening);
    expect_refused(
        env.device_call_raw(&alder, ACCEPT_UPGRADE, v4.encode(), vault_place(), None)
            .1,
        &UPGRADE_WAITS,
        "after take_back closes",
    );
    assert_eq!(env.lantern_in_force(), (PackState::Active, V3));
    assert_eq!(
        env.accept_opening_listed(Some(&alder)),
        (
            true,
            Some(OpeningListed {
                key: accept_key(),
                opened: false,
            })
        ),
        "ordinary pack.accept_upgrade power still stands after take_back"
    );

    // 6. Setting K = true (Change One) opens the branch with Setting opening basis; setting K = false closes it.
    env.owner_set_key(accept_key(), Value::Bool(true));
    assert_eq!(
        env.accept_opening_listed(Some(&alder)),
        (
            true,
            Some(OpeningListed {
                key: accept_key(),
                opened: true,
            })
        )
    );
    let (raw, receipt_setting) = expect_done(
        env.device_call_raw(&alder, ACCEPT_UPGRADE, v4.encode(), vault_place(), None)
            .1,
        "alder setting_open accept v4",
    );
    let ans_v4: CatalogueAnswer = postcard::from_bytes(&raw).expect("catalogue answer v4");
    assert_eq!(
        ans_v4.row.as_ref().and_then(|r| r.pin_in_force()),
        Some(v4.pin())
    );
    assert_eq!(ans_v4.give_asked, vec![powers::WORK]);
    assert_eq!(receipt_setting.actor, Holder::person(alder.id));
    assert_eq!(receipt_setting.verb, ACCEPT_UPGRADE);
    assert_eq!(
        receipt_setting.under,
        vec![alder_ordinary.0, owner_open_setting_basis(&accept_key())]
    );
    assert_eq!(env.stored_receipt(receipt_setting.id), receipt_setting);
    assert_ping_version(&mut env, Some(&alder), V4, "v4 callable after setting open");

    env.reopen_lantern(&v4);
    assert_eq!(env.lantern_in_force(), (PackState::Active, V4));
    assert_eq!(env.stored_receipt(receipt_setting.id), receipt_setting);

    env.owner_set_key(accept_key(), Value::Bool(false));
    env.reopen_lantern(&v5);
    expect_refused(
        env.device_call_raw(&alder, ACCEPT_UPGRADE, v5.encode(), vault_place(), None)
            .1,
        &UPGRADE_WAITS,
        "setting back to false closes again",
    );
    assert_eq!(env.lantern_in_force(), (PackState::Active, V4));
}

fn check_reaches_actual_installer_give_and_revocation_while_held() {
    let v1 = lantern_decl(V1, &[]);
    let v2 = lantern_decl(V2, &[powers::WORK]);
    let mut env = Env::new(vec![v1.clone()], vec![Arc::new(LanternBody(v1.pin()))]);
    env.install_pack(&v1);
    let v1_grant_id = env.lantern_grants()[0].0;

    // Human Birch holds grant.give + memory.write; the Owner's row makes Birch's REVERSIBLE_WORK ask
    // on the Owner ladder, letting us test revocation-while-held and full resumed two-act signing.
    let birch = env.invite_person("Birch", PersonKind::Human);
    let birch_ordinary = env.give(
        None,
        Holder::person(birch.id),
        &[ACCEPT_UPGRADE, powers::GIVE, powers::WORK, LANTERN_PING],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    env.set_mode(birch.id, Subject::Class(REVERSIBLE_WORK), Mode::AlwaysAsk);

    env.reopen_lantern(&v2);

    // Closed caller who holds grant.give + memory.write still refuses immediately in reaches (no ask opened).
    expect_refused(
        env.device_call_raw(&birch, ACCEPT_UPGRADE, v2.encode(), vault_place(), None)
            .1,
        &UPGRADE_WAITS,
        "closed birch with grant.give refuses before ask",
    );
    assert!(env.open_asks().is_empty(), "closed reaches opens no ask");

    // With opening: accepted() reaches checkin.world_widening (gives == true) -> Check-in holds the act.
    let opening_1 = env.give(
        None,
        Holder::person(birch.id),
        &[accept_key_power()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (held_call, ans) =
        env.device_call_raw(&birch, ACCEPT_UPGRADE, v2.encode(), vault_place(), None);
    assert!(
        matches!(ans, CallAnswer::Held { .. }),
        "widening give with actual installer reaches world_widening and holds: {ans:?}"
    );
    assert_eq!(env.open_asks().len(), 1, "one check-in ask opened");

    // Revoke opening while held, then approve ask -> resume refuses UPGRADE_WAITS and writes nothing.
    env.take_back(opening_1);
    env.approve_one_open_ask_no_tick();
    let t_resume = env.next_time();
    expect_refused(
        env.device_call_with_id(
            &birch,
            held_call,
            ACCEPT_UPGRADE,
            v2.encode(),
            vault_place(),
            None,
            t_resume,
        ),
        &UPGRADE_WAITS,
        "revoked while held refuses on resume",
    );
    let _ = env.tick();
    assert_eq!(env.lantern_in_force(), (PackState::Active, V1));
    assert_eq!(
        env.lantern_grants().len(),
        1,
        "no grant given on revoked resume"
    );

    // Fresh opening + ApproveOnce on the widening ask:
    // Birch accepts v2 and signs BOTH ACT_INSTALL and GIVE as actual installer.
    let opening_2 = env.give(
        None,
        Holder::person(birch.id),
        &[accept_key_power()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (call2, ans2) =
        env.device_call_raw(&birch, ACCEPT_UPGRADE, v2.encode(), vault_place(), None);
    let (raw, receipt) = match ans2 {
        CallAnswer::Done { output, receipt } => (output, receipt),
        CallAnswer::Held { .. } => {
            env.approve_one_open_ask_no_tick();
            let t2 = env.next_time();
            let done = expect_done(
                env.device_call_with_id(
                    &birch,
                    call2,
                    ACCEPT_UPGRADE,
                    v2.encode(),
                    vault_place(),
                    None,
                    t2,
                ),
                "resumed birch widening accept",
            );
            let _ = env.tick();
            done
        }
        other => panic!("unexpected birch accept_upgrade: {other:?}"),
    };
    let ans: CatalogueAnswer = postcard::from_bytes(&raw).expect("catalogue answer");
    assert_eq!(
        ans.row.as_ref().and_then(|r| r.pin_in_force()),
        Some(v2.pin())
    );
    assert!(
        ans.give_asked.is_empty(),
        "actual installer gave memory.write"
    );
    assert_eq!(receipt.actor, Holder::person(birch.id));
    assert_eq!(receipt.under, vec![birch_ordinary.0, opening_2.0]);
    assert_eq!(receipt.acts.len(), 2, "ACT_INSTALL + actual installer GIVE");

    let grants = env.lantern_grants();
    assert_eq!(grants.len(), 2, "old v1 grant + new v2 grant");
    let row = env.lantern_row();
    assert!(core_pack::grant_counts(&row, v1_grant_id.0));
    let new_grant = grants
        .iter()
        .find(|(id, _, _)| *id != v1_grant_id)
        .expect("new grant from birch");
    assert_eq!(
        new_grant.1,
        Giver::Person(birch.id),
        "giver is actual installer, not Owner"
    );
    assert_eq!(new_grant.2, vec![powers::WORK]);
    assert!(
        core_pack::grant_counts(&row, new_grant.0.0),
        "new grant recorded against v2 hash"
    );

    // Reopen preserves pin, both grants, and callable v2 body.
    env.reopen_lantern(&v2);
    assert_eq!(env.lantern_in_force(), (PackState::Active, V2));
    assert_ping_version(
        &mut env,
        Some(&birch),
        V2,
        "v2 callable after birch widening accept",
    );
    assert_eq!(env.lantern_grants().len(), 2);
}

fn check_nested_call_and_for_whom_isolation() {
    let v1 = lantern_decl(V1, &[]);
    let v2 = lantern_decl(V2, &[]);
    let relay = relay_decl();
    let mut env = Env::new(
        vec![v1.clone(), relay.clone()],
        vec![
            Arc::new(LanternBody(v1.pin())),
            Arc::new(RelayBody(relay.pin())),
        ],
    );
    env.install_pack(&v1);
    env.install_pack(&relay);

    let alder = env.invite_person("Alder", PersonKind::Human);
    let other = env.invite_person("Other", PersonKind::Human);
    env.give(
        None,
        pack_holder(&RELAY),
        &[ACCEPT_UPGRADE],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    env.give(
        None,
        Holder::person(alder.id),
        &[RELAY_TRY_ACCEPT, ACCEPT_UPGRADE],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    env.set_mode(alder.id, Subject::Class(REVERSIBLE_WORK), Mode::NeverAsk);

    env.reopen(
        vec![v2.clone(), relay.clone()],
        vec![
            Arc::new(LanternBody(v2.pin())),
            Arc::new(RelayBody(relay.pin())),
        ],
    );

    // Nested call as Owner refuses with UPGRADE_WAITS.
    let (raw, _) = expect_done(
        env.owner_call_raw(RELAY_TRY_ACCEPT, v2.encode(), vault_place(), None),
        "nested owner relay",
    );
    let inner: Option<Name> = postcard::from_bytes(&raw).expect("inner outcome");
    assert_eq!(
        inner,
        Some(UPGRADE_WAITS),
        "nested owner call must stay closed"
    );
    assert_eq!(env.lantern_in_force(), (PackState::Active, V1));

    // Nested call as Alder with Named opening Grant refuses with UPGRADE_WAITS.
    let opening = env.give(
        None,
        Holder::person(alder.id),
        &[accept_key_power()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (raw, _) = expect_done(
        env.device_call_raw(&alder, RELAY_TRY_ACCEPT, v2.encode(), vault_place(), None)
            .1,
        "nested alder named relay",
    );
    let inner: Option<Name> = postcard::from_bytes(&raw).expect("inner outcome");
    assert_eq!(
        inner,
        Some(UPGRADE_WAITS),
        "nested named call must stay closed"
    );
    assert_eq!(env.lantern_in_force(), (PackState::Active, V1));

    // Acting for another person (`for_whom != actor`) never carries direct Owner access.
    let for_other = env.device_call_raw(
        &alder,
        ACCEPT_UPGRADE,
        v2.encode(),
        vault_place(),
        Some(Holder::person(other.id)),
    );
    assert!(
        matches!(for_other.1, CallAnswer::Refused { .. }),
        "for_whom != actor must not succeed: {:?}",
        for_other.1
    );
    assert_eq!(env.lantern_in_force(), (PackState::Active, V1));

    // Nested call with Setting K = true STILL refuses with UPGRADE_WAITS (no pack body moves a pin).
    env.take_back(opening);
    env.owner_set_key(accept_key(), Value::Bool(true));
    let (raw, _) = expect_done(
        env.device_call_raw(&alder, RELAY_TRY_ACCEPT, v2.encode(), vault_place(), None)
            .1,
        "nested alder setting_open relay",
    );
    let inner: Option<Name> = postcard::from_bytes(&raw).expect("inner outcome");
    assert_eq!(
        inner,
        Some(UPGRADE_WAITS),
        "nested call must stay closed even when K = true"
    );
    assert_eq!(env.lantern_in_force(), (PackState::Active, V1));
}

fn check_agent_eligibility() {
    let v1 = lantern_decl(V1, &[]);
    let v2 = lantern_decl(V2, &[]);
    let mut env = Env::new(vec![v1.clone()], vec![Arc::new(LanternBody(v1.pin()))]);
    env.install_pack(&v1);
    let v1_grant_id = env.lantern_grants()[0].0;

    let spark = env.invite_person("Spark", PersonKind::Agent);
    env.name_agent_here(spark.id);
    let spark_ordinary = env.give(
        None,
        Holder::person(spark.id),
        &[ACCEPT_UPGRADE, LANTERN_PING],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    env.set_mode(spark.id, Subject::Class(REVERSIBLE_WORK), Mode::NeverAsk);

    env.reopen_lantern(&v2);
    assert_ping_not_here(&mut env, Some(&spark), "v2 waits before agent accept");

    // Closed agent -> UPGRADE_WAITS.
    expect_refused(
        env.device_call_raw(&spark, ACCEPT_UPGRADE, v2.encode(), vault_place(), None)
            .1,
        &UPGRADE_WAITS,
        "closed agent refused",
    );
    assert_eq!(env.lantern_in_force(), (PackState::Active, V1));

    // Direct Owner Grant naming setting.key.pack.owner_open.accept_upgrade opens pack.accept_upgrade for agent.
    let spark_opening = env.give(
        None,
        Holder::person(spark.id),
        &[accept_key_power()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (raw, receipt) = expect_done(
        env.device_call_raw(&spark, ACCEPT_UPGRADE, v2.encode(), vault_place(), None)
            .1,
        "agent named grant accept v2",
    );
    let ans: CatalogueAnswer = postcard::from_bytes(&raw).expect("catalogue answer");
    assert_eq!(
        ans.row.as_ref().and_then(|r| r.pin_in_force()),
        Some(v2.pin())
    );
    assert!(ans.give_asked.is_empty());
    assert_eq!(receipt.actor, Holder::person(spark.id));
    assert_eq!(receipt.for_whom, Holder::person(spark.id));
    assert_eq!(receipt.verb, ACCEPT_UPGRADE);
    assert_eq!(receipt.under, vec![spark_ordinary.0, spark_opening.0]);
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert!(!is_owner(
        spark.id,
        &env.gate.folded.grant,
        &env.gate.folded.people
    ));
    assert!(core_pack::grant_counts(&env.lantern_row(), v1_grant_id.0));
    assert_ping_version(&mut env, Some(&spark), V2, "v2 callable after agent accept");

    env.reopen_lantern(&v2);
    assert_eq!(env.lantern_in_force(), (PackState::Active, V2));
    assert_ping_version(&mut env, Some(&spark), V2, "v2 callable after agent reopen");
    let stored = env.stored_receipt(receipt.id);
    assert_eq!(stored.id, receipt.id);
    assert_eq!(stored.call, receipt.call);
    assert_eq!(stored.verb, ACCEPT_UPGRADE);
    assert_eq!(stored.actor, Holder::person(spark.id));
    assert_eq!(stored.for_whom, Holder::person(spark.id));
    assert_eq!(stored.under, vec![spark_ordinary.0, spark_opening.0]);
    assert_eq!(stored.end, ReceiptEnd::Applied);
    assert_eq!(stored.acts, receipt.acts);
    assert!(
        stored.changed.contains(&core_pack::row_key(&LANTERN)),
        "stored receipt records catalogue move"
    );

    // Agent widening with grant.give + memory.write under REVERSIBLE_WORK = NeverAsk proves
    // reaches() runs accepted() with the same owner_access() decision: closed refuses immediately,
    // while open reaches GuardedEffect::WorldWideningByAgent and holds despite NeverAsk.
    let v3 = lantern_decl(V3, &[powers::WORK]);
    env.give(
        None,
        Holder::person(spark.id),
        &[powers::GIVE, powers::WORK],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    env.take_back(spark_opening);
    env.reopen_lantern(&v3);
    expect_refused(
        env.device_call_raw(&spark, ACCEPT_UPGRADE, v3.encode(), vault_place(), None)
            .1,
        &UPGRADE_WAITS,
        "closed agent widening refuses before GuardedEffect::WorldWideningByAgent",
    );
    let _spark_opening_2 = env.give(
        None,
        Holder::person(spark.id),
        &[accept_key_power()],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, agent_widen) =
        env.device_call_raw(&spark, ACCEPT_UPGRADE, v3.encode(), vault_place(), None);
    assert!(
        matches!(agent_widen, CallAnswer::Held { .. }),
        "opened agent widening must reach WorldWideningByAgent and hold despite NeverAsk: {agent_widen:?}"
    );
    assert_eq!(env.lantern_in_force(), (PackState::Active, V2));
}

#[test]
fn owner_key_upgrade() {
    check_owner_direct();
    check_non_owner_matrix_and_setting_open();
    check_reaches_actual_installer_give_and_revocation_while_held();
    check_nested_call_and_for_whom_isolation();
    check_agent_eligibility();
}
