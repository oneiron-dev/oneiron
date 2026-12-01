//! A second person of the vault, let in the real way: invited and accepted with People's verbs, a key of their
//! own enrolled with their proof of possession, and a role given with Grant's verb.

use crate::{Vault, decode, done};
use core_gate::call::HandedValue;
use core_gate::core_body::part_b::people::{self as people_verbs, AcceptByAccountArgs, EnrolKeyArgs, InvitationArgs, InviteArgs, Invited};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_grant::Reach;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::rows::scope::Place;
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::{PersonId, PersonKind};
use core_secret::KeyHandle;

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
        let place = core_vault::log::log_place();
        let invited: Invited = self.owner(people_verbs::INVITE, &InviteArgs { kind: PersonKind::Human, label: label.into(), lasts: 86_400_000, by_link: false, asks_account: false }, place);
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

    /// A second person let in on a HOSTED vault with NO key (card T23): the Owner invites them by a link that asks
    /// for an account, they sign in at this machine and accept with the link's secret, and the machine signs the
    /// accept for them. With `member_at`, the Owner gives them the role of a member reaching that place. Their calls
    /// are [`Vault::signed_in`].
    pub fn let_in_by_account(&mut self, label: &str, member_at: Option<Place>) -> PersonId {
        let place = core_vault::log::log_place();
        let invite = InviteArgs { kind: PersonKind::Human, label: label.into(), lasts: 86_400_000, by_link: true, asks_account: true };
        let handed: HandedValue = self.owner(people_verbs::INVITE, &invite, place);
        let invited: Invited = decode(&handed.answer);
        let secret: [u8; 32] = handed.value.as_slice().try_into().expect("a link's secret is 32 bytes");
        // The host's own opaque name for the account that signed in: never a mail address.
        let account = Id::of(Purpose::new("proofs.host_account"), &[label.as_bytes()]);
        let accept = AcceptByAccountArgs { invitation: invited.invitation, secret, account };
        done(self.signed_in(invited.person, people_verbs::ACCEPT_INVITE, &accept, place), &people_verbs::ACCEPT_INVITE);
        if let Some(reach) = member_at {
            self.give(Holder::person(invited.person), Some(roles::MEMBER), &[], Reach::At(reach));
        }
        invited.person
    }
}
