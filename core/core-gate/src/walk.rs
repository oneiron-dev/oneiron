//! Shared fixtures for calls through the Gate. The walk crate depends on this crate,
//! so its tests cannot supply fixtures to unit tests here.

pub(crate) mod paired;
pub(crate) mod verbs;

pub(crate) mod bench {
    use crate::core_body::part_b::checkin::AnswerArgs;
    use crate::core_body::part_b::people::{ACCEPT, INVITE, InvitationArgs, InviteArgs, Invited};
    use crate::open::{OpenArgs, Start, StoreAt, vault_place};
    use crate::tick::TickBudget;
    use crate::types::Ports;
    use crate::types::{CallAnswer, CallId, CallReq, Receipt, Times};
    use crate::{Gate, HeldId};
    use core_base::register::Name;
    use core_pack_api::{ActInput, CompiledBody, Declaration, PlaceFrom};
    use core_people::Presented;
    use core_people::{PersonId, PersonKind};
    use core_rows::scope::Moment;
    use core_rows::scope::Place;
    use core_secret::{KeyHandle, Keystore};
    use proofs_host::openings::plain as frame;
    use serde::{Serialize, de::DeserializeOwned};
    use std::sync::Arc;

    pub(crate) fn at(ms: u64) -> Times {
        Times {
            recording: Moment(ms),
            authority: Moment(ms),
        }
    }

    pub(crate) fn signed_call(
        gate: &mut Gate,
        key: KeyHandle,
        call: CallId,
        verb: Name,
        place: Place,
        input: ActInput,
        times: Times,
    ) -> CallAnswer {
        let message = gate.challenge_for(call, times).message();
        let presented = Presented::Key {
            key: gate.keystore.public(&key).expect("caller's key"),
            signature: gate
                .keystore
                .sign(&key, core_people::proof::PURPOSE_CALLER_PROOF, &message)
                .expect("caller signs"),
        };
        gate.call(
            CallReq {
                call,
                verb,
                place,
                input: input.encode(),
                presented,
                for_whom: None,
            },
            times,
        )
    }

