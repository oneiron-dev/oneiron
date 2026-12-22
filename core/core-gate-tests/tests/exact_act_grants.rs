//! A write by the Owner for a member needs both Grants, in that order.
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::{
    Author, Mode, ModeRow, ProofKind, Reply, Subject, Whom, classes::REVERSIBLE_WORK, mode_row_id,
};
use core_decls::grant::{Holder, roles};
use core_gate::call::{
    ExactGrants, HandedValue, call_across_change, invitee::accept_on_own_proof, probe_grants,
    read_held, resume_held,
};
use core_gate::commit::read_receipt;
use core_gate::core_body::part_b::{
    checkin::{ANSWER, AnswerArgs, ModeChange, WRITE_MODE_ROW},
    grant::{GIVE, TAKE_BACK},
    people::{INVITE, InviteArgs, Invited},
};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::words::POWER_ENDED;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Receipt, ReceiptEnd, Times};
use core_grant::fold::{Give, TakeBack};
use core_grant::{GrantId, GrantKind, Reach};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use core_people::PersonId;
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_secret::{KeyHandle, Keystore};
use std::sync::{Arc, Mutex};

const WRITE: Name = Name::new("probe.write");
const ITEM: Name = Name::new("probe.item");
const SAVE: Name = Name::new("probe.save");

fn item() -> RowKey {
    RowKey::new(ITEM, b"one".to_vec())
}

struct Probe {
    pin: Pin,
    expected: Mutex<Option<Vec<Id>>>,
    entry: Mutex<Option<Result<(), Refusal>>>,
}

impl CompiledBody for Probe {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        _: &Name,
        cx: &ActContext,
        _: &dyn View,
        _: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if let Some(ids) = self.expected.lock().unwrap().as_deref() {
            // Even a body that ignores the error must not land its batch.
            *self.entry.lock().unwrap() = Some(core.expect_grants(ids));
        }
        Ok(Answer {
            batch: Batch::new().put(Draft::of(item(), ITEM, cx.place, &cx.act)),
            ..Answer::default()
        })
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

fn request(
    gate: &mut Gate,
    ms: u64,
    verb: Name,
    args: Vec<u8>,
    for_whom: Option<Holder>,
) -> CallReq {
    let call = CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]);
    CallReq {
        call,
        verb,
        input: ActInput {
            args,
            ..ActInput::default()
        }
        .encode(),
        presented: gate.present_signing_key(call, at(ms)).unwrap(),
        for_whom,
        place: vault_place(),
    }
}

fn call(
    gate: &mut Gate,
    ms: u64,
    verb: Name,
    args: Vec<u8>,
    for_whom: Option<Holder>,
) -> CallAnswer {
    let req = request(gate, ms, verb, args, for_whom);
    gate.call(req, at(ms))
}

fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    let CallAnswer::Done { output, receipt } = answer else {
        panic!("expected done: {answer:?}");
    };
    (output, receipt)
}

fn admin(gate: &mut Gate, ms: u64, verb: Name, args: &impl serde::Serialize) -> Vec<u8> {
    done(call(
        gate,
        ms,
        verb,
        postcard::to_allocvec(args).unwrap(),
        None,
    ))
    .0
}

fn installed() -> (Gate, Arc<Probe>) {
    let mut d = Declaration::new(Name::new("probe"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds.push(KindDecl::new(ITEM, ITEM, Shape::Table));
    d.effects.push(EffectDecl {
        name: SAVE,
        guarded: false,
    });
    d.verbs.push(VerbDecl::write(
        WRITE,
        ITEM,
        ITEM,
        REVERSIBLE_WORK,
        Undo::ByVerb { verb: WRITE },
        &[SAVE],
    ));
    let probe = Arc::new(Probe {
        pin: d.pin(),
        expected: Mutex::new(None),
        entry: Mutex::new(None),
    });
    let mut gate = Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: vec![d.clone()],
        bodies: vec![probe.clone()],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".into(),
        times: at(1000),
    })
    .unwrap();
    done(call(
        &mut gate,
        1100,
        Name::new("pack.install"),
        d.encode(),
        None,
    ));
    assert!(
        gate.tick(at(1150), TickBudget::default())
            .refused
            .is_empty()
    );
    (gate, probe)
}

