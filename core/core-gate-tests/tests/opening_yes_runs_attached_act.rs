//! End-to-end integration tests for row `opening-yes-runs-attached-act-and-once`:
//!
//! Proves through the real `Gate` on a fresh ONE-machine vault with an agent whose reversible work
//! asks (the one Check-in mode row is the Owner's, `AlwaysAsk`; no `NeverAsk` row stands):
//! - (a) Local pack write without signed act: `ApproveOnce` lands once, `checkin.own_ask_state`
//!   reads `Went`, repeating the same call adds nothing; `ApproveAlways` runs the attached act
//!   once while a subsequent new write by that agent still hits its ordinary Check-in wait (not
//!   `StopAsking`, no further mode row written).
//! - (b) Signed-act targets folded under Owner access (`machine.set_name` and `people.let_back_in`):
//!   `checkin.open_asks` offers `ApproveAlways` and `Deny` only (never `ApproveOnce`), answering
//!   `ApproveOnce` is refused with `checkin.other_effect`, and after `ApproveAlways` on
//!   `machine.set_name`, `checkin.own_ask_state` reads `Went` and re-telling the exact call after
//!   signing `machine.name_set` commits `done` with `machine.read` showing the new name and
//!   `receipt.under` citing the `ApproveAlways` Grant (all with NO `NeverAsk` mode row).
//! - (c) Ordinary Check-in wait NOT settled by the Owner's opening answer (both ladder rung 0 not
//!   reaching the answering Owner and a two-Owner Erase delay window): both `ApproveOnce` and
//!   `ApproveAlways` refuse `checkin.other_act` at resume and write nothing.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::mode::TABLE_MODE_ROW;
use core_checkin::{
    AskId, AskState, Author, DAY_MS, Mode, ModeRow, ProofKind, Reply, Subject, Whom,
    classes::{ERASE as CLASS_ERASE, REVERSIBLE_WORK},
    effects::ERASE as EFFECT_ERASE,
    keys::VETO_WINDOW_MS,
};
use core_decls::grant::{GrantId, GrantKind, Holder, Reach, owner_open_key, powers, roles};
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SlotValue, Value};
use core_gate::call::invitee::accept_on_own_proof;
use core_gate::call::{HandedValue, deny_opening, read_held, resume_held};
use core_gate::core_body::part_b::checkin::{
    ANSWER, AnswerArgs, ModeChange, OPEN_ASKS, OWN_ASK_STATE, OpenAskSeen, OwnAskSeen,
};
use core_gate::core_body::part_b::machine::{
    MachineSeen, NameArgs, READ as MACHINE_READ, SET_NAME,
};
use core_gate::core_body::part_b::opening_request::OpeningOutcome;
use core_gate::core_body::part_b::people::{
    InviteArgs, Invited, LET_BACK_IN, LetBackInArgs, PUT_OUT, PutOutArgs,
};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Receipt, Times};
use core_gate_read::opening::{
    OpeningBinding, OpeningChoice, OpeningPreview, OpeningRequest, OpeningSource, OpeningTarget,
    REQUEST_OPENING, normalize_reach,
};
use core_grant::fold::Give;
use core_grant::judge::setting_key_power;
use core_machine::MachineId;
use core_machine::acts::AgentNamed;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use core_people::acts::PutOutHow;
use core_people::proof::PURPOSE_CALLER_PROOF;
use core_people::{PersonId, PersonKind, Presented};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_secret::{KeyHandle, Keystore, PublicKey};
use core_setting::SettingPlace;
use core_vault::SignedAct;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tempfile::TempDir;

const TEST_P: Purpose = Purpose::new("test.opening_yes_runs_attached_act");
const PACK: Name = Name::new("opening_attached");
const VERB_WRITE: Name = Name::new("opening_attached.write");
const VERB_WRITE_ERASE: Name = Name::new("opening_attached.write_erase");
const KIND_MARKER: Name = Name::new("opening_attached.marker");
const EFFECT_MARK: Name = Name::new("opening_attached.mark");
const WORD_CLOSED: Name = Name::new("opening_attached.closed");
const WORD_FRAME: Name = Name::new("opening_attached.frame");

fn key_of(verb: &Name) -> Name {
    owner_open_key(verb.as_str()).expect("verb has owner_open key")
}

fn at(ms: u64) -> Times {
    Times {
        authority: Moment(ms),
        recording: Moment(ms),
    }
}

fn frame<T: serde::Serialize>(args: &T) -> Vec<u8> {
    ActInput {
        args: postcard::to_allocvec(args).expect("args encode"),
        ..ActInput::default()
    }
    .encode()
}

