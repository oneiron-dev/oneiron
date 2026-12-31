//! A message given new words (`talk.edit`), the versions its words have had (`talk.edit.history`) and an Owner's purge
//! of the earlier ones (`talk.edit.purge`), through the real Gate: what each reader is given, and who is refused.
use crate::laboratory::*;
use core_gate::core_body::part_a::scope::History;
use core_gate::words::STALE;
use core_pack_api::ActInput;
use core_pack_api::decls::grant::powers::READ;
use pack_talk::forms::*;
use pack_talk::kept_forms::turn_row_key;
use pack_talk::{kinds, powers, verbs, words};
use proofs_host::calling_pack::{self, Called};
use proofs_host::refused;
use serde_json::json;

/// New words for the first message of `of`.
fn new_words(of: Id, text: &str) -> EditArgs {
    EditArgs {
        turn: of,
        message_index: None,
        text: text.into(),
    }
}

/// `who` gives the first message of `of` new words, a second after what was done last: the version a history tells.
fn edited(lab: &mut Lab, who: Who, of: Id, text: &str) -> EditVersionSeen {
    lab.vault.machine.later(1_000);
    let answer = lab.call(who, verbs::EDIT, &new_words(of, text));
    let (output, receipt) = done(answer, &verbs::EDIT);
    let edited: Edited = decode(&output);
    assert_eq!((edited.turn, edited.message_index), (of, 0));
    assert_eq!(edited.edited_at, receipt.at);
    EditVersionSeen {
        version: edited.version,
        text: text.into(),
        editor: receipt.actor.id,
        edited_at: edited.edited_at,
    }
}

/// The version a history tells of the words `of` was posted with, its row read by `who`.
fn posted(lab: &mut Lab, who: Who, of: Id, text: &str) -> EditVersionSeen {
    let row = lab.read_turn(who, of).turn.expect("a turn is shown").row;
    EditVersionSeen {
        version: 0,
        text: text.into(),
        editor: row.author,
        edited_at: row.at,
    }
}

fn history(lab: &mut Lab, who: Who, of: Id) -> EditHistorySeen {
    let args = EditHistoryArgs {
        turn: of,
        message_index: None,
    };
    lab.done(who, verbs::EDIT_HISTORY, &args)
}

/// The history of the first message of `of` that tells these versions.
fn told(of: Id, history_purged: bool, versions: &[&EditVersionSeen]) -> EditHistorySeen {
    let stands = versions.last().expect("a version stands");
    EditHistorySeen {
        turn: of,
        message_index: 0,
        current_text: stands.text.clone(),
        history_purged,
        versions: versions.iter().copied().cloned().collect(),
    }
}

/// The words of `of` as `who` reads them: the turn by itself and on its room's page, which give the same.
fn read(lab: &mut Lab, who: Who, of: Id) -> Vec<String> {
    let alone = lab.read_turn(who, of).turn.expect("a turn is shown");
    let page = lab.page(who);
    let on_the_page = page.turns.iter().find(|turn| turn.turn == of);
    assert_eq!(on_the_page, Some(&alone));
    in_turns(&[alone])
}

fn in_turns(turns: &[TurnSeen]) -> Vec<String> {
    let messages = turns.iter().flat_map(|turn| &turn.messages);
    messages.filter_map(|m| m.text.clone()).collect()
}

