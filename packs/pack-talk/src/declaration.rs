//! The declaration of the pack `talk`: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::lead_defaults;
use crate::{
    PACK, board_section, effects, keys, kinds, leans_on, ports, powers, receipts, verbs, words,
};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, PlaceKind, Value, ValueType};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape, Travel};
use core_pack_api::{
    BodyForm, BoundVerbDecl, Declaration, EffectDecl, EventShape, PlaceFrom, PortDecl,
    PortOperation, Reach, RolePreset, RoomBindingDecl, ShownTo, Undo, VerbDecl, VerbMark, Version,
};

// 0.3.0: the read talk.read.asks, a person's open asks.
// 0.4.0: the kinds talk.room.index and talk.room.by_place (a room's and a thread's read cost what they return), so that a
// standing vault takes them by the Owner's accept of the changed declaration.
// 0.5.0: the verb talk.turn.job_end under a power of its own (a job's end is a named mark on its turn's row).
// 0.6.0: a carrier's three verbs, each under a power of its own: talk.wake.read, talk.wake.take (its mark the kind
// talk.wake.mark) and talk.read.place_asks.
// 0.7.0: the verb talk.turn.carry_answer under a power of its own (the Owner's answer on one ask, carried: a turn
// marked `Carried`, the carrier's own, confers no standing).
// 0.8.0: the read talk.read.last_activity, for each room a caller names the moment of the
// newest turn it is shown there.
pub const VERSION: Version = Version::new(0, 32, 0);

