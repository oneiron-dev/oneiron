//! File a local request for one exact enrolment. The caller proves who is asking,
//! not authority to enrol. No signing or held-act machinery runs here.

use super::{Flight, HandRoute, Hands, Step, part_b, people, route};
use crate::judge::{self, Judged, ProvedActor};
use crate::types::{CallId, Origin, ReadState};
use core_base::register::Refusal;
use core_checkin::ask::{Handover, KIND_HANDOVER, read_handover};
use core_checkin::{
    AskId, AskPlan, AskTo, Asker, Here, Ladder, Mode, OpenAsk, ProofKind, ProofWanted, Rung,
    RungKind, Silence,
};
use core_pack_api::ActInput;
use core_people::acts::{PURPOSE_KEY_POSSESSION, possession_message};
use core_people::{KeyClass, PersonId, ProofKind as Credential, Rooting, Strength};
use core_rows::store::{Batch, View};
use core_secret::PublicKey;
use part_b::checkin::{HANDOVER, HandoverArgs, HandoverTarget, OpenAskSeen};

pub(super) static ROUTE: HandRoute = route(
    "checkin.handover",
    Hands::CallerProof,
    Step::Handover,
    true,
    "handover::file",
    "nothing: the request and its ask are one commit",
);

fn requester(
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    owner: PersonId,
) -> Result<Credential, Refusal> {
    let refused = || {
        Refusal::new(
            core_checkin::words::OWNER_ONLY,
            "only the Owner may directly request their own enrolment",
        )
    };
    let ProvedActor::Person(p) = &judged.actor else {
        return Err(refused());
    };
    if !matches!(f.origin, Origin::Host)
        || f.input_by_a_pack()
        || judged.for_whom != judged.actor.holder()
    {
        return Err(refused());
    }
    if p.person != owner || !core_grant::is_owner(owner, &read.folded.grant, &read.folded.people) {
        return Err(refused());
    }
    Ok(p.kind)
}

/// As at binding, a raised signature line requires this key's own pins. Verify
/// any offer now, against the new public key and this vault, not the host.
fn check_pins(read: &ReadState, a: &HandoverArgs) -> Result<(), Refusal> {
    let line = core_secret::policy::line_asked(&read.crypto_policy().value)
        .unwrap_or(core_secret::SIGNATURE_FORMAT);
    let Some(pinned) = &a.pinned else {
        if line >= core_secret::SIGNATURE_FORMAT_DUAL {
            return Err(Refusal::new(
                core_vault::words::PIN_FIRST,
                "this Owner key requires its own pins",
            ));
        }
        return Ok(());
    };
    let vault = read.folded.vault.vault().expect("rooted route");
    let keys = pinned.pins.with(a.key);
    let message = core_vault::signer_pinned_message(vault, &keys);
    if !keys.well_formed()
        || !core_secret::verify_verdict(
            &keys,
            core_vault::PURPOSE_SIGNER_PINNED,
            &message,
            &pinned.proof,
        )
        .meets(core_secret::rule_of(core_secret::SignatureUse::Root))
    {
        return Err(Refusal::new(
            core_people::words::BAD_PROOF,
            "the new key did not prove these pins",
        ));
    }
    Ok(())
}

/// Encode just the target verb's arguments, never an arbitrary caller-supplied frame.
fn enrolment(read: &ReadState, a: HandoverArgs) -> Result<Vec<u8>, Refusal> {
    if a.class == KeyClass::RecoveryRoot {
        return Err(Refusal::new(
            core_people::words::BAD_PAYLOAD,
            "a recovery root is not an enrolment",
        ));
    }
    if matches!(read.folded.rooting(), Rooting::Hosted { host } if host == a.key) {
        return Err(Refusal::new(
            core_people::words::HOST_ALONE,
            "the host is not a device of the Owner",
        ));
    }
    let message = possession_message(read.folded.vault.vault(), a.person, a.key, a.class);
    if !core_secret::verify(&a.key, PURPOSE_KEY_POSSESSION, &message, &a.possession) {
        return Err(Refusal::new(
            core_people::words::NO_POSSESSION,
            "the new key must prove possession",
        ));
    }
    check_pins(read, &a)?;
    let HandoverArgs {
        person,
        key,
        class,
        possession,
        pinned,
    } = a;
    let possession = Some(possession);
    // People's presence and freshness checks only; no draft is signed or appended.
    core_people::keys::enrol_key(&read.folded.people, person, key, class, possession.clone())?;
    let args = match pinned {
        Some(pinned) => part_b::output(&people::EnrolPinnedKeyArgs {
            person,
            key,
            class,
            possession,
            pinned,
        }),
        None => part_b::output(&people::EnrolKeyArgs {
            person,
            key,
            class,
            possession,
        }),
    };
    Ok(ActInput {
        args,
        ..ActInput::default()
    }
    .encode())
}

