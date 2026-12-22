//! The caller program uses the Gate's ordinary acts, not a bridge session or a grant to the executor.
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{Author, Mode, ModeRow, Subject, Whom, classes::REVERSIBLE_WORK};
use core_decls::grant::{Holder, pack_holder};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::core_body::part_b::{
    checkin::ModeChange,
    grant::Shown,
    people::{InviteArgs, Invited},
};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Receipt, Times};
use core_grant::{GrantKind, Reach, fold::Give, words::MISSING_POWER};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version,
};
use core_people::{PersonId, Presented};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_secret::{KeyHandle, Keystore};
use std::sync::Arc;

const RUN: Name = Name::new("script.run");
const ORDINARY: Name = Name::new("script.ordinary");
const VIA: Name = Name::new("limited.via");
const OWN: Name = Name::new("limited.own");
const READ: Name = Name::new("page.read");
const WRITE: Name = Name::new("page.write");
const DENIED: Name = Name::new("page.other");
const UNMARKED: Name = Name::new("page.unmarked");
const ITEM: Name = Name::new("page.item");
const SAVE: Name = Name::new("page.save");

fn pack(name: Name, reads: &[Name]) -> Declaration {
    let mut d = Declaration::new(name.clone(), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.verbs = reads
        .iter()
        .map(|v| VerbDecl::read(v.clone(), name.clone(), name.clone()))
        .collect();
    d
}

fn declarations() -> [Declaration; 3] {
    let mut script = pack(Name::new("script"), &[ORDINARY]);
    // Only a write can wait for a held inner act.
    let execute = Name::new("script.execute");
    script.effects.push(EffectDecl {
        name: execute.clone(),
        guarded: false,
    });
    script.verbs.push(VerbDecl::write(
        RUN,
        RUN,
        RUN,
        REVERSIBLE_WORK,
        Undo::OneWay,
        &[execute],
    ));
    script.runs_caller_program.extend([RUN, ORDINARY]);
    assert!(script.grant_asked.powers.is_empty());

    let mut limited = pack(Name::new("limited"), &[VIA]);
    limited.verbs.push(VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::read(OWN, OWN, OWN)
    });
    limited.runs_caller_program.push(OWN);
    limited.grant_asked.powers.extend([RUN, OWN]);

    let mut page = pack(Name::new("page"), &[READ, DENIED, UNMARKED]);
    page.kinds.push(KindDecl::new(ITEM, ITEM, Shape::Table));
    page.effects.push(EffectDecl {
        name: SAVE,
        guarded: false,
    });
    page.verbs.push(VerbDecl::write(
        WRITE,
        ITEM,
        ITEM,
        REVERSIBLE_WORK,
        Undo::ByVerb { verb: WRITE },
        &[SAVE],
    ));
    [script, limited, page]
}

fn item() -> RowKey {
    RowKey::new(ITEM, b"one".to_vec())
}

// Report the answers in order. A hold must reach the waiting path, never the list of answers.
type Replies = Vec<Result<Vec<u8>, Name>>;
fn program(core: &dyn CoreCalls, ordinary: bool, input: &[u8]) -> Answer {
    let frame: ActInput = postcard::from_bytes(input).unwrap();
    let verbs: Vec<Name> = postcard::from_bytes(&frame.args).unwrap();
    let mut replies = Replies::new();
    let empty = ActInput::default().encode();
    for verb in verbs {
        let reply = if ordinary {
            core.call_verb(&verb, &empty)
        } else {
            core.call_as_caller(&verb, &empty)
        };
        replies.push(match reply {
            InnerCall::Done(bytes) => Ok(bytes),
            InnerCall::Refused(r) => Err(r.word),
            InnerCall::Held(held) => return Answer::waiting_on(held),
            InnerCall::DoneNotAtHand(why) => panic!("new call already applied: {why:?}"),
        });
    }
    Answer {
        output: postcard::to_allocvec(&replies).unwrap(),
        ..Answer::default()
    }
}

struct Body(Pin);
impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let mut answer = Answer::default();
        if *verb == READ {
            answer.output = view
                .get(&item())
                .map_or(b"empty".to_vec(), |row| row.body.clone());
        } else if *verb == DENIED {
            answer.output = b"other".to_vec();
        } else if *verb == WRITE {
            answer.batch = Batch::new().put(Draft::of(item(), ITEM, cx.place, &cx.actor));
            answer.output = b"written".to_vec();
        } else if *verb == VIA {
            let InnerCall::Done(output) = core.call_verb(&RUN, input) else {
                panic!("the intermediary may run the program")
            };
            answer.output = output;
        } else {
            answer = program(core, *verb == ORDINARY, input);
        }
        Ok(answer)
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

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.caller_program"), &[b"home"]))
}

fn request(ms: u64, verb: Name, args: Vec<u8>, place: Place) -> CallReq {
    CallReq {
        call: CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]),
        verb,
        input: ActInput {
            args,
            ..ActInput::default()
        }
        .encode(),
        presented: Presented::OneMachine,
        for_whom: None,
        place,
    }
}

fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    let CallAnswer::Done { output, receipt } = answer else {
        panic!("expected done: {answer:?}")
    };
    (output, receipt)
}

fn replies(answer: CallAnswer) -> (Replies, Receipt) {
    let (out, receipt) = done(answer);
    (postcard::from_bytes(&out).unwrap(), receipt)
}

fn owner(gate: &mut Gate, ms: u64, mut req: CallReq) -> CallAnswer {
    req.presented = gate.present_signing_key(req.call, at(ms)).unwrap();
    gate.call(req, at(ms))
}

fn admin(gate: &mut Gate, ms: u64, verb: &'static str, args: &impl serde::Serialize) -> Vec<u8> {
    let req = request(
        ms,
        Name::new(verb),
        postcard::to_allocvec(args).unwrap(),
        vault_place(),
    );
    done(owner(gate, ms, req)).0
}