/// Today's values of the keys (the old constants; the design's part 5).
pub const SESSION_IDLE_AFTER_S: i64 = 1200;
pub const MESSAGE_SPLIT_AT_BYTES: i64 = 1_048_576;
pub const THREAD_FRESH_FOR_S: i64 = 604_800;
pub const REPLY_STRIPS_PAGE_MAX: i64 = 256;
pub const READ_TURN_MODELS_MAX: i64 = 256;
/// What a number key that is not set reads as: no limit.
pub const NO_LIMIT: i64 = i64::MAX;

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.kinds.push(watch_hit());
    // The place-level fence and K1 start accounting for guarded wakes, keyed by exact place.
    d.kinds.push(KindDecl::new(
        kinds::WAKE_SLOT,
        kinds::WAKE_SLOT,
        Shape::Table,
    ));
    d.kinds.push(relay_binding());
    d.kinds.push(
        KindDecl::new(kinds::RELAY_EVIDENCE, kinds::RELAY_EVIDENCE, Shape::Table)
            .goes_with(&[core_pack_api::rows::conversation::TABLE_TURN]),
    );
    d.kinds.push(
        KindDecl::new(kinds::CHOICE, kinds::CHOICE, Shape::Table)
            .goes_with(&[core_pack_api::rows::conversation::TABLE_TURN]),
    );
    d.kinds.push(
        KindDecl::new(kinds::CHOICE_WINNER, kinds::CHOICE_WINNER, Shape::Table)
            .goes_with(&[core_pack_api::rows::conversation::TABLE_TURN])
            .both_stand(),
    );
    d.kinds.push(reaction());
    d.kinds.push(turn_file());
    d.kinds.push(turn_note());
    d.kinds.push(
        KindDecl::new(kinds::TURN_VIEW, kinds::TURN_VIEW, Shape::Table).goes_with(&[kinds::TURN]),
    );
    d.kinds.push(turn_edit());
    d.kinds.push(turn_edit_purge());
    d.kinds.push(turn_facet());
    // A file part's name, media type and bytes are the kept version's own. This pack is given that row where every
    // reader of its act may read the file, and nowhere else: the artifacts pack declares who reads it.
    // Of a note it hears the row that stands while the note does, which holds no word of it: so it may be told of an
    // erase. What a note part shows is the notes pack's own answer to the reader.
    d.hears = vec![forms_artifacts::kinds::VERSION, leans_on::NOTES_WITNESS];
    d.effects = vec![EffectDecl {
        name: effects::ROWS,
        guarded: false,
    }];
    d.verbs = declared_verbs();
    d.room_bindings = vec![RoomBindingDecl {
        kind: kinds::RELAY_BINDING,
        bind_verb: verbs::RELAY_BIND,
        conversation_purpose: Name::new("talk.conversation"),
    }];
    d.bound_verbs = vec![
        BoundVerbDecl {
            verb: verbs::RELAY_READ,
            binding_kind: kinds::RELAY_BINDING,
            event: None,
        },
        BoundVerbDecl {
            verb: verbs::RELAY_SAY,
            binding_kind: kinds::RELAY_BINDING,
            event: Some(EventShape::Text),
        },
        BoundVerbDecl {
            verb: verbs::RELAY_PRESS,
            binding_kind: kinds::RELAY_BINDING,
            event: Some(EventShape::RowAndText),
        },
    ];
    d.keys = declared_keys();
    // One deadline for each open stream, armed at the begin and again at each append; it fires once, as the pack's
    // own act, on the machine that holds the stream's row (the row stays on one machine).
    d.jobs = vec![
        JobDecl::new(verbs::STREAM_END_IDLE, When::PerArming)
            .at_its_subject()
            .under_power(verbs::STREAM_END_IDLE),
    ];
    d.ports_offered = vec![
        PortDecl::new(
            ports::ROOM,
            form::ROOM_STANDING_ASK,
            form::ROOM_STANDING_ANSWER,
        )
        .with(PortOperation::new(
            ports::ROOM_STANDING,
            Reach::Inside,
            form::ROOM_STANDING_ASK,
            form::ROOM_STANDING_ANSWER,
        )),
    ];
    d.forms = crate::forms::room_form_decls();
    // Need G50 (landed): this pack is the ONE keeper of the core's four kinds of a conversation.
    d.ports_filled = vec![
        board_section::PORT,
        core_pack_api::rows::conversation::PORT_CONVERSATION_KEEPER,
        ports::ROOM,
    ];
    d.grant_asked.powers = [
        powers::SESSION_INGEST,
        verbs::STREAM_END_IDLE,
        verbs::BOARD_SECTION,
        core_pack_api::decls::grant::powers::READ,
        Name::new("gpu.result.delivery"),
        // A note part is read for the turn's reader: under their power and this one, whichever gives less.
        leans_on::NOTES_BRIEF_VIEW,
    ]
    .into_iter()
    .collect();
    d.words.receipt_words = receipts::ALL.to_vec();
    d.words.error_words = words::ALL.to_vec();
    // Every role that can be in a room posts and reads; WHERE each may is the room's roster, which is Scope's.
    d.words.role_presets = [
        roles::DEPUTY,
        roles::ADMIN,
        roles::STEWARD,
        roles::MEMBER,
        roles::DELEGATE,
        roles::GUEST,
    ]
    .into_iter()
    .map(|role| {
        let mut powers = vec![powers::POST, powers::READ];
        if role != roles::GUEST {
            powers.push(powers::SESSION_INGEST);
        }
        RolePreset { role, powers }
    })
    .collect();
    // A turn of an old room may need the room's roster, so it is tried on the Gate's own thread first.
    d.verb_marks = vec![
        (verbs::READ_ROOM, VerbMark::ReadBeside),
        (verbs::PARTS_NOTE, VerbMark::ReadBeside),
        (verbs::READ_TURN, VerbMark::ReadBesideOnTheGatesThread),
    ];
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    let one_machine = |why: &str| Travel::StaysOnOneMachine { reason: why.into() };
    // `talk.head` is one machine's own choice of the main line (CHOICE[TALK-Q1] A); `talk.line` is derived from it,
    // made again by a head move. Both are written only in the commit of a turn or of a head move. `talk.turn.tail`
    // and `talk.turn.once` hold ids and a count, no word of content, keyed under a turn's kept key: they go with
    // that turn's erase.
    // A stream's row and its saved parts are keyed under the person whose turn arrives and go with an erase of that
    // person; they are dropped in the commit that writes the turn.
    let person = [Name::new("people.person")];
    let turn = [core_pack_api::rows::conversation::TABLE_TURN];
    let stream = |kind: Name| {
        KindDecl {
            travel: one_machine(
                "a turn that arrives is held, one copy, by the machine that takes it",
            ),
            ..KindDecl::new(kind.clone(), kind, Shape::Table)
        }
        .goes_with(&person)
    };
    let mine = |kind: Name| KindDecl {
        travel: one_machine("the branch one machine reads as the main line is that machine's own"),
        ..KindDecl::new(kind.clone(), kind, Shape::Table)
    };
    let under_turn = |kind: Name| KindDecl::new(kind.clone(), kind, Shape::Table).goes_with(&turn);
    let session = [core_pack_api::rows::conversation::TABLE_SESSION];
    // The head is keyed under the conversation's kept key: it goes with the conversation's erase, as a line goes
    // with its turn's.
    let conversation = [core_pack_api::rows::conversation::TABLE_CONVERSATION];
    vec![
        stream(kinds::STREAM),
        stream(kinds::STREAM_PART),
        mine(kinds::HEAD).goes_with(&conversation),
        KindDecl {
            travel: one_machine("made again from this machine's head"),
            ..under_turn(kinds::LINE)
        },
        under_turn(kinds::TURN_TAIL),
        under_turn(kinds::TURN_ONCE),
        KindDecl::new(kinds::SESSION_CLOSED, kinds::SESSION_CLOSED, Shape::Table)
            .goes_with(&session),
        KindDecl::new(kinds::ROOM_INDEX, kinds::ROOM_INDEX, Shape::Table).goes_with(&[
            kinds::CONVERSATION,
            kinds::SESSION,
            kinds::TURN,
        ]),
        KindDecl::new(kinds::ROOM_BY_PLACE, kinds::ROOM_BY_PLACE, Shape::Table)
            .goes_with(&conversation),
        // Whoever reads at the project's place is told which thread the project came of, and nobody else.
        KindDecl::new(kinds::ROOM_ORIGIN, kinds::ROOM_ORIGIN, Shape::Table)
            .goes_with(&conversation)
            .read_by(ReaderRule::AnyoneInThePlace),
        KindDecl::new(kinds::WAKE_MARK, kinds::WAKE_MARK, Shape::Table).goes_with(&conversation),
    ]
}

