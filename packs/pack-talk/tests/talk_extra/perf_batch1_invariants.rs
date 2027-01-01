//! Page-size and visibility bounds observed at the Gate.

use crate::history::{mark_key, replies_args, reply_to, span_args, thread_args, turn_ids};
use crate::laboratory::*;
use crate::placement::claim_for;
use crate::scoped_reads::{models_args, sub_reads};
use crate::watch::{Access, Changed, Look, watched};
use core_pack_api::rows::conversation::{TABLE_MESSAGE, TABLE_TURN, TurnBody};
use core_pack_api::rows::memory::TABLE_ENTITY;
use pack_talk::forms::*;
use pack_talk::kept_forms::turn_row_key;
use pack_talk::placed::{Action, Finish, GuardedWake, Outcome};
use pack_talk::room_pages::PageRefused;
use pack_talk::{keys, kinds, powers, verbs, words};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::json;

#[derive(Debug)]
struct Reads(Vec<Look>);

impl Reads {
    fn accesses(&self, table: &Name) -> impl Iterator<Item = Access> {
        self.0
            .iter()
            .filter(move |r| r.table == *table)
            .map(|r| r.access)
    }

    fn gets(&self, table: &Name) -> usize {
        self.accesses(table).filter(|a| *a == Access::Get).count()
    }

    fn scans(&self, table: &Name) -> usize {
        self.accesses(table)
            .filter(|a| matches!(a, Access::Scan(_)))
            .count()
    }

    fn scan_ranges(&self, table: &Name) -> usize {
        self.accesses(table).filter(|a| *a == Access::Range).count()
    }

    fn entity_reads(&self) -> usize {
        self.0
            .iter()
            .filter(|r| r.table == TABLE_ENTITY || r.access == Access::IndexRange)
            .count()
    }
    fn message_rows(&self) -> usize {
        self.accesses(&TABLE_MESSAGE)
            .map(|access| match access {
                Access::Scan(n) => n,
                _ => 0,
            })
            .sum()
    }
}

fn measured<T>(lab: &mut Lab, verb: Name, ask: impl FnOnce(&mut Lab) -> T) -> (T, Reads) {
    let (result, looks) = watched(lab, verb, Changed::new(), ask);
    assert!(!looks.is_empty(), "the verb used no monitored view");
    (result, Reads(looks))
}

fn read<T: DeserializeOwned>(lab: &mut Lab, verb: Name, args: &impl Serialize) -> (T, Reads) {
    measured(lab, verb.clone(), |lab| lab.done(None, verb, args))
}

fn stored_turn_level(lab: &mut Lab, turn_id: Id) -> u8 {
    let key = turn_row_key(lab.room.id, turn_id);
    let rows = lab.rows(&kinds::TURN);
    let row = rows.get(&key).expect("stored turn row");
    row.read_in_form::<TurnBody>().expect("turn body").level
}

#[test]
fn stream_finish_uses_indexed_fast_path_and_batch_part_scan() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    for i in 0..40 {
        lab.vault.machine.later(1_000);
        lab.say(None, &format!("prior turn {i}"));
    }
    let prior = lab.head().unwrap();
    let mut finish = |framed: bool| {
        let stream = lab.begin(None, placing(room, None));
        let mut expected = Vec::new();
        if framed {
            for sequence in 0..4 {
                let text = format!("segment-{sequence}");
                let frame = StreamFrame {
                    sequence,
                    view_fragment: String::new(),
                    end: true,
                };
                let input = StreamAppendInput {
                    stream,
                    text: text.clone(),
                    frame: Some(frame),
                };
                let _: StreamProgress = lab.done(None, verbs::STREAM_APPEND, &input);
                expected.push(text);
            }
        } else {
            for i in 0..12 {
                let piece = format!("part-{i:02} ");
                lab.append(None, stream, &piece);
                expected.push(piece);
            }
        }
        let (end, reads) =
            read::<StreamEnded>(&mut lab, verbs::STREAM_FINISH, &StreamEndArgs { stream });
        assert_eq!(reads.scans(&TABLE_TURN), 0);
        assert_eq!(reads.gets(&kinds::STREAM_PART), 0);
        assert_eq!(reads.scans(&kinds::STREAM_PART), 1);
        let turn = lab.read_turn(None, end.posted.unwrap().turn).turn.unwrap();
        let text: Vec<_> = turn
            .messages
            .iter()
            .filter_map(|m| m.text.as_deref())
            .collect();
        if framed {
            assert_eq!(text, expected);
        } else {
            assert_eq!(turn.end, End::Complete);
            assert_eq!(turn.row.follows, Some(prior));
            assert_eq!(text.concat(), expected.concat());
            assert!(reads.gets(&TABLE_TURN) <= 8, "{reads:?}");
            assert_eq!(reads.scans(&TABLE_MESSAGE), 0);
            assert_eq!(reads.gets(&kinds::TURN_TAIL), 0);
        }
    };
    finish(false);
    finish(true);
}

