//! Two facets of one reader: frames apart, and of what recall finds, each is shown its own and what its sharing says.

use crate::fixtures::build;
use crate::set_up::{Fills, SHELF, home, note, rows_in, section, step};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::carry::facet_policy::{MemorySharingMode, facet_key};
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::RowKey;
use forms_recall_ranking::{AskArgs, Reply, Served};
use pack_context_board::facet_overlay::BoardFacetOverlay;
use pack_context_board::forms::{BuildArgs, BuildCall, FrameAnswer, Part, ViewAsked};
use pack_context_board::{kinds, verbs, words};
use proofs_host::{Vault, decode, openings::overlaid, refused};
use std::sync::{Arc, Mutex};

fn facet(person: Id, facet_id: &str, memory_sharing: MemorySharingMode) -> BoardFacetOverlay {
    BoardFacetOverlay {
        core_person: person,
        facet_id: facet_id.into(),
        facet_key: facet_key(person, facet_id),
        display_name: format!("Mira · {facet_id}"),
        role_prompt: "Be kind.".into(),
        skill_filter: None,
        memory_sharing,
        policy_revision: 1,
    }
}

fn of(plain: BuildArgs, facet: Option<BoardFacetOverlay>) -> BuildCall {
    BuildCall {
        plain,
        view: Some(ViewAsked {
            facet,
            ..ViewAsked::default()
        }),
    }
}

fn query() -> BuildArgs {
    BuildArgs {
        message: Some("orchard".into()),
        ..step("orchard", Part::Query, None)
    }
}

fn served(key: &RowKey, place: Place) -> Served {
    Served {
        key: key.clone(),
        version: Id::of(crate::fixtures::TEST, &[b"served"]),
        kind: proofs_test_client::kinds::NOTE,
        place,
        sources: vec![],
        sources_not_shown: 0,
        score: 1.0,
        parts: vec![],
        text: "orchard".into(),
        occurred: None,
        learned: Moment(1),
    }
}

/// A vault whose recall answers `found` whatever it is asked, and keeps what it was asked.
fn recalling(found: &Arc<Mutex<Vec<Served>>>, asked: &Arc<Mutex<Vec<AskArgs>>>) -> Vault {
    let (found, asked) = (found.clone(), asked.clone());
    let recall = pack_recall_ranking::declaration();
    let body = overlaid(
        &recall,
        pack_recall_ranking::body(),
        move |_, verb, _, _, input, _| {
            if *verb != pack_recall_ranking::verbs::ASK {
                return None;
            }
            asked
                .lock()
                .unwrap()
                .push(decode(&decode::<ActInput>(input).args));
            let rows = found.lock().unwrap().clone();
            Some(Ok(crate::support::answer(&Reply {
                rows,
                ..Reply::default()
            })))
        },
    );
    crate::support::installed(build(pack_context_board::body()).with_pack(recall, body))
}

#[test]
fn a_facet_is_recalled_its_own_and_its_persons_notes_as_its_sharing_says_and_never_a_siblings() {
    use MemorySharingMode::*;
    let (found, asked) = (Arc::default(), Arc::default());
    let mut v = recalling(&found, &asked);
    let mira = v.owner_person().0;
    let own = |facet_id: &str| Place {
        facet: Axis::One(facet_key(mira, facet_id)),
        ..home()
    };
    let places = [home(), own("lab"), own("daily")];
    let notes = places.map(|place| note(&mut v, "orchard", place));
    *found.lock().unwrap() = notes
        .iter()
        .zip(places)
        .map(|(key, place)| served(key, place))
        .collect();
    let [core, lab, daily] = notes;

    for (facet_id, mode, shown, inside) in [
        (
            "lab",
            SharedCoreReadOnlyLocalWrite,
            vec![&core, &lab],
            vec![home(), own("lab")],
        ),
        (
            "daily",
            SharedCoreReadWrite,
            vec![&core, &daily],
            vec![home(), own("daily")],
        ),
        ("lab", IsolatedNotes, vec![&lab], vec![own("lab")]),
    ] {
        asked.lock().unwrap().clear();
        let call = of(query(), Some(facet(mira, facet_id, mode)));
        let answer: FrameAnswer = v.owner(verbs::FRAME_PEEK, &call, home());
        let lines = &section(&answer.plain, "memories").lines;
        assert_eq!(
            lines
                .iter()
                .filter_map(|line| line.row.as_ref())
                .collect::<Vec<_>>(),
            shown,
            "{facet_id} {mode:?}"
        );
        assert_eq!(asked.lock().unwrap()[0].inside, inside);
    }
    let whole: FrameAnswer = v.owner(verbs::FRAME_PEEK, &of(query(), None), home());
    assert_eq!(section(&whole.plain, "memories").lines.len(), 3);
}

#[test]
fn two_miras_keep_two_frames_of_one_step_and_a_facet_of_nobody_here_is_refused() {
    let mut v = crate::set_up::vault(&[(SHELF, Fills::Notes)]);
    note(&mut v, "plant the bulbs", home());
    let mira = v.owner_person().0;
    let plain = step("one step", Part::State, Some(SHELF));
    let shared = MemorySharingMode::SharedCoreReadWrite;
    let calls = [None, Some("lab"), Some("daily")].map(|facet_id| {
        of(
            plain.clone(),
            facet_id.map(|facet_id| facet(mira, facet_id, shared)),
        )
    });
    let mut frames = Vec::new();
    for call in &calls {
        let built: FrameAnswer = v.owner(verbs::FRAME_BUILD, call, home());
        let again: FrameAnswer = v.owner(verbs::FRAME_BUILD, call, home());
        assert_eq!(again.plain.frame, built.plain.frame);
        frames.push(built.plain.frame.expect("a kept frame"));
    }
    assert!(frames[0] != frames[1] && frames[1] != frames[2] && frames[0] != frames[2]);
    assert_eq!(rows_in(&mut v, &kinds::FRAME), 3);

    let lab = facet(mira, "lab", shared);
    let another = facet(Id::of(crate::fixtures::TEST, &[b"lin"]), "lab", shared);
    let forged = BoardFacetOverlay {
        facet_key: facet_key(mira, "daily"),
        ..lab
    };
    for facet in [another, forged] {
        let call = of(plain.clone(), Some(facet));
        assert_eq!(
            refused(v.owner_answer(verbs::FRAME_PEEK, &call, home())).word,
            words::INPUT_UNREADABLE
        );
    }
}

#[test]
fn a_view_asked_before_facets_reads_as_one_with_none_and_a_broken_facet_is_no_facet_at_all() {
    let none = ViewAsked {
        explain: true,
        ..ViewAsked::default()
    };
    let old = postcard::to_allocvec(&none).unwrap();
    assert_eq!(postcard::from_bytes::<ViewAsked>(&old).unwrap(), none);
    let some = ViewAsked {
        facet: Some(facet(
            Id::of(crate::fixtures::TEST, &[b"mira"]),
            "lab",
            MemorySharingMode::IsolatedNotes,
        )),
        ..none.clone()
    };
    let new = postcard::to_allocvec(&some).unwrap();
    assert_eq!(new[..old.len()], old);
    assert_eq!(postcard::from_bytes::<ViewAsked>(&new).unwrap(), some);
    for cut in old.len() + 1..new.len() {
        assert!(
            postcard::from_bytes::<ViewAsked>(&new[..cut]).is_err(),
            "cut at {cut}"
        );
    }
    let said = serde_json::json!({ "explain": true });
    assert_eq!(serde_json::from_value::<ViewAsked>(said).unwrap(), none);
}
