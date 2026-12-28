//! Typed handles reach a person by an alias in two steps (shown names before aliases),
//! aliases follow rename and removal cleanly, and no post by id or read is shown any People row
//! it was not shown before.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_gate::call::Measurement;
use core_gate::core_body::part_b::people::{
    EDIT_ALIASES, EditAliasesArgs, READ as PEOPLE_READ, RENAME, RenameArgs, WhoIsIn,
};
use core_gate::kinds::TABLE_MEASUREMENT;
use core_gate::open::vault_place;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Window;
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookAt, HookDecl,
    HookOutcome, HookPoint, OutcomeKind, Pin, READ_ROSTER, ScopeRoster, ScopeRosterQuery,
    VerbPattern, VerbSelector, Version,
};
use laboratory::*;
use pack_talk::forms::*;
use pack_talk::{verbs, words};

fn edit_aliases(lab: &mut Lab, who: Who, person: LetIn, add: &[&str], remove: &[&str]) {
    let args = EditAliasesArgs {
        person: person.person,
        add: add.iter().map(|s| (*s).to_string()).collect(),
        remove: remove.iter().map(|s| (*s).to_string()).collect(),
    };
    done(
        lab.call_at(vault_place(), who, EDIT_ALIASES, &args),
        &EDIT_ALIASES,
    );
}

fn rename_person(lab: &mut Lab, who: Who, person: LetIn, label: &str) {
    let args = RenameArgs {
        person: person.person,
        label: label.to_string(),
    };
    done(lab.call_at(vault_place(), who, RENAME, &args), &RENAME);
}

fn handles_placing(lab: &Lab, handles: &[&str]) -> TurnPlacing {
    TurnPlacing {
        addressed: handles
            .iter()
            .map(|h| Addressed::Handle((*h).to_string()))
            .collect(),
        ..placing(lab.room.id, lab.head())
    }
}

fn post_to_handles(lab: &mut Lab, writer: LetIn, handles: &[&str]) -> core_gate::types::CallAnswer {
    let p = handles_placing(lab, handles);
    lab.call(Some(writer.key), verbs::TURN_POST, &turn(p, "hello"))
}

fn addressed_of(lab: &mut Lab, reader: LetIn, posted: &Posted) -> Vec<Id> {
    lab.read_turn(Some(reader.key), posted.turn)
        .turn
        .expect("turn read")
        .row
        .addressed_to
}

/// A room at the vault's own place (`vault_place()`), where members see `people.person` rows.
fn house_lab() -> Lab {
    let mut lab = Lab::open();
    let house = lab.make_room(vault_place());
    lab.enter(house);
    lab
}

