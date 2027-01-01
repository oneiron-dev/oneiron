//! Handle resolution may consult People. Posts by id and reads must leave those rows untouched.

use super::publisher::observe;
use crate::laboratory::*;
use crate::scoped_reads::sub_reads;
use core_gate::core_body::part_b::people::{
    EDIT_ALIASES, EditAliasesArgs, READ as PEOPLE_READ, RENAME, RenameArgs, WhoIsIn,
};

use core_gate::open::vault_place;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Window;
use core_pack_api::{READ_ROSTER, ScopeRoster, ScopeRosterQuery, VerbPattern};
use pack_talk::forms::*;
use pack_talk::{verbs, words};

fn edit_aliases(lab: &mut Lab, person: LetIn, add: &[&str], remove: &[&str]) {
    let args = EditAliasesArgs {
        person: person.person,
        add: add.iter().map(|s| (*s).to_string()).collect(),
        remove: remove.iter().map(|s| (*s).to_string()).collect(),
    };
    done(
        lab.call_at(vault_place(), Some(person.key), EDIT_ALIASES, &args),
        &EDIT_ALIASES,
    );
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

fn unknown(lab: &mut Lab, writer: LetIn, handle: &str) -> String {
    let to = handles_placing(lab, &[handle]);
    let refused =
        proofs_host::refused(lab.call(Some(writer.key), verbs::TURN_POST, &turn(to, "hello")));
    assert_eq!(refused.word, words::NOT_IN_ROOM);
    refused.why
}

fn reaches(lab: &mut Lab, writer: LetIn, handles: &[&str], who: LetIn) {
    let placing = handles_placing(lab, handles);
    let posted = lab.post(Some(writer.key), placing, "hello");
    assert_eq!(
        addressed_of(lab, writer, &posted),
        [who.person.0],
        "{handles:?}"
    );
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
    // The same alias names nobody, then one member, then two, then the other member.
    lab.set(pack_talk::keys::MESSAGE_SPLIT_AT, 16.into());
    let draft = begin(handles_placing(&lab, &["@Ari"]));
    assert_eq!(
        lab.refused(who, verbs::STREAM_BEGIN, &draft),
        words::NOT_IN_ROOM
    );
    edit_aliases(&mut lab, first, &["Ari"], &[]);
    let saved: StreamSeen = lab.done(who, verbs::STREAM_BEGIN, &draft);
    edit_aliases(&mut lab, second, &["Ari"], &[]);
    assert_eq!(
        lab.refused(who, verbs::STREAM_BEGIN, &draft),
        words::NOT_IN_ROOM
    );
    edit_aliases(&mut lab, first, &[], &["Ari"]);
    let stream = saved.stream;
    lab.append(who, stream, "long enough to flush");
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
    let stream = lab.begin(who, lab.to(&[second.person.0]));
    lab.append(who, stream, "draft");
    lab.leave(second);
    let end = StreamEndArgs { stream };
    assert_eq!(
        lab.refused(who, verbs::STREAM_FINISH, &end),
        words::NOT_IN_ROOM
    );
    let edited = lab.append(who, stream, " edit");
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
fn rename_keeps_the_old_handle_until_the_person_drops_it() {
    let mut lab = house_lab();
    let writer = lab.person("Writer");
    let who = lab.person("Ariadne");
    edit_aliases(&mut lab, who, &["Ari"], &[]);
    let list: WhoIsIn = lab.done_at(vault_place(), None, PEOPLE_READ, &());
    assert!(list.labels.contains(&(who.person, "Ariadne".into())));
    assert_eq!(list.aliases, [(who.person, "Ari".into())]);

    let handles = ["Ari", "@Ari", "Ariadne"];
    for handle in handles {
        reaches(&mut lab, writer, &[handle], who);
    }
    reaches(&mut lab, writer, &handles, who);
    assert!(unknown(&mut lab, writer, "ari").ends_with(": ari"));

    let rename = RenameArgs {
        person: who.person,
        label: "Ariadne II".into(),
    };
    done(
        lab.call_at(vault_place(), Some(who.key), RENAME, &rename),
        &RENAME,
    );
    for handle in ["Ariadne II", "Ariadne", "@Ariadne", "Ari"] {
        reaches(&mut lab, writer, &[handle], who);
    }
    edit_aliases(&mut lab, who, &[], &["Ari", "Ariadne"]);
    reaches(&mut lab, writer, &["Ariadne II"], who);
    for handle in ["Ari", "@Ari", "Ariadne", "@Ariadne"] {
        let bare = handle.trim_start_matches('@');
        assert_eq!(
            unknown(&mut lab, writer, handle),
            format!(
                "a handle addressed names nobody on the roster of the room; address the person by id, or by the name they carry: {bare}"
            )
        );
    }
}

#[test]
fn a_shown_name_resolves_an_ambiguous_alias() {
    let mut lab = house_lab();
    let writer = lab.person("Writer");
    let [a, b] = ["Ariadne", "Aristotle"].map(|name| lab.person(name));
    for member in [a, b] {
        edit_aliases(&mut lab, member, &["Ari"], &[]);
    }
    for handle in ["Ari", "@Ari"] {
        assert_eq!(
            unknown(&mut lab, writer, handle),
            "a handle addressed is carried by more than one person on the roster of the room; address the person by id: Ari"
        );
    }
    let direct = lab.post(Some(writer.key), lab.to(&[a.person.0]), "direct");
    assert_eq!(addressed_of(&mut lab, writer, &direct), [a.person.0]);

    let named = lab.person("Ari");
    for handle in ["Ari", "@Ari"] {
        reaches(&mut lab, writer, &[handle], named);
    }
}

#[test]
fn an_alias_shows_no_people_row_a_post_or_a_read_was_not_shown_before() {
    let mut lab = observe(vec![
        VerbPattern::Under(Name::new("talk")),
        VerbPattern::Exact(READ_ROSTER),
    ]);
    let scoped_writer = lab.person("ScopedWriter");
    let scoped_ariadne = lab.person("ScopedAriadne");
    edit_aliases(&mut lab, scoped_ariadne, &["ScAri"], &[]);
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

    // Vault-place members can see People rows, so inspect the served rows explicitly.
    let house = lab.make_room(vault_place());
    lab.enter(house);
    let writer = lab.person("Writer");
    let ariadne = lab.person("Ariadne");
    edit_aliases(&mut lab, ariadne, &["Ari"], &[]);

    let people_keys = [
        RowKey::by_id(TABLE_ENTITY, writer.person.0),
        RowKey::by_id(TABLE_ENTITY, ariadne.person.0),
        RowKey::by_id(TABLE_ENTITY, lab.owner),
    ];
    let room = house.id;
    let mut checked = |verb: Name, args| {
        let answer = lab.call_raw(house.place, Some(writer.key), verb.clone(), args);
        let (bytes, receipt) = done(answer, &verb);
        let rows = lab.served(&receipt);
        for key in &people_keys {
            assert!(!rows.contains(key), "{verb} served a People row: {rows:?}");
        }
        (bytes, rows)
    };
    let by_id = TurnPlacing {
        addressed: vec![Addressed::Person(ariadne.person.0)],
        ..placing(room, None)
    };
    let by_id: Posted = decode(&checked(verbs::TURN_POST, raw(&turn(by_id, "by id"))).0);
    let plain = turn(placing(room, by_id.head), "plain");
    let plain: Posted = decode(&checked(verbs::TURN_POST, raw(&plain)).0);
    for (verb, args) in sub_reads(room, by_id.turn, plain.turn).into_iter().chain([
        (verbs::READ_ROOM, raw(&room_args(room))),
        (
            verbs::READ_TURN,
            raw(&ReadTurnArgs {
                room,
                turn: by_id.turn,
            }),
        ),
        (
            verbs::READ_LAST_ACTIVITY,
            raw(&ReadLastActivityArgs { rooms: vec![room] }),
        ),
    ]) {
        checked(verb, args);
    }

    let query = ScopeRosterQuery {
        of: room,
        within: Window::ALWAYS,
        labels: false,
    };
    let roster = decode::<Option<ScopeRoster>>(&checked(READ_ROSTER, raw(&query)).0).unwrap();
    assert!(roster.aliases.is_empty());
    assert!(roster.members.iter().all(|m| m.label.is_none()));

    let by_handle = TurnPlacing {
        addressed: vec![Addressed::Handle("Ari".into())],
        ..placing(room, plain.head)
    };
    let (bytes, rows) = checked(verbs::TURN_POST, raw(&turn(by_handle, "by handle")));
    assert_eq!(
        addressed_of(&mut lab, writer, &decode(&bytes)),
        [ariadne.person.0]
    );
    assert!(rows.iter().any(|k| k.table.as_str() == "scope.room"));
}
