//! A second person of the vault, let in the real way: invited and accepted with People's verbs, a key of their
//! own enrolled with their proof of possession, and a role given with Grant's verb.

use crate::{Vault, decode, done};
use core_gate::call::HandedValue;
use core_gate::core_body::part_b::grant::{self as grant_verbs, MAKE_OWNER, Shown as GrantsShown};
use core_gate::core_body::part_b::people::{
    self as people_verbs, EnrolKeyArgs, InvitationArgs, InviteArgs, Invited, PutOutArgs,
};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_grant::{Grant, GrantState, Reach};
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::rows::scope::Place;
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, PutOutHow, possession_message};
use core_people::{PersonId, PersonKind};
use core_secret::KeyHandle;

/// The host's own opaque id for the account a sign-in names, by a label of the test's: never a mail address.
pub fn host_account(label: &str) -> Id {
    Id::of(Purpose::new("proofs.host_account"), &[label.as_bytes()])
}

/// A person let in: who they are, and the key on their device that proves their calls ([`Vault::call_as`]).
#[derive(Clone, Copy, Debug)]
pub struct LetIn {
    pub person: PersonId,
    pub key: KeyHandle,
}

impl Vault {
    /// A second person let in by the Owner, with a key on a device of their own. With `member_at`, the Owner gives
    /// them the role of a member reaching that place and NO power by name: what a member may do with a pack is
    /// what the pack's own preset for the role says. With `None` they hold no Grant.
    pub fn let_in(&mut self, label: &str, member_at: Option<Place>) -> LetIn {
        self.let_in_of_kind(PersonKind::Human, label, member_at)
    }

    /// [`Vault::let_in`] for an AGENT of the vault: invited as one, so People's part holds it as an agent and what
    /// it writes is written as a model's output.
    pub fn let_in_agent(&mut self, label: &str, member_at: Option<Place>) -> LetIn {
        self.let_in_of_kind(PersonKind::Agent, label, member_at)
    }

    /// [`Vault::let_in`] for a second Owner: gives them the Owner role, sets their recovery
    /// root, and enrols an owner-grade device key vouched by that kit (PE-3).
    pub fn let_in_owner(&mut self, label: &str) -> LetIn {
        let joined = self.let_in(label, None);
        let place = core_vault::log::log_place();
        let made = self.owner_answer(MAKE_OWNER, &Holder::person(joined.person), place);
        self.done_or_confirmed(made, &MAKE_OWNER);
        let who = joined.person;
        let vault = self
            .host()
            .gate()
            .open_report()
            .expect("the vault reports how it stands")
            .vault;
        let (owner_key, owner_pub, root_key, root_pub, anchor_key, anchor_pub, of_root, of_dev) = {
            let mut device = self.device.lock().expect("the device");
            let owner_key = device.generate();
            let root_key = device.generate();
            let anchor_key = device.generate();
            let owner_pub = device.public(&owner_key).expect("owner key public");
            let root_pub = device.public(&root_key).expect("root key public");
            let anchor_pub = device.public(&anchor_key).expect("anchor key public");
            let root_msg = possession_message(vault, who, root_pub, KeyClass::RecoveryRoot);
            let of_root = device
                .sign(&root_key, PURPOSE_KEY_POSSESSION, &root_msg)
                .expect("root possession");
            let dev_msg = possession_message(vault, who, owner_pub, KeyClass::Device);
            let of_dev = device
                .sign(&owner_key, PURPOSE_KEY_POSSESSION, &dev_msg)
                .expect("device possession");
            (owner_key, owner_pub, root_key, root_pub, anchor_key, anchor_pub, of_root, of_dev)
        };
        let mut delivery = host_node::outside::SharedPath::new(
            core_replica::path::MemoryPort::new(),
        );
        let prev_path = std::mem::replace(&mut self.path, delivery.clone());
        self.reopen();
        let kit_draft = {
            let people = &self.host().gate().folded.people;
            core_people::keys::set_recovery_root_keys(
                people,
                who,
                root_pub,
                Some(anchor_pub),
                Some(of_root),
            )
            .expect("set recovery root draft")
        };
        let kit_body = self.device_act_body(&joined.key, kit_draft.kind, kit_draft.payload);
        let kit_act = {
            let device = self.device.lock().expect("the device");
            core_vault::SignedAct::sign(kit_body, &device, &joined.key)
                .expect("device signs recovery root")
        };
        self.deliver_device_act(&mut delivery, kit_act);
        let enrol_draft = {
            let people = &self.host().gate().folded.people;
            core_people::keys::enrol_key(people, who, owner_pub, KeyClass::Device, Some(of_dev))
                .expect("enrol owner device draft")
        };
        let mut enrol_body = self.device_act_body(
            &root_key,
            enrol_draft.kind,
            enrol_draft.payload,
        );
        let enrol_act = {
            let device = self.device.lock().expect("the device");
            let msg = core_people::acts::kit_message(&enrol_body, &enrol_body.payload);
            let second = device
                .sign(&anchor_key, core_people::acts::PURPOSE_KIT_SECOND, &msg)
                .expect("kit second signature");
            core_people::acts::kit_add_second(&mut enrol_body, &second);
            core_vault::SignedAct::sign(enrol_body, &device, &root_key)
                .expect("root signs owner device enrolment")
        };
        self.deliver_device_act(&mut delivery, enrol_act);
        self.path = prev_path;
        self.reopen();
        let stands = self
            .host()
            .gate()
            .folded
            .people
            .key_record(&owner_pub)
            .is_some_and(|r| r.owner_grade);
        assert!(stands, "let_in_owner enrolled an owner-grade device key");
        LetIn {
            person: who,
            key: owner_key,
        }
    }