#[test]
fn draft_stream_resolves_addresses_at_begin_rejects_new_address_on_continue_and_recovers_stale_target()
 {
    let mut lab = house_lab();
    let writer = lab.person("Writer");
    let who = Some(writer.key);
    let first = lab.person("Ariadne");
    let second = lab.person("Aristotle");
    let begin = |placing| StreamBeginArgs {
        placing,
        quote: None,
    };
    let part = |stream, text: &str| StreamAppendArgs {
        stream,
        text: text.into(),
    };

    // The same alias names nobody, then one member, then two, then the other member.
    lab.set(pack_talk::keys::MESSAGE_SPLIT_AT, 16.into());
    let draft = begin(handles_placing(&lab, &["@Ari"]));
    assert_eq!(
        lab.refused(who, verbs::STREAM_BEGIN, &draft),
        words::NOT_IN_ROOM
    );
    edit_aliases(&mut lab, Some(first.key), first, &["Ari"], &[]);
    let saved: StreamSeen = lab.done(who, verbs::STREAM_BEGIN, &draft);
    edit_aliases(&mut lab, Some(second.key), second, &["Ari"], &[]);
    assert_eq!(
        lab.refused(who, verbs::STREAM_BEGIN, &draft),
        words::NOT_IN_ROOM
    );
    edit_aliases(&mut lab, Some(first.key), first, &[], &["Ari"]);
    let stream = saved.stream;
    let _: StreamSeen = lab.done(
        who,
        verbs::STREAM_APPEND,
        &part(stream, "long enough to flush"),
    );
    let ended: StreamEnded = lab.done(who, verbs::STREAM_CANCEL, &StreamEndArgs { stream });
    let open = ended.posted.unwrap();
    assert_eq!(addressed_of(&mut lab, writer, &open), [first.person.0]);

    let changed = TurnPlacing {
        continues: Some(open.turn),
        ..draft.placing
    };
    let post = turn(changed.clone(), "more");
    let refusal = proofs_host::refused(lab.call(who, verbs::TURN_POST, &post));
    assert_eq!(refusal.word, words::LINK_REFUSED);
    assert!(refusal.why.contains("start a new turn"), "{refusal}");
    assert_eq!(
        lab.refused(who, verbs::STREAM_BEGIN, &begin(changed)),
        words::LINK_REFUSED
    );
    let replay = TurnPlacing {
        continues: Some(open.turn),
        ..handles_placing(&lab, &["Ariadne", "@Ariadne"])
    };
    assert_eq!(lab.post(who, replay, "done").turn, open.turn);

    // Losing the target blocks publication, not edits, idle retries or explicit discard.
    lab.set(pack_talk::keys::STREAM_IDLE_AFTER, 30.into());
    let draft = begin(lab.to(&[second.person.0]));
    let saved: StreamSeen = lab.done(who, verbs::STREAM_BEGIN, &draft);
    let stream = saved.stream;
    let _: StreamSeen = lab.done(who, verbs::STREAM_APPEND, &part(stream, "draft"));
    lab.leave(second);
    let end = StreamEndArgs { stream };
    assert_eq!(
        lab.refused(who, verbs::STREAM_FINISH, &end),
        words::NOT_IN_ROOM
    );
    let edited: StreamSeen = lab.done(who, verbs::STREAM_APPEND, &part(stream, " edit"));
    assert_eq!(edited.parts, 2);
    for _ in 0..2 {
        let tick = lab.vault.tick_after(31_000);
        assert!(
            tick.receipts
                .iter()
                .any(|r| r.verb == verbs::STREAM_END_IDLE)
        );
    }
    let dropped: StreamEnded = lab.done(who, verbs::STREAM_CANCEL, &end);
    assert!(dropped.posted.is_none());
    assert_eq!(
        lab.refused(who, verbs::STREAM_FINISH, &end),
        words::NO_SUCH_STREAM
    );
}

#[test]
fn a_post_to_an_alias_or_its_at_form_or_the_shown_name_reaches_the_person_once() {
    let mut lab = house_lab();
    let writer = lab.person("Writer");
    let ariadne = lab.person("Ariadne");
    edit_aliases(&mut lab, Some(ariadne.key), ariadne, &["Ari"], &[]);

    // Shown name stays "Ariadne" and `people.read` lists "Ari" as her alias.
    let who: WhoIsIn = decode(
        &done(
            lab.call_at(vault_place(), None, PEOPLE_READ, &()),
            &PEOPLE_READ,
        )
        .0,
    );
    assert!(
        who.labels
            .contains(&(ariadne.person, "Ariadne".to_string()))
    );
    assert_eq!(who.aliases, vec![(ariadne.person, "Ari".to_string())]);

    // Posts to "Ari", "@Ari", and "Ariadne" each reach Ariadne's id, once.
    for handle in ["Ari", "@Ari", "Ariadne"] {
        let p = handles_placing(&lab, &[handle]);
        let posted = lab.post(Some(writer.key), p, "hello");
        assert_eq!(
            addressed_of(&mut lab, writer, &posted),
            vec![ariadne.person.0],
            "handle {handle:?} reaches Ariadne once"
        );
    }

    // All three in one post still address Ariadne's id once.
    let p = handles_placing(&lab, &["Ari", "@Ari", "Ariadne"]);
    let posted = lab.post(Some(writer.key), p, "hello");
    assert_eq!(
        addressed_of(&mut lab, writer, &posted),
        vec![ariadne.person.0]
    );

    // Matching stays exact (no case folding).
    let wrong_case = proofs_host::refused(post_to_handles(&mut lab, writer, &["ari"]));
    assert_eq!(wrong_case.word, words::NOT_IN_ROOM);
    assert!(wrong_case.why.ends_with(": ari"), "{wrong_case}");
}