#[test]
fn talk_edit_b15_author_and_owner_edit_with_versioned_history_and_read_overlay() {
    let mut lab = Lab::open();
    let [a, b] = ["a", "b"].map(|label| lab.person(label));
    let (by_a, by_b) = (Some(a.key), Some(b.key));
    let anchor = lab.post(None, lab.to(&[]), "anchor").turn;
    let reply = TurnPlacing {
        thread: Some(anchor),
        ..lab.to(&[])
    };
    let of = lab.post(by_a, reply, "first words").turn;
    let stored = |lab: &mut Lab| [kinds::TURN, kinds::MESSAGE].map(|table| lab.rows(&table));
    let as_posted = stored(&mut lab);
    let v0 = posted(&mut lab, by_a, of, "first words");
    assert_eq!(history(&mut lab, by_a, of), told(of, false, &[&v0]));

    let v1 = edited(&mut lab, by_a, of, "second words");
    let v2 = edited(&mut lab, by_a, of, "third words");
    let v3 = edited(&mut lab, None, of, "the owner's words");
    let versions = [&v0, &v1, &v2, &v3];
    assert_eq!(versions.map(|one| one.version), [0, 1, 2, 3]);
    let (author, owner) = (a.person.0, lab.owner);
    let editors = [author, author, author, owner];
    assert_eq!(versions.map(|one| one.editor), editors);
    let in_order = |two: &[&EditVersionSeen]| two[0].edited_at < two[1].edited_at;
    assert!(versions.windows(2).all(in_order));

    let anothers = new_words(of, "not b's to change");
    let word = lab.refused(by_b, verbs::EDIT, &anothers);
    assert_eq!(word, words::EDIT_REFUSED);
    for who in [None, by_a, by_b] {
        assert_eq!(read(&mut lab, who, of), ["the owner's words"]);
        assert_eq!(history(&mut lab, who, of), told(of, false, &versions));
    }
    let room = lab.room.id;
    let thread = ReadThreadArgs {
        room,
        thread: anchor,
        after: None,
        rows: None,
    };
    let page: ThreadPage = lab.done(by_b, verbs::READ_THREAD, &thread);
    assert_eq!(in_turns(&page.turns), ["the owner's words"]);
    let span = ReadSpanArgs {
        room,
        after: anchor,
        through: of,
        session: None,
        include_forks: false,
    };
    let span: SpanRead = lab.done(by_b, verbs::READ_SPAN, &span);
    assert_eq!(in_turns(&span.turns), ["the owner's words"]);
    let unchanged = stored(&mut lab) == as_posted;
    assert!(unchanged, "no edit writes a posted row again");
}

#[test]
fn talk_edit_b15_only_a_complete_turn_can_be_edited_even_if_completed_later() {
    let mut lab = Lab::open();
    let a = Some(lab.person("a").key);
    let first = half(lab.to(&[]), "first");
    let of = lab.post_with(a, verbs::TURN_POST, &first).turn;
    let edit = new_words(of, "changed");
    for who in [a, None] {
        assert_eq!(lab.refused(who, verbs::EDIT, &edit), words::EDIT_REFUSED);
    }
    let more = TurnPlacing {
        continues: Some(of),
        ..lab.to(&[])
    };
    lab.post(a, more, "last");
    assert_eq!(edited(&mut lab, a, of, "changed").version, 1);
    assert_eq!(read(&mut lab, a, of), ["changed", "last"]);
}

#[test]
fn talk_edit_b15_new_words_must_be_nonblank_and_fit_one_message() {
    let mut lab = Lab::open();
    lab.set(pack_talk::keys::MESSAGE_SPLIT_AT, json!(4));
    let of = lab.post(None, lab.to(&[]), "old").turn;
    for text in ["", " \t\n", "éé!"] {
        let refused = lab.refused(None, verbs::EDIT, &new_words(of, text));
        assert_eq!(refused, words::EDIT_REFUSED);
    }
    assert_eq!(edited(&mut lab, None, of, "éé").version, 1);
    assert_eq!(read(&mut lab, None, of), ["éé"]);
}