    fn device_act_body(
        &mut self,
        signer: &KeyHandle,
        kind: core_pack_api::base::register::Name,
        payload: Vec<u8>,
    ) -> core_vault::ActBody {
        self.machine.later(10);
        let at = core_pack_api::rows::scope::Moment(self.now());
        let public = self
            .device
            .lock()
            .expect("the device")
            .public(signer)
            .expect("device signer public");
        let snapshot = self.host().gate().store_snapshot();
        let own_last = core_vault::log::signer_seq(&snapshot, &public);
        let mut parents = core_vault::log::heads(&snapshot);
        parents.sort();
        parents.dedup();
        let vault = self.host().gate().folded.vault.vault();
        core_vault::ActBody {
            vault,
            kind,
            payload,
            signer: public,
            seq: own_last.map_or(1, |s| s.last + 1),
            parents,
            at,
            actor: None,
        }
    }

    fn deliver_device_act(
        &mut self,
        delivery: &mut host_node::outside::SharedPath,
        act: core_vault::SignedAct,
    ) {
        use core_replica::Port as _;
        self.machine.later(10);
        let act_id = act.id();
        let to = core_machine::MachineId(self.host().gate().machine());
        let from = core_machine::MachineId(Id::of(
            Purpose::new("proofs.let_in_owner"),
            &[b"peer"],
        ));
        let unit = core_replica::encode(&core_replica::Unit::Act(act));
        // Frame as host_node::frame::UNIT (0) so Host::receive hands it straight to Gate::receive.
        let framed = [&[0u8][..], &unit].concat();
        delivery
            .send(from, to, vec![framed])
            .expect("memory port accepts act");
        let reports = self.host().receive();
        let refused: Vec<_> = reports.iter().flat_map(|(_, r)| &r.refused).collect();
        assert!(refused.is_empty(), "device act refused: {refused:?}");
        let snapshot = self.host().gate().store_snapshot();
        let verdict = core_vault::log::verdict(&snapshot, &act_id);
        assert_eq!(
            verdict,
            Some(core_vault::log::Verdict::Counted),
            "device act counted in log"
        );
    }

