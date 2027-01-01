use super::{
    ActInput, CallAnswer, CallId, CallReq, CompiledBody, Declaration, Gate, Name, PersonId,
    PersonKind, Place, Ports, Presented, Times, at, done,
};
use crate::call::{HandedValue, held::read_held, invitee::accept_on_own_proof};
use crate::core_body::part_b::{
    checkin::{ANSWER, AnswerArgs},
    grant::{GIVE, Give, TAKE_BACK, TakeBack},
    machine::NAME_AGENT,
    people::{ACCEPT, INVITE, InvitationArgs, InviteArgs, Invited},
};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tick::TickBudget;
use core_checkin::{ProofKind, Reply};
use core_decls::grant::Holder;
use core_grant::{GrantId, GrantKind, Reach};
use core_machine::{MachineId, acts::AgentNamed};
use core_secret::{KeyHandle, Keystore};
use proofs_host::openings::plain;
use serde::Serialize;
use std::sync::Arc;

pub(crate) fn open_args(
    compiled: Vec<Declaration>,
    bodies: Vec<Arc<dyn CompiledBody + Send + Sync>>,
) -> OpenArgs {
    OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled,
        bodies,
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".into(),
        times: at(1_000),
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Caller<'a> {
    Owner,
    Device(&'a Keystore, &'a KeyHandle),
}

impl Caller<'_> {
    pub(crate) fn request(
        self,
        gate: &Gate,
        call: CallId,
        verb: Name,
        input: Vec<u8>,
        times: Times,
    ) -> CallReq {
        let presented = match self {
            Self::Owner => gate.present_signing_key(call, times).expect("owner key"),
            Self::Device(keys, key) => Presented::Key {
                key: keys.public(key).expect("device public key"),
                signature: keys
                    .sign(
                        key,
                        core_people::proof::PURPOSE_CALLER_PROOF,
                        &gate.challenge_for(call, times).message(),
                    )
                    .expect("device proof"),
            },
        };
        CallReq {
            call,
            verb,
            input,
            presented,
            for_whom: None,
            place: vault_place(),
        }
    }

    pub(crate) fn call(
        self,
        gate: &mut Gate,
        tag: &str,
        verb: Name,
        input: Vec<u8>,
        times: Times,
    ) -> CallAnswer {
        let req = self.request(gate, CallId::of(&[tag.as_bytes()]), verb, input, times);
        gate.call(req, times)
    }
}