#[test]
fn wake_take_evaluates_once_and_preserves_owner_precedence() {
    let mut lab = Lab::open();
    lab.vault.machine.at(1_000_000);
    let lead = lab.lead("lead");
    let peer = lab.person("peer");
    let carrier = lab.carrier("carrier");
    let by = Some(carrier.key);

    lab.enrol(60, 100);
    lab.say_wakes(None, "resumed");

    // Bind placement, run one guarded Claim + Finish so a historical `talk.wake.slot` row exists.
    lab.place_carrier(lead, carrier, "perf-authority");
    lab.say(Some(peer.key), "seed wake");
    let args = lab.wake_args(lead.person.0);
    let offered = lab.guarded_read(carrier, &args);
    assert!(offered.admitted);
    let claim = claim_for(lab.room.place, &offered, "first");
    let finish = Finish {
        win: claim.win,
        outcome: Outcome::Ended {
            started_ms: 1_000_000,
            ended_ms: 1_001_000,
            empty_tree: true,
            complete: true,
            turn: None,
            repo: None,
        },
    };
    for action in [Action::Claim(claim), Action::Finish(finish)] {
        let taken = lab.guarded_take(carrier, &args, &action);
        let _: GuardedWake = decode(&done(taken, &verbs::WAKE_TAKE).0);
    }
    assert_eq!(lab.rows(&kinds::WAKE_SLOT).len(), 1);

    // Unbind placement so plain `talk.wake.take` runs against the existing historical slot row.
    lab.set(keys::WAKE_PLACEMENT, json!({}));

    // While within `gap_s`, fenced plain_take fails in O(1) without scanning room turns.
    let (refusal, reads) = measured(&mut lab, verbs::WAKE_TAKE, |lab| {
        lab.refused(by, verbs::WAKE_TAKE, &args)
    });
    assert_eq!(refusal, words::SHAPE_REFUSED);
    assert_eq!(reads.gets(&TABLE_TURN), 0);
    assert_eq!(reads.scans(&TABLE_TURN), 0);
    lab.vault.machine.later(120_000);
    let peer_first = lab.say(Some(peer.key), "peer first").turn;
    lab.vault.machine.later(1_000);
    let owner_turn = lab.say(None, "owner speaks").turn;
    lab.vault.machine.later(1_000);
    let peer_second = lab.say(Some(peer.key), "peer second").turn;

    // Baseline WAKE_READ vs plain WAKE_TAKE with existing slot: single evaluation & identical `rows`.
    let (read, before) = measured(&mut lab, verbs::WAKE_READ, |lab| {
        lab.wake(by, lead.person.0)
    });
    let (taken, after) = measured(&mut lab, verbs::WAKE_TAKE, |lab| {
        lab.take(by, lead.person.0)
    });
    assert!(taken.taken);
    assert_eq!(taken.line, "taken: the Owner's words in the room");
    assert_eq!(taken.rows, read.rows);
    assert_eq!(
        after.entity_reads(),
        before.entity_reads(),
        "one control evaluation"
    );
    assert_eq!(after.scans(&TABLE_TURN), 0);
    assert_eq!(after.gets(&kinds::RELAY_EVIDENCE), 0);
    assert!(after.scan_ranges(&kinds::RELAY_EVIDENCE) <= 1);
    let mark: WakeMark = lab.rows(&kinds::WAKE_MARK)[&mark_key(lab.room.id, Some(lead.person.0))]
        .read()
        .unwrap();
    assert_eq!(mark.took, vec![owner_turn, peer_first, peer_second]);
}

