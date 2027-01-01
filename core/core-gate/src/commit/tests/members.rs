use crate::call::tests::rooted::{Caller, Vault, enrol_args};
use crate::core_body::part_b::people::ENROL_KEY;
use crate::types::{CallAnswer, CallId, CallReq, Times};
use core_base::register::Name;
use core_pack_api::{ActInput, PlaceFrom};
use core_people::{PersonId, PersonKind};
use core_rows::scope::Place;
use core_secret::KeyHandle;
use serde::{Serialize, de::DeserializeOwned};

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
        let from_input = self
            .gate
            .tables
            .verbs
            .get(&verb)
            .is_some_and(|v| v.decl.place == PlaceFrom::Input);
        let input = ActInput {
            place: from_input.then_some(place),
            args: postcard::to_allocvec(args).unwrap(),
            ..Default::default()
        }
        .encode();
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

    pub(in crate::commit) fn approve(&mut self, ans: CallAnswer) {
        let CallAnswer::Held { held, .. } = ans else {
            applied(ans);
            return;
        };
        let t = self.next_time();
        let report = crate::walk::bench::confirm_held(&mut self.gate, &held, t, |gate, a, ts| {
            let call = CallId::of(&[b"confirm", &ts.recording.0.to_le_bytes()]);
            let input = ActInput {
                args: postcard::to_allocvec(a).unwrap(),
                ..Default::default()
            }
            .encode();
            let req = Caller::Owner.request(
                gate,
                call,
                crate::core_body::part_b::checkin::ANSWER,
                input,
                ts,
            );
            gate.call(req, ts)
        });
        assert!(report.refused.is_empty(), "{report:?}");
    }

    pub(in crate::commit) fn invite_device(&mut self, name: &str) -> (PersonId, KeyHandle) {
        let person = self.admit(PersonKind::Human, name);
        let key = self.gate.keystore.generate();
        let args = enrol_args(
            self.gate.folded.vault.vault(),
            person,
            &self.gate.keystore,
            &key,
        );
        let enrol = self.call(ENROL_KEY, &args);
        assert!(matches!(enrol, CallAnswer::Held { .. }), "{enrol:?}");
        self.approve(enrol);
        (person, key)
    }
}

#[track_caller]
pub(in crate::commit) fn applied(ans: CallAnswer) -> Vec<u8> {
    let CallAnswer::Done { output, .. } = ans else {
        panic!("expected Done, got {ans:?}")
    };
    output
}

#[track_caller]
pub(in crate::commit) fn done<T: DeserializeOwned>(ans: CallAnswer) -> T {
    postcard::from_bytes(&applied(ans)).expect("output decodes")
}

#[track_caller]
pub(in crate::commit) fn refused(ans: CallAnswer, word: Name) {
    let CallAnswer::Refused { refusal, .. } = ans else {
        panic!("expected {word}, got {ans:?}")
    };
    assert_eq!(refusal.word, word, "{refusal:?}");
}
