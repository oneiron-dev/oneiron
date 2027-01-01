use crate::set_up::*;
use core_pack_api::Answer;
use core_pack_api::base::Id;
use core_pack_api::rows::memory::WriterClass;
use core_pack_api::rows::scope::level;
use pack_recall_ranking::forms::{AskArgs, Served, Step, StoredVector};
use pack_recall_ranking::verbs;
use proofs_host::Steps;
use proofs_host::linking_pack::{KIND_NODE, node};

#[test]
fn a_served_row_carries_its_stored_vector_only_where_the_caller_asks() {
    let steps = Steps::default();
    let mut vault = opened_with_links_behind(&steps);
    let kept = embedded([0.6, -0.8]);
    let named = ("n1", "a heron by the weir");
    let at_home = (home(), level::PRIVATE);
    let heron = node_with_vector(&mut vault, &steps, None, named, at_home, &kept);
    node(&mut vault, "n2", "a heron in flight", home());
    let asked = |include_vectors, rows| AskArgs {
        kinds: vec![KIND_NODE],
        rows,
        include_vectors,
        ..light("heron")
    };
    for not_asked in [None, Some(false)] {
        let reply = ask(&mut vault, &asked(not_asked, None));
        assert_eq!((reply.rows.len(), reply.vectors), (2, None));
    }
    let both = ask(&mut vault, &asked(Some(true), None));
    let first = step(&mut vault, None, Step::Search(asked(Some(true), Some(1))));
    let next = step(&mut vault, first.handle.clone(), Step::Continue);
    let whole = step(&mut vault, first.handle.clone(), expand(&heron));
    for (reply, rows) in [(both, 2), (first, 1), (next, 1), (whole, 1)] {
        let of = |row: &Served| (row.key == heron).then(|| kept.clone());
        let vectors: Vec<Option<StoredVector>> = reply.rows.iter().map(of).collect();
        assert_eq!((reply.rows.len(), reply.vectors), (rows, Some(vectors)));
    }
}

#[test]
fn a_row_the_readers_view_cuts_never_shows_its_vector_or_its_writer() {
    let steps = Steps::default();
    let mut vault = opened_with_links_behind(&steps);
    let (seen, near) = (embedded([0.6, 0.8]), embedded([1.0, 0.0]));
    let mut heron = |origin, at, kept| {
        let named = (origin, "a heron by the weir");
        node_with_vector(&mut vault, &steps, None, named, at, kept)
    };
    let shown = heron("n1", (home(), level::PRIVATE), &seen);
    let hidden = [
        heron("n2", (elsewhere(), level::PRIVATE), &near),
        heron("n3", (home(), level::SEALED), &near),
    ];
    let member = vault.let_in("member-d", Some(home()));
    let asked = AskArgs {
        effort: Some("high".into()),
        kinds: vec![KIND_NODE],
        seeds: hidden.to_vec(),
        vector: Some(near.vector.clone()),
        vector_space: Some(near.space),
        include_vectors: Some(true),
        ..light("heron")
    };
    let owners = ask(&mut vault, &asked);
    let members = ask_by(&mut vault, Some(member.key), &asked);
    for row in &hidden {
        assert_eq!(owners.stored_vector_of(row), Some(&near), "{owners:?}");
    }
    assert_eq!(served(&members), [&shown]);
    assert!(members.cut.is_empty());
    assert_eq!(members.vectors, Some(vec![Some(seen)]));

    let all_of_it = (Some((near.vector, near.space)), Some(WriterClass::Human));
    for row in hidden {
        for (who, told) in [(None, all_of_it.clone()), (Some(member.key), (None, None))] {
            let row = row.clone();
            steps.next(verbs::ASK, move |call| {
                let vector = call.core.memory().stored_vector(call.view, &row);
                let writer = call.core.row_writer_class(call.view, &row);
                Ok(Answer {
                    output: postcard::to_allocvec(&(vector, writer)).expect("plain data"),
                    ..Answer::default()
                })
            });
            let read: (Option<(Vec<f32>, Id)>, Option<WriterClass>) =
                at_home(&mut vault, who, verbs::ASK, &light(""));
            assert_eq!(read, told);
        }
    }
}

#[test]
fn a_vector_leg_shortlists_by_prefix_and_returns_only_full_scores() {
    use pack_recall_ranking::arms;
    use pack_recall_ranking::forms::{ArmAsked, ArmRows};
    use serde_json::json;

    let steps = Steps::default();
    let mut vault = opened_with_links_behind(&steps);
    let space = embedded([1.0, 0.0]).space;
    let [first, best, other] = [
        (("n1", "first"), vec![1.0, 0.0, 0.0]),
        (("n2", "best"), vec![1.0, 0.25, 1.0]),
        (("n3", "other"), vec![1.0, 1.0, 0.0]),
    ]
    .map(|(named, vector)| {
        let at = (home(), level::PRIVATE);
        let kept = StoredVector { vector, space };
        node_with_vector(&mut vault, &steps, None, named, at, &kept)
    });
    let vector = Some(vec![1.0, 0.0, 1.0]);
    let mut read = |dims: &str, size: &str| -> ArmRows {
        let asked = ArmAsked {
            vector: vector.clone(),
            vector_space: Some(space),
            with: [
                ("fast_dims".into(), dims.into()),
                ("shortlist_k".into(), size.into()),
            ]
            .into(),
            ..ArmAsked::default()
        };
        vault.owner_at(arms::VECTOR, &asked, home())
    };
    let exact = read("0", "1").rows;
    let keys = exact.iter().map(|row| &row.key);
    assert!(keys.eq([&best, &first, &other]));
    assert_eq!(read("2", "1").rows, exact[1..2]);
    assert_eq!(read("2", "2").rows, exact[..2]);
    assert_eq!(read("2", "0").rows, exact);
    assert_eq!(read("3", "1").rows, exact);

    let leg = json!({"read": "recall.arm.vector", "with": {"fast_dims":"2", "shortlist_k":"1"}});
    let asked = AskArgs {
        vector,
        vector_space: Some(space),
        ..by_leg("", leg)
    };
    let reply = ask(&mut vault, &asked);
    assert_eq!(served(&reply), [&first]);
}

#[test]
fn only_vector_legs_accept_whole_prefix_and_shortlist_sizes() {
    use pack_recall_ranking::words;
    use proofs_host::refused;
    use serde_json::json;

    let mut vault = opened();
    for (arm, with) in [
        ("recall.arm.vector", json!({"fast_dims": "-1"})),
        ("recall.arm.vector", json!({"shortlist_k": "1.5"})),
        ("recall.arm.words", json!({"fast_dims": "1"})),
    ] {
        let args = by_leg("heron", json!({"read": arm, "with": with}));
        let refusal = refused(ask_answer(&mut vault, None, &args, home()));
        assert_eq!(refusal.word, words::PLAN_UNFIT);
    }
}
