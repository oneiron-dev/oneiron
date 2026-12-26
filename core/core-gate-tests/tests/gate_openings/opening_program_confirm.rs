//! A caller program of the one Owner's reaches a verb that is his alone: the write waits for his own key, one write at
//! a time, and runs once. Nobody else's program opens such a wait, and not where there is a second Owner.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_checkin::words::*;
use core_checkin::{ProofKind, Reply};
use core_gate::CallAnswer;
use core_gate::core_body::part_b::checkin::AnswerArgs;
use core_gate::core_body::part_b::grant::{GIVE, MAKE_OWNER};
use core_gate::core_body::part_b::machine::{NameArgs, SET_NAME};
use core_gate::core_body::part_b::people::{REMOVE_KEY, RemoveKeyArgs};
use core_gate_read::opening::OpeningChoice::{ApproveOnce, Deny};
use core_gate_read::opening::{OpeningPreview, OpeningSource};
use core_grant::words::MISSING_POWER;
use laboratory::*;

const DIRECT_ONLY: Name = Name::new("gate.direct_only");

fn vault() -> Lab {
    Lab::with_packs(vec![script(), door()])
}

fn replies(answer: CallAnswer) -> Replies {
    decode(&done(answer).0)
}

/// The Owner's program of these writes, and the one ask it waits on.
#[track_caller]
fn waits(lab: &mut Lab, steps: &[(Name, Vec<u8>)]) -> (core_gate::CallReq, OpeningPreview) {
    let program = lab.program(steps);
    held(lab.tell(OWNER, &program));
    let [asked] = lab.openings_asked(OWNER).try_into().unwrap();
    (program, asked)
}

#[test]
fn opening_program_confirm() {
    let mut lab = vault();
    let steps = [lab.step(&WRITE, &"one"), lab.step(&SECOND, &"two")];
    let (program, first) = waits(&mut lab, &steps);
    assert_eq!(
        first.source,
        OpeningSource::Program {
            outer: program.call
        }
    );
    assert_eq!(first.target.as_ref().unwrap().verb, WRITE);
    let offered = first.choices.iter().map(|c| (c.choice, c.proof));
    let by_key = ProofKind::HolderKey;
    assert_eq!(offered.collect::<Vec<_>>().len(), 2);
    for choice in [ApproveOnce, Deny] {
        lab.offered(&first, choice, by_key);
    }
    // Another program for the same key does not wait beside it.
    let another = [lab.step(&WRITE, &"three")];
    let another = lab.program(&another);
    let told = lab.tell(OWNER, &another);
    assert_eq!(replies(told), [Err(OPENING_REQUEST_WAITS)]);
    // Only the answer the ask offers, with his key, and under a call of its own.
    let yes = lab.answer_to(&first, ApproveOnce);
    let call = lab.offered(&first, ApproveOnce, by_key);
    refused(lab.answer_by(OWNER, &first, &yes, program.call));
    let changes: [fn(&mut AnswerArgs); 3] = [
        |a| a.proof = ProofKind::ConfirmByHand,
        |a| a.reply = Reply::ApproveAlways,
        |a| a.effect = id("another effect"),
    ];
    for change in changes {
        let mut other = yes.clone();
        change(&mut other);
        refused(lab.answer_by(OWNER, &first, &other, call));
    }
    assert!(lab.marked("one").is_none());

    let grants = lab.gate.folded.grant.all().count();
    done(lab.choose(OWNER, &first, ApproveOnce));
    assert!(lab.tick().refused.is_empty());
    assert!(lab.marked("one").is_some() && lab.marked("two").is_none());
    let [second] = lab.openings_asked(OWNER).try_into().unwrap();
    assert_eq!(second.target.as_ref().unwrap().verb, SECOND);
    done(lab.choose(OWNER, &second, ApproveOnce));
    assert!(lab.tick().refused.is_empty());
    assert!(lab.marked("two").is_some());
    assert_eq!(lab.gate.folded.grant.all().count(), grants);
    let kept = lab.rows();
    let output = replies(lab.tell(OWNER, &program));
    assert!(output.len() == 2 && output.iter().all(|step| step.is_ok()));
    let same = |tag| {
        let row = |rows: &core_store::Snapshot| core_rows::store::View::get(rows, &marker(tag));
        row(&kept) == row(&lab.rows())
    };
    assert!(same("one") && same("two"));

    // Refused by the Owner, the program goes on with the refusal.
    let steps = [lab.step(&WRITE, &"no")];
    let (program, asked) = waits(&mut lab, &steps);
    done(lab.choose(OWNER, &asked, Deny));
    lab.tick();
    let denied = Name::new("gate.ask_denied");
    assert_eq!(replies(lab.tell(OWNER, &program)), [Err(denied)]);
    assert!(lab.marked("no").is_none());
}