fn marker_key(tag: &str) -> RowKey {
    RowKey::by_id(KIND_MARKER, Id::of(TEST_P, &[b"marker", tag.as_bytes()]))
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct MarkerBody {
    tag: String,
    actor: Holder,
    place: Place,
}

fn owner_open_decl(verb: &Name) -> KeyDecl {
    KeyDecl::new(
        key_of(verb),
        Value::Bool(false),
        Value::Bool(false),
        CompareRule::FalseIsStricter,
    )
    .at(&[PlaceKind::Vault])
    .risky()
}

fn probe_declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds
        .push(KindDecl::new(KIND_MARKER, KIND_MARKER, Shape::Table));
    d.effects.push(EffectDecl {
        name: EFFECT_MARK,
        guarded: false,
    });
    d.words.error_words = vec![WORD_CLOSED, WORD_FRAME];
    let tag = Name::new("opening_attached.tag");
    let out = Name::new("opening_attached.out");
    let write = VerbDecl::write(
        VERB_WRITE,
        tag.clone(),
        out.clone(),
        REVERSIBLE_WORK,
        Undo::ByVerb { verb: VERB_WRITE },
        &[EFFECT_MARK],
    );
    let write_erase = VerbDecl::write(
        VERB_WRITE_ERASE,
        tag,
        out,
        CLASS_ERASE,
        Undo::OneWay,
        &[EFFECT_ERASE],
    );
    d.verbs = vec![write, write_erase];
    d.keys = vec![
        owner_open_decl(&VERB_WRITE),
        owner_open_decl(&VERB_WRITE_ERASE),
    ];
    d
}

struct ProbeBody {
    pin: Pin,
    write_runs: Arc<AtomicUsize>,
}

