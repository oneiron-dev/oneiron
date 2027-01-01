use crate::call::tests::rooted::{Caller, Vault};
use crate::types::{CallAnswer, CallId, CallReq, Times};
use core_base::register::Name;
use core_people::{PersonId, PersonKind};
use core_rows::scope::Place;
use core_secret::KeyHandle;
use serde::Serialize;

pub(in crate::commit) use crate::walk::bench::done_as as done;

impl Vault {
    pub(in crate::commit) fn owner_key(&self) -> KeyHandle {
        self.gate.signing_key.expect("owner key")
    }

    pub(in crate::commit) fn device_req(
        &mut self,
        key: KeyHandle,
        verb: Name,
        args: &impl Serialize,
        place: Place,
        t: Times,
    ) -> CallReq {
        let seq = self.next_time();
        let call = CallId::of(&[
            verb.as_str().as_bytes(),
            &t.recording.0.to_le_bytes(),
            &seq.recording.0.to_le_bytes(),
        ]);
        let args = crate::call::tests::encode(args);
        let input = crate::walk::bench::placed_input(&self.gate, &verb, args, place).encode();
        let mut req =
            Caller::Device(&self.gate.keystore, &key).request(&self.gate, call, verb, input, t);
        req.place = place;
        req
    }

    pub(in crate::commit) fn by(
        &mut self,
        key: KeyHandle,
        verb: Name,
        args: &impl Serialize,
        place: Place,
    ) -> CallAnswer {
        let t = self.next_time();
        let req = self.device_req(key, verb, args, place, t);
        self.gate.call(req, t)
    }

    pub(in crate::commit) fn invite_device(&mut self, name: &str) -> (PersonId, KeyHandle) {
        let person = self.admit(PersonKind::Human, name);
        (person, self.enrol_local(person))
    }
}

#[track_caller]
pub(in crate::commit) fn applied(ans: CallAnswer) -> Vec<u8> {
    crate::walk::bench::done(ans).0
}

#[track_caller]
pub(in crate::commit) fn refused(ans: CallAnswer, word: Name) {
    let CallAnswer::Refused { refusal, .. } = ans else {
        panic!("expected {word}, got {ans:?}")
    };
    assert_eq!(refusal.word, word, "{refusal:?}");
}