#[test]
fn a_shown_name_beats_another_members_alias() {
    let mut lab = house_lab();
    let writer = lab.person("Writer");
    let member_a = lab.person("Ariadne");
    let member_b = lab.person("Ari");
    let member_c = lab.person("Aristotle");
    edit_aliases(&mut lab, Some(member_a.key), member_a, &["Ari"], &[]);
    edit_aliases(&mut lab, Some(member_c.key), member_c, &["Ari"], &[]);

    for handle in ["Ari", "@Ari"] {
        let p = handles_placing(&lab, &[handle]);
        let posted = lab.post(Some(writer.key), p, "hello");
        let reached = addressed_of(&mut lab, writer, &posted);
        assert_eq!(reached, vec![member_b.person.0], "{handle} reaches B alone");
        assert!(!reached.contains(&member_a.person.0));
        assert!(!reached.contains(&member_c.person.0));
    }
}

#[test]
fn an_alias_two_members_carry_and_nobody_shows_is_refused_by_name() {
    let mut lab = house_lab();
    let writer = lab.person("Writer");
    let member_a = lab.person("Ariadne");
    let member_b = lab.person("Aristotle");
    edit_aliases(&mut lab, Some(member_a.key), member_a, &["Ari"], &[]);
    edit_aliases(&mut lab, Some(member_b.key), member_b, &["Ari"], &[]);

    for handle in ["Ari", "@Ari"] {
        let refusal = proofs_host::refused(post_to_handles(&mut lab, writer, &[handle]));
        assert_eq!(refusal.word, words::NOT_IN_ROOM);
        assert_eq!(
            refusal.why,
            "a handle addressed is carried by more than one person on the roster of the room; address the person by id: Ari",
            "{handle} refusal uses today's exact words"
        );
    }

    // Addressing by id still lands cleanly.
    let by_id = lab.post(Some(writer.key), lab.to(&[member_a.person.0]), "direct");
    assert_eq!(
        addressed_of(&mut lab, writer, &by_id),
        vec![member_a.person.0]
    );
}

#[test]
fn after_a_rename_the_former_name_reaches_the_person_and_a_removed_alias_reaches_nobody() {
    let mut lab = house_lab();
    let writer = lab.person("Writer");
    let ariadne = lab.person("Ariadne");
    edit_aliases(&mut lab, Some(ariadne.key), ariadne, &["Ari"], &[]);

    // Rename Ariadne -> Ariadne II: old name becomes an alias; hand-set alias stays.
    rename_person(&mut lab, Some(ariadne.key), ariadne, "Ariadne II");
    for handle in ["Ariadne II", "Ariadne", "@Ariadne", "Ari"] {
        let p = handles_placing(&lab, &[handle]);
        let posted = lab.post(Some(writer.key), p, "hello");
        assert_eq!(
            addressed_of(&mut lab, writer, &posted),
            vec![ariadne.person.0],
            "{handle} reaches Ariadne after rename"
        );
    }

    // Remove both the hand-set alias and the former spelling without changing shown name.
    edit_aliases(
        &mut lab,
        Some(ariadne.key),
        ariadne,
        &[],
        &["Ari", "Ariadne"],
    );
    let p = handles_placing(&lab, &["Ariadne II"]);
    let posted = lab.post(Some(writer.key), p, "hello");
    assert_eq!(
        addressed_of(&mut lab, writer, &posted),
        vec![ariadne.person.0]
    );

    for removed in ["Ari", "@Ari", "Ariadne", "@Ariadne"] {
        let refusal = proofs_host::refused(post_to_handles(&mut lab, writer, &[removed]));
        assert_eq!(refusal.word, words::NOT_IN_ROOM);
        let bare = removed.strip_prefix('@').unwrap_or(removed);
        assert_eq!(
            refusal.why,
            format!(
                "a handle addressed names nobody on the roster of the room; address the person by id, or by the name they carry: {bare}"
            ),
            "removed alias {removed} reaches nobody"
        );
    }
}