#[test]
fn replies_turn_models_and_thread_tip_paginate_without_full_thread_decode() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    let peer = lab.person("peer");

    let anchor = lab.say(None, "thread anchor").turn;
    lab.vault.machine.later(1_000);
    // Advance trunk head past anchor so anchor is neither head nor newest.
    // `later_trunk` follows `anchor` on the trunk (so it is the first child in READ_REPLIES,
    // while NOT part of `thread = Some(anchor)` in READ_THREAD / READ_TURN_MODELS).
    let later_trunk = lab.say(None, "later trunk").turn;

    // Post 25 replies all directly following `anchor` inside `thread = Some(anchor)`.
    let mut reply_ids = Vec::new();
    let mut last_reply_at = Moment(0);
    for i in 0..25 {
        lab.vault.machine.later(1_000);
        let who = if i == 0 { Some(peer.key) } else { None };
        let posted = lab.post(
            who,
            reply_to(room, anchor, anchor),
            &format!("reply-{i:02}"),
        );
        reply_ids.push(posted.turn);
        last_reply_at = Moment(lab.vault.now());
    }
    let mut all_children = vec![later_trunk];
    all_children.extend_from_slice(&reply_ids);

    // 1. READ_REPLIES paginated in O(page) without decoding all 26 children of `anchor`.
    lab.set(keys::READ_TURN_MODELS_MAX, json!(3));
    let (mut children, mut models, mut thread) = (None, None, None);
    for (child, reply) in all_children.chunks(3).zip(reply_ids.chunks(3)).take(2) {
        let args = ReadRepliesArgs {
            after: children,
            rows: Some(3),
            ..replies_args(room, anchor)
        };
        let (page, reads) = read::<RepliesPage>(&mut lab, verbs::READ_REPLIES, &args);
        assert_eq!(turn_ids(&page.replies), child);
        assert_eq!(page.next_after, child.last().copied());
        assert_eq!(reads.scans(&TABLE_TURN), 0);
        assert!(reads.gets(&TABLE_TURN) <= 8, "{reads:?}");
        assert!(reads.scans(&TABLE_MESSAGE) <= 3);
        children = page.next_after;

        let args = models_args(room, Some(anchor), models);
        let (page, reads) = read::<TurnModels>(&mut lab, verbs::READ_TURN_MODELS, &args);
        assert_eq!(page.turns.iter().map(|t| t.turn).collect::<Vec<_>>(), reply);
        assert_eq!(page.next_after, reply.last().copied());
        assert_eq!(reads.scans(&TABLE_MESSAGE), 0);
        assert!(reads.gets(&TABLE_TURN) <= 8, "{reads:?}");
        models = page.next_after;

        let args = ReadThreadArgs {
            after: thread,
            rows: Some(3),
            ..thread_args(room, anchor)
        };
        let (page, reads) = read::<ThreadPage>(&mut lab, verbs::READ_THREAD, &args);
        assert_eq!(turn_ids(&page.turns), reply);
        assert_eq!(page.next_after, reply.last().copied());
        assert_eq!(page.count, 25);
        assert_eq!(page.last_at, Some(last_reply_at));
        assert!(page.live);
        assert_eq!(reads.scans(&TABLE_TURN), 0);
        assert!(reads.scans(&TABLE_MESSAGE) <= 3);
        thread = page.next_after;
    }

    let ask = AskAgain {
        turn: reply_ids[0],
        how: AskHow::MakeAgain,
    };
    let (post, reads) =
        read::<Posted>(&mut lab, verbs::TURN_ASK_AGAIN, &AskAgainArgs { room, ask });
    let row = lab.read_turn(None, post.turn).turn.unwrap().row;
    assert_eq!(row.thread, Some(anchor));
    assert_eq!(row.follows, Some(reply_ids[24]));
    assert_eq!(reads.scans(&TABLE_TURN), 0);
    assert!(reads.gets(&TABLE_TURN) <= 14, "{reads:?}");
    assert!(reads.scans(&TABLE_MESSAGE) <= 2);
}

