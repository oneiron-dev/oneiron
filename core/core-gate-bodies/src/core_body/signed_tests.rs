//! Signed histories shared by the Grant and Setting body tests.
use super::part_a::testing::{Bench, id, world};
use crate::types::{ActDraft, CoreAnswer};
use core_base::{fingerprint::Id, register::Name};
use core_gate_read::fold::{FoldOutcome, FoldStep, fold_run};
use core_gate_read::folded::{FoldContext, Folded};
use core_grant::fold::{FirstGrants, Give, act_kinds, payload};
use core_grant::{Change, ChangeSet, GrantId, GrantKind, Holder, Limit, LimitKind, Reach};
use core_people::{KeyClass, PersonId, PersonKind, acts};
use core_rows::{scope::Moment, store::View};
use core_secret::{KeyHandle, Keystore};
use core_vault::{ActBody, RootedBy, SignedAct, VaultId, log};
use serde::Serialize;

pub(super) fn draft(kind: Name, body: &impl Serialize) -> ActDraft {
    ActDraft {
        kind,
        payload: postcard::to_allocvec(body).unwrap(),
    }
}

pub(super) fn single(answer: CoreAnswer) -> ActDraft {
    let [draft]: [ActDraft; 1] = answer.acts.try_into().unwrap();
    draft
}

pub(super) struct Rooted {
    pub b: Bench,
    pub owner: PersonId,
    pub key: KeyHandle,
    keys: Keystore,
    vault: VaultId,
}

impl Rooted {
    pub fn new(mut b: Bench) -> Self {
        let owner = PersonId(id("first"));
        let first = core_people::person::first_person(owner, PersonKind::Human, "first", world());
        b.apply(owner.0, first).unwrap();
        let read = b.read_state();
        b.folded = Folded::from_rows(&read.snapshot, &FoldContext::of(&read)).unwrap();
        let mut keys = Keystore::in_memory();
        let key = keys.generate();
        let public = keys.public(&key).unwrap();
        let first = core_vault::start::first_act_body(public, [3; 32], RootedBy::OwnerKey, b.now());
        let signed = SignedAct::sign(first, &keys, &key).unwrap();
        let vault = core_vault::vault_id_of(&signed);
        let mut rv = Self {
            b,
            owner,
            key,
            keys,
            vault,
        };
        let people = core_people::person::part_from_rows(&rv.b.view());
        let admit = core_people::person::rooting_admissions(&people).remove(0);
        let enrol =
            core_people::keys::enrol_key(&people, owner, public, KeyClass::Device, None).unwrap();
        let (_, _, recovery) = rv.recovery(owner);
        let root = core_people::keys::set_recovery_root_keys(
            &people,
            owner,
            recovery.root,
            Some(recovery.anchor),
            recovery.possession,
        )
        .unwrap();
        let machine = rv.keys.generate();
        let profile = core_machine::pairing::first_machine_draft(
            &rv.keys,
            &machine,
            vault,
            owner,
            core_machine::MachineClass::Yours,
        )
        .unwrap();
        let grants = FirstGrants {
            first_person: owner,
            defaults: vec![],
            build_table: [9; 32],
        };
        assert_eq!(rv.take(&signed), FoldOutcome::Counted);
        for (kind, payload) in [
            (admit.kind, admit.payload),
            (act_kinds::FIRST_GRANTS, payload(&grants)),
            (enrol.kind, enrol.payload),
            (root.kind, root.payload),
            (profile.kind, profile.payload),
        ] {
            rv.count(key, ActDraft { kind, payload });
        }
        assert!(rv.b.folded.rooted);
        rv.b.signer = Some(public);
        rv
    }

    pub fn grant(&self, person: PersonId) -> GrantId {
        self.b.grant_basis(&Holder::person(person)).grant().unwrap()
    }

    fn body(&self, key: KeyHandle, draft: ActDraft) -> ActBody {
        let view = self.b.view();
        let signer = self.keys.public(&key).unwrap();
        ActBody {
            vault: Some(self.vault),
            kind: draft.kind,
            payload: draft.payload,
            signer,
            seq: log::signer_seq(&view, &signer).map_or(1, |seq| seq.last + 1),
            parents: log::heads(&view),
            at: Moment(self.b.n + 1),
            actor: None,
        }
    }

    pub fn sign(&self, key: KeyHandle, draft: ActDraft) -> SignedAct {
        SignedAct::sign(self.body(key, draft), &self.keys, &key).unwrap()
    }