fn join(gate: &mut Gate, probe: Option<&Arc<Probe>>) -> (Holder, Receipt, Keystore, KeyHandle) {
    let invite = InviteArgs {
        kind: core_people::PersonKind::Human,
        label: "Member".into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let handed: HandedValue = postcard::from_bytes(&admin(gate, 1200, INVITE, &invite)).unwrap();
    let invited: Invited = postcard::from_bytes(&handed.answer).unwrap();
    let mut keys = Keystore::in_memory();
    let key = keys.generate();
    // Only core acts can stand on the person alone. Probe the actual empty judgement
    // before accepting, without ever applying the probe's batch on core authority.
    let secret = handed.value.as_slice().try_into().unwrap();
    if let Some(probe) = probe {
        use core_people::invitee::{ACCEPT_INVITE, AcceptArgs, AcceptWith, PURPOSE_INVITEE_PROOF};
        let call = CallId::of(&[b"join"]);
        let invitation = invited.invitation;
        let challenge = gate.challenge_for(call, at(1300));
        let message = core_people::invitee::invitee_message(&challenge, &invitation);
        let args = AcceptArgs {
            invitation,
            secret,
            with: AcceptWith::Key {
                class: core_people::acts::KeyClass::Device,
                signed: None,
            },
        };
        let req = CallReq {
            call,
            verb: ACCEPT_INVITE,
            input: ActInput {
                args: postcard::to_allocvec(&args).unwrap(),
                ..Default::default()
            }
            .encode(),
            presented: core_people::Presented::Key {
                key: keys.public(&key).unwrap(),
                signature: keys.sign(&key, PURPOSE_INVITEE_PROOF, &message).unwrap(),
            },
            for_whom: None,
            place: vault_place(),
        };
        let real = owner_grant(gate);
        *probe.expected.lock().unwrap() = Some(vec![real]);
        let err = probe_grants(gate, req.clone(), at(1300), probe.clone()).unwrap_err();
        assert_eq!(err.word, POWER_ENDED);
        assert!(!err.why.contains(&real.short()));
        assert_eq!(probe.entry.lock().unwrap().take(), Some(Err(err)));
        assert!(gate.store.snapshot().get(&item()).is_none());

        *probe.expected.lock().unwrap() = Some(vec![]);
        let under = probe_grants(gate, req, at(1300), probe.clone()).unwrap();
        assert!(under.is_empty());
        assert_eq!(probe.entry.lock().unwrap().take(), Some(Ok(())));
        *probe.expected.lock().unwrap() = None;
    }
    let joined = accept_on_own_proof(
        gate,
        &keys,
        &key,
        invited.invitation,
        secret,
        "join",
        vault_place(),
        at(1300),
    )
    .unwrap();
    (Holder::person(invited.person), done(joined).1, keys, key)
}

fn owner_grant(gate: &Gate) -> Id {
    let owner = Holder::person(gate.folded.people.first_person().unwrap());
    let grants = gate.folded.grant.standing_of(&owner);
    let grant = grants
        .into_iter()
        .find(|g| g.role == Some(roles::OWNER))
        .unwrap();
    grant.id.0
}

fn give(gate: &mut Gate, member: Holder, ms: u64) -> Id {
    let give = Give {
        holder: member,
        role: None,
        powers: [WRITE].into_iter().collect(),
        reach: Reach::Vault,
        kind: GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    admin(gate, ms, GIVE, &give);
    let grants = gate.folded.grant.standing_of(&member);
    let grant = grants
        .into_iter()
        .find(|g| g.powers.contains(&WRITE))
        .unwrap();
    grant.id.0
}

fn replace(gate: &mut Gate, member: Holder, old: Id, ms: u64) -> Id {
    admin(
        gate,
        ms,
        TAKE_BACK,
        &TakeBack {
            grant: GrantId(old),
        },
    );
    let new = give(gate, member, ms);
    assert_ne!(old, new);
    new
}

fn written(gate: &Gate, answer: CallAnswer, basis: &[Id]) {
    let (_, receipt) = done(answer);
    let view = gate.store.snapshot();
    let stored = read_receipt(&view, &receipt.id).unwrap();
    assert_eq!(stored.end, ReceiptEnd::Applied);
    assert_eq!(stored.under, basis);
    assert!(stored.changed.contains(&item()));
    assert_eq!(
        view.get(&item()).unwrap().read::<Id>(),
        Some(receipt.call.0)
    );
}

fn refused(gate: &Gate, answer: CallAnswer) -> Refusal {
    let CallAnswer::Refused {
        refusal,
        receipt: Some(receipt),
    } = answer
    else {
        panic!("expected refusal with receipt: {answer:?}");
    };
    assert_eq!(refusal.word, POWER_ENDED);
    assert!(receipt.under.is_empty());
    let stored = read_receipt(&gate.store.snapshot(), &receipt.id).unwrap();
    assert_eq!(stored.end, ReceiptEnd::Refused);
    assert_eq!(stored.word, Some(POWER_ENDED));
    assert!(stored.under.is_empty());
    assert!(!stored.changed.contains(&item()));
    refusal
}

#[test]
fn basis_is_opt_in() {
    let (mut gate, probe) = installed();
    let (member, joined, ..) = join(&mut gate, Some(&probe));
    // Pack writes always need a Grant. An invitation stands on the person alone:
    // exercise the same entry and commit checks on this real empty basis.
    assert!(joined.under.is_empty());
    let view = gate.store.snapshot();
    let stored = read_receipt(&view, &joined.id).unwrap();
    assert_eq!(stored.end, ReceiptEnd::Applied);
    assert!(stored.under.is_empty());
    assert!(!stored.changed.is_empty());
    assert!(view.get(&item()).is_none());
    let empty = ExactGrants::at_entry(&[], &joined.under).unwrap();
    empty.at_write(Some(&[]), []).unwrap();

    let owner = owner_grant(&gate);
    let original = [owner, give(&mut gate, member, 1400)];
    let mismatch = empty.at_write(None, original).unwrap_err();
    assert_eq!(mismatch.word, POWER_ENDED);
    // Model an empty entry header. The actual power still requires both Grants, so
    // judge_again will find them at the write. An empty opt-in must not act like None.
    let req = request(&mut gate, 1900, WRITE, vec![], Some(member));
    *probe.expected.lock().unwrap() = Some(vec![]);
    let answer = call_across_change(
        &mut gate,
        req,
        at(1900),
        |judged| {
            assert_eq!(judged.under(), original);
            judged.power.allowed.under.clear();
        },
        |_| {},
    );
    assert_eq!(probe.entry.lock().unwrap().take(), Some(Ok(())));
    assert_eq!(refused(&gate, answer), mismatch);
    assert!(gate.store.snapshot().get(&item()).is_none());

    *probe.expected.lock().unwrap() = None;
    let answer = call(&mut gate, 2000, WRITE, vec![], Some(member));
    written(&gate, answer, &original);
    let before = gate.store.snapshot().get(&item()).unwrap();
    let req = request(&mut gate, 2050, WRITE, vec![], Some(member));
    *probe.expected.lock().unwrap() = Some(original.to_vec());
    let mut replacement = None;
    let answer = call_across_change(
        &mut gate,
        req,
        at(2050),
        |_| {},
        |gate| replacement = Some(replace(gate, member, original[1], 2050)),
    );
    assert_eq!(probe.entry.lock().unwrap().take(), Some(Ok(())));
    assert_eq!(refused(&gate, answer), mismatch);
    assert_eq!(gate.store.snapshot().get(&item()).unwrap(), before);
    *probe.expected.lock().unwrap() = None;
    let new = [owner, replacement.unwrap()];
    // A final change alone must suffice even when entry and hold matched.
    let exact = ExactGrants::at_entry(&original, &original).unwrap();
    assert_eq!(exact.at_write(Some(&original), new).unwrap_err(), mismatch);
    let answer = call(&mut gate, 2300, WRITE, vec![], Some(member));
    written(&gate, answer, &new);

    // Without an opt-in even a replacement during the call leaves the write valid.
    let req = request(&mut gate, 2350, WRITE, vec![], Some(member));
    let answer = call_across_change(
        &mut gate,
        req,
        at(2350),
        |_| {},
        |gate| replacement = Some(replace(gate, member, new[1], 2350)),
    );
    let new = [owner, replacement.unwrap()];
    written(&gate, answer, &new);
    assert!(probe.entry.lock().unwrap().is_none());

    *probe.expected.lock().unwrap() = Some(new.to_vec());
    let answer = call(&mut gate, 2400, WRITE, vec![], Some(member));
    written(&gate, answer, &new);
    assert_eq!(probe.entry.lock().unwrap().take(), Some(Ok(())));
    let before = gate.store.snapshot().get(&item()).unwrap();
    let wrong = [original.to_vec(), vec![new[1], new[0]], vec![]];
    for (i, ids) in wrong.into_iter().enumerate() {
        *probe.expected.lock().unwrap() = Some(ids);
        let answer = call(&mut gate, 2500 + i as u64, WRITE, vec![], Some(member));
        let error = refused(&gate, answer);
        assert_eq!(error, mismatch);
        assert_eq!(probe.entry.lock().unwrap().take(), Some(Err(error)));
        assert_eq!(gate.store.snapshot().get(&item()).unwrap(), before);
    }
}

// The Owner's row: this member's reversible work asks him first.
fn always_asks(gate: &mut Gate, member: Holder, ms: u64) {
    let owner = gate.folded.people.first_person().unwrap();
    let about = Subject::Class(REVERSIBLE_WORK);
    let whom = Whom::Person(PersonId(member.id));
    let author = Author::PolicyHolder(owner);
    let row = ModeRow {
        id: mode_row_id(&about, &Reach::Vault, &whom, &author),
        about,
        at: Reach::Vault,
        whom,
        mode: Mode::AlwaysAsk,
        author,
    };
    admin(gate, ms, WRITE_MODE_ROW, &ModeChange::Put(row));
}

// A member whose work asks waits for the Owner before this write.
fn member_write(gate: &mut Gate, keys: &Keystore, key: &KeyHandle) -> CallAnswer {
    let call = CallId::of(&[b"member writes"]);
    let time = at(2000);
    let message = gate.challenge_for(call, time).message();
    let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
    let req = CallReq {
        call,
        verb: WRITE,
        input: ActInput::default().encode(),
        presented: core_people::Presented::Key {
            key: keys.public(key).unwrap(),
            signature: keys.sign(key, purpose, &message).unwrap(),
        },
        for_whom: None,
        place: vault_place(),
    };
    gate.call(req, time)
}

#[test]
fn held_basis_is_not_exchangeable() {
    for (replace_grant, opt_in) in [(false, true), (true, false), (true, true)] {
        let (mut gate, probe) = installed();
        let (member, _, keys, key) = join(&mut gate, None);
        let original = give(&mut gate, member, 1400);
        always_asks(&mut gate, member, 1500);
        let answer = member_write(&mut gate, &keys, &key);
        let CallAnswer::Held { held, receipt } = answer else {
            panic!("expected hold: {answer:?}");
        };
        assert_eq!(receipt.end, ReceiptEnd::Held);
        assert_eq!(receipt.under, [original]);
        let (act, _) = read_held(&gate.store.snapshot(), &held).unwrap();
        assert_eq!(act.under, [original]);
        assert!(gate.store.snapshot().get(&item()).is_none());
        let current = if replace_grant {
            replace(&mut gate, member, original, 2100)
        } else {
            original
        };
        let yes = AnswerArgs {
            ask: act.ask,
            reply: Reply::ApproveOnce,
            proof: ProofKind::ConfirmByHand,
            effect: act.effect,
        };
        admin(&mut gate, 2300, ANSWER, &yes);
        // Match at entry even after a replacement: only the hold can now disagree.
        *probe.expected.lock().unwrap() = opt_in.then(|| vec![current]);
        let answer = resume_held(&mut gate, held, at(2400));
        assert_eq!(probe.entry.lock().unwrap().take(), opt_in.then_some(Ok(())));
        if opt_in && replace_grant {
            refused(&gate, answer);
            assert!(gate.store.snapshot().get(&item()).is_none());
        } else {
            written(&gate, answer, &[current]);
        }
        assert!(read_held(&gate.store.snapshot(), &held).is_none());
    }
}