    pub(crate) fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
        match answer {
            CallAnswer::Done { output, receipt } => (output, receipt),
            other => panic!("expected a completed call, got {other:?}"),
        }
    }

    pub(crate) fn done_as<T: DeserializeOwned>(answer: CallAnswer) -> T {
        postcard::from_bytes(&done(answer).0).expect("decode output")
    }

    /// A vault of start A in a temporary folder, and the key its Owner signs with.
    pub(crate) struct Bench {
        pub(crate) gate: Gate,
        pub(crate) owner: KeyHandle,
        pub(crate) now: u64,
        _folder: tempfile::TempDir,
    }

    pub(crate) fn open_with(
        compiled: Vec<Declaration>,
        bodies: Vec<Arc<dyn CompiledBody + Send + Sync>>,
    ) -> Bench {
        let folder = tempfile::tempdir().unwrap();
        let args = OpenArgs {
            store: StoreAt::Folder(folder.path().join("vault")),
            keystore: Keystore::open(&folder.path().join("keys")).unwrap(),
            compiled,
            bodies,
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".to_owned(),
            times: at(1_000),
        };
        let gate = Gate::open(args).unwrap();
        let owner = gate.signing_key.expect("owner's key");
        Bench {
            gate,
            owner,
            now: 2_000,
            _folder: folder,
        }
    }

    impl Bench {
        pub(crate) fn issue_as(
            &mut self,
            key: KeyHandle,
            verb: Name,
            place: Place,
            input: ActInput,
        ) -> CallAnswer {
            self.now += 10;
            let call = CallId::of(&[verb.as_str().as_bytes(), &self.now.to_le_bytes()]);
            signed_call(&mut self.gate, key, call, verb, place, input, at(self.now))
        }

        pub(crate) fn issue(&mut self, verb: Name, place: Place, input: ActInput) -> CallAnswer {
            self.issue_as(self.owner, verb, place, input)
        }

        pub(crate) fn install(&mut self, decl: &Declaration) {
            let input = ActInput {
                args: decl.encode(),
                ..Default::default()
            };
            done(self.issue(core_pack::verbs::INSTALL, vault_place(), input));
            self.now += 10;
            let report = self.gate.tick(at(self.now), TickBudget::default());
            assert!(report.refused.is_empty(), "{:?}", report.refused);
        }

        pub(crate) fn admit(&mut self, label: &str) -> PersonId {
            let input = InviteArgs {
                kind: PersonKind::Human,
                label: label.into(),
                lasts: 60_000,
                by_link: false,
                asks_account: false,
            };
            let invited: Invited = done_as(self.issue(INVITE, vault_place(), frame(&input)));
            let accept = InvitationArgs {
                invitation: invited.invitation,
            };
            done(self.issue(ACCEPT, vault_place(), frame(&accept)));
            invited.person
        }

        /// One call through `Gate::call`, proved by `key`'s signature over the Gate's challenge.
        pub(crate) fn call<T: Serialize>(
            &mut self,
            key: KeyHandle,
            name: &str,
            verb: Name,
            args: &T,
            place: Place,
            ms: u64,
        ) -> CallAnswer {
            self.call_raw(
                key,
                name,
                verb,
                postcard::to_allocvec(args).expect("a test value encodes"),
                place,
                ms,
            )
        }

        /// The same call with its arguments as the bytes they are (a declaration to install).
        pub(crate) fn call_raw(
            &mut self,
            key: KeyHandle,
            name: &str,
            verb: Name,
            args: Vec<u8>,
            place: Place,
            ms: u64,
        ) -> CallAnswer {
            let (t, call) = (at(ms), CallId::of(&[name.as_bytes()]));
            let from_input = self
                .gate
                .tables
                .verbs
                .get(&verb)
                .is_some_and(|e| e.decl.place == PlaceFrom::Input);
            let input = ActInput {
                place: from_input.then_some(place),
                args,
                ..ActInput::default()
            };
            signed_call(&mut self.gate, key, call, verb, place, input, t)
        }
    }

    /// Answers a held act through `answer_as_owner` (the Owner's `checkin.answer`, confirmed by hand), then ticks
    /// one step at a time until the act is resumed or a step is refused. The tick's report.
    pub(crate) fn confirm_held(
        gate: &mut Gate,
        held: &HeldId,
        t: Times,
        answer_as_owner: impl FnOnce(&mut Gate, &AnswerArgs, Times) -> CallAnswer,
    ) -> crate::tick::TickReport {
        let (row, _) =
            crate::call::read_held(&gate.store.snapshot(), held).expect("the held act is a row");
        let a = AnswerArgs {
            ask: row.ask,
            reply: core_checkin::Reply::ApproveOnce,
            proof: core_checkin::ProofKind::ConfirmByHand,
            effect: row.effect,
        };
        let answer = answer_as_owner(gate, &a, t);
        assert!(
            matches!(answer, CallAnswer::Done { .. }),
            "the act was not applied: {answer:?}"
        );
        let after = Times {
            recording: Moment(t.recording.0 + 1),
            authority: Moment(t.authority.0 + 1),
        };
        for _ in 0..8 {
            let report = gate.tick(after, crate::tick::TickBudget { max_steps: 1 });
            if !report.refused.is_empty()
                || crate::call::read_held(&gate.store.snapshot(), held).is_none()
            {
                return report;
            }
        }
        panic!("eight ticks of one step did not resume the confirmed act");
    }
}

pub(crate) mod crypto_policy {
    use core_secret::policy::{Policy, Span};

    /// The next revision of an encryption policy that changes nothing: each class's written list read one revision on.
    pub(crate) fn next_revision(before: &Policy) -> Policy {
        let mut after = Policy {
            revision: before.revision + 1,
            closes: None,
            ..before.clone()
        };
        for class in &mut after.classes {
            match class
                .read
                .iter_mut()
                .find(|span| span.list == class.written && span.to == before.revision)
            {
                Some(span) => span.to = after.revision,
                None => class.read.push(Span {
                    list: class.written.clone(),
                    from: after.revision,
                    to: after.revision,
                }),
            }
        }
        after
    }
}