/// The purge is kept in the vault itself, not in the reading alone: no row of a dropped draft is left. It may be asked
/// again, and an erase of the turn takes its edits and its purge.
#[test]
fn talk_edit_b15_owner_purge_drops_prior_history_keeps_current_and_blocks_non_owner() {
    let mut lab = Lab::open();
    let a = Some(lab.person("a").key);
    let of = lab.post(a, lab.to(&[]), "first words").turn;
    edited(&mut lab, a, of, "second words");
    edited(&mut lab, a, of, "third words");
    let v3 = edited(&mut lab, None, of, "the owner's words");
    let messages = lab.rows(&kinds::MESSAGE);
    let purge = EditPurgeArgs {
        turn: of,
        message_index: None,
    };

    let word = lab.refused(a, verbs::EDIT_PURGE, &purge);
    assert_eq!(word, words::EDIT_REFUSED);
    let whole = history(&mut lab, a, of);
    assert_eq!((whole.versions.len(), whole.history_purged), (4, false));

    let kept = EditPurged {
        turn: of,
        message_index: 0,
        version: 3,
    };
    for _ in 0..2 {
        let purged: EditPurged = lab.done(None, verbs::EDIT_PURGE, &purge);
        assert_eq!(purged, kept);
        for who in [None, a] {
            assert_eq!(read(&mut lab, who, of), ["the owner's words"]);
            assert_eq!(history(&mut lab, who, of), told(of, true, &[&v3]));
        }
    }
    assert_eq!(lab.rows(&kinds::TURN_EDIT).len(), 1, "the drafts are gone");
    let unchanged = lab.rows(&kinds::MESSAGE) == messages;
    assert!(unchanged, "a purge leaves the posted row as it was");

    let v4 = edited(&mut lab, a, of, "words after the purge");
    assert_eq!(v4.version, 4);
    assert_eq!(read(&mut lab, a, of), ["words after the purge"]);
    assert_eq!(history(&mut lab, a, of), told(of, true, &[&v3, &v4]));

    let (turn, place) = (turn_row_key(lab.room.id, of), lab.room.place);
    lab.vault.erase(&turn, place);
    for table in [kinds::TURN_EDIT, kinds::TURN_EDIT_PURGE] {
        assert!(lab.rows(&table).is_empty(), "{table}");
    }
}

/// One who is in the room and not in its private thread is told, at either place, what one who names a turn that never
/// was is told.
#[test]
fn talk_edit_b15_private_thread_edit_history_never_leaks_outside_thread() {
    let mut lab = Lab::open();
    let home = lab.room.place;
    let trunk = lab.make_room(inside(home, "trunk"));
    lab.enter(trunk);
    let [member, outsider] = ["member", "outsider"].map(|label| {
        let person = lab.vault.let_in(label, Some(home));
        lab.join(person);
        person
    });
    let (member_key, outsider) = (Some(member.key), Some(outsider.key));
    let anchor = lab.post(None, lab.to(&[]), "trunk").turn;
    let thread = Room {
        id: trunk.id,
        place: inside(home, "private"),
    };
    lab.private_thread(thread.place, member);
    lab.enter(thread);
    let reply = TurnPlacing {
        thread: Some(anchor),
        ..placing(trunk.id, Some(anchor))
    };
    let of = lab.post(member_key, reply, "a private word").turn;
    let v0 = posted(&mut lab, member_key, of, "a private word");
    let v1 = edited(&mut lab, member_key, of, "a private correction");
    let ask = ReadThreadArgs {
        room: trunk.id,
        thread: anchor,
        after: None,
        rows: None,
    };
    let page: ThreadPage = lab.done(member_key, verbs::READ_THREAD, &ask);
    assert_eq!(in_turns(&page.turns), ["a private correction"]);
    let inside_it = told(of, false, &[&v0, &v1]);
    assert_eq!(history(&mut lab, member_key, of), inside_it);

    // One text and one word for the turn that is hidden and for one that never was, at either place; the history's word
    // is the one `talk.read.turn` refuses with.
    let turns = [of, id("a turn that never was")];
    let edits = turns.map(|turn| raw(&new_words(turn, "an outsider's words")));
    let histories = turns.map(|turn| {
        raw(&EditHistoryArgs {
            turn,
            message_index: None,
        })
    });
    let asks = [
        (verbs::EDIT, words::EDIT_REFUSED, edits),
        (verbs::EDIT_HISTORY, words::NOT_IN_ROOM, histories),
    ];
    for place in [thread.place, trunk.place] {
        for (verb, word, args) in asks.clone() {
            let [hidden, unknown] =
                args.map(|args| refused(lab.call_raw(place, outsider, verb.clone(), args)));
            assert_eq!((&hidden.word, &hidden), (&word, &unknown), "{verb}");
        }
    }
    let read = ReadTurnArgs {
        room: trunk.id,
        turn: of,
    };
    let word = lab.refused(outsider, verbs::READ_TURN, &read);
    assert_eq!(word, words::NOT_IN_ROOM);
    assert_eq!(history(&mut lab, member_key, of), inside_it);
}