#[test]
fn only_the_one_owners_own_program_waits_for_his_key() {
    let mut lab = vault();
    let step = [lab.step(&WRITE, &"one")];
    // The pack in its own name, and an agent's program.
    let as_the_pack = replies(lab.call(OWNER, ORDINARY, &step.to_vec()));
    assert!(as_the_pack[0].is_err());
    let agent = lab.let_in_agent("Eve", &[RUN, WRITE]);
    let program = lab.program(&step);
    assert_eq!(replies(lab.tell(&agent, &program)), [Err(MISSING_POWER)]);
    let bea = lab.let_in("Bea", &[]);
    // A second Owner comes while the first one's yes is given and has not run.
    let (_, asked) = waits(&mut lab, &step);
    done(lab.choose(OWNER, &asked, ApproveOnce));
    let promoted = lab.call(OWNER, MAKE_OWNER, &bea.holder());
    lab.settled_alone(promoted);
    let not_run = lab.tick().refused;
    assert!(
        not_run
            .iter()
            .any(|r| r.word.as_str() == "checkin.owner_only")
    );
    assert!(lab.marked("one").is_none());
    let program = lab.program(&step);
    assert_eq!(replies(lab.tell(OWNER, &program)), [Err(MISSING_POWER)]);
}

/// A verb of the core's that no program may call reaches the same wait where it has an opening of the Owner's, and the
/// program is handed nothing of its output; a key that opens the verb to all does not open it to programs.
#[test]
fn a_direct_only_verb_waits_too_and_is_never_opened_by_its_setting() {
    let mut lab = vault();
    let machine = lab.machine();
    let name = |name: &str| NameArgs {
        machine,
        name: name.into(),
    };
    let step = [lab.step(&SET_NAME, &name("Workbench"))];
    let (program, asked) = waits(&mut lab, &step);
    done(lab.choose(OWNER, &asked, ApproveOnce));
    assert!(lab.tick().refused.is_empty());
    let shown = lab.gate.folded.machine.display_name(&machine);
    assert_eq!(shown, Some("Workbench"));
    let output = replies(lab.tell(OWNER, &program)).remove(0).unwrap();
    assert!(output.unwrap_or_default().is_empty());

    // Turning on `MEMBER` role power never bypasses sole-Owner program confirmation for either
    // `WRITE` or direct-only `SET_NAME`, and `grant.give` (no act power) stays `gate.direct_only`.
    for verb in [WRITE, SET_NAME] {
        lab.open_to_all(&verb, true);
    }
    let give_only = [lab.step(&GIVE, &())];
    let give_prog = lab.program(&give_only);
    assert_eq!(replies(lab.tell(OWNER, &give_prog)), [Err(DIRECT_ONLY)]);
    let still_waits = [lab.step(&SET_NAME, &name("Other"))];
    let (_, second_asked) = waits(&mut lab, &still_waits);
    done(lab.choose(OWNER, &second_asked, Deny));
}

/// The key that started the program is the key that answers, for as long as it is his.
#[test]
fn the_key_that_ran_the_program_answers_while_it_is_the_owners() {
    let mut lab = vault();
    let step = [lab.step(&WRITE, &"one")];
    let device = lab.next_owner_device();
    let program = lab.program(&step);
    held(lab.tell(&device, &program));
    let [asked] = lab.openings_asked(&device).try_into().unwrap();
    refused(lab.choose(OWNER, &asked, ApproveOnce));
    done(lab.choose(&device, &asked, ApproveOnce));
    // Removed before the act runs: the yes is worth nothing any more.
    let gone = RemoveKeyArgs {
        person: lab.owner,
        key: device.public(),
    };
    let removed = lab.call(OWNER, REMOVE_KEY, &gone);
    lab.settled_alone(removed);
    assert!(!lab.tick().refused.is_empty());
    assert!(lab.marked("one").is_none());
}