#[test]
fn newest_first_opens_the_last_40_of_300_in_one_read() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    let thread = lab.say(None, "root").turn;
    let mut ids = vec![thread];
    for _ in 0..300 {
        let reply = reply_to(room, thread, thread);
        ids.push(lab.post(None, reply, "reply").turn);
    }
    ids.reverse();

    let mut request = ReadThreadInput::newest_first(room, thread, 40);
    assert_eq!(
        request,
        of_json::<ReadThreadInput>(json!({
            "room": room, "thread": thread, "rows": 40, "order": "NewestFirst"
        }))
    );
    let (mut page, counts) = read::<ThreadPage>(&mut lab, verbs::READ_THREAD, &request);
    assert_eq!(turn_ids(&page.turns), ids[..40]);
    assert_eq!(page.count, 301);
    assert_eq!(page.next_after, Some(ids[39]));
    assert_eq!(counts.scans(&TABLE_TURN), 0);
    assert_eq!(counts.message_rows(), 40);

    // The total grows, but the next page still starts just behind the same turn.
    lab.post(None, reply_to(room, thread, thread), "newer");
    for older in ids[40..].chunks(40) {
        request = request.next_page(&page).expect("older turns remain");
        page = lab.done(None, verbs::READ_THREAD, &request);
        assert_eq!(turn_ids(&page.turns), older);
        assert_eq!(page.count, 302);
        assert_eq!(
            page.next_after,
            older.last().copied().filter(|&id| id != thread)
        );
    }
    assert!(request.next_page(&page).is_none());
}

#[test]
fn main_line_turn_models_reads_trunk_without_room_or_message_scans() {
    let mut lab = Lab::open();
    let full = lab.room;
    let root = lab.say(None, "root").turn;
    let head = lab.say(None, "main line").turn;
    let fork = lab.post(None, placing(full.id, Some(root)), "off head fork");
    assert!(!fork.head_moved);
    assert_eq!(fork.head, Some(head));
    let args = models_args(full.id, None, None);
    let page: TurnModels = lab.done(None, verbs::READ_TURN_MODELS, &args);
    let mut trunk = vec![root, head];
    assert_eq!(page.turns.iter().map(|t| t.turn).collect::<Vec<_>>(), trunk);
    assert_eq!(page.next_after, None);
    trunk.extend((2..5).map(|i| lab.say(None, &format!("trunk {i}")).turn));
    // Off the line, under the four turns below the head.
    let below = |i: usize| trunk[i % 4];
    let replies: Vec<Id> = (0..40)
        .map(|i| lab.reply(None, below(i), below(i), "in a thread"))
        .collect();
    for i in 1..15 {
        lab.post(None, placing(full.id, Some(below(i))), "a fork");
    }

    let read = |lab: &mut Lab, after: Option<Id>| {
        let args = models_args(lab.room.id, None, after);
        let (page, c) = read::<TurnModels>(lab, verbs::READ_TURN_MODELS, &args);
        for table in [&TABLE_TURN, &TABLE_MESSAGE] {
            assert_eq!(c.scans(table) + c.scan_ranges(table), 0, "{table}: {c:?}");
        }
        assert_eq!(c.gets(&TABLE_MESSAGE), 0, "{c:?}");
        let turns: Vec<Id> = page.turns.iter().map(|t| t.turn).collect();
        (turns, page.next_after, c.gets(&TABLE_TURN))
    };
    lab.set(keys::READ_TURN_MODELS_MAX, json!(3));
    let mut after = None;
    for (line, next) in [(&trunk[..3], Some(trunk[2])), (&trunk[3..], None)] {
        let (turns, next_after, gets) = read(&mut lab, after);
        assert_eq!((turns.as_slice(), next_after), (line, next));
        assert!(
            gets <= trunk.len(),
            "{gets} turns read for a trunk of 5 in a room of 60"
        );
        after = next_after;
    }

    let empty = lab.make_room(inside(world("home"), "empty"));
    lab.enter(empty);
    lab.plant_room_marker(empty);
    assert_eq!(read(&mut lab, None), (Vec::new(), None, 0));

    for (room, after) in [(full, replies[0]), (full, fork.turn), (empty, trunk[0])] {
        lab.enter(room);
        let args = models_args(room.id, None, Some(after));
        let refusal = proofs_host::refused(lab.call(None, verbs::READ_TURN_MODELS, &args));
        assert_eq!(
            (refusal.word, refusal.why.as_str()),
            (words::PAGE_REFUSED, PageRefused::CursorNotInList.reason())
        );
    }
}

