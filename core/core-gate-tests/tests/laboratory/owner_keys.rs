//! Keys of the Owner's beside the one a vault is rooted in: his first key on a hosted vault, and the next device.

use super::{Device, Lab};
use core_base::register::Name;
use core_checkin::ProofKind;
use core_gate::Gate;
use core_gate::core_body::part_b::checkin::{HandoverArgs, OpenSudoArgs};
use core_gate::core_body::part_b::people::{ENROL_KEY, EnrolKeyArgs};
use core_people::PersonId;
use core_people::acts::{
    KeyClass, PURPOSE_KEY_POSSESSION, PURPOSE_KIT_SECOND, kit_add_second, kit_message,
    possession_message,
};
use core_people::keys::{binding_draft, enrol_key, set_recovery_root_keys};
use core_secret::{PublicKey, Signature};
use core_vault::Verdict;

impl Device {
    /// The proof that this device keeps its key, over the binding of the key to `who` in this vault.
    pub fn possession(&self, gate: &Gate, who: PersonId, class: KeyClass) -> Signature {
        let vault = gate.folded.vault.vault();
        let message = possession_message(vault, who, self.public(), class);
        self.keys
            .sign(&self.key, PURPOSE_KEY_POSSESSION, &message)
            .unwrap()
    }

    /// The request that hands the person's standing over to this device too.
    pub fn handover(&self, gate: &Gate) -> HandoverArgs {
        let class = KeyClass::Device;
        HandoverArgs {
            person: self.person,
            key: self.public(),
            class,
            possession: self.possession(gate, self.person, class),
            pinned: None,
        }
    }
}

impl Lab {
    /// The Owner of a hosted vault enrols the first key of his own, with a kit: his device.
    pub fn first_owner_key(&mut self) -> Device {
        let [device, root, anchor] = [(); 3].map(|_| Device::new(self.owner));
        let (gate, who) = (&self.gate, self.owner);
        let people = &gate.folded.people;
        let of_device = device.possession(gate, who, KeyClass::Device);
        let (key, class) = (device.public(), KeyClass::Device);
        let enrol = enrol_key(people, who, key, class, Some(of_device)).unwrap();
        let bind = binding_draft(who, key);
        let of_root = root.possession(gate, who, KeyClass::RecoveryRoot);
        let (key, second) = (root.public(), Some(anchor.public()));
        let kit = set_recovery_root_keys(people, who, key, second, Some(of_root)).unwrap();
        self.this_machine_signs(enrol.kind, enrol.payload);
        for draft in [bind, kit] {
            let act = self.sign(&device, draft.kind, draft.payload, None);
            self.receive(act);
        }
        assert!(self.gate.folded.people.owner_key_required());
        device
    }

    /// The Owner of a hosted vault signs in afresh, which lets his sign-in do risky things for a while.
    pub fn open_sudo(&mut self) {
        let t = self.next();
        let login = self.gate.attest_fresh_login(self.owner, t.authority);
        let args = OpenSudoArgs {
            by: ProofKind::FreshLogin,
            login: Some(login.unwrap()),
        };
        self.owner(Name::new("checkin.open_sudo"), &args);
    }

    /// One more device of the Owner's own, enrolled with his key.
    pub fn next_owner_device(&mut self) -> Device {
        let device = Device::new(self.owner);
        let class = KeyClass::Device;
        let enrol = EnrolKeyArgs {
            person: self.owner,
            key: device.public(),
            class,
            possession: Some(device.possession(&self.gate, self.owner, class)),
        };
        self.owner(ENROL_KEY, &enrol);
        assert_eq!(self.key_stands(&device), Some(true));
        device
    }

    /// One more Owner, let in by the first, with a device whose key may act as an Owner's.
    pub fn second_owner(&mut self, label: &str) -> Device {
        let joined = self.let_in(label, &[]);
        self.owner_device(&joined)
    }

    /// This person becomes an Owner too, with a kit and a device whose key may act as an Owner's.
    pub fn owner_device(&mut self, joined: &Device) -> Device {
        let device = Device::new(joined.person);
        let proof = device.possession(&self.gate, joined.person, KeyClass::Device);
        self.enroll_owner_key(joined, device.public(), proof);
        assert_eq!(self.key_stands(&device), Some(true));
        device
    }

    pub(crate) fn enroll_owner_key(
        &mut self,
        joined: &Device,
        public: PublicKey,
        proof: Signature,
    ) {
        self.make_owner(joined);
        let who = joined.person;
        let [root, anchor] = [(); 2].map(|_| Device::new(who));
        let of_root = root.possession(&self.gate, who, KeyClass::RecoveryRoot);
        let people = &self.gate.folded.people;
        let (key, second) = (root.public(), Some(anchor.public()));
        let kit = set_recovery_root_keys(people, who, key, second, Some(of_root)).unwrap();
        let act = self.sign(joined, kit.kind, kit.payload, None);
        assert_eq!(self.receive(act), Verdict::Counted);
        let people = &self.gate.folded.people;
        let enrol = enrol_key(people, who, public, KeyClass::Device, Some(proof)).unwrap();
        let mut body = self.sign(&root, enrol.kind, enrol.payload, None).body;
        let message = kit_message(&body, &body.payload);
        let beside = anchor.keys.sign(&anchor.key, PURPOSE_KIT_SECOND, &message);
        kit_add_second(&mut body, &beside.unwrap());
        let act = core_vault::SignedAct::sign(body, &root.keys, &root.key).unwrap();
        assert_eq!(self.receive(act), Verdict::Counted);
    }

    /// One telling of a call whose acts are not signed yet: the acts the Gate asks this device to sign, signed.
    pub fn signed_in_advance(
        &mut self,
        who: &Device,
        req: &core_gate::CallReq,
    ) -> Vec<core_vault::SignedAct> {
        let t = self.next();
        let mut req = req.clone();
        req.presented = who.present(&self.gate, req.call, t);
        self.gate.call(req.clone(), t);
        let frames = self.gate.acts_to_sign(req.call, &req.presented, t);
        let sign = |frame| core_vault::SignedAct::sign(frame, &who.keys, &who.key).unwrap();
        frames.into_iter().map(sign).collect()
    }

    /// Whose key of the vault this is now, and whether it may act as an Owner's.
    pub fn key_stands(&self, device: &Device) -> Option<bool> {
        let record = self.gate.folded.people.key_record(&device.public())?;
        Some(record.owner_grade)
    }
}
