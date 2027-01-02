//! Two facets of one agent in one room: each is named by its own handle, each turn of theirs says which of them spoke,
//! and the room's rows say one person all along.

use crate::laboratory::*;
use crate::person_aliases::house_lab as house;
use crate::scoped_reads::{room_with_two_members, thread_tip};
use core_gate::types::CallAnswer;
use core_pack_api::carry::facet_policy::facet_key;
use pack_talk::forms::*;
use pack_talk::{kinds, verbs, words};

fn to(lab: &Lab, handles: &[&str]) -> TurnPlacing {
    let addressed = handles
        .iter()
        .map(|handle| Addressed::Handle(handle.to_string()))
        .collect();
    TurnPlacing {
        addressed,
        ..placing(lab.room.id, lab.head())
    }
}

fn stamp(person: Id, facet_id: &str) -> FacetStamp {
    FacetStamp {
        person,
        facet_id: facet_id.into(),
        facet_key: facet_key(person, facet_id),
        display_name: format!("Mira · {facet_id}"),
        avatar: Default::default(),
    }
}

fn stamping(lab: &Lab, turn: Id, author_facet: FacetStamp) -> TurnStampFacetArgs {
    TurnStampFacetArgs {
        room: lab.room.id,
        turn,
        author_facet: Some(author_facet),
        addressed_facets: vec![],
    }
}

fn facets(lab: &mut Lab, who: LetIn, turns: &[Id]) -> Vec<TurnFacetRow> {
    let args = TurnFacetsArgs {
        room: lab.room.id,
        turns: turns.to_vec(),
    };
    let out: TurnFacetsOut = lab.done(Some(who.key), verbs::READ_TURN_FACETS, &args);
    assert!(!out.cut);
    out.rows
}

fn named(row: &TurnFacetRow) -> Vec<(Id, &str)> {
    row.addressed_facets
        .iter()
        .map(|facet| (facet.person, facet.facet_id.as_str()))
        .collect()
}

#[test]
fn each_mira_is_addressed_by_her_own_handle_and_each_turn_says_which_of_them_spoke() {
    let mut lab = house();
    let (writer, mira) = (lab.person("writer"), lab.person("mira"));
    let her = mira.person.0;
    let mut asked = Vec::new();
    for facet_id in ["lab", "daily"] {
        let placing = to(&lab, &[&format!("@mira:{facet_id}")]);
        let posted = lab.post(Some(writer.key), placing, "how does it go?");
        let read = lab.read_turn(Some(writer.key), posted.turn).turn.unwrap();
        assert_eq!(read.row.addressed_to, [her]);
        let rows = facets(&mut lab, writer, &[posted.turn]);
        assert_eq!(
            (rows.len(), named(&rows[0]), &rows[0].author_facet),
            (1, vec![(her, facet_id)], &None)
        );
        asked.push(posted.turn);
    }
    let plain = to(&lab, &["@mira"]);
    let plain = lab.post(Some(writer.key), plain, "and you?").turn;
    assert!(facets(&mut lab, writer, &[plain]).is_empty());

    for facet_id in ["lab", "daily"] {
        let said = lab.say(Some(mira.key), "well").turn;
        let args = stamping(&lab, said, stamp(her, facet_id));
        let row: TurnFacetRow = lab.done(Some(mira.key), verbs::TURN_STAMP_FACET, &args);
        assert_eq!(
            (row.author_person, row.author_facet.clone()),
            (her, args.author_facet.clone())
        );
        let again: TurnFacetRow = lab.done(Some(mira.key), verbs::TURN_STAMP_FACET, &args);
        assert_eq!(again, row);
        asked.push(said);
    }
    let rows = facets(&mut lab, writer, &[]);
    assert_eq!(
        rows.iter()
            .map(|row| row.turn)
            .collect::<std::collections::BTreeSet<_>>(),
        asked.iter().copied().collect()
    );
    let keys: Vec<Id> = rows
        .iter()
        .filter_map(|row| row.author_facet.as_ref())
        .map(|facet| facet.facet_key)
        .collect();
    assert_eq!(keys.len(), 2);
    assert_ne!(keys[0], keys[1]);
}

#[test]
fn a_stamp_is_the_authors_own_facet_and_is_never_changed() {
    let mut lab = house();
    let (writer, mira) = (lab.person("writer"), lab.person("mira"));
    let her = mira.person.0;
    let said = lab.say(Some(mira.key), "well").turn;
    let good = stamping(&lab, said, stamp(her, "lab"));
    let no = |lab: &mut Lab, who: Who, args: &TurnStampFacetArgs| {
        lab.assert_refused(who, verbs::TURN_STAMP_FACET, args, words::INVALID_FACET);
    };
    // Neither another member nor the Owner says who spoke.
    no(&mut lab, Some(writer.key), &good);
    no(&mut lab, None, &good);
    let mut forged = stamp(her, "lab");
    forged.facet_key = facet_key(her, "daily");
    for facet in [forged, stamp(writer.person.0, "lab"), stamp(her, "Lab")] {
        let args = stamping(&lab, said, facet);
        no(&mut lab, Some(mira.key), &args);
    }
    let unaddressed = FacetMention {
        person: writer.person.0,
        facet_id: "x".into(),
        handle: "writer:x".into(),
    };
    let args = TurnStampFacetArgs {
        addressed_facets: vec![unaddressed],
        ..good.clone()
    };
    no(&mut lab, Some(mira.key), &args);
    assert!(lab.rows(&kinds::TURN_FACET).is_empty());

    let _: TurnFacetRow = lab.done(Some(mira.key), verbs::TURN_STAMP_FACET, &good);
    let other = stamping(&lab, said, stamp(her, "daily"));
    no(&mut lab, Some(mira.key), &other);
    assert_eq!(
        facets(&mut lab, writer, &[said])[0].author_facet,
        good.author_facet
    );
}