/// A watch's rows (`body::watch`): a subject's last sample and each hit it made due, keyed under
/// the room's conversation key, so they go with the conversation's erase, as the wake's mark does.
fn watch_hit() -> KindDecl {
    let conversation = [core_pack_api::rows::conversation::TABLE_CONVERSATION];
    KindDecl::new(kinds::WATCH_HIT, kinds::WATCH_HIT, Shape::Table).goes_with(&conversation)
}

/// A relay binding (`body::relay`), keyed under the room's conversation so it goes with the
/// conversation's erase.
fn relay_binding() -> KindDecl {
    let conversation = [core_pack_api::rows::conversation::TABLE_CONVERSATION];
    KindDecl::new(kinds::RELAY_BINDING, kinds::RELAY_BINDING, Shape::Table).goes_with(&conversation)
}

/// One entry of a reaction (`body::reactions`): a claim about a turn or one message of it, in the core's table of
/// claims, beside no table of the pack's own. It travels, each entry under an identity of its own. The rows it is
/// about are its sources, so only their readers read it, and it goes with their erase and their delete. It takes the
/// two side rows of any claim with it. Nothing indexes it: a mark is no word to find or to recall by.
fn reaction() -> KindDecl {
    use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_CLAIM};
    KindDecl {
        erased_with: vec![KIND_LINEAGE, KIND_ARCHIVE_MARK],
        ..KindDecl::new(kinds::REACTION, TABLE_CLAIM, Shape::Claim)
    }
    .goes_with(&[kinds::TURN, kinds::MESSAGE])
}

/// One file part of a turn (`body::turn_files`), keyed under its turn: it travels with the turn and goes with its erase.
fn turn_file() -> KindDecl {
    KindDecl::new(kinds::TURN_FILE, kinds::TURN_FILE, Shape::Table).goes_with(&[kinds::TURN])
}

/// One note part of a turn (`body::turn_files`), keyed under its turn as a file part is.
fn turn_note() -> KindDecl {
    KindDecl::new(kinds::TURN_NOTE, kinds::TURN_NOTE, Shape::Table).goes_with(&[kinds::TURN])
}

/// One edit of a message (`body::edits`), keyed under its turn: it travels with the turn and goes with its erase. The
/// message is its source, so only the message's readers read the new words. Of one version that two machines each wrote
/// apart, both stand until it is settled: neither's words are dropped.
fn turn_edit() -> KindDecl {
    KindDecl::new(kinds::TURN_EDIT, kinds::TURN_EDIT, Shape::Table)
        .goes_with(&[kinds::TURN])
        .read_by(ReaderRule::ReadersOfSources)
        .both_stand()
}