/// Two acts that read one state never both land: an edit read before another's is refused and overwrites nothing, and a
/// purge read before an edit drops nothing.
#[test]
fn talk_edit_b15_two_edits_of_one_reading_never_overwrite_each_other() {
    let mut lab = Lab::open();
    let a = Some(lab.person("a").key);
    let of = lab.post(a, lab.to(&[]), "first words").turn;
    let v0 = posted(&mut lab, a, of, "first words");
    let late = new_words(of, "words of a late edit");
    let kept = lab.steps.keep_aside(verbs::EDIT);
    assert_eq!(lab.refused(a, verbs::EDIT, &late), KEPT_ASIDE);
    let v1 = edited(&mut lab, None, of, "the owner's words");
    kept.commit();
    assert_eq!(lab.refused(a, verbs::EDIT, &late), STALE);

    let purge = EditPurgeArgs {
        turn: of,
        message_index: None,
    };
    let kept = lab.steps.keep_aside(verbs::EDIT_PURGE);
    let word = lab.refused(None, verbs::EDIT_PURGE, &purge);
    assert_eq!(word, KEPT_ASIDE);
    let v2 = edited(&mut lab, a, of, "the author's words");
    kept.commit();
    assert_eq!(lab.refused(None, verbs::EDIT_PURGE, &purge), STALE);
    let every_version = told(of, false, &[&v0, &v1, &v2]);
    assert_eq!(history(&mut lab, a, of), every_version);
}

/// An erase of one version closes its number for good: the words before it stand again, and the next edit goes past it,
/// its author's or the Owner's.
#[test]
fn talk_edit_b15_the_next_edit_goes_past_an_erased_version() {
    let mut lab = Lab::open();
    let a = Some(lab.person("a").key);
    for who in [a, None] {
        let of = lab.post(a, lab.to(&[]), "first words").turn;
        let v0 = posted(&mut lab, a, of, "first words");
        edited(&mut lab, who, of, "words to forget");
        let of_the_turn = turn_row_key(lab.room.id, of).key;
        let mut kept = lab.rows(&kinds::TURN_EDIT).into_keys();
        let key = kept.find(|key| key.key.starts_with(&of_the_turn));
        let place = lab.room.place;
        lab.vault.erase(&key.expect("the edit is kept"), place);
        assert_eq!(read(&mut lab, a, of), ["first words"]);
        let v2 = edited(&mut lab, who, of, "second words");
        assert_eq!(v2.version, 2);
        assert_eq!(read(&mut lab, a, of), ["second words"]);
        assert_eq!(history(&mut lab, a, of), told(of, false, &[&v0, &v2]));
    }
}

