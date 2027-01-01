//! Shared fixtures for calls through the Gate. The walk crate depends on this crate,
//! so its tests cannot supply fixtures to unit tests here.

pub(crate) mod conversation;
pub(crate) mod pages;
pub(crate) mod paired;
pub(crate) mod verbs;

pub(crate) mod bench {
    use crate::call::tests::rooted::{Caller, open_args};
    use crate::core_body::part_b::checkin::AnswerArgs;
    use crate::core_body::part_b::people::{ACCEPT, INVITE, InvitationArgs, InviteArgs, Invited};
    use crate::open::{StoreAt, vault_place};
    use crate::tick::TickBudget;
    use crate::types::{CallAnswer, CallId, Receipt, Times};
    use crate::{Gate, HeldId};
    use core_base::register::Name;
    use core_pack_api::{ActInput, CompiledBody, Declaration, PlaceFrom};
    use core_people::{PersonId, PersonKind};
    use core_rows::scope::Moment;
    use core_rows::scope::Place;
    use core_secret::{KeyHandle, Keystore};
    use core_vault::SignedAct;
    use proofs_host::openings::plain as frame;
    use serde::{Serialize, de::DeserializeOwned};
    use std::sync::Arc;

    pub(crate) fn at(ms: u64) -> Times {
        Times {
            recording: Moment(ms),
            authority: Moment(ms),
        }
    }

    pub(crate) fn placed_input(gate: &Gate, verb: &Name, args: Vec<u8>, place: Place) -> ActInput {
        let from_input = gate
            .tables
            .verbs
            .get(verb)
            .is_some_and(|entry| entry.decl.place == PlaceFrom::Input);
        ActInput {
            place: from_input.then_some(place),
            args,
            ..ActInput::default()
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
        let signer = Caller::Device(&gate.keystore, &key);
        let mut req = signer.request(gate, call, verb, input.encode(), times);
        req.place = place;
        gate.call(req, times)
    }

    pub(crate) fn owner(gate: &mut Gate, verb: Name, input: ActInput, ms: u64) -> CallAnswer {
        let key = gate.signing_key.expect("owner key");
        let call = CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]);
        signed_call(gate, key, call, verb, vault_place(), input, at(ms))
    }

    pub(crate) fn machine_setting(
        gate: &mut Gate,
        key: Name,
        value: core_decls::setting::Value,
        ms: u64,
    ) -> Receipt {
        use crate::core_body::part_a::setting::{SET, SlotValue};
        let slot = SlotValue {
            key,
            value,
            place: core_setting::SettingPlace::Machine(gate.machine),
        };
        done(owner(gate, SET, frame(&slot), ms)).1
    }

    pub(crate) fn local_work(
        gate: &Gate,
        kind: Name,
        work: core_run::WorkId,
        place: Place,
    ) -> core_run::NewWork {
        core_run::NewWork {
            work,
            kind: core_run::WorkKind::new(kind),
            place,
            paid: false,
            named: [core_machine::MachineId(gate.machine)].into(),
            root: None,
            started_under: core_run::StartedUnder {
                act: work.0,
                grant: None,
            },
            parent: None,
        }
    }

    pub(crate) fn admission(person: PersonId) -> Vec<u8> {
        postcard::to_allocvec(&core_people::acts::Admitted {
            person,
            kind: PersonKind::Human,
            invitation: None,
            rooting: false,
            first: false,
        })
        .expect("encode admission")
    }

    /// Signs each draft with its key (this machine's keystore when `device` is `None`) as that key's
    /// next act, each after the one before, the first over the log's heads.
    pub(crate) fn sign_chain(
        gate: &Gate,
        drafts: Vec<(Option<(&Keystore, KeyHandle)>, Name, Vec<u8>)>,
        times: Times,
    ) -> Vec<SignedAct> {
        use core_vault::{ActBody, log};
        use std::collections::BTreeMap;
        let view = gate.store.snapshot();
        let vault = log::identity(&view).expect("a rooted vault").vault;
        let mut parents = log::heads(&view);
        parents.sort();
        let mut seqs: BTreeMap<core_secret::PublicKey, u64> = BTreeMap::new();
        let mut out = Vec::new();
        for (device, kind, payload) in drafts {
            let (ks, key) = device.unwrap_or_else(|| {
                (
                    &gate.keystore,
                    gate.signing_key.expect("this machine's signing key"),
                )
            });
            let signer = ks.public(&key).expect("a key the keystore holds");
            let seq = seqs
                .entry(signer)
                .or_insert_with(|| log::signer_seq(&view, &signer).map_or(0, |s| s.last));
            *seq += 1;
            let body = ActBody {
                vault: Some(vault),
                kind,
                payload,
                signer,
                seq: *seq,
                parents,
                at: times.authority,
                actor: None,
            };
            let act = SignedAct::sign(body, ks, &key).expect("the keystore signs");
            parents = vec![act.id()];
            out.push(act);
        }
        out
    }

    #[track_caller]
    pub(crate) fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
        match answer {
            CallAnswer::Done { output, receipt } => (output, receipt),
            other => panic!("expected a completed call, got {other:?}"),
        }
    }

    #[track_caller]
    pub(crate) fn done_as<T: DeserializeOwned>(answer: CallAnswer) -> T {
        postcard::from_bytes(&done(answer).0).expect("decode output")
    }

    /// Temporary on-disk vault with the owner key in its local keystore.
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
        let mut args = open_args(compiled, bodies);
        args.store = StoreAt::Folder(folder.path().join("vault"));
        args.keystore = Keystore::open(&folder.path().join("keys")).unwrap();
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
            let input = placed_input(&self.gate, &verb, args, place);
            signed_call(&mut self.gate, key, call, verb, place, input, t)
        }
    }

    // Step individually so a refused resume remains observable.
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
        done(answer_as_owner(gate, &a, t));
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
