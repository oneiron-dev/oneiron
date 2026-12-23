//! The declaration of the pack `git`: everything the core carries it by. Data only.

use crate::forms::names as forms;
use crate::{EFFECT_ROWS, PACK, kinds, leaned, request, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::checkin::effects::PROTECTED_REF_MOVE_OR_DELETE;
use core_pack_api::decls::grant::roles::ADMIN;
use core_pack_api::decls::secret::{RequestClass, RequestShape};
use core_pack_api::decls::setting::Loss;
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{
    ActPowerDecl, BodyForm, Callers, Declaration, EffectDecl, PlaceFrom, RolePreset, Undo,
    VerbDecl, Version, Words, act_power_name,
};

/// 0.2.0: `git.worktree`, `git.worktree.read` and the core's `git.worktree.outcome` (row m3-git-bridge-core-needs).
pub const VERSION: Version = Version::new(0, 5, 0);

fn form(last: &str) -> Name {
    Name::parse(&format!("git.verb_form.{last}")).expect("a form's name")
}

pub fn declared_verbs() -> Vec<VerbDecl> {
    let at_input = |verb: VerbDecl| VerbDecl {
        place: PlaceFrom::Input,
        ..verb
    };
    vec![
        at_input(VerbDecl::read(
            verbs::REFS,
            form("refs_args"),
            form("refs_seen"),
        )),
        // CHOICE[GIT-1]: the ref moves land in one commit. The brief's undo `queue.withdraw` holds once a push is a
        // change in the queue (G3: its pack). A plain ref move names no verb that takes it back: Unstated.
        at_input(VerbDecl::write(
            verbs::PUSH,
            form("push_args"),
            form("pushed"),
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[EFFECT_ROWS],
        )),
        // CHOICE[GIT-10]: a rewrite or a delete has a verb of its own that names the core's guarded effect on a
        // protected ref, so it asks at EVERY call, for any ref: stricter than the brief (only a protected ref
        // asks), never looser, until GITB-N1 lets one call reach the effect for one ref.
        at_input(VerbDecl {
            losses: vec![Loss::DataWithNoCopy],
            ..VerbDecl::write(
                verbs::PUSH_FORCE,
                form("push_args"),
                form("pushed"),
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[EFFECT_ROWS, PROTECTED_REF_MOVE_OR_DELETE],
            )
        }),
        // CHOICE[GIT-8]: the brief's undo is the same verb naming the machine before, but that move is a number one
        // above, not the number before: a push that expected the old number stays refused. Unstated until a call
        // can restore the machine and the number before.
        at_input(VerbDecl::write(
            verbs::ORIGIN_MOVE,
            form("origin_move_args"),
            form("origin_moved"),
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[EFFECT_ROWS],
        )),
        // CHOICE[GIT-4]: the store of large files is the Store's; the row binds its bytes. No verb takes a file back.
        at_input(VerbDecl::write(
            verbs::LFS_PUT,
            form("lfs_put_args"),
            form("lfs_put"),
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[EFFECT_ROWS],
        )),
        at_input(VerbDecl::read(
            verbs::LFS_GET,
            form("lfs_get_args"),
            form("lfs_bytes"),
        )),
        at_input(VerbDecl::read(
            verbs::LFS_VERIFY,
            form("lfs_verify_args"),
            form("lfs_verified"),
        )),
        // A worktree through the bridge (M3 piece 3): stock git makes it on the machine, through the host's process
        // port, at the host's next turn; what became of it reaches the core-only outcome. The worktree is the caller's
        // to work in and to drop: no verb takes it back.
        worktree(),
        VerbDecl::read(
            verbs::WORKTREE_READ,
            forms::WORKTREE_FOLDER,
            forms::WORKTREE_SEEN,
        ),
        VerbDecl {
            callers: Callers::CoreOnly,
            ..VerbDecl::write(
                verbs::WORKTREE_OUTCOME,
                forms::OUTCOME,
                forms::NOTHING,
                REVERSIBLE_WORK,
                Undo::OneWay,
                &[EFFECT_ROWS],
            )
        },
    ]
}

fn worktree() -> VerbDecl {
    let mut verb = VerbDecl::write(
        verbs::WORKTREE,
        forms::WORKTREE_ARGS,
        forms::WORKTREE_SEEN,
        REVERSIBLE_WORK,
        Undo::OneWay,
        &[EFFECT_ROWS],
    )
    .calling(leaned::PROCESS_PORT, leaned::PROCESS_RUN);
    verb.on_outcome = Some(verbs::WORKTREE_OUTCOME);
    verb
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    // CHOICE[GIT-2]: the brief's body is an organ that wraps stock git; no host starts one (NEEDS[NEW]). This
    // build's verbs run no process: a compiled body.
    d.body = BodyForm::Compiled;
    // Each row is written FROM its repository's row: a reader not shown the repository is shown none of them, and
    // the repository's erase takes them.
    let from_its_repository = |kind: Name| {
        KindDecl::new(kind.clone(), kind, Shape::Table).read_by(ReaderRule::ReadersOfSources)
    };
    d.kinds = vec![
        from_its_repository(kinds::ORIGIN).both_stand(),
        from_its_repository(kinds::REF),
        from_its_repository(kinds::KEEP),
        from_its_repository(kinds::LFS),
    ];
    // A worktree is kept at the place of the act that asked for it.
    d.kinds.extend(
        [kinds::WORKTREE, kinds::WORKTREE_SENT]
            .into_iter()
            .map(|kind| KindDecl::new(kind.clone(), kind, Shape::Table)),
    );
    d.effects = vec![EffectDecl {
        name: EFFECT_ROWS,
        guarded: false,
    }];
    d.verbs = declared_verbs();
    d.act_powers = vec![ActPowerDecl::open(verbs::ORIGIN_MOVE)];
    d.grant_asked.powers.insert(verbs::WORKTREE_OUTCOME);
    d.requests.shapes = vec![RequestShape {
        host: request::HOST.into(),
        method: request::METHOD.into(),
        path: request::PATH.into(),
        class: RequestClass::Send,
    }];
    d.words = Words {
        purposes: vec![
            Name::new(crate::body::REF_KEY.as_str()),
            Name::new(crate::body::KEEP_KEY.as_str()),
            Name::new(crate::body::LFS_KEY.as_str()),
        ],
        receipt_words: words::RECEIPTS.to_vec(),
        error_words: words::ERRORS.to_vec(),
        role_presets: vec![RolePreset {
            role: ADMIN,
            powers: vec![
                act_power_name(verbs::ORIGIN_MOVE.as_str()).expect("git.power.origin.move"),
            ],
        }],
    };
    d
}