pub(super) fn file(
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    view: &dyn View,
) -> Result<(AskId, Batch), Refusal> {
    let args: HandoverArgs = part_b::args(&HANDOVER, &f.input)?;
    let owner = args.person;
    let requester = requester(read, judged, f, owner)?;
    let frame = enrolment(read, args)?;
    let target = read
        .tables
        .verbs
        .get(&people::ENROL_KEY)
        .ok_or_else(|| Refusal::new(crate::words::NO_SUCH_VERB, "enrolment is unavailable"))?;
    let place = judged.input.place;
    let power = judge::judge_power(read, &target.decl, &judged.actor, None, &place)?;
    // The normal target judgement supplies its guarded effects and effect_of this
    // call, verb, frame and place. No upgrade of the requester's proof.
    let facts = judge::wait_facts(read, f.call, &target.decl, &frame, &judged.actor, &power);
    let mut act = facts.act;
    act.reaches.insert(KIND_HANDOVER);
    let here = Here {
        machine: read.machine,
        copy: read.copy.storage,
        now: judged.times.recording,
    };
    let (ask, batch) = ask_owner(view, &act, &facts.actor, &here)?;
    let request = Handover {
        ask,
        call: f.call.0,
        owner,
        requester,
        verb: people::ENROL_KEY,
        place,
        frame,
        effect: act.effect,
    };
    Ok((ask, batch.and(request.file())))
}

/// The Owner's own proof rung does not time out or climb to another Owner.
/// Unlike a normal confirm it needs a different device's individual key.
fn ask_owner(
    view: &dyn View,
    act: &core_checkin::Act,
    actor: &core_checkin::Actor,
    here: &Here,
) -> Result<(AskId, Batch), Refusal> {
    let plan = AskPlan {
        to: AskTo::OwnProof(actor.person),
        proof: ProofWanted {
            answer: Some([ProofKind::HolderKey].into()),
            quorum: None,
            window_ms: None,
        },
        silence: Silence::Hold,
        mode: Mode::AlwaysAsk,
        bypassed_by: Vec::new(),
    };
    let ladder = Ladder {
        rungs: vec![Rung {
            kind: RungKind::Owners,
            people: vec![actor.person],
            waits_ms: None,
        }],
        skipped: Vec::new(),
    };
    let asker = Asker {
        person: actor.person,
        kind: actor.kind,
        lineage: Default::default(),
        run: None,
        fork: None,
        pack: None,
        slot: None,
        longer_wait_ms: None,
        cutoff: None,
    };
    let (row, batch) = core_checkin::open(view, &plan, act, &asker, ladder, here)?;
    Ok((row.id, batch))
}

fn receiving_key(read: &ReadState, judged: &Judged, owner: PersonId) -> Option<PublicKey> {
    let ProvedActor::Person(p) = &judged.actor else {
        return None;
    };
    let Credential::Key {
        key,
        class: KeyClass::Device,
    } = p.kind
    else {
        return None;
    };
    (p.person == owner
        && p.strength == Strength::Key
        && judge::proved_owner(read, &judged.actor)
        && judged.for_whom == judged.actor.holder())
    .then_some(key)
}

/// A missing, unreadable or mismatched request is never shown as an ordinary ask.
pub(super) fn seen(read: &ReadState, judged: &Judged, open: OpenAsk) -> Option<OpenAskSeen> {
    let key = receiving_key(read, judged, open.asker)?;
    let (r, _) = read_handover(&read.snapshot, open.id).ok()?;
    if matches!(r.requester, Credential::Key { key: sender, .. } if sender == key) {
        return None;
    }
    let call = CallId(r.call);
    if r.owner != open.asker
        || r.verb != people::ENROL_KEY
        || judge::held_of(call).0 != open.held_act
        || r.effect != open.effect
        || judge::effect_of(call, &r.verb, &r.frame, &r.place) != open.effect
    {
        return None;
    }
    // The pinned form starts with these same fields; neither proof is projected.
    let a: people::EnrolKeyArgs = part_b::args(&r.verb, &r.frame).ok()?;
    if a.person != r.owner || a.key == key {
        return None;
    }
    let mut seen = OpenAskSeen::from(open);
    seen.verb = Some(r.verb);
    seen.place = Some(r.place);
    seen.target = Some(HandoverTarget {
        person: a.person,
        key: a.key,
        class: a.class,
    });
    Some(seen)
}