fn run(gate: &mut Gate, ms: u64, entry: Name, verbs: &[Name]) -> CallAnswer {
    let req = request(ms, entry, postcard::to_allocvec(verbs).unwrap(), home());
    owner(gate, ms, req)
}

fn installed() -> Gate {
    let compiled = declarations().to_vec();
    let bodies = compiled
        .iter()
        .map(|d| Arc::new(Body(d.pin())) as Arc<dyn CompiledBody + Send + Sync>)
        .collect();
    let mut gate = Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: compiled.clone(),
        bodies,
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".into(),
        times: at(1000),
    })
    .unwrap();
    for (i, d) in compiled.iter().enumerate() {
        let ms = 1100 + i as u64;
        let req = request(ms, Name::new("pack.install"), d.encode(), vault_place());
        done(owner(&mut gate, ms, req));
    }
    let report = gate.tick(at(1150), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    gate
}

fn receipts(gate: &Gate, verb: Name) -> Vec<Receipt> {
    gate.store
        .snapshot()
        .scan(&core_gate::kinds::TABLE_RECEIPT, b"")
        .into_iter()
        .map(|(_, row)| row.read_in_form::<Receipt>().unwrap())
        .filter(|receipt| receipt.verb == verb)
        .collect()
}

fn mode(gate: &mut Gate, person: PersonId, about: Subject, mode: Mode) {
    let owner = gate.folded.people.first_person().unwrap();
    let whom = Whom::Person(person);
    let author = Author::PolicyHolder(owner);
    let row = ModeRow {
        id: core_checkin::mode_row_id(&about, &Reach::Vault, &whom, &author),
        about,
        at: Reach::Vault,
        whom,
        mode,
        author,
    };
    admin(gate, 1600, "checkin.write_mode_row", &ModeChange::Put(row));
}

struct Member {
    id: PersonId,
    device: Keystore,
    key: KeyHandle,
}
impl Member {
    fn new(gate: &mut Gate) -> Self {
        let invite = InviteArgs {
            kind: core_people::PersonKind::Human,
            label: "Member".into(),
            lasts: 86_400_000,
            by_link: true,
            asks_account: false,
        };
        let handed: HandedValue =
            postcard::from_bytes(&admin(gate, 1200, "people.invite", &invite)).unwrap();
        let invited: Invited = postcard::from_bytes(&handed.answer).unwrap();
        let secret = handed.value.as_slice().try_into().unwrap();
        let mut device = Keystore::in_memory();
        let key = device.generate();
        done(
            accept_on_own_proof(
                gate,
                &device,
                &key,
                invited.invitation,
                secret,
                "join",
                vault_place(),
                at(1300),
            )
            .unwrap(),
        );
        let id = invited.person;
        // Separate grants so withdrawing the read still permits entry into the program.
        for (ms, powers) in [(1400, vec![RUN, WRITE]), (1500, vec![READ])] {
            let give = Give {
                holder: Holder::person(id),
                role: None,
                powers: powers.into_iter().collect(),
                reach: Reach::At(home()),
                kind: GrantKind::Ordinary,
                line_maxima: Default::default(),
                widens: None,
            };
            admin(gate, ms, "grant.give", &give);
        }
        mode(gate, id, Subject::Class(REVERSIBLE_WORK), Mode::NeverAsk);
        Self { id, device, key }
    }
    fn run(&self, gate: &mut Gate, ms: u64, verbs: &[Name]) -> (Replies, Receipt) {
        let mut req = request(ms, RUN, postcard::to_allocvec(verbs).unwrap(), home());
        let message = gate.challenge_for(req.call, at(ms)).message();
        let signature = self
            .device
            .sign(
                &self.key,
                core_people::proof::PURPOSE_CALLER_PROOF,
                &message,
            )
            .unwrap();
        req.presented = Presented::Key {
            key: self.device.public(&self.key).unwrap(),
            signature,
        };
        replies(gate.call(req, at(ms)))
    }
}

#[test]
fn ordinary_call_still_meets_the_empty_grant() {
    let mut gate = installed();
    let shown: Shown = postcard::from_bytes(&admin(&mut gate, 1700, "grant.show", &())).unwrap();
    let executor = pack_holder(&Name::new("script"));
    assert!(!shown.grants.iter().any(|(g, _)| g.holder == executor));
    assert_eq!(
        replies(run(&mut gate, 2000, RUN, &[READ])).0,
        [Ok(b"empty".to_vec())]
    );
    assert_eq!(
        replies(run(&mut gate, 2100, ORDINARY, &[READ])).0,
        [Err(MISSING_POWER)]
    );
}

#[test]
fn the_mark_is_local_sorted_and_absent_from_old_bytes() {
    let mut d = Declaration::new(Name::new("sample"), Version::new(1, 0, 0));
    let bytes = d.encode();
    // The canonical bytes and pin of this declaration on the parent.
    assert_eq!(bytes.len(), 277);
    assert_eq!(
        core_base::hex::encode(&d.pin().hash.0),
        "3d9dfd638657bc23d1db345b2d0eb4e977c42209b0d94d47b82e004497a6eb6e"
    );
    assert_eq!(Declaration::decode(&bytes).unwrap(), d);
    let own = Name::new("sample.run");
    d.runs_caller_program = vec![own.clone(), READ];
    assert!(d.runs_caller_program(&own));
    assert!(!d.runs_caller_program(&READ));
    let marked = d.encode();
    assert_ne!(marked, bytes);
    d.runs_caller_program.reverse();
    assert_eq!(d.encode(), marked);
    assert_eq!(Declaration::decode(&marked).unwrap(), d.canonical());
}