impl CompiledBody for ProbeBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        _name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let Ok(inp) = postcard::from_bytes::<ActInput>(input) else {
            return Err(Refusal::new(WORD_FRAME, "probe frame unreadable"));
        };
        let tag: String = postcard::from_bytes(&inp.args).unwrap_or_default();
        if !core.owner_access().is_open() {
            return Err(deny_opening(Refusal::new(
                WORD_CLOSED,
                "probe Owner branch is closed",
            )));
        }
        self.write_runs.fetch_add(1, Ordering::SeqCst);
        let body = MarkerBody {
            tag: tag.clone(),
            actor: cx.actor,
            place: cx.place,
        };
        let row = Draft::of(marker_key(&tag), KIND_MARKER, cx.place, &body);
        Ok(Answer {
            output: format!("done:{tag}").into_bytes(),
            batch: Batch::new().put(row),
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
    handle: KeyHandle,
}

impl Device {
    fn key(&self) -> PublicKey {
        self.keys.public(&self.handle).expect("device public key")
    }

    fn present(&self, gate: &Gate, call: CallId, t: Times) -> Presented {
        let ch = gate.challenge_for(call, t);
        let sig = self
            .keys
            .sign(&self.handle, PURPOSE_CALLER_PROOF, &ch.message())
            .expect("challenge signs");
        Presented::Key {
            key: self.key(),
            signature: sig,
        }
    }
}

struct Env {
    _dir: TempDir,
    gate: Gate,
    owner: PersonId,
    owner_signing_key: KeyHandle,
    clock: u64,
    write_runs: Arc<AtomicUsize>,
}

impl Env {
    fn open() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let store_dir = dir.path().join("vault");
        let keys_dir = dir.path().join("keys");
        let decl = probe_declaration();
        let write_runs = Arc::new(AtomicUsize::new(0));
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(ProbeBody {
            pin: decl.pin(),
            write_runs: write_runs.clone(),
        });
        let keystore = Keystore::open(&keys_dir).expect("keystore opens");
        let gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(store_dir),
            keystore,
            compiled: vec![decl.clone()],
            bodies: vec![body],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".into(),
            times: at(1_000),
        })
        .expect("gate opens");
        let owner = core_grant::owners(&gate.folded.grant, &gate.folded.people)[0];
        let owner_signing_key = gate.signing_key.expect("rooted owner signing key");
        let mut env = Self {
            _dir: dir,
            gate,
            owner,
            owner_signing_key,
            clock: 2_000,
            write_runs,
        };
        let install_call = CallId::of(&[b"pack-install"]);
        let _ = expect_done(
            env.owner_call_with_id(
                install_call,
                Name::new("pack.install"),
                ActInput {
                    args: decl.encode(),
                    ..ActInput::default()
                }
                .encode(),
                vault_place(),
            ),
            "pack.install",
        );
        let r = env.tick();
        assert!(
            r.refused.is_empty(),
            "install tick refused: {:?}",
            r.refused
        );
        env
    }

    fn next_time(&mut self) -> Times {
        self.clock += 100;
        at(self.clock)
    }

    fn present_owner(&self, call: CallId, t: Times) -> Presented {
        let ch = self.gate.challenge_for(call, t);
        let pub_key = self
            .gate
            .keystore
            .public(&self.owner_signing_key)
            .expect("owner public key");
        let sig = self
            .gate
            .keystore
            .sign(&self.owner_signing_key, PURPOSE_CALLER_PROOF, &ch.message())
            .expect("owner signs");
        Presented::Key {
            key: pub_key,
            signature: sig,
        }
    }

    fn owner_call_with_id(
        &mut self,
        call: CallId,
        verb: Name,
        input: Vec<u8>,
        place: Place,
    ) -> CallAnswer {
        let t = self.next_time();
        let presented = self.present_owner(call, t);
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

    fn owner_done<T: serde::Serialize>(
        &mut self,
        verb: Name,
        args: &T,
        place: Place,
    ) -> (Vec<u8>, Receipt) {
        let label = format!("owner-{verb}-{}", self.clock + 100);
        let call = CallId::of(&[label.as_bytes()]);
        match self.owner_call_with_id(call, verb.clone(), frame(args), place) {
            CallAnswer::Done { output, receipt } => (output, receipt),
            other => panic!("owner {verb} expected Done, got {other:?}"),
        }
    }

    fn owner_confirmed<T: serde::Serialize>(&mut self, verb: Name, args: &T, place: Place) {
        let label = format!("owner-confirm-{verb}-{}", self.clock + 100);
        let call = CallId::of(&[label.as_bytes()]);
        match self.owner_call_with_id(call, verb.clone(), frame(args), place) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => {
                let asks = self.open_asks_owner();
                let target = asks
                    .iter()
                    .find(|a| a.opening.is_none())
                    .expect("ordinary open ask");
                let answer = AnswerArgs {
                    ask: target.ask,
                    reply: Reply::ApproveOnce,
                    proof: ProofKind::HolderKey,
                    effect: target.effect,
                };
                self.owner_done(ANSWER, &answer, vault_place());
                let rep = self.tick();
                assert!(
                    rep.refused.is_empty(),
                    "confirm tick refused: {:?}",
                    rep.refused
                );
            }
            other => panic!("owner {verb} expected Done/Held, got {other:?}"),
        }
    }

    fn invite(&mut self, label: &str, kind: PersonKind) -> Device {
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
        let handle = keys.generate();
        let t = self.next_time();
        let joined = accept_on_own_proof(
            &mut self.gate,
            &keys,
            &handle,
            invited.invitation,
            secret,
            &format!("join-{label}"),
            vault_place(),
            t,
        )
        .expect("invitee accepts");
        assert!(matches!(joined, CallAnswer::Done { .. }), "{joined:?}");
        Device {
            id: invited.person,
            keys,
            handle,
        }
    }

    fn give(&mut self, holder: Holder, powers: &[Name]) -> GrantId {
        let before: Vec<GrantId> = self
            .gate
            .folded
            .grant
            .standing_of(&holder)
            .into_iter()
            .map(|g| g.id)
            .collect();
        let give = Give {
            holder,
            role: None,
            powers: powers.iter().cloned().collect(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        self.owner_done(Name::new("grant.give"), &give, vault_place());
        self.gate
            .folded
            .grant
            .standing_of(&holder)
            .into_iter()
            .find(|g| !before.contains(&g.id))
            .expect("new grant stands")
            .id
    }

    fn make_owner(&mut self, person: PersonId) {
        self.owner_confirmed(
            Name::new("grant.make_owner"),
            &Holder::person(person),
            vault_place(),
        );
    }

    fn name_agent_here(&mut self, agent: PersonId) {
        let args = AgentNamed {
            machine: MachineId(self.gate.machine()),
            agent,
            moved_from: None,
        };
        self.owner_confirmed(Name::new("machine.name_agent"), &args, vault_place());
    }

    fn never_ask(&mut self, person: PersonId) {
        self.reversible_work_row(person, Mode::NeverAsk);
    }

    fn always_ask(&mut self, person: PersonId) {
        self.reversible_work_row(person, Mode::AlwaysAsk);
    }

    fn reversible_work_row(&mut self, person: PersonId, mode: Mode) {
        let whom = Whom::Person(person);
        let author = Author::PolicyHolder(self.owner);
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

    fn tell(&mut self, who: &Device, req: &CallReq) -> CallAnswer {
        let t = self.next_time();
        let mut req = req.clone();
        req.presented = who.present(&self.gate, req.call, t);
        self.gate.call(req, t)
    }

    fn tell_signing(&mut self, who: &Device, req: &CallReq) -> CallAnswer {
        let mut signed: Vec<SignedAct> = Vec::new();
        for _ in 0..4 {
            let t = self.next_time();
            let mut r = req.clone();
            r.presented = who.present(&self.gate, r.call, t);
            let ans = self.gate.call(r.clone(), t);
            let CallAnswer::Refused { refusal, .. } = &ans else {
                return ans;
            };
            if refusal.word != core_gate::words::SIGN_THIS_FIRST {
                return ans;
            }
            let frames = self.gate.acts_to_sign(r.call, &r.presented, t);
            assert!(!frames.is_empty(), "SIGN_THIS_FIRST must supply frames");
            for body in frames {
                if !signed.iter().any(|a| a.body == body) {
                    let act = SignedAct::sign(body, &who.keys, &who.handle).expect("signs frame");
                    signed.push(act);
                }
            }
            self.gate.hand_signed_acts(r.call, signed.clone());
        }
        panic!("tell_signing exceeded signing rounds");
    }

    fn request_opening_req(
        &self,
        label: &str,
        key: Name,
        reason: &str,
        target: Option<OpeningTarget>,
        place: Place,
    ) -> CallReq {
        let req = OpeningRequest {
            key,
            requester_reason: reason.to_string(),
            target,
        };
        CallReq {
            call: CallId::of(&[b"req-open", label.as_bytes()]),
            verb: REQUEST_OPENING,
            input: frame(&req),
            presented: Presented::OneMachine,
            for_whom: None,
            place,
        }
    }

    fn open_asks_owner(&mut self) -> Vec<OpenAskSeen> {
        let (raw, _) = self.owner_done(OPEN_ASKS, &(), vault_place());
        postcard::from_bytes(&raw).expect("open asks decode")
    }

    fn own_ask_state(&mut self, who: &Device, ask: AskId) -> OwnAskSeen {
        let call = CallId::of(&[
            b"own-ask-state",
            ask.0.as_bytes(),
            &self.clock.to_le_bytes(),
        ]);
        let ans = self.tell(
            who,
            &CallReq {
                call,
                verb: OWN_ASK_STATE,
                input: frame(&ask),
                presented: Presented::OneMachine,
                for_whom: None,
                place: vault_place(),
            },
        );
        match ans {
            CallAnswer::Done { output, .. } => {
                postcard::from_bytes(&output).expect("OwnAskSeen decodes")
            }
            other => panic!("checkin.own_ask_state expected Done, got {other:?}"),
        }
    }

    fn owner_answer_opening(
        &mut self,
        preview: &OpeningPreview,
        choice: OpeningChoice,
        proof: ProofKind,
    ) -> CallAnswer {
        let offered = preview
            .choices
            .iter()
            .find(|c| c.choice == choice && c.proof == proof)
            .expect("offered choice matches");
        let reply = match choice {
            OpeningChoice::ApproveOnce => Reply::ApproveOnce,
            OpeningChoice::ApproveAlways => Reply::ApproveAlways,
            OpeningChoice::Deny => Reply::Deny,
        };
        let (ask_row, _) =
            core_checkin::read_ask(&self.gate.store.snapshot(), preview.ask).expect("ask exists");
        let args = AnswerArgs {
            ask: preview.ask,
            reply,
            proof,
            effect: ask_row.act.effect,
        };
        self.owner_call_with_id(offered.call_id, ANSWER, frame(&args), preview.place)
    }

    /// Computes the exact bound `ApproveOnce` call id from the stored ask/held act so an explicit
    /// `ApproveOnce` attempt reaches `check_once_rules` (driven by `local_write == false`).
    fn owner_attempt_unoffered_approve_once(
        &mut self,
        preview: &OpeningPreview,
        request: OpeningRequest,
        proof: ProofKind,
    ) -> CallAnswer {
        let snap = self.gate.store.snapshot();
        let (ask_row, _) = core_checkin::read_ask(&snap, preview.ask).expect("ask exists");
        let (held, _) =
            read_held(&snap, &core_gate::HeldId(ask_row.act.held_act)).expect("held act exists");
        let binding = OpeningBinding {
            vault: self.gate.folded.vault.vault(),
            machine: self.gate.machine(),
            ask: ask_row.id,
            owner: self.owner,
            owner_kind: self
                .gate
                .folded
                .people
                .kind(&self.owner)
                .expect("owner kind"),
            requester: ask_row.asker,
            fork: ask_row.fork,
            place: held.place,
            reach: normalize_reach(ask_row.act.reach),
            source: OpeningSource::Direct,
            proposal: held.call,
            request,
            effect: Some(held.effect),
            named: Vec::new(),
        };
        let full_preview = binding.preview().expect("binding preview");
        let offered = full_preview
            .choices
            .iter()
            .find(|c| c.choice == OpeningChoice::ApproveOnce && c.proof == proof)
            .expect("full preview has ApproveOnce call id");
        let args = AnswerArgs {
            ask: preview.ask,
            reply: Reply::ApproveOnce,
            proof,
            effect: ask_row.act.effect,
        };
        self.owner_call_with_id(offered.call_id, ANSWER, frame(&args), preview.place)
    }

    fn read_machines(&mut self) -> Vec<MachineSeen> {
        let (raw, _) = self.owner_done(MACHINE_READ, &(), vault_place());
        postcard::from_bytes(&raw).expect("MachineSeen list decodes")
    }

    fn marker(&self, tag: &str) -> Option<MarkerBody> {
        self.gate
            .store
            .snapshot()
            .get(&marker_key(tag))
            .and_then(|r| r.read::<MarkerBody>())
    }

    fn mode_row_count(&self) -> usize {
        self.gate.store.snapshot().scan(&TABLE_MODE_ROW, &[]).len()
    }

    fn tick(&mut self) -> core_gate::tick::TickReport {
        let t = self.next_time();
        self.gate.tick(t, TickBudget::default())
    }
}

fn expect_held(gate: &Gate, ans: CallAnswer, ctx: &str) -> (core_gate::HeldId, AskId) {
    match ans {
        CallAnswer::Held { held, .. } => {
            let (row, _) = read_held(&gate.store.snapshot(), &held).expect("held row exists");
            (held, row.ask)
        }
        other => panic!("{ctx}: expected Held, got {other:?}"),
    }
}

fn expect_done(ans: CallAnswer, ctx: &str) -> (Vec<u8>, Receipt) {
    match ans {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("{ctx}: expected Done, got {other:?}"),
    }
}

fn expect_refused(ans: CallAnswer, ctx: &str) -> (Refusal, Option<Receipt>) {
    match ans {
        CallAnswer::Refused { refusal, receipt } => (refusal, receipt),
        other => panic!("{ctx}: expected Refused, got {other:?}"),
    }
}

/// (a) Local pack write without signed act on a fresh one-machine vault where the agent's one
/// Check-in mode row is the Owner's `AlwaysAsk` (its reversible work asks; no row lets it go):
/// - `ApproveOnce` lands the attached write once, `checkin.own_ask_state` reads `Went`, repeating
///   the same call adds nothing;
/// - `ApproveAlways` lands the attached write once (no further mode row), while a subsequent
///   new write by the same agent still hits its ordinary Check-in wait (not `StopAsking`).
#[test]
fn local_pack_write_approve_once_and_approve_always_with_no_mode_row() {
    let mut env = Env::open();
    let agent = env.invite("DefaultAgentA", PersonKind::Agent);
    env.give(Holder::person(agent.id), &[VERB_WRITE, powers::READ]);
    env.name_agent_here(agent.id);
    env.always_ask(agent.id);
    assert_eq!(
        env.mode_row_count(),
        1,
        "the agent's one Check-in mode row makes its work ask"
    );

    // 1. ApproveOnce on local pack write.
    let req_once = env.request_opening_req(
        "a-once-1",
        key_of(&VERB_WRITE),
        "run local pack write once",
        Some(OpeningTarget {
            verb: VERB_WRITE,
            frame: frame(&"once-default".to_string()),
        }),
        vault_place(),
    );
    let (_held_once, ask_once) = {
        let _ans = env.tell(&agent, &req_once);
        expect_held(&env.gate, _ans, "request_opening ApproveOnce")
    };
    assert_eq!(env.own_ask_state(&agent, ask_once), OwnAskSeen::Waits);

    let preview_once = env
        .open_asks_owner()
        .into_iter()
        .find(|a| a.ask == ask_once)
        .and_then(|a| a.opening)
        .expect("ApproveOnce preview");
    assert!(
        preview_once
            .choices
            .iter()
            .any(|c| c.choice == OpeningChoice::ApproveOnce),
        "local pack write offers ApproveOnce"
    );

    let _ = expect_done(
        env.owner_answer_opening(
            &preview_once,
            OpeningChoice::ApproveOnce,
            ProofKind::HolderKey,
        ),
        "owner ApproveOnce",
    );
    assert!(
        matches!(env.own_ask_state(&agent, ask_once), OwnAskSeen::Went { .. }),
        "checkin.own_ask_state reads Went after ApproveOnce"
    );

    let rep = env.tick();
    assert!(rep.refused.is_empty(), "tick refused: {:?}", rep.refused);
    assert_eq!(env.write_runs.load(Ordering::SeqCst), 1);
    let m1 = env
        .marker("once-default")
        .expect("local pack write effect landed once");
    assert_eq!(m1.actor, Holder::person(agent.id));
    assert!(
        matches!(env.own_ask_state(&agent, ask_once), OwnAskSeen::Went { .. }),
        "checkin.own_ask_state keeps Went after resume"
    );

    // Repeating the exact same call adds nothing.
    let (repeat_out, _) = expect_done(
        env.tell(&agent, &req_once),
        "repeating ApproveOnce call returns terminal Done",
    );
    assert!(repeat_out.is_empty());
    assert_eq!(
        env.write_runs.load(Ordering::SeqCst),
        1,
        "repeating the same call executes nothing more"
    );
    assert_eq!(env.mode_row_count(), 1);

    // 2. ApproveAlways on local pack write (still the one `AlwaysAsk` row alone).
    let req_always = env.request_opening_req(
        "a-always-1",
        key_of(&VERB_WRITE),
        "ongoing local pack write",
        Some(OpeningTarget {
            verb: VERB_WRITE,
            frame: frame(&"always-default-1".to_string()),
        }),
        vault_place(),
    );
    let (_held_always, ask_always) = {
        let _ans = env.tell(&agent, &req_always);
        expect_held(&env.gate, _ans, "request_opening ApproveAlways")
    };
    let preview_always = env
        .open_asks_owner()
        .into_iter()
        .find(|a| a.ask == ask_always)
        .and_then(|a| a.opening)
        .expect("ApproveAlways preview");
    let _ = expect_done(
        env.owner_answer_opening(
            &preview_always,
            OpeningChoice::ApproveAlways,
            ProofKind::HolderKey,
        ),
        "owner ApproveAlways",
    );
    assert!(
        matches!(
            env.own_ask_state(&agent, ask_always),
            OwnAskSeen::Went { .. }
        ),
        "checkin.own_ask_state reads Went after ApproveAlways"
    );

    let rep2 = env.tick();
    assert!(rep2.refused.is_empty(), "tick2 refused: {:?}", rep2.refused);
    assert_eq!(env.write_runs.load(Ordering::SeqCst), 2);
    let m2 = env
        .marker("always-default-1")
        .expect("ApproveAlways attached write landed once");
    assert_eq!(m2.actor, Holder::person(agent.id));
    assert_eq!(
        env.mode_row_count(),
        1,
        "ApproveAlways writes NO Check-in mode row (never StopAsking)"
    );

    // A subsequent NEW direct write by the same agent has Owner access under the Grant,
    // yet STILL waits by its ordinary Check-in mode!
    let next_write = CallReq {
        call: CallId::of(&[b"subsequent-write"]),
        verb: VERB_WRITE,
        input: frame(&"always-default-2".to_string()),
        presented: Presented::OneMachine,
        for_whom: None,
        place: vault_place(),
    };
    let (_held_next, ask_next) = {
        let _ans = env.tell(&agent, &next_write);
        expect_held(
            &env.gate,
            _ans,
            "subsequent write must hit ordinary Check-in wait",
        )
    };
    let (ask_next_row, _) =
        core_checkin::read_ask(&env.gate.store.snapshot(), ask_next).expect("ordinary ask row");
    assert!(
        !core_checkin::ask::opening::is_opening(&ask_next_row),
        "subsequent wait is an ordinary Check-in ask, not an opening ask"
    );
    assert!(
        env.marker("always-default-2").is_none(),
        "subsequent write has not executed while waiting"
    );
}

/// (b) Signed acts folded under Owner access (`machine.set_name` and `people.let_back_in`):
/// - `checkin.open_asks` offers `ApproveAlways` and `Deny`, NOT `ApproveOnce`;
/// - answering `ApproveOnce` is refused with `checkin.other_effect`;
/// - approving `ApproveAlways` on `machine.set_name` reports `Went` on `checkin.own_ask_state`;
///   re-telling the exact same call and signing `machine.name_set` commits `done`, `machine.read`
///   shows the new name, and `receipt.under` cites the `ApproveAlways` Grant (with NO `NeverAsk`
///   mode row).
#[test]
fn signed_act_targets_omit_and_refuse_approve_once_and_complete_under_approve_always() {
    let mut env = Env::open();
    let agent = env.invite("DefaultAgentB", PersonKind::Agent);
    let bob = env.invite("PutOutBob", PersonKind::Human);
    env.owner_confirmed(
        PUT_OUT,
        &PutOutArgs {
            person: bob.id,
            how: PutOutHow::Remove,
        },
        vault_place(),
    );
    env.give(
        Holder::person(agent.id),
        &[
            SET_NAME,
            MACHINE_READ,
            Name::new("grant.make_owner"),
            powers::READ,
        ],
    );
    env.name_agent_here(agent.id);
    env.always_ask(agent.id);
    assert_eq!(
        env.mode_row_count(),
        1,
        "the agent's one Check-in mode row makes its work ask"
    );

    // 1. Target `machine.set_name`.
    let this_machine = MachineId(env.gate.machine());
    let rename_args = NameArgs {
        machine: this_machine,
        name: "Renamed-One".into(),
    };
    let rename_key = key_of(&SET_NAME);
    let rename_target = OpeningTarget {
        verb: SET_NAME,
        frame: frame(&rename_args),
    };
    let rename_req = env.request_opening_req(
        "b-machine-set-name",
        rename_key.clone(),
        "rename this machine",
        Some(rename_target.clone()),
        vault_place(),
    );
    let (_held_m, ask_m) = {
        let _ans = env.tell(&agent, &rename_req);
        expect_held(&env.gate, _ans, "request_opening machine.set_name")
    };

    let preview_m = env
        .open_asks_owner()
        .into_iter()
        .find(|a| a.ask == ask_m)
        .and_then(|a| a.opening)
        .expect("machine.set_name opening preview");
    assert!(
        !preview_m
            .choices
            .iter()
            .any(|c| c.choice == OpeningChoice::ApproveOnce),
        "machine.set_name must NOT offer ApproveOnce: {:?}",
        preview_m.choices
    );
    assert!(
        preview_m
            .choices
            .iter()
            .any(|c| c.choice == OpeningChoice::ApproveAlways),
        "machine.set_name offers ApproveAlways"
    );
    assert!(
        preview_m
            .choices
            .iter()
            .any(|c| c.choice == OpeningChoice::Deny),
        "machine.set_name offers Deny"
    );

    // Explicit `ApproveOnce` answer is refused with `checkin.other_effect`.
    let (once_refusal, _) = expect_refused(
        env.owner_attempt_unoffered_approve_once(
            &preview_m,
            OpeningRequest {
                key: rename_key.clone(),
                requester_reason: "rename this machine".into(),
                target: Some(rename_target),
            },
            ProofKind::HolderKey,
        ),
        "ApproveOnce on machine.set_name must be refused",
    );
    assert_eq!(once_refusal.word, core_checkin::words::OTHER_EFFECT);

    // Owner approves `ApproveAlways`.
    let key_power = setting_key_power(&rename_key).expect("setting key power");
    let _ = expect_done(
        env.owner_answer_opening(
            &preview_m,
            OpeningChoice::ApproveAlways,
            ProofKind::HolderKey,
        ),
        "owner ApproveAlways on machine.set_name",
    );
    let always_grant: GrantId = env
        .gate
        .folded
        .grant
        .standing_of(&Holder::person(agent.id))
        .into_iter()
        .find(|g| g.powers.contains(&key_power))
        .expect("ApproveAlways Grant stands for machine.owner_open.set_name")
        .id;

    assert!(
        matches!(env.own_ask_state(&agent, ask_m), OwnAskSeen::Went { .. }),
        "checkin.own_ask_state reads Went after ApproveAlways"
    );

    // Tick hits SIGN_THIS_FIRST and keeps the held act with its yes (no refusal recorded).
    let rep = env.tick();
    assert!(rep.refused.is_empty(), "tick refused: {:?}", rep.refused);
    assert!(
        matches!(env.own_ask_state(&agent, ask_m), OwnAskSeen::Went { .. }),
        "checkin.own_ask_state still reads Went while awaiting device signature"
    );

    // Agent re-tells the exact same call, signs `machine.name_set`, and commits `done`.
    let (done_out, done_receipt) = expect_done(
        env.tell_signing(&agent, &rename_req),
        "re-tell + sign machine.name_set commits done",
    );
    let outcome: OpeningOutcome = postcard::from_bytes(&done_out).expect("OpeningOutcome decodes");
    match outcome {
        OpeningOutcome::TargetDone {
            verb,
            output,
            grant,
            ..
        } => {
            assert_eq!(verb, SET_NAME);
            assert!(output.is_empty());
            assert_eq!(grant, Some(always_grant));
        }
        other => panic!("expected TargetDone, got {other:?}"),
    }
    assert!(
        done_receipt.under.contains(&always_grant.0),
        "receipt.under must cite the ApproveAlways Grant ({:?}), got {:?}",
        always_grant.0,
        done_receipt.under
    );
    let machines = env.read_machines();
    let here_machine = machines
        .iter()
        .find(|m| m.machine == this_machine)
        .expect("this machine in machine.read");
    assert_eq!(here_machine.name.as_deref(), Some("Renamed-One"));
    assert_eq!(
        env.mode_row_count(),
        1,
        "completed signed act with NO further Check-in mode row"
    );

    // 2. Second signed-act target (`people.let_back_in`) verifies structural generalization.
    let readmit_key = key_of(&LET_BACK_IN);
    let readmit_target = OpeningTarget {
        verb: LET_BACK_IN,
        frame: frame(&LetBackInArgs {
            person: bob.id,
            role: roles::MEMBER,
        }),
    };
    let readmit_req = env.request_opening_req(
        "b-people-let-back-in",
        readmit_key.clone(),
        "readmit put-out member",
        Some(readmit_target.clone()),
        vault_place(),
    );
    let (_held_p, ask_p) = {
        let _ans = env.tell(&agent, &readmit_req);
        expect_held(&env.gate, _ans, "request_opening people.let_back_in")
    };
    let preview_p = env
        .open_asks_owner()
        .into_iter()
        .find(|a| a.ask == ask_p)
        .and_then(|a| a.opening)
        .expect("people.let_back_in opening preview");
    assert!(
        !preview_p
            .choices
            .iter()
            .any(|c| c.choice == OpeningChoice::ApproveOnce),
        "people.let_back_in must NOT offer ApproveOnce: {:?}",
        preview_p.choices
    );
    assert!(
        preview_p
            .choices
            .iter()
            .any(|c| c.choice == OpeningChoice::ApproveAlways),
        "people.let_back_in offers ApproveAlways"
    );
    assert!(
        preview_p
            .choices
            .iter()
            .any(|c| c.choice == OpeningChoice::Deny),
        "people.let_back_in offers Deny"
    );
    let (once_p_refusal, _) = expect_refused(
        env.owner_attempt_unoffered_approve_once(
            &preview_p,
            OpeningRequest {
                key: readmit_key,
                requester_reason: "readmit put-out member".into(),
                target: Some(readmit_target),
            },
            ProofKind::HolderKey,
        ),
        "ApproveOnce on people.let_back_in must be refused",
    );
    assert_eq!(once_p_refusal.word, core_checkin::words::OTHER_EFFECT);
}

/// (c) Rule that stays: when the ordinary Check-in wait would NOT be settled immediately by the
/// Owner's opening answer (both when rung 0 does not reach the Owner and when a two-Owner Erase
/// veto window is required), both `ApproveOnce` and `ApproveAlways` refuse `checkin.other_act` at
/// resume and write nothing.
#[test]
fn ordinary_wait_not_settled_by_opening_answer_still_refuses_other_act() {
    let mut env = Env::open();
    let agent = env.invite("DefaultAgentC", PersonKind::Agent);
    env.give(Holder::person(agent.id), &[VERB_WRITE, VERB_WRITE_ERASE]);
    env.name_agent_here(agent.id);
    env.always_ask(agent.id);

    // 1. Ladder rung 0 does NOT reach the Owner: a human power holder with NeverAsk stands on
    //    `RungKind::Holders` (rung 0) ahead of `RungKind::Owners` (rung 1).
    let helper = env.invite("FrontHolder", PersonKind::Human);
    env.give(Holder::person(helper.id), &[VERB_WRITE]);
    env.never_ask(helper.id);

    // 1a. ApproveOnce refuses OTHER_ACT and writes nothing.
    let req_ladder_once = env.request_opening_req(
        "c-ladder-once",
        key_of(&VERB_WRITE),
        "ladder rung 0 excludes owner (once)",
        Some(OpeningTarget {
            verb: VERB_WRITE,
            frame: frame(&"unsettled-ladder-once".to_string()),
        }),
        vault_place(),
    );
    let (held_lo, ask_lo) = {
        let _ans = env.tell(&agent, &req_ladder_once);
        expect_held(&env.gate, _ans, "request_opening ladder-once")
    };
    let preview_lo = env
        .open_asks_owner()
        .into_iter()
        .find(|a| a.ask == ask_lo)
        .and_then(|a| a.opening)
        .expect("ladder-once preview");
    let _ = expect_done(
        env.owner_answer_opening(
            &preview_lo,
            OpeningChoice::ApproveOnce,
            ProofKind::HolderKey,
        ),
        "owner ApproveOnce ladder-once",
    );
    let t_lo = env.next_time();
    let (ref_lo, _) = expect_refused(
        resume_held(&mut env.gate, held_lo, t_lo),
        "ApproveOnce when Owner is not on rung 0 must refuse OTHER_ACT",
    );
    assert_eq!(ref_lo.word, core_checkin::words::OTHER_ACT);
    assert!(env.marker("unsettled-ladder-once").is_none());
    assert_eq!(env.write_runs.load(Ordering::SeqCst), 0);

    // 1b. ApproveAlways ALSO refuses OTHER_ACT at resume and writes nothing.
    let req_ladder_always = env.request_opening_req(
        "c-ladder-always",
        key_of(&VERB_WRITE),
        "ladder rung 0 excludes owner (always)",
        Some(OpeningTarget {
            verb: VERB_WRITE,
            frame: frame(&"unsettled-ladder-always".to_string()),
        }),
        vault_place(),
    );
    let (held_la, ask_la) = {
        let _ans = env.tell(&agent, &req_ladder_always);
        expect_held(&env.gate, _ans, "request_opening ladder-always")
    };
    let preview_la = env
        .open_asks_owner()
        .into_iter()
        .find(|a| a.ask == ask_la)
        .and_then(|a| a.opening)
        .expect("ladder-always preview");
    let _ = expect_done(
        env.owner_answer_opening(
            &preview_la,
            OpeningChoice::ApproveAlways,
            ProofKind::HolderKey,
        ),
        "owner ApproveAlways ladder-always",
    );
    let t_la = env.next_time();
    let (ref_la, _) = expect_refused(
        resume_held(&mut env.gate, held_la, t_la),
        "ApproveAlways when Owner is not on rung 0 must refuse OTHER_ACT",
    );
    assert_eq!(ref_la.word, core_checkin::words::OTHER_ACT);
    assert!(env.marker("unsettled-ladder-always").is_none());
    assert_eq!(env.write_runs.load(Ordering::SeqCst), 0);

    // 2. Two-Owner Erase veto window (`plan.proof.window_ms.is_some()`): even though the answering
    //    Owner IS on rung 0 (`Owners`), an immediate answer cannot satisfy the objection window.
    let owner2 = env.invite("SecondOwner", PersonKind::Human);
    env.make_owner(owner2.id);
    env.owner_confirmed(
        Name::new("setting.set"),
        &SlotValue {
            key: VETO_WINDOW_MS,
            place: SettingPlace::Vault,
            value: Value::Int(DAY_MS),
        },
        vault_place(),
    );

    // 2a. ApproveOnce on Erase with 2 Owners -> refuses OTHER_ACT, writes nothing.
    let req_win_once = env.request_opening_req(
        "c-window-once",
        key_of(&VERB_WRITE_ERASE),
        "erase requires veto window (once)",
        Some(OpeningTarget {
            verb: VERB_WRITE_ERASE,
            frame: frame(&"unsettled-window-once".to_string()),
        }),
        vault_place(),
    );
    let (held_wo, ask_wo) = {
        let _ans = env.tell(&agent, &req_win_once);
        expect_held(&env.gate, _ans, "request_opening window-once")
    };
    let preview_wo = env
        .open_asks_owner()
        .into_iter()
        .find(|a| a.ask == ask_wo)
        .and_then(|a| a.opening)
        .expect("window-once preview");
    let _ = expect_done(
        env.owner_answer_opening(
            &preview_wo,
            OpeningChoice::ApproveOnce,
            ProofKind::HolderKey,
        ),
        "owner ApproveOnce window-once",
    );
    let t_wo = env.next_time();
    let (ref_wo, _) = expect_refused(
        resume_held(&mut env.gate, held_wo, t_wo),
        "ApproveOnce when Erase requires a two-Owner veto window must refuse OTHER_ACT",
    );
    assert_eq!(ref_wo.word, core_checkin::words::OTHER_ACT);
    assert!(env.marker("unsettled-window-once").is_none());
    assert_eq!(env.write_runs.load(Ordering::SeqCst), 0);

    // 2b. ApproveAlways on Erase with 2 Owners -> refuses OTHER_ACT, writes nothing.
    let req_win_always = env.request_opening_req(
        "c-window-always",
        key_of(&VERB_WRITE_ERASE),
        "erase requires veto window (always)",
        Some(OpeningTarget {
            verb: VERB_WRITE_ERASE,
            frame: frame(&"unsettled-window-always".to_string()),
        }),
        vault_place(),
    );
    let (held_wa, ask_wa) = {
        let _ans = env.tell(&agent, &req_win_always);
        expect_held(&env.gate, _ans, "request_opening window-always")
    };
    let preview_wa = env
        .open_asks_owner()
        .into_iter()
        .find(|a| a.ask == ask_wa)
        .and_then(|a| a.opening)
        .expect("window-always preview");
    let _ = expect_done(
        env.owner_answer_opening(
            &preview_wa,
            OpeningChoice::ApproveAlways,
            ProofKind::HolderKey,
        ),
        "owner ApproveAlways window-always",
    );
    let t_wa = env.next_time();
    let (ref_wa, _) = expect_refused(
        resume_held(&mut env.gate, held_wa, t_wa),
        "ApproveAlways when Erase requires a two-Owner veto window must refuse OTHER_ACT",
    );
    assert_eq!(ref_wa.word, core_checkin::words::OTHER_ACT);
    assert!(env.marker("unsettled-window-always").is_none());
    assert_eq!(env.write_runs.load(Ordering::SeqCst), 0);
    let (ask_wa_row, _) =
        core_checkin::read_ask(&env.gate.store.snapshot(), ask_wa).expect("ask_wa row");
    assert_ne!(ask_wa_row.state, AskState::Spent);
}