#[test]
fn an_alias_shows_no_people_row_a_post_or_a_read_was_not_shown_before() {
    struct MeasureReads(Pin);
    impl CompiledBody for MeasureReads {
        fn pin(&self) -> Pin {
            self.0.clone()
        }
        fn call(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            Ok(Answer::default())
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::AddNote("observed".into())])
        }
    }

    let mut observer = Declaration::new(Name::new("alias_observer"), Version::new(1, 0, 0));
    observer.body = BodyForm::Compiled;
    observer.hooks = vec![HookDecl {
        name: Name::new("alias_observer.after"),
        at: HookAt::After(VerbSelector {
            verbs: vec![
                VerbPattern::Under(Name::new("talk")),
                VerbPattern::Exact(READ_ROSTER),
            ],
            keys: Vec::new(),
        }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::AddNote],
    }];
    let pin = observer.pin();
    let mut lab = Lab::with(
        pack_talk::declaration(),
        Build::default().with_pack(observer, MeasureReads(pin)),
    );
    let scoped_room = lab.room;
    let scoped_writer = lab.person("ScopedWriter");
    let scoped_ariadne = lab.person("ScopedAriadne");
    edit_aliases(
        &mut lab,
        Some(scoped_ariadne.key),
        scoped_ariadne,
        &["ScAri"],
        &[],
    );
    // Outside `vault_place()`, a post addressing by id lands (and would fail `scope.audience_wider`
    // if aliases caused any People row read).
    let scoped_post = lab.post(
        Some(scoped_writer.key),
        lab.to(&[scoped_ariadne.person.0]),
        "scoped by id",
    );
    assert_eq!(
        addressed_of(&mut lab, scoped_writer, &scoped_post),
        vec![scoped_ariadne.person.0]
    );
    let _ = scoped_room;

    // Now switch to a room at `vault_place()` where members see People rows, and assert every
    // post-by-id and every read records zero People rows in `Measurement.served`.
    let house = lab.make_room(vault_place());
    lab.enter(house);
    let writer = lab.person("Writer");
    let ariadne = lab.person("Ariadne");
    edit_aliases(&mut lab, Some(ariadne.key), ariadne, &["Ari"], &[]);

    let people_keys = [
        RowKey::by_id(TABLE_ENTITY, writer.person.0),
        RowKey::by_id(TABLE_ENTITY, ariadne.person.0),
        RowKey::by_id(TABLE_ENTITY, lab.owner),
    ];
    let served_of = |lab: &mut Lab, receipt: &core_gate::types::Receipt| -> Vec<RowKey> {
        let rows = lab.rows(&TABLE_MEASUREMENT);
        let row = rows
            .get(&core_gate::call::measurement_key(&receipt.call))
            .expect("measurement row recorded for act");
        let measured: Measurement = row.read().expect("measurement decodes");
        measured.served
    };
    let assert_no_people_rows = |what: &str, served: &[RowKey]| {
        for key in &people_keys {
            assert!(
                !served.contains(key),
                "{what} must be shown no People row, saw {served:?}"
            );
        }
    };

    // 1. A post addressing by id is shown no People row.
    let by_id_placing = TurnPlacing {
        addressed: vec![Addressed::Person(ariadne.person.0)],
        ..placing(lab.room.id, None)
    };
    let by_id_ans = lab.call(
        Some(writer.key),
        verbs::TURN_POST,
        &turn(by_id_placing, "by id"),
    );
    let (by_id_bytes, by_id_receipt) = done(by_id_ans, &verbs::TURN_POST);
    let by_id: Posted = decode(&by_id_bytes);
    assert_no_people_rows("post by id", &served_of(&mut lab, &by_id_receipt));

    // 2. A plain post addressing nobody is shown no People row.
    let plain_ans = lab.call(
        Some(writer.key),
        verbs::TURN_POST,
        &turn(placing(lab.room.id, by_id.head), "plain"),
    );
    let (plain_bytes, plain_receipt) = done(plain_ans, &verbs::TURN_POST);
    let plain: Posted = decode(&plain_bytes);
    assert_no_people_rows("plain post", &served_of(&mut lab, &plain_receipt));

    // 3. Every talk read and `scope.read_roster(labels: false)` is shown no People row.
    let read_room_ans = lab.call(
        Some(writer.key),
        verbs::READ_ROOM,
        &ReadRoomArgs {
            room: lab.room.id,
            after: None,
            rows: None,
            order: None,
            limit: None,
        },
    );
    let (_, read_room_receipt) = done(read_room_ans, &verbs::READ_ROOM);
    assert_no_people_rows("talk.read.room", &served_of(&mut lab, &read_room_receipt));

    let read_turn_ans = lab.call(
        Some(writer.key),
        verbs::READ_TURN,
        &ReadTurnArgs {
            room: lab.room.id,
            turn: by_id.turn,
        },
    );
    let (_, read_turn_receipt) = done(read_turn_ans, &verbs::READ_TURN);
    assert_no_people_rows("talk.read.turn", &served_of(&mut lab, &read_turn_receipt));

    let read_thread_ans = lab.call(
        Some(writer.key),
        verbs::READ_THREAD,
        &ReadThreadArgs {
            room: lab.room.id,
            thread: by_id.turn,
            after: None,
            rows: None,
        },
    );
    let (_, read_thread_receipt) = done(read_thread_ans, &verbs::READ_THREAD);
    assert_no_people_rows(
        "talk.read.thread",
        &served_of(&mut lab, &read_thread_receipt),
    );

    let read_replies_ans = lab.call(
        Some(writer.key),
        verbs::READ_REPLIES,
        &ReadRepliesArgs {
            room: lab.room.id,
            turn: by_id.turn,
            after: None,
            rows: None,
        },
    );
    let (_, read_replies_receipt) = done(read_replies_ans, &verbs::READ_REPLIES);
    assert_no_people_rows(
        "talk.read.replies",
        &served_of(&mut lab, &read_replies_receipt),
    );

    let read_span_ans = lab.call(
        Some(writer.key),
        verbs::READ_SPAN,
        &ReadSpanArgs {
            room: lab.room.id,
            after: by_id.turn,
            through: plain.turn,
            session: None,
            include_forks: false,
        },
    );
    let (_, read_span_receipt) = done(read_span_ans, &verbs::READ_SPAN);
    assert_no_people_rows("talk.read.span", &served_of(&mut lab, &read_span_receipt));

    let read_last_ans = lab.call(
        Some(writer.key),
        verbs::READ_LAST_ACTIVITY,
        &ReadLastActivityArgs {
            rooms: vec![lab.room.id],
        },
    );
    let (_, read_last_receipt) = done(read_last_ans, &verbs::READ_LAST_ACTIVITY);
    assert_no_people_rows(
        "talk.read.last_activity",
        &served_of(&mut lab, &read_last_receipt),
    );

    let roster_no_labels_ans = lab.call(
        Some(writer.key),
        READ_ROSTER,
        &ScopeRosterQuery {
            of: lab.room.id,
            within: Window::ALWAYS,
            labels: false,
        },
    );
    let (roster_bytes, roster_receipt) = done(roster_no_labels_ans, &READ_ROSTER);
    let roster: Option<ScopeRoster> = decode(&roster_bytes);
    let roster = roster.expect("roster seen");
    assert!(roster.aliases.is_empty());
    assert!(roster.members.iter().all(|m| m.label.is_none()));
    assert_no_people_rows(
        "scope.read_roster(labels: false)",
        &served_of(&mut lab, &roster_receipt),
    );

    // 4. A post addressing by handle resolves Ariadne via `scope.read_roster(labels: true)`
    // (folded People labels), so it records the room's roster row without reading People rows
    // through the metered view (`Measurement.served`).
    let by_handle_placing = TurnPlacing {
        addressed: vec![Addressed::Handle("Ari".into())],
        ..placing(lab.room.id, plain.head)
    };
    let by_handle_ans = lab.call(
        Some(writer.key),
        verbs::TURN_POST,
        &turn(by_handle_placing, "by handle"),
    );
    let (by_handle_bytes, by_handle_receipt) = done(by_handle_ans, &verbs::TURN_POST);
    let by_handle: Posted = decode(&by_handle_bytes);
    assert_eq!(
        addressed_of(&mut lab, writer, &by_handle),
        vec![ariadne.person.0],
        "post by handle resolves Ariadne from folded roster labels"
    );
    let handle_served = served_of(&mut lab, &by_handle_receipt);
    assert_no_people_rows("post by handle", &handle_served);
    assert!(
        handle_served.iter().any(|k| k.table.as_str() == "scope.room"),
        "post by handle reads the room's scope.room row: {handle_served:?}"
    );
}
