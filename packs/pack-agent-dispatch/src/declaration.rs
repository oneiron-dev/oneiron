//! The declaration of the `dispatch` pack: data only.

use crate::forms::names as form;
use crate::{PACK, effects, kinds, outside, ports, purposes, verbs, words};
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::powers::READ;
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{
    BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation,
    Reach, RolePreset, Undo, VerbDecl, Version, Words, WorkDecl,
};

pub const VERSION: Version = Version::new(0, 14, 0);

pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = vec![
        KindDecl::new(kinds::CHILD, kinds::CHILD, Shape::Table),
        KindDecl::new(kinds::TEAM_RUN, kinds::TEAM_RUN, Shape::Table),
        KindDecl::new(kinds::TEAM_OUTCOME, kinds::TEAM_OUTCOME, Shape::Table),
        KindDecl::new(kinds::CURSOR, kinds::CURSOR, Shape::Table)
            .read_by(ReaderRule::ReadersOfSources),
        // Private to this pack: not a source other packs can hear. The verb checks
        // the inbox boundary, including holders of the run-reading power.
        KindDecl::new(kinds::EXHAUST, kinds::EXHAUST, Shape::Table)
            .read_by(ReaderRule::Undeclared)
            .goes_with(&[core_pack_api::base::register::Name::new("people.person")]),
        // As private as the exhaust: the verb judges who reads a being's forks, and its erase takes them.
        KindDecl::new(kinds::FORK, kinds::FORK, Shape::Table)
            .read_by(ReaderRule::Undeclared)
            .goes_with(&[core_pack_api::base::register::Name::new("people.person")]),
        KindDecl::new(kinds::NOTICE, kinds::NOTICE, Shape::Table)
            .read_by(ReaderRule::AnyoneInThePlace),
    ];
    d.hears = vec![outside::TASKS_FACT, outside::REVIEW_DELIVERY];
    d.effects = vec![EffectDecl {
        name: effects::RUN_ROWS,
        guarded: false,
    }];
    d.ports_offered = vec![
        PortDecl::new(ports::SEAT, form::SEAT_RUN, form::SEAT_ENDED)
            .with(PortOperation::new(
                ports::SEAT_DESCRIBE,
                Reach::Inside,
                form::SEAT_NOTHING,
                form::SEAT_DESCRIBED,
            ))
            .with(PortOperation::new(
                ports::SEAT_RUN,
                Reach::Inside,
                form::SEAT_RUN,
                form::SEAT_ENDED,
            ))
            .with(PortOperation::new(
                ports::SEAT_NOTE,
                Reach::Inside,
                form::SEAT_NOTE,
                form::SEAT_NOTED,
            )),
    ];
    d.ports_filled = vec![core_pack_api::notifier::PORT];
    d.verbs = declared_verbs();
    // These verbs check the run-reading power under the caller's own Grant.
    d.runs_caller_program = vec![
        verbs::INBOX,
        verbs::EXHAUST,
        verbs::FORKS_LIST,
        verbs::SEAT_INFO,
        verbs::SEAT_NOTE,
    ];
    d.work = vec![WorkDecl::new(verbs::STEP).may_be_taken_again(&[])];
    d.words = Words {
        purposes: purposes::ALL.to_vec(),
        receipt_words: Vec::new(),
        error_words: words::ERRORS.to_vec(),
        // Each role whose holder may accept a task (the tasks pack gives all three `tasks.accept`) asks for the wake of
        // a task it took up. On a task the body counts only the agent's own Accepted fact (`body/wake.rs`). A held wake
        // is asked of the holders of these roles before the Owners (Check-in's rung of the holders of the power).
        role_presets: vec![
            RolePreset {
                role: roles::ADMIN,
                powers: vec![
                    verbs::SPAWN,
                    verbs::TEAM_VALIDATE,
                    verbs::TEAM_LAUNCH,
                    verbs::TEAM_RECORD_OUTCOME,
                    verbs::WAKE,
                    verbs::INBOX,
                    verbs::EXHAUST,
                    verbs::FORKS_LIST,
                    verbs::LANE_CLAIM,
                    verbs::LANE_RENEW,
                    verbs::LANE_SETTLE,
                    verbs::FORK_TRANSITION,
                    verbs::SEAT_INFO,
                    verbs::SEAT_NOTE,
                ],
            },
            RolePreset {
                role: roles::MEMBER,
                powers: vec![
                    verbs::SPAWN,
                    verbs::TEAM_VALIDATE,
                    verbs::TEAM_LAUNCH,
                    verbs::TEAM_RECORD_OUTCOME,
                    verbs::CURSOR_MOVE,
                    verbs::WAKE,
                    verbs::INBOX,
                    verbs::EXHAUST,
                    verbs::FORKS_LIST,
                    verbs::LANE_CLAIM,
                    verbs::LANE_RENEW,
                    verbs::LANE_SETTLE,
                    verbs::FORK_TRANSITION,
                    verbs::SEAT_INFO,
                    verbs::SEAT_NOTE,
                ],
            },
            RolePreset {
                role: roles::DELEGATE,
                powers: vec![
                    verbs::SPAWN,
                    verbs::TEAM_VALIDATE,
                    verbs::TEAM_LAUNCH,
                    verbs::TEAM_RECORD_OUTCOME,
                    verbs::WAKE,
                    verbs::INBOX,
                    verbs::EXHAUST,
                    verbs::FORKS_LIST,
                    verbs::LANE_CLAIM,
                    verbs::LANE_RENEW,
                    verbs::LANE_SETTLE,
                    verbs::FORK_TRANSITION,
                    verbs::SEAT_INFO,
                    verbs::SEAT_NOTE,
                ],
            },
        ],
    };
    // Requests only its own work/cursor powers, the exact read powers it calls (`agentdef`, `tasks`,
    // `memory.read`), and the exact unkept/free/read seat onward powers — never wildcards, `WORK`,
    // paid attempts, `memory.write`, or grant-giving powers. The loop's Code Mode calls, the
    // two note operations and its speech post still need the proved agent's own powers.
    d.grant_asked = GrantAsked {
        powers: [
            verbs::STEP,
            verbs::CURSOR_MOVE,
            verbs::NOTIFY,
            outside::AGENTDEF_GET,
            outside::AGENTDEF_SEAT_OF,
            outside::TASKS_GET,
            outside::MODEL_GENERATE_UNKEPT,
            outside::MODEL_BIND,
            outside::MODEL_ATTEMPT_FREE_UNKEPT,
            outside::BOARD_FRAME_PEEK,
            outside::RECALL_ASK,
            outside::CODEMODE_VIEW,
            outside::CODEMODE_EXECUTE,
            outside::CODEMODE_RESUME,
            outside::NOTES_CREATE,
            outside::NOTES_LIST,
            outside::TALK_TURN_POST,
            outside::TALK_READ_ROOM,
            outside::TALK_READ_TURN,
            outside::TALK_READ_SPAN,
            READ,
        ]
        .into_iter()
        .collect(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [effects::RUN_ROWS];
    let spawn = VerbDecl::write(
        verbs::SPAWN,
        form::SPAWN,
        form::SPAWNED,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &fx,
    );
    let team_validate = VerbDecl {
        answer_not_kept: true,
        ..VerbDecl::read(
            verbs::TEAM_VALIDATE,
            form::TEAM_VALIDATE,
            form::TEAM_VALIDATION_REPORT,
        )
    };
    let team_launch = VerbDecl::write(
        verbs::TEAM_LAUNCH,
        form::TEAM_LAUNCH,
        form::TEAM_LAUNCHED,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &fx,
    );
    let team_record_outcome = VerbDecl::write(
        verbs::TEAM_RECORD_OUTCOME,
        form::TEAM_RECORD_OUTCOME,
        form::TEAM_OUTCOME_RECORDED,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &fx,
    );
    let step = VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::write(
            verbs::STEP,
            form::STEP,
            form::NOTHING,
            STANDING_GRANT_WORK,
            Undo::Unstated,
            &fx,
        )
        .calling(ports::SEAT, ports::SEAT_RUN)
    };
    let wake = VerbDecl::write(
        verbs::WAKE,
        form::WAKE,
        form::WOKEN,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &fx,
    );
    let advance = VerbDecl::write(
        verbs::ADVANCE,
        form::ADVANCE,
        form::ADVANCED,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &fx,
    )
    .calling(ports::SEAT, ports::SEAT_RUN);
    let cursor_move = VerbDecl::write(
        verbs::CURSOR_MOVE,
        form::CURSOR_MOVE,
        form::CURSOR_MOVED,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &fx,
    );
    let inbox = VerbDecl::read(verbs::INBOX, form::INBOX, form::INBOX_SHOWN);
    let exhaust = VerbDecl::read(verbs::EXHAUST, form::EXHAUST, form::EXHAUST_SHOWN);
    let forks_list = VerbDecl::read(verbs::FORKS_LIST, form::FORKS_LIST, form::FORKS_LISTED);
    let of_lane = |verb, args, output| {
        VerbDecl::write(verb, args, output, REVERSIBLE_WORK, Undo::Unstated, &fx)
    };
    let lane_claim = of_lane(verbs::LANE_CLAIM, form::LANE_CLAIM, form::LANE_CLAIMED);
    let lane_renew = of_lane(verbs::LANE_RENEW, form::LANE_RENEW, form::LANE_RENEWED);
    let lane_settle = of_lane(verbs::LANE_SETTLE, form::LANE_SETTLE, form::LANE_SETTLED);
    let fork_transition = of_lane(
        verbs::FORK_TRANSITION,
        form::FORK_TRANSITION,
        form::FORK_MOVED,
    );
    let info = VerbDecl::read(verbs::SEAT_INFO, form::SEAT_INFO, form::SEAT_DESCRIBED)
        .calling(ports::SEAT, ports::SEAT_DESCRIBE);
    let note = VerbDecl::write(
        verbs::SEAT_NOTE,
        form::SEAT_NOTE,
        form::SEAT_NOTED,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &fx,
    )
    .calling(ports::SEAT, ports::SEAT_NOTE);
    let notify = VerbDecl::write(
        verbs::NOTIFY,
        form::CHECKIN_NOTICE,
        form::CHECKIN_DELIVERY,
        STANDING_GRANT_WORK,
        Undo::Unstated,
        &fx,
    )
    .filling(core_pack_api::notifier::PORT, core_pack_api::notifier::SEND);
    vec![
        spawn,
        team_validate,
        team_launch,
        team_record_outcome,
        step,
        wake,
        advance,
        cursor_move,
        inbox,
        notify,
        exhaust,
        forks_list,
        lane_claim,
        lane_renew,
        lane_settle,
        fork_transition,
        info,
        note,
    ]
}