#[test]
fn served_band_floor_tracks_all_write_verbs_and_house_access_keeps_empty_check() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    let lead = lab.lead("lead");

    // Seed a RESTRICTED turn so every subsequent write reading it must stamp >= RESTRICTED.
    let secret = lab.post_with(
        Some(lead.key),
        verbs::TURN_POST,
        &restricted(lab.to(&[lab.owner]), "restricted trunk"),
    );
    assert_eq!(stored_turn_level(&mut lab, secret.turn), level::RESTRICTED);

    // 1. Plain TURN_POST stating PUBLIC still stamps RESTRICTED via Served::strictest().
    let mut public_post = turn(lab.to(&[]), "plain follow-up");
    public_post.level = Some(level::PUBLIC);
    let plain = lab.post_with(None, verbs::TURN_POST, &public_post);
    assert_eq!(stored_turn_level(&mut lab, plain.turn), level::RESTRICTED);

    // 2. STREAM_FINISH stamps RESTRICTED via tracks_strictest(STREAM_FINISH).
    let stream = lab.begin(None, placing(room, None));
    lab.append(None, stream, "streamed follow-up");
    let finished: StreamEnded = lab.done(None, verbs::STREAM_FINISH, &StreamEndArgs { stream });
    let posted = finished.posted.unwrap();
    assert_eq!(stored_turn_level(&mut lab, posted.turn), level::RESTRICTED);
    let ask = AskAgain {
        turn: secret.turn,
        how: AskHow::MakeAgain,
    };
    let asked: Posted = lab.done(None, verbs::TURN_ASK_AGAIN, &AskAgainArgs { room, ask });
    assert_eq!(stored_turn_level(&mut lab, asked.turn), level::RESTRICTED);

    let card = lab.card(lead, lab.owner, "Choose path?");
    assert_eq!(stored_turn_level(&mut lab, card.turn), level::RESTRICTED);

    let job = lab.job_end(None, "job completed");
    assert_eq!(stored_turn_level(&mut lab, job.turn), level::RESTRICTED);

    // 4. Read-only verbs run with track_strictest=false (never panic on debug_assert!).
    let page = lab.page(None);
    assert!(page.turns.len() >= 6);
    let got_turn = lab.read_turn(None, plain.turn);
    assert_eq!(got_turn.turn.as_ref().map(|t| t.turn), Some(plain.turn));

    let missing = id("unknown turn in member room");
    assert!(lab.read_turn(None, missing).turn.is_none());
    let args = ReadThreadArgs {
        rows: Some(4),
        ..thread_args(room, missing)
    };
    let thread: ThreadPage = lab.done(None, verbs::READ_THREAD, &args);
    assert!(thread.turns.is_empty());
    let args = ReadRepliesArgs {
        rows: Some(4),
        ..replies_args(room, missing)
    };
    let replies: RepliesPage = lab.done(None, verbs::READ_REPLIES, &args);
    assert!(replies.replies.is_empty());
    let args = models_args(room, Some(missing), None);
    let models: TurnModels = lab.done(None, verbs::READ_TURN_MODELS, &args);
    assert!(models.turns.is_empty());
    let args = span_args(room, secret.turn, plain.turn);
    let span: SpanRead = lab.done(None, verbs::READ_SPAN, &args);
    assert_eq!(span.turns.len(), 1);

    let house = lab.room;
    let seat = lab.agent("house seat", &[powers::READ, powers::POST]);
    let child = lab.make_room(inside(house.place, "isolated room"));
    lab.enter(child);
    let child_turn = lab.say(None, "private to child").turn;
    let outsider = Some(seat.key);
    let turn = ReadTurnArgs {
        room: child.id,
        turn: child_turn,
    };
    assert_eq!(
        lab.refused(outsider, verbs::READ_TURN, &turn),
        words::NOT_IN_ROOM
    );
    for (verb, args) in sub_reads(child.id, child_turn, child_turn) {
        assert_eq!(
            word(lab.call_raw(child.place, outsider, verb, args)),
            words::NOT_IN_ROOM
        );
    }
    assert!(lab.page(outsider).turns.is_empty());
}