/// An Owner's purge of a message's earlier words (`body::edits`). It holds a number and declares no reader: this
/// pack's body reads it for whoever reads the message, so no reader is told a version the purge dropped.
fn turn_edit_purge() -> KindDecl {
    KindDecl::new(kinds::TURN_EDIT_PURGE, kinds::TURN_EDIT_PURGE, Shape::Table)
        .goes_with(&[kinds::TURN])
}

/// Of which facets a turn is (`body::facets`), keyed by the turn's own key and gone with it. It declares no reader:
/// this pack's body gives it to whoever is shown the turn.
fn turn_facet() -> KindDecl {
    KindDecl::new(kinds::TURN_FACET, kinds::TURN_FACET, Shape::Table).goes_with(&[kinds::TURN])
}

fn declared_verbs() -> Vec<VerbDecl> {
    let write = |name: Name, input: Name, output: Name, undo: Undo, power: Name| VerbDecl {
        power,
        ..VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &[effects::ROWS])
    };
    // The room is read from the input: the act is judged at the room's place.
    let at_the_room = |verb: VerbDecl| VerbDecl {
        place: PlaceFrom::Input,
        ..verb
    };
    let read = |name: Name, input: Name, output: Name| VerbDecl {
        power: powers::READ,
        ..VerbDecl::read(name, input, output)
    };
    // NO verb declares a loss, and that is the true declaration: in the core a loss mark is a rule, not a label.
    // `SecretLeaving` is the hand-over of a kept value (held back on a copy that has not joined) and `MoneyLeaving`
    // asks a quote and a payer; a post hands over no kept value and `talk.turn.ask_again` pays nothing itself. A
    // secret pasted into a turn or a part meets the core's scan at every put of the pack's.
    // The people of the room see what these verbs write: a post, an origin link, and every verb that can hand a
    // stream's text to the room (its begin, an append that flushes, its two ends and the idle firing). The Gate
    // works the audience out itself, from the roster of the room (or private thread) whose place is the act's
    // place; people a caller's frame names are added to it and can only narrow what the act reads. The pack reads
    // no roster for it.
    let shown_to_the_room = |verb: VerbDecl| VerbDecl {
        shows_to: ShownTo::Input {
            people: true,
            contacts: true,
        },
        ..verb
    };
    vec![
        // No verb of this pack takes a post back: Memory's delete by reason is the core's verb. So no undo is stated.
        // NEED[TALK-N2]: a mark for "words shown to the people of a place".
        shown_to_the_room(at_the_room(write(
            verbs::TURN_POST,
            form::POST_ARGS,
            form::POSTED,
            Undo::Unstated,
            powers::POST,
        ))),
        // It posts a request turn and calls nobody: the author's seat hears the turn and answers in an act of its
        // own. The paid run is that act's, judged there with its own quote and hold: this verb declares no money
        // (a verb that can make money leave names a quote and a payer, and this one takes no hold).
        // NEED[TALK-N3]: a mark for "it wakes an author whose answer is a paid run".
        at_the_room(write(
            verbs::TURN_ASK_AGAIN,
            form::ASK_AGAIN_ARGS,
            form::POSTED,
            Undo::Unstated,
            powers::POST,
        )),
        // A mark on a turn or on one message of it, and the take-back of the caller's own mark: under the power to
        // post and judged at the room's place, as a post is, so whoever may post in the room may do both and no Grant
        // names a new power. Each undoes the other, and as for every write of this pack but a head move no undo is
        // stated: a call that Check-in was unsure of does not go ahead on silence.
        // They show to their caller alone, as `talk.turn.ask_again` does. An act that shows to the room reads only
        // what EVERY member may read now, so one person let in from now on would stop everybody's mark on an older
        // message, and its take-back. What is written shows to nobody it should not: the turn or the message is its
        // source, so only that row's readers read it.
        at_the_room(write(
            verbs::REACTION_PUT,
            form::REACTION_ARGS,
            form::REACTED,
            Undo::Unstated,
            powers::POST,
        )),
        at_the_room(write(
            verbs::REACTION_TAKE_BACK,
            form::REACTION_ARGS,
            form::REACTED,
            Undo::Unstated,
            powers::POST,
        )),
        // A file part taken out of a turn by whoever wrote it, or an Owner. It deletes nothing: the file is kept as it
        // was, and may be posted again. It shows to its caller alone, as a mark does.
        at_the_room(write(
            verbs::TURN_FILE_TAKE_OUT,
            form::TURN_FILE_NAMED,
            form::TURN_FILE_NAMED,
            Undo::Unstated,
            powers::POST,
        )),
        // A message's new words, and an Owner's purge of the versions before the ones that stand. Both are under the
        // power to post, so no preset is widened: whose message it is, and that a purge is an Owner's own act, is the
        // body's rule. They show to their caller alone, as a mark does: the message is the new words' source, so only
        // its readers read them.
        at_the_room(write(
            verbs::EDIT,
            form::EDIT_ARGS,
            form::EDITED,
            Undo::Unstated,
            powers::POST,
        )),
        // Nothing brings a purged version back. No undo is stated, as for a closed session: declared one-way, the call
        // of an agent with no role would be held for an ask, and no yes carries a purge that is not an Owner's own
        // act. So every such call is refused by the body, at once.
        at_the_room(write(
            verbs::EDIT_PURGE,
            form::EDIT_PURGE_ARGS,
            form::EDIT_PURGED,
            Undo::Unstated,
            powers::POST,
        )),
        // The facet a turn's author spoke as. It shows to its caller alone, as an edit does.
        at_the_room(write(
            verbs::TURN_STAMP_FACET,
            form::TURN_STAMP_FACET_ARGS,
            form::TURN_FACET,
            Undo::Unstated,
            powers::POST,
        )),
        // A job's end: a post whose turn is marked `JobEnd`, written from outside by whoever ran the job, under its
        // own power (no role preset holds it: a Grant names it, or the Owner writes it). It records an end, no more.
        // NEED[TALK-N2]: as `talk.turn.post`.
        shown_to_the_room(at_the_room(write(
            verbs::TURN_JOB_END,
            form::JOB_END_ARGS,
            form::POSTED,
            Undo::Unstated,
            powers::JOB_END,
        ))),
        // The Owner's answer CARRIED on one ask (q84, ARCH-0097): the words alone, a turn of the carrier's own marked
        // `Carried`, under a power of its own that no role preset holds. It names no grant, role, permission, consent
        // or Setting: its form holds an ask's id and words, and the ask must be a turn or request at the frame's place.
        // Judged at the frame's place, the company's ONE place its carrier's Grant names, as the carrier's take.
        write(
            verbs::TURN_CARRY_ANSWER,
            form::CARRY_ARGS,
            form::POSTED,
            Undo::Unstated,
            powers::CARRY_ANSWER,
        ),
        // NEED[TALK-N2]: as `talk.turn.post`.
        shown_to_the_room(at_the_room(write(
            verbs::STREAM_BEGIN,
            form::STREAM_BEGIN_ARGS,
            form::STREAM_SEEN,
            Undo::Unstated,
            powers::POST,
        ))),
        // NEED[TALK-N2]: as `talk.turn.post`, for each of the four below: an append that flushes and the three
        // ends post the stream's text to the room.
        shown_to_the_room(at_the_room(write(
            verbs::STREAM_APPEND,
            form::STREAM_APPEND_ARGS,
            form::STREAM_SEEN,
            Undo::Unstated,
            powers::POST,
        ))),
        shown_to_the_room(at_the_room(write(
            verbs::STREAM_FINISH,
            form::STREAM_END_ARGS,
            form::STREAM_ENDED,
            Undo::Unstated,
            powers::POST,
        ))),
        shown_to_the_room(at_the_room(write(
            verbs::STREAM_CANCEL,
            form::STREAM_END_ARGS,
            form::STREAM_ENDED,
            Undo::Unstated,
            powers::POST,
        ))),
        // The job's firing, and nothing else: a person ends a stream with `finish` or `cancel`. It is fired at its
        // subject, the stream's row, which sits at the room's place: no frame names a place for it.
        shown_to_the_room(write(
            verbs::STREAM_END_IDLE,
            form::ARMED,
            form::STREAM_ENDED,
            Undo::Unstated,
            verbs::STREAM_END_IDLE,
        )),
        // Judged at the room's place its frame names, as a post is: the head of a room and its session are the
        // room's, never a wider place's.
        at_the_room(write(
            verbs::HEAD_MOVE,
            form::HEAD_MOVE_ARGS,
            form::HEAD_MOVED,
            Undo::ByVerb {
                verb: verbs::HEAD_MOVE,
            },
            powers::READ,
        )),
        // Imports do not post. Only the seat's ingest power can create evidence;
        // pages and byte ranges both use the ordinary read power.
        at_the_room(write(
            verbs::SESSION_INGEST,
            form::INGEST_SESSION,
            form::INGESTED,
            Undo::Unstated,
            powers::SESSION_INGEST,
        )),
        at_the_room(write(
            verbs::SESSION_KEEP,
            form::KEEP_SESSION,
            form::NOTHING,
            Undo::Unstated,
            powers::SESSION_INGEST,
        )),
        read(
            verbs::READ_SESSION,
            form::READ_SESSION_ARGS,
            form::SESSION_READ,
        ),
        // The next turn opens a new session: nothing brings the closed one back.
        at_the_room(write(
            verbs::SESSION_CLOSE,
            form::SESSION_CLOSE_ARGS,
            form::SESSION_CLOSED,
            Undo::Unstated,
            powers::POST,
        )),
        shown_to_the_room(at_the_room(write(
            verbs::ROOM_LINK_ORIGIN,
            form::LINK_ORIGIN_ARGS,
            form::LINKED,
            Undo::Unstated,
            powers::POST,
        ))),
        // The room's headers and the single turn read both resolve visible answer links.
        read(verbs::READ_ROOM, form::READ_ROOM_ARGS, form::ROOM_PAGE),
        read(
            verbs::READ_THREAD,
            form::READ_THREAD_ARGS,
            form::THREAD_PAGE,
        ),
        read(
            verbs::READ_THREADS,
            form::READ_THREADS_ARGS,
            form::THREADS_READ,
        ),
        read(
            verbs::READ_REPLIES,
            form::READ_REPLIES_ARGS,
            form::REPLIES_PAGE,
        ),
        read(verbs::READ_TURN, form::READ_TURN_ARGS, form::TURN_READ),
        read(
            verbs::EDIT_HISTORY,
            form::EDIT_HISTORY_ARGS,
            form::EDIT_HISTORY_SEEN,
        ),
        read(verbs::READ_SPAN, form::READ_SPAN_ARGS, form::SPAN_READ),
        read(
            verbs::READ_TURN_FACETS,
            form::TURN_FACETS_ARGS,
            form::TURN_FACETS,
        ),
        read(
            verbs::READ_TURN_FILE,
            form::READ_TURN_FILE_ARGS,
            form::TURN_FILE_READ,
        ),
        read(verbs::PARTS_NOTE, form::NOTHING, form::PARTS_NOTE_SUPPORTED),
        read(
            verbs::READ_TURN_MODELS,
            form::READ_TURN_MODELS_ARGS,
            form::TURN_MODELS,
        ),
        // Read at the frame's place across every room the reader is shown there: the view gives only those turns.
        read(verbs::READ_ASKS, form::NOTHING, form::OPEN_ASKS),
        // Read at the call's place for each room its input names, as `talk.read.asks` is:
        // the view gives only the turns the caller is shown there, so a room it is shown no
        // turn of reads none.
        read(
            verbs::READ_LAST_ACTIVITY,
            form::READ_LAST_ACTIVITY_ARGS,
            form::LAST_ACTIVITIES,
        ),
        // A carrier's three (row m3-carrier-reads-are-verbs-of-their-own): what is due and the open asks and requests
        // at the frame's ONE place, read inside the vault, so a carrier's Grant holds these powers and no read of a
        // room's page or a note's text. Each under a power of its own that no role preset holds. A take writes its
        // mark, a row of its own kind, and nothing else.
        VerbDecl {
            power: powers::WAKE_READ,
            ..VerbDecl::read(verbs::WAKE_READ, form::WAKE_ARGS, form::WAKE_LINE)
        },
        write(
            verbs::WAKE_TAKE,
            form::WAKE_ARGS,
            form::WAKE_LINE,
            Undo::Unstated,
            powers::WAKE_TAKE,
        ),
        VerbDecl {
            power: powers::PLACE_ASKS,
            ..VerbDecl::read(
                verbs::READ_PLACE_ASKS,
                form::PLACE_ASKS_ARGS,
                form::PLACE_ASKS,
            )
        },
        // A watch rule's reader samples its stored read at the place its frame names, which must be
        // the rule's exact place, under a power of its own that no role preset holds. It writes the
        // watch's rows and nothing else: no turn, and no clock of its own.
        at_the_room(write(
            verbs::WATCH_SAMPLE,
            form::SAMPLE,
            form::SAMPLED,
            Undo::Unstated,
            powers::WATCH_SAMPLE,
        )),
        at_the_room(write(
            verbs::RELAY_BIND,
            form::RELAY_BIND_ARGS,
            form::RELAY_BOUND,
            Undo::Unstated,
            powers::RELAY_BIND,
        )),
        shown_to_the_room(at_the_room(write(
            verbs::RELAY_SAY,
            form::RELAY_SAY_ARGS,
            form::RELAY_TURN,
            Undo::Unstated,
            powers::RELAY_SAY,
        ))),
        shown_to_the_room(at_the_room(write(
            verbs::TURN_CHOICE,
            form::CHOICE_ARGS,
            form::POSTED,
            Undo::Unstated,
            powers::POST,
        ))),
        shown_to_the_room(at_the_room(write(
            verbs::RELAY_PRESS,
            form::RELAY_PRESS_ARGS,
            form::RELAY_TURN,
            Undo::Unstated,
            powers::RELAY_PRESS,
        ))),
        VerbDecl {
            power: powers::RELAY_READ,
            ..VerbDecl::read(
                verbs::RELAY_READ,
                form::RELAY_READ_ARGS,
                form::RELAY_MAIL_PAGE,
            )
        },
        VerbDecl::read(
            verbs::BOARD_SECTION,
            form::SECTION_REQUEST,
            form::SECTION_ANSWER,
        )
        .filling(board_section::PORT, board_section::FILL),
        // Declared under `talk.board_section` (which the pack's Grant already holds on every standing vault).
        VerbDecl {
            power: verbs::BOARD_SECTION,
            ..VerbDecl::read(
                verbs::ROOM_STANDING,
                form::ROOM_STANDING_ASK,
                form::ROOM_STANDING_ANSWER,
            )
            .filling(ports::ROOM, ports::ROOM_STANDING)
        },
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let int = |name: Name, value: i64| {
        KeyDecl::new(
            name,
            Value::Int(value),
            Value::Int(value),
            CompareRule::NotComparable,
        )
    };
    vec![
        int(keys::SESSION_IDLE_AFTER, SESSION_IDLE_AFTER_S)
            .at(&[PlaceKind::Vault, PlaceKind::Project]),
        // No `talk.stream.default`: no verb takes a choice of whole or parts (a caller asks for parts by calling
        // `talk.stream.begin`), so a key would decide nothing (the second reading of talk-6, LOW declaration.rs:135).
        // Not set: an idle stream is not ended. The strictest is one second, never 0: that would end every stream.
        KeyDecl::new(
            keys::STREAM_IDLE_AFTER,
            Value::Absent,
            Value::Int(1),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
        .at(&[PlaceKind::Vault, PlaceKind::Person]),
        int(keys::MESSAGE_SPLIT_AT, MESSAGE_SPLIT_AT_BYTES).at(&[PlaceKind::Vault]),
        int(keys::THREAD_FRESH_FOR, THREAD_FRESH_FOR_S).at(&[PlaceKind::Vault, PlaceKind::Project]),
        // The settle debounce of a room's wake; read at most `WAKE_DEBOUNCE_MAX_MS`.
        int(
            keys::WAKE_DEBOUNCE_MS,
            crate::WAKE_DEBOUNCE_DEFAULT_MS as i64,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person]),
        // Today's `conversation_dag.reply_strips.max_page`: smaller is stricter, and a stored 0 reads as 1.
        KeyDecl::new(
            keys::REPLY_STRIPS_PAGE_MAX,
            Value::Int(REPLY_STRIPS_PAGE_MAX),
            Value::Int(1),
            CompareRule::SmallerIsStricter,
        )
        .at(&[PlaceKind::Vault]),
        int(keys::READ_TURN_MODELS_MAX, READ_TURN_MODELS_MAX).at(&[PlaceKind::Vault]),
        // The ceilings on a count or a size a caller chooses: none is set, and a refusal or a cut names its key. What a
        // turn may hold is a place's to bound too.
        ceiling(keys::TURN_ADDRESSED_MAX),
        ceiling(keys::TURN_PARTS_MAX).at(&[PlaceKind::Vault, PlaceKind::Project]),
        ceiling(keys::TURN_FILE_BYTES_MAX).at(&[PlaceKind::Vault, PlaceKind::Project]),
        KeyDecl::new(
            keys::CHOICE_OPTIONS_MAX,
            Value::Int(16),
            Value::Int(1),
            CompareRule::SmallerIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project]),
        KeyDecl::new(
            keys::CHOICE_TEXT_BYTES_MAX,
            Value::Int(4096),
            Value::Int(1),
            CompareRule::SmallerIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project]),
        ceiling(keys::STREAM_PARTS_MAX),
        ceiling(keys::READ_ROOM_PAGE_MAX),
        KeyDecl::new(
            keys::WAKE_CLOCK,
            Value::Map(Default::default()),
            Value::Map(Default::default()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
        KeyDecl::new(
            keys::LEAD_DEFAULTS,
            lead_defaults::default_value(),
            Value::Map(Default::default()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
        KeyDecl::new(
            keys::LEAD_PLACES,
            Value::Map(Default::default()),
            Value::Map(Default::default()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
        KeyDecl::new(
            keys::CARRY,
            Value::Map(Default::default()),
            Value::Map(Default::default()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
        // The Owner's watch rules, a map each (`body::watch`): none by default or when unreadable.
        KeyDecl::new(
            keys::WATCH_RULES,
            Value::List(Vec::new()),
            Value::List(Vec::new()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
        // Risky, Owner-signed placement binding of an exact place for guarded wakes (`body::placed_wake`).
        KeyDecl::new(
            keys::WAKE_PLACEMENT,
            Value::Map(Default::default()),
            Value::Map(Default::default()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
    ]
}

/// Not set by default: the caller's count stands. A smaller value is stricter.
fn ceiling(name: Name) -> KeyDecl {
    KeyDecl::new(
        name,
        Value::Absent,
        Value::Int(1),
        CompareRule::SmallerIsStricter,
    )
    .absent(AbsentEnd::Loosest, ValueType::Int)
    .at(&[PlaceKind::Vault])
}

/// The number an Int key of `keys` reads at: the value in force when it is an Int of 0 or more (every Int key of
/// this pack is a count or a duration), else the key's declared default, [`NO_LIMIT`] for a key that is not set.
/// Never 0 for a value that does not read: a deadline read as 0 would end its stream at the next tick.
pub fn int_in_force(keys: &[KeyDecl], in_force: Option<&Value>, key: &Name) -> Option<i64> {
    let declared = keys
        .iter()
        .find(|decl| decl.name == *key)
        .map(|decl| &decl.default);
    match (in_force, declared) {
        (Some(Value::Int(n)), Some(Value::Int(_) | Value::Absent)) if *n >= 0 => Some(*n),
        (_, Some(Value::Int(default))) => Some(*default),
        (_, Some(Value::Absent)) => Some(NO_LIMIT),
        _ => None,
    }
}

/// A ceiling's value as a count, never below 1: a stored 0 and a stored negative number both read as 1, the
/// strictest value of a `SmallerIsStricter` key (a negative number is below every count, so it is no way to the
/// loosest value). A value that is no Int reads as the key's declared default, `usize::MAX` for one not set.
pub fn ceiling_in_force(keys: &[KeyDecl], in_force: Option<&Value>, key: &Name) -> Option<usize> {
    let number = match in_force {
        Some(Value::Int(n)) => int_in_force(keys, None, key).map(|_| *n),
        _ => int_in_force(keys, None, key),
    };
    number.map(|n| match n {
        NO_LIMIT => usize::MAX,
        n => usize::try_from(n.max(1)).unwrap_or(usize::MAX),
    })
}