/// The second message of a turn is edited and the first stays as it was; a reply in the turn's thread is edited too. A
/// quote keeps the words it was made of. The same in a room with its index and without it.
#[test]
fn talk_edit_b15_every_read_gives_the_newest_words_of_the_message_edited() {
    for indexed in [true, false] {
        let mut lab = Lab::open();
        let room = lab.room.id;
        let part = |text: &str| PartArgs {
            text: text.into(),
            quote: None,
        };
        pack_talk::writes_room_index(indexed);
        let root = lab.post(None, lab.to(&[]), "root").turn;
        lab.vault.machine.later(1_000);
        let two = PostArgs {
            parts: vec![part("first part"), part("second part")],
            ..turn(lab.to(&[]), "")
        };
        let two = lab.post_with(None, verbs::TURN_POST, &two);
        lab.vault.machine.later(1_000);
        let in_its_thread = TurnPlacing {
            thread: Some(two.turn),
            ..placing(room, Some(two.turn))
        };
        let mut reply = turn(in_its_thread, "reply");
        reply.parts[0].quote = Some(QuoteArgs {
            message: two.messages[1],
            start: 0,
            end: 6,
        });
        let reply = lab.post_with(None, verbs::TURN_POST, &reply).turn;
        pack_talk::writes_room_index(true);

        let of_two = |message_index, text: &str| EditArgs {
            message_index: Some(message_index),
            ..new_words(two.turn, text)
        };
        let _: Edited = lab.done(None, verbs::EDIT, &of_two(1, "new second part"));
        let _: Edited = lab.done(None, verbs::EDIT, &new_words(reply, "new reply"));

        let newest = ["first part", "new second part"];
        assert_eq!(read(&mut lab, None, two.turn), newest);
        let on_the_page = ["root", "first part", "new second part", "new reply"];
        assert_eq!(texts(&lab.page(None)), on_the_page);
        let span = ReadSpanArgs {
            room,
            after: root,
            through: two.turn,
            session: None,
            include_forks: false,
        };
        let span: SpanRead = lab.done(None, verbs::READ_SPAN, &span);
        assert_eq!(in_turns(&span.turns), newest);
        let thread = ReadThreadArgs {
            room,
            thread: two.turn,
            after: None,
            rows: None,
        };
        let thread: ThreadPage = lab.done(None, verbs::READ_THREAD, &thread);
        assert_eq!(in_turns(&thread.turns), ["new reply"]);
        let mut replies = |turn: Id| -> RepliesPage {
            let ask = ReadRepliesArgs {
                room,
                turn,
                after: None,
                rows: None,
            };
            lab.done(None, verbs::READ_REPLIES, &ask)
        };
        assert_eq!(in_turns(&replies(root).replies), newest);
        let page = replies(two.turn);
        assert_eq!(in_turns(&page.replies), ["new reply"]);
        let quoted = page.strips.iter().map(|strip| strip.text.as_deref());
        assert_eq!(quoted.collect::<Vec<_>>(), [Some("second")]);

        let mut versions = |index| -> Vec<u32> {
            let args = EditHistoryArgs {
                turn: two.turn,
                message_index: Some(index),
            };
            let seen: EditHistorySeen = lab.done(None, verbs::EDIT_HISTORY, &args);
            seen.versions.iter().map(|one| one.version).collect()
        };
        assert_eq!((versions(0), versions(1)), (vec![0], vec![0, 1]));
        let word = lab.refused(None, verbs::EDIT, &of_two(2, "no such part"));
        assert_eq!(word, words::EDIT_REFUSED);
    }
}

/// The Owner's act started the call and another pack chose what it calls: it edits as the Owner may, and purges
/// nothing.
#[test]
fn talk_edit_b15_a_packs_call_inside_the_owners_act_purges_nothing() {
    let powers = [verbs::EDIT, verbs::EDIT_PURGE, powers::POST, READ];
    let (caller, its_body) = calling_pack::calling_any(powers);
    let more = Build::default().with_pack(caller, its_body);
    let mut lab = Lab::with(pack_talk::declaration(), more);
    let of = lab.post(None, lab.to(&[]), "first words").turn;
    let place = lab.room.place;
    let mut through_the_pack = |verb: Name, args: Vec<u8>| -> Called {
        let frame = ActInput {
            place: Some(place),
            args,
            ..ActInput::default()
        };
        let asked = calling_pack::args_for(&verb, &frame);
        let answer = lab.call_raw(place, None, calling_pack::CALL, asked);
        decode(&done(answer, &calling_pack::CALL).0)
    };
    let edit = raw(&new_words(of, "words of the pack's choice"));
    assert_eq!(through_the_pack(verbs::EDIT, edit).refused, None);
    let purge = raw(&EditPurgeArgs {
        turn: of,
        message_index: None,
    });
    let told = through_the_pack(verbs::EDIT_PURGE, purge);
    let word = words::EDIT_REFUSED;
    assert_eq!(told.refused.as_deref(), Some(word.as_str()));
    let seen = history(&mut lab, None, of);
    assert_eq!((seen.versions.len(), seen.history_purged), (2, false));
}

