//! The vector the vault keeps of a row, beside the row where the caller asks for it; and of no row its reader is not
//! given.

use crate::set_up::*;
use core_pack_api::Answer;
use core_pack_api::base::Id;
use core_pack_api::rows::memory::WriterClass;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;
use pack_recall_ranking::forms::{AskArgs, Served, Step, StoredVector};
use pack_recall_ranking::verbs;
use proofs_host::linking_pack::{KIND_NODE, node};
use proofs_host::{Steps, decode, done};

/// The very vector and the space it was made in, and nothing for a row that has none; each next step of a search goes on
/// with it. A caller who does not ask is told of none.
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

/// Two rows the member is not given, one of a world she does not reach and one above her band, have the words and the very
/// vector she asks with, and she names them both: her reply holds neither, nor a vector of either. Nor does the core
/// tell a body that acts for her of their vector or of who wrote them. The Owner is told all of it.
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
    let rows: Vec<&RowKey> = members.rows.iter().map(|row| &row.key).collect();
    assert_eq!((rows, &members.cut), (vec![&shown], &Vec::new()));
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
            let answer = ask_answer(&mut vault, who, &light(""), home());
            let read: (Option<(Vec<f32>, Id)>, Option<WriterClass>) =
                decode(&done(answer, &verbs::ASK).0);
            assert_eq!(read, told);
        }
    }
}