    pub fn fold(&self, act: &SignedAct) -> FoldStep {
        let mut read = self.b.read_state();
        read.times.recording = act.body.at;
        read.times.authority = act.body.at;
        let mut steps = fold_run(&read, std::slice::from_ref(act)).unwrap();
        assert_eq!(steps.len(), 1);
        steps.pop().unwrap()
    }

    pub fn take(&mut self, act: &SignedAct) -> FoldOutcome {
        let step = self.fold(act);
        self.b.n = act.body.at.0;
        self.b.apply(self.owner.0, step.batch).unwrap();
        self.b.folded = step.next;
        self.b.folded.store_seq = self.b.view().seq();
        step.outcome
    }

    pub fn count(&mut self, key: KeyHandle, draft: ActDraft) -> Id {
        let act = self.sign(key, draft);
        assert_eq!(self.take(&act), FoldOutcome::Counted, "{:?}", act.body.kind);
        act.id().0
    }

    fn recovery(&mut self, person: PersonId) -> (KeyHandle, KeyHandle, acts::RecoveryRootSet) {
        let root = self.keys.generate();
        let kit = self.keys.generate();
        let recovery = acts::RecoveryRootSet {
            person,
            root: self.keys.public(&root).unwrap(),
            anchor: self.keys.public(&kit).unwrap(),
            possession: Some(self.possession(person, root, KeyClass::RecoveryRoot)),
        };
        (root, kit, recovery)
    }

    fn possession(
        &self,
        person: PersonId,
        key: KeyHandle,
        class: KeyClass,
    ) -> core_secret::Signature {
        let message = acts::possession_message(
            Some(self.vault),
            person,
            self.keys.public(&key).unwrap(),
            class,
        );
        self.keys
            .sign(&key, acts::PURPOSE_KEY_POSSESSION, &message)
            .unwrap()
    }

    fn device(&mut self, person: PersonId) -> (KeyHandle, acts::KeyEnrolment) {
        let handle = self.keys.generate();
        let key = acts::KeyEnrolment {
            person,
            key: self.keys.public(&handle).unwrap(),
            class: KeyClass::Device,
            possession: Some(self.possession(person, handle, KeyClass::Device)),
        };
        (handle, key)
    }

    pub fn admit(&mut self, person: PersonId) {
        let human = acts::Admitted {
            person,
            kind: PersonKind::Human,
            invitation: None,
            rooting: false,
            first: false,
        };
        self.count(self.key, draft(acts::KIND_PERSON_ADMITTED, &human));
    }

    pub fn admit_with_key(&mut self, person: PersonId) -> KeyHandle {
        self.admit(person);
        let (key, enrol) = self.device(person);
        self.count(self.key, draft(acts::KIND_KEY_ENROLLED, &enrol));
        key
    }

    pub fn second_owner(&mut self, person: PersonId) -> KeyHandle {
        let first = self.admit_with_key(person);
        let owner = Give::new(
            Holder::person(person),
            Some(core_grant::roles::OWNER),
            Default::default(),
            Reach::Vault,
            GrantKind::Ordinary,
        );
        self.count(self.key, draft(act_kinds::GIVE, &owner));
        let (root, kit, recovery) = self.recovery(person);
        self.count(first, draft(acts::KIND_RECOVERY_ROOT_SET, &recovery));

        let (key, enrol) = self.device(person);
        let mut body = self.body(root, draft(acts::KIND_KEY_ENROLLED, &enrol));
        let message = acts::kit_message(&body, &body.payload);
        let second = self
            .keys
            .sign(&kit, acts::PURPOSE_KIT_SECOND, &message)
            .unwrap();
        acts::kit_add_second(&mut body, &second);
        let signed = SignedAct::sign(body, &self.keys, &root).unwrap();
        assert_eq!(self.take(&signed), FoldOutcome::Counted);
        assert!(
            self.b
                .folded
                .people
                .key_record(&enrol.key)
                .unwrap()
                .owner_grade
        );
        self.b.signer = Some(enrol.key);
        key
    }

    fn change(&mut self, change: Change) -> Id {
        let edit = ChangeSet {
            authored_under: Some(self.grant(self.owner)),
            change_set_id: id(&format!("change-{}", self.b.n)),
            change,
        };
        self.count(self.key, draft(edit.kind(), &edit))
    }

    pub fn block(&mut self, person: PersonId, reach: Reach, kind: LimitKind) -> Id {
        self.change(Change::Block(Limit {
            subject: Holder::person(person),
            reach,
            kind,
            expires: None,
        }))
    }

    pub fn release(&mut self, limit: Id) {
        self.change(Change::ReleaseLimit(limit));
    }
}