/// An edit is shown as the turn it is of would be: to one who was in the room when it was made.
#[test]
fn talk_edit_b15_one_who_left_keeps_the_words_they_were_shown_and_edits_no_more() {
    let mut lab = Lab::open();
    let away = lab.agent("away", &[powers::READ, powers::POST]);
    let by = Some(away.key);
    let of = lab.post(by, lab.to(&[]), "first words").turn;
    let v0 = posted(&mut lab, by, of, "first words");
    let v1 = edited(&mut lab, by, of, "second words");
    lab.vault.machine.later(1_000);
    lab.leave(away);
    let v2 = edited(&mut lab, None, of, "words after they left");
    assert_eq!(read(&mut lab, by, of), ["second words"]);
    assert_eq!(history(&mut lab, by, of), told(of, false, &[&v0, &v1]));
    let from_outside = new_words(of, "words of one who left");
    let word = lab.refused(by, verbs::EDIT, &from_outside);
    assert_eq!(word, words::EDIT_REFUSED);

    // Back from now on, its author goes past the version it is not shown.
    lab.vault.machine.later(1_000);
    lab.join_with(away.person.0, History::FromNow);
    let v3 = edited(&mut lab, by, of, "words of one who is back");
    let shown = told(of, false, &[&v0, &v1, &v3]);
    assert_eq!((v3.version, history(&mut lab, by, of)), (3, shown));
    let whole = told(of, false, &[&v0, &v1, &v2, &v3]);
    assert_eq!(history(&mut lab, None, of), whole);

    // After it left again, a purge drops the versions it read, and the one that stands is not its to read.
    lab.vault.machine.later(1_000);
    lab.leave(away);
    edited(&mut lab, None, of, "the last words");
    let purge = EditPurgeArgs {
        turn: of,
        message_index: None,
    };
    let _: EditPurged = lab.done(None, verbs::EDIT_PURGE, &purge);
    assert!(read(&mut lab, by, of).is_empty());
    let ask = EditHistoryArgs {
        turn: of,
        message_index: None,
    };
    let word = lab.refused(by, verbs::EDIT_HISTORY, &ask);
    assert_eq!(word, words::EDIT_REFUSED);
}

/// A turn a relay carried is its own act and holds the Owner's words: the Owner changes them, and the relay does not,
/// though it may post and read in the room.
#[test]
fn talk_edit_b15_carried_words_are_not_their_relays_to_edit() {
    let mut lab = Lab::open();
    let (lead, relay) = (lab.lead("lead"), lab.agent("relay", &[]));
    let by = Some(relay.key);
    let grant = lab.delegate(relay, &[powers::RELAY_SAY]);
    let binding = lab.bind(grant, lead, "phone");
    let said = lab.event(binding, "phone", "first", json!({"text": "go on"}));
    let said: RelaySayArgs = of_json(said);
    let carried: RelayTurn = lab.done(by, verbs::RELAY_SAY, &said);
    lab.allow(relay, &[powers::POST, powers::READ]);
    let next = placing(lab.room.id, Some(carried.turn));
    let own = lab.post(by, next, "the relay's own words").turn;
    assert_eq!(edited(&mut lab, by, own, "changed by it").version, 1);

    let theirs = new_words(carried.turn, "stop");
    let word = lab.refused(by, verbs::EDIT, &theirs);
    assert_eq!(word, words::EDIT_REFUSED);
    assert_eq!(edited(&mut lab, None, carried.turn, "wait").version, 1);
}