    fn let_in_of_kind(&mut self, kind: PersonKind, label: &str, member_at: Option<Place>) -> LetIn {
        let place = core_vault::log::log_place();
        let invited: Invited = self.owner(people_verbs::INVITE, &InviteArgs { kind, label: label.into(), lasts: 86_400_000, by_link: false, asks_account: false }, place);
        done(self.owner_answer(people_verbs::ACCEPT, &InvitationArgs { invitation: invited.invitation }, place), &people_verbs::ACCEPT);
        let vault = self.host().gate().open_report().expect("the vault reports how it stands").vault;
        let (key, public, possession) = {
            let mut device = self.device.lock().expect("the device");
            let key = device.generate();
            let public = device.public(&key).expect("the device keeps the key it made");
            (key, public, device.sign(&key, PURPOSE_KEY_POSSESSION, &possession_message(vault, invited.person, public, KeyClass::Device)).expect("the device's key signs"))
        };
        // A change of keys is a guarded act: the Owner's own is held for his one confirm.
        let enrol = self.owner_answer(people_verbs::ENROL_KEY, &EnrolKeyArgs { person: invited.person, key: public, class: KeyClass::Device, possession: Some(possession) }, place);
        self.done_or_confirmed(enrol, &people_verbs::ENROL_KEY);
        if let Some(reach) = member_at {
            self.give(Holder::person(invited.person), Some(roles::MEMBER), &[], Reach::At(reach));
        }
        LetIn { person: invited.person, key }
    }

    /// The Owner invites a person by a link that asks for an account (card T23): the invitation, and the link's
    /// secret. The invitee accepts with [`Vault::accept_signed_in`].
    pub fn invite_asking_account(&mut self, label: &str) -> (Invited, [u8; 32]) {
        let invite = InviteArgs { kind: PersonKind::Human, label: label.into(), lasts: 86_400_000, by_link: true, asks_account: true };
        let handed: HandedValue = self.owner(people_verbs::INVITE, &invite, core_vault::log::log_place());
        (decode(&handed.answer), handed.value.as_slice().try_into().expect("a link's secret is 32 bytes"))
    }

    /// A second person let in on a HOSTED vault with NO key (card T23): the Owner invites them by a link that asks
    /// for an account, they sign in at this machine and accept with the link's secret, and the machine signs the
    /// accept for them. With `member_at`, the Owner gives them the role of a member reaching that place. Their calls
    /// are [`Vault::signed_in`].
    pub fn let_in_by_account(&mut self, label: &str, member_at: Option<Place>) -> PersonId {
        let (invited, secret) = self.invite_asking_account(label);
        let account = host_account(label);
        done(self.accept_signed_in(invited.invitation, secret, invited.person, account, account), &people_verbs::ACCEPT_INVITE);
        self.accounts.insert(invited.person, account);
        if let Some(reach) = member_at {
            self.give(Holder::person(invited.person), Some(roles::MEMBER), &[], Reach::At(reach));
        }
        invited.person
    }

    /// Generates a fresh key on the test device that has not been enrolled or admitted to the vault.
    pub fn unadmitted_key(&mut self) -> KeyHandle {
        self.device.lock().expect("the device").generate()
    }

    /// Removes `person` from the vault as the Owner (`people.put_out` with `PutOutHow::Remove`).
    pub fn remove_person(&mut self, person: PersonId) {
        let place = core_vault::log::log_place();
        let ans = self.owner_answer(
            people_verbs::PUT_OUT,
            &PutOutArgs { person, how: PutOutHow::Remove },
            place,
        );
        self.done_or_confirmed(ans, &people_verbs::PUT_OUT);
    }

    /// All currently standing Grants visible to the Owner (`grant.show`).
    pub fn standing_grants(&mut self) -> Vec<Grant> {
        let shown: GrantsShown = self.owner(grant_verbs::SHOW, &(), core_vault::log::log_place());
        shown
            .grants
            .into_iter()
            .filter_map(|(grant, state)| (state == GrantState::Standing).then_some(grant))
            .collect()
    }
}