#[test]
fn what_names_no_facet_posts_nothing_and_a_stream_keeps_the_facets_it_began_with() {
    let mut lab = house();
    let (writer, mira) = (lab.person("writer"), lab.person("mira"));
    let who = Some(writer.key);
    for (handle, word) in [
        ("@mira:Lab!", words::INVALID_FACET),
        ("@nobody:lab", words::NOT_IN_ROOM),
    ] {
        let post = turn(to(&lab, &[handle]), "hello");
        lab.assert_refused(who, verbs::TURN_POST, &post, word);
    }
    assert_eq!(lab.head(), None);

    let placing = to(&lab, &["@mira:lab"]);
    let stream = lab.begin(who, placing);
    lab.append(who, stream, "a long thought");
    let ended: StreamEnded = lab.done(who, verbs::STREAM_FINISH, &StreamEndArgs { stream });
    let posted = ended.posted.expect("a turn").turn;
    let rows = facets(&mut lab, mira, &[posted]);
    assert_eq!(named(&rows[0]), [(mira.person.0, "lab")]);
}

#[test]
fn the_facets_of_a_turn_are_shown_with_it_and_go_with_it() {
    let mut lab = house();
    let writer = lab.person("writer");
    lab.person("mira");
    let placing = to(&lab, &["@mira:lab"]);
    let posted = lab.post(Some(writer.key), placing, "hello").turn;
    let here = lab.room;
    let other = lab.make_room(world("another"));
    lab.enter(other);
    let args = TurnFacetsArgs {
        room: here.id,
        turns: vec![posted],
    };
    let out: TurnFacetsOut = lab.done(None, verbs::READ_TURN_FACETS, &args);
    assert!(out.rows.is_empty());
    lab.enter(here);
    assert_eq!(lab.rows(&kinds::TURN_FACET).len(), 1);
    lab.erase_turn(posted);
    assert!(lab.rows(&kinds::TURN_FACET).is_empty());
    assert!(facets(&mut lab, writer, &[posted]).is_empty());
}

/// At each place, and for each reader, a turn's facets are given exactly where `talk.read.turn` gives the turn.
#[test]
fn the_facets_of_a_private_threads_turn_are_shown_where_the_turn_is() {
    let (mut lab, a, b) = room_with_two_members();
    let (room, trunk) = (lab.room.id, lab.room.place);
    let root = lab.say(Some(a.key), "the anchor").turn;
    let at = inside(world("home"), "only a");
    lab.private_thread(at, [a]);
    let inner: Posted = lab.done_at(
        at,
        Some(a.key),
        verbs::TURN_POST,
        &turn(thread_tip(room, root), "within"),
    );
    for (place, said) in [(trunk, root), (at, inner.turn)] {
        let args = stamping(&lab, said, stamp(a.person.0, "lab"));
        let _: TurnFacetRow = lab.done_at(place, Some(a.key), verbs::TURN_STAMP_FACET, &args);
    }

    let mut seen = Vec::new();
    for (name, who) in [("a", Some(a.key)), ("b", Some(b.key)), ("owner", None)] {
        for (place, here) in [(trunk, "room"), (at, "thread")] {
            let mut all = Vec::new();
            for said in [root, inner.turn] {
                let asked = ReadTurnArgs { room, turn: said };
                let turn_is = match lab.call_at(place, who, verbs::READ_TURN, &asked) {
                    answer @ CallAnswer::Done { .. } => {
                        let out = done(answer, &verbs::READ_TURN).0;
                        decode::<RelayTurnRead>(&out).turn.is_some()
                    }
                    _ => false,
                };
                let args = TurnFacetsArgs {
                    room,
                    turns: vec![said],
                };
                let out: TurnFacetsOut = lab.done_at(place, who, verbs::READ_TURN_FACETS, &args);
                assert_eq!(!out.rows.is_empty(), turn_is, "{name} at the {here}");
                all.extend(out.rows);
            }
            let args = TurnFacetsArgs {
                room,
                turns: vec![],
            };
            let mut every: TurnFacetsOut = lab.done_at(place, who, verbs::READ_TURN_FACETS, &args);
            every.rows.sort_by_key(|row| row.turn);
            all.sort_by_key(|row| row.turn);
            assert_eq!(every.rows, all, "{name} at the {here}");
            seen.push((name, here, all.iter().any(|row| row.turn == inner.turn)));
        }
    }
    assert!(seen.contains(&("a", "thread", true)));
    assert!(
        seen.iter()
            .all(|(name, here, inner)| !inner || (*name != "b" && *here == "thread")),
        "{seen:?}"
    );
}