pub(crate) fn enrol_args(
    vault: Option<core_vault::VaultId>,
    person: PersonId,
    keys: &Keystore,
    key: &KeyHandle,
) -> core_people::acts::EnrolKeyArgs {
    use core_people::acts::{EnrolKeyArgs, KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
    let public = keys.public(key).expect("device public key");
    let class = KeyClass::Device;
    let message = possession_message(vault, person, public, class);
    let proof = keys
        .sign(key, PURPOSE_KEY_POSSESSION, &message)
        .expect("proof of possession");
    EnrolKeyArgs {
        person,
        key: public,
        class,
        possession: Some(proof),
    }
}

pub(crate) fn model_roles_declaration() -> Declaration {
    use core_decls::setting::{CompareRule, KEY_MODEL_ROLES, KeyDecl, PlaceKind, Value};
    use core_pack_api::{BodyForm, Version};
    use std::collections::BTreeMap;

    let mut d = Declaration::new(Name::new("model"), Version::new(1, 0, 0));
    d.body = BodyForm::None;
    let empty = Value::Map(BTreeMap::new());
    d.keys.push(
        KeyDecl::new(
            KEY_MODEL_ROLES,
            empty.clone(),
            empty,
            CompareRule::NotComparable,
        )
        .at(&[
            PlaceKind::Vault,
            PlaceKind::Project,
            PlaceKind::Person,
            PlaceKind::Machine,
        ]),
    );
    d
}

pub(crate) struct Device {
    pub(crate) person: PersonId,
    pub(crate) keys: Keystore,
    pub(crate) key: KeyHandle,
}

impl Device {
    pub(crate) fn request(
        &self,
        vault: &Vault,
        id: CallId,
        verb: Name,
        input: ActInput,
        place: Place,
        times: Times,
    ) -> CallReq {
        let mut req = Caller::Device(&self.keys, &self.key).request(
            &vault.gate,
            id,
            verb,
            input.encode(),
            times,
        );
        req.place = place;
        req
    }
}

pub(crate) struct Vault {
    pub(crate) gate: Gate,
    pub(crate) seq: u64,
    pub(crate) owner: PersonId,
}

impl Vault {
    pub(crate) fn open(args: OpenArgs) -> Self {
        let seq = args.times.recording.0;
        let gate = Gate::open(args).expect("open rooted vault");
        let owner = gate.folded.owners()[0];
        Self { gate, seq, owner }
    }

    pub(crate) fn installed(args: OpenArgs) -> Self {
        let decls = args.compiled.clone();
        let mut vault = Self::open(args);
        for decl in decls {
            done(vault.call_at(
                core_pack::verbs::INSTALL,
                ActInput {
                    args: decl.encode(),
                    ..ActInput::default()
                },
                vault_place(),
            ));
            vault.tick();
        }
        vault
    }

    pub(crate) fn next_time(&mut self) -> Times {
        self.seq += 10;
        at(self.seq)
    }

    pub(crate) fn tick(&mut self) {
        let times = self.next_time();
        let report = self.gate.tick(times, TickBudget::default());
        assert!(
            report.refused.is_empty(),
            "tick refused: {:?}",
            report.refused
        );
    }

    pub(crate) fn call_at(&mut self, verb: Name, input: ActInput, place: Place) -> CallAnswer {
        let times = self.next_time();
        let call = CallId::of(&[verb.as_str().as_bytes(), &self.seq.to_le_bytes()]);
        let mut req = Caller::Owner.request(&self.gate, call, verb, input.encode(), times);
        req.place = place;
        self.gate.call(req, times)
    }

    pub(crate) fn call(&mut self, verb: Name, args: &impl Serialize) -> CallAnswer {
        self.call_at(verb, plain(args), vault_place())
    }

    pub(crate) fn settle(&mut self, verb: Name, args: &impl Serialize) -> Vec<u8> {
        self.settle_at(verb, args, vault_place())
    }

    pub(crate) fn settle_at(&mut self, verb: Name, args: &impl Serialize, place: Place) -> Vec<u8> {
        match self.call_at(verb, plain(args), place) {
            CallAnswer::Held { held, .. } => {
                let (act, _) = read_held(&self.gate.store.snapshot(), &held).expect("held act");
                let answer = AnswerArgs {
                    ask: act.ask,
                    reply: Reply::ApproveOnce,
                    proof: ProofKind::HolderKey,
                    effect: act.effect,
                };
                done(self.call_at(ANSWER, plain(&answer), act.place));
                self.tick();
                Vec::new()
            }
            answer => done(answer).0,
        }
    }

    fn invite(&mut self, kind: PersonKind, label: &str, by_link: bool) -> Vec<u8> {
        self.settle(
            INVITE,
            &InviteArgs {
                kind,
                label: label.into(),
                lasts: 60_000,
                by_link,
                asks_account: false,
            },
        )
    }

    pub(crate) fn admit(&mut self, kind: PersonKind, label: &str) -> PersonId {
        let out = self.invite(kind, label, false);
        let invited: Invited = postcard::from_bytes(&out).expect("invitation");
        self.settle(
            ACCEPT,
            &InvitationArgs {
                invitation: invited.invitation,
            },
        );
        invited.person
    }

    pub(crate) fn approve(&mut self, answer: CallAnswer) {
        let CallAnswer::Held { held, .. } = answer else {
            done(answer);
            return;
        };
        let t = self.next_time();
        let report =
            crate::walk::bench::confirm_held(&mut self.gate, &held, t, |gate, args, ts| {
                let call = CallId::of(&[b"confirm", &ts.recording.0.to_le_bytes()]);
                let req = Caller::Owner.request(gate, call, ANSWER, plain(args).encode(), ts);
                gate.call(req, ts)
            });
        assert!(report.refused.is_empty(), "{report:?}");
    }

    pub(crate) fn enrol_local(&mut self, person: PersonId) -> KeyHandle {
        let key = self.gate.keystore.generate();
        let args = enrol_args(
            self.gate.folded.vault.vault(),
            person,
            &self.gate.keystore,
            &key,
        );
        let enrol = self.call(crate::core_body::part_b::people::ENROL_KEY, &args);
        assert!(matches!(enrol, CallAnswer::Held { .. }), "{enrol:?}");
        self.approve(enrol);
        key
    }

    pub(crate) fn join(
        &mut self,
        kind: PersonKind,
        label: &str,
        keys: &Keystore,
        key: &KeyHandle,
    ) -> PersonId {
        let out = self.invite(kind, label, true);
        let handed: HandedValue = postcard::from_bytes(&out).expect("handed invitation");
        let invited: Invited = postcard::from_bytes(&handed.answer).expect("invitation");
        let secret = handed.value.as_slice().try_into().expect("invite secret");
        let times = self.next_time();
        done(
            accept_on_own_proof(
                &mut self.gate,
                keys,
                key,
                invited.invitation,
                secret,
                label,
                vault_place(),
                times,
            )
            .expect("accept invitation"),
        );
        invited.person
    }

    pub(crate) fn device(&mut self, kind: PersonKind, label: &str) -> Device {
        let mut keys = Keystore::in_memory();
        let key = keys.generate();
        let person = self.join(kind, label, &keys, &key);
        Device { person, keys, key }
    }

    pub(crate) fn call_as(
        &mut self,
        dev: &Device,
        verb: Name,
        input: ActInput,
        place: Place,
        id: Option<CallId>,
    ) -> CallAnswer {
        let times = self.next_time();
        let call =
            id.unwrap_or_else(|| CallId::of(&[verb.as_str().as_bytes(), &self.seq.to_le_bytes()]));
        for _ in 0..8 {
            let req = dev.request(self, call, verb.clone(), input.clone(), place, times);
            let presented = req.presented.clone();
            let answer = self.gate.call(req, times);
            let CallAnswer::Refused { refusal, .. } = &answer else {
                return answer;
            };
            if refusal.word != crate::words::SIGN_THIS_FIRST {
                return answer;
            }
            let signed = self
                .gate
                .acts_to_sign(call, &presented, times)
                .into_iter()
                .map(|frame| {
                    core_vault::SignedAct::sign(frame, &dev.keys, &dev.key)
                        .expect("device signs act")
                })
                .collect();
            self.gate.hand_signed_acts(call, signed);
        }
        panic!("device signing exceeded round limit for {verb}")
    }

    pub(crate) fn start_project(
        &mut self,
        card: core_project::moves::NewCard,
    ) -> core_project::ProjectId {
        use crate::core_body::part_a::project::{
            CardProposal, PROPOSE, START, StartInput, Started,
        };
        use core_project::{moves, revision::SignedRevision};
        let proposal = CardProposal {
            card,
            shown_to: self.owner,
        };
        let raw = done(self.call(PROPOSE, &proposal)).0;
        let card = postcard::from_bytes(&raw).expect("card id");
        let row = moves::card(&self.gate.store.snapshot(), card).expect("stored card");
        let key = self.gate.signing_key.expect("owner key");
        let birth =
            SignedRevision::sign(moves::birth_of(&row), self.owner, &self.gate.keystore, &key)
                .expect("signed project birth");
        let raw = done(self.call(
            START,
            &StartInput {
                card,
                signed: Some(birth),
            },
        ))
        .0;
        let started: Started = postcard::from_bytes(&raw).expect("started project");
        started.project
    }

    pub(crate) fn name_agent(&mut self, agent: PersonId) {
        let machine = MachineId(self.gate.machine());
        self.settle(
            NAME_AGENT,
            &AgentNamed {
                agent,
                machine,
                moved_from: None,
            },
        );
    }

    pub(crate) fn agent(&mut self, label: &str) -> PersonId {
        let agent = self.admit(PersonKind::Agent, label);
        self.name_agent(agent);
        agent
    }

    pub(crate) fn set_mode(
        &mut self,
        class: Name,
        whom: core_checkin::Whom,
        mode: core_checkin::Mode,
    ) {
        use crate::core_body::part_b::checkin::{ModeChange, WRITE_MODE_ROW};
        use core_checkin::{Author, ModeRow, Subject, mode_row_id};
        let author = Author::PolicyHolder(self.owner);
        let about = Subject::Class(class);
        let row = ModeRow {
            id: mode_row_id(&about, &Reach::Vault, &whom, &author),
            about,
            at: Reach::Vault,
            whom,
            mode,
            author,
        };
        done(self.call(WRITE_MODE_ROW, &ModeChange::Put(row)));
    }

    pub(crate) fn issue_grant(&mut self, grant: Give) -> GrantId {
        let holder = grant.holder;
        let standing = |gate: &Gate| {
            gate.folded
                .grant
                .standing_of(&holder)
                .into_iter()
                .map(|g| g.id)
                .collect::<Vec<_>>()
        };
        let before = standing(&self.gate);
        self.settle(GIVE, &grant);
        let new: Vec<_> = standing(&self.gate)
            .into_iter()
            .filter(|id| !before.contains(id))
            .collect();
        let [id] = new.as_slice() else {
            panic!("expected one new grant for {holder:?}, got {new:?}")
        };
        *id
    }

    pub(crate) fn grant(&mut self, holder: Holder, powers: &[Name]) -> GrantId {
        self.issue_grant(Give::new(
            holder,
            None,
            powers.iter().cloned().collect(),
            Reach::Vault,
            GrantKind::Ordinary,
        ))
    }

    pub(crate) fn take_back(&mut self, grant: GrantId) {
        self.settle(TAKE_BACK, &TakeBack { grant });
    }

    pub(crate) fn read_state(&mut self) -> crate::types::ReadState {
        let times = self.next_time();
        self.gate.read_state(times)
    }
}
