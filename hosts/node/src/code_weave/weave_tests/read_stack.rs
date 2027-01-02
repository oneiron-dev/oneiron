//! L0 to L3 over the same vault a writer edits.

use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::code_weave::git_object::{MODE_EXEC, MODE_FILE};
use crate::code_weave::read_stack::bm25::{CodeIndex, Reindexed};
use crate::code_weave::read_stack::graph::*;
use crate::code_weave::read_stack::pattern::ast_grep;
use crate::code_weave::read_stack::snapshot::*;
use crate::code_weave::read_stack::syntax::Language;
use crate::code_weave::weave::*;

const MATH: &str = concat!(
    "//! Sums.\n",
    "\n",
    "/// Adds.\n",
    "pub fn add(a: u32, b: u32) -> u32 {\n",
    "    a + b\n",
    "}\n",
    "\n",
    "/// Doubles.\n",
    "pub fn twice(a: u32) -> u32 {\n",
    "    add(a, a)\n",
    "}\n",
    "\n",
    "pub struct Total(pub u32);\n",
    "\n",
    "impl Total {\n",
    "    pub fn grow(&mut self, by: u32) {\n",
    "        self.0 = add(self.0, by);\n",
    "    }\n",
    "}\n",
);
const SHOP: &str = concat!(
    "use crate::math::{Total, twice as double};\n",
    "\n",
    "pub fn price(n: u32) -> u32 {\n",
    "    double(n)\n",
    "}\n",
    "\n",
    "pub fn bill(total: &mut Total) {\n",
    "    total.grow(price(2));\n",
    "}\n",
);
const MAIN: &str = concat!(
    "mod math;\n",
    "mod shop;\n",
    "use shop::bill;\n",
    "\n",
    "fn main() {\n",
    "    bill(&mut math::Total(0));\n",
    "}\n",
    "\n",
    "fn idle() {}\n",
);

fn tree() -> (CodeWeave, FrontierId) {
    let mut weave = vault();
    let act = agent("ada", "start", 1);
    for (path, text) in [
        ("src/math.rs", MATH),
        ("src/shop.rs", SHOP),
        ("src/main.rs", MAIN),
        ("notes/plan.md", "# Plan\nadd more\n"),
    ] {
        weave
            .write_file(path, MODE_FILE, text.as_bytes(), &act)
            .unwrap();
    }
    weave
        .bring_in([("logo.bin", MODE_FILE, &b"\0add"[..])], &act)
        .unwrap();
    let at = weave.commit("start", None, &act).unwrap();
    (weave, at)
}

fn names(listed: Vec<Named>) -> Vec<String> {
    listed
        .into_iter()
        .map(|one| {
            if one.folder {
                format!("{}/", one.name)
            } else {
                one.name
            }
        })
        .collect()
}

#[test]
fn code_weave_l0_a_tree_has_one_name_and_nine_reads_and_an_overlay_that_never_reaches_it() {
    let (mut weave, first) = tree();
    weave
        .rename(
            "src/shop.rs",
            "src/store.rs",
            &agent("bo", "a better name", 2),
        )
        .unwrap();
    weave
        .set_mode("src/main.rs", MODE_EXEC, &agent("bo", "run it", 2))
        .unwrap();
    weave
        .write_file(
            "src/store.rs",
            MODE_FILE,
            SHOP.replace("price(2)", "price(3)").as_bytes(),
            &agent("bo", "three", 2),
        )
        .unwrap();
    let second = weave
        .commit("the store", None, &agent("bo", "commit", 2))
        .unwrap();
    assert_eq!(
        live_hash(&weave).unwrap(),
        GraphFs::of_frontier(&weave, second).unwrap().fork_hash()
    );

    let was = GraphFs::of_frontier(&weave, first).unwrap();
    let mut fs = GraphFs::pinned(&weave, was.fork_hash()).unwrap();
    assert_eq!(
        (fs.frontier(), fs.fork_hash(), fs.dirty_hash()),
        (first, was.fork_hash(), was.fork_hash())
    );
    assert!(matches!(
        GraphFs::pinned(&weave, ForkHash([0; 32])),
        Err(WeaveError::NoSuchFork(_))
    ));

    // stat, list_dir, read_file, read_range, find_glob, grep, tree
    assert!(
        matches!(fs.stat("src/math.rs").unwrap(), Stat::File { mode: MODE_FILE, len, dirty: false, .. } if len == MATH.len() as u64)
    );
    assert_eq!(fs.stat("src").unwrap(), Stat::Folder { files: 3 });
    assert!(fs.stat("sr").is_err() && fs.list_dir("src/math.rs").is_err());
    assert_eq!(
        names(fs.list_dir("").unwrap()),
        ["logo.bin", "notes/", "src/"]
    );
    assert_eq!(fs.read_file("src/shop.rs").unwrap(), SHOP.as_bytes());
    let lines = fs.read_range("src/shop.rs", 3, 4).unwrap();
    assert_eq!(
        (lines.text.as_str(), lines.total),
        ("pub fn price(n: u32) -> u32 {\n    double(n)\n", 9)
    );
    assert_eq!(fs.read_range("src/shop.rs", 9, 99).unwrap().text, "}\n");
    assert_eq!(fs.read_range("src/shop.rs", 50, 60).unwrap().text, "");
    assert!(fs.read_range("logo.bin", 1, 1).is_err());
    assert_eq!(
        fs.find_glob("**/{math,main}.rs"),
        ["src/main.rs", "src/math.rs"]
    );
    let find = |fs: &GraphFs<'_>, query: Grep| {
        fs.grep(&query)
            .unwrap()
            .hits
            .into_iter()
            .map(|hit| format!("{}:{}:{}", hit.path, hit.line, hit.column))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        find(
            &fs,
            Grep {
                text: "ADD".into(),
                any_case: true,
                whole_word: true,
                glob: Some("**/*.rs".into()),
                ..Grep::default()
            }
        ),
        ["src/math.rs:4:7", "src/math.rs:10:4", "src/math.rs:17:17"]
    );
    assert_eq!(
        find(
            &fs,
            Grep {
                text: "add".into(),
                whole_word: true,
                ..Grep::default()
            }
        )
        .len(),
        4,
        "the text in the binary file is none"
    );
    let cut = fs
        .grep(&Grep {
            text: "fn".into(),
            most: 2,
            ..Grep::default()
        })
        .unwrap();
    assert_eq!((cut.hits.len(), cut.cut), (2, true));
    assert_eq!(
        names(fs.tree("", 2).unwrap()),
        [
            "logo.bin",
            "notes/",
            "notes/plan.md",
            "src/",
            "src/main.rs",
            "src/math.rs",
            "src/shop.rs"
        ]
    );
    assert_eq!(
        names(fs.tree("", 1).unwrap()),
        ["logo.bin", "notes/", "src/"]
    );

    // file_history follows the document through its rename; diff_snapshots says it moved.
    let now = GraphFs::of_frontier(&weave, second).unwrap();
    let past: Vec<(String, String)> = now
        .file_history("src/store.rs")
        .unwrap()
        .into_iter()
        .map(|past| (past.path, past.message))
        .collect();
    assert_eq!(
        past,
        [
            ("src/store.rs".to_owned(), "the store".to_owned()),
            ("src/shop.rs".to_owned(), "start".to_owned())
        ]
    );
    let diff: BTreeMap<String, Difference> =
        was.diff_snapshots(&now).unwrap().into_iter().collect();
    assert_eq!(diff.len(), 2);
    assert_eq!(
        diff["src/store.rs"],
        Difference::Changed {
            moved_from: Some("src/shop.rs".into()),
            mode: None,
            hunks: Some(vec![Hunk {
                base: (7, 8),
                new: (7, 8)
            }])
        }
    );
    assert_eq!(
        diff["src/main.rs"],
        Difference::Changed {
            moved_from: None,
            mode: Some((MODE_FILE, MODE_EXEC)),
            hunks: Some(Vec::new())
        }
    );

    // The overlay: every verb sees it, and the snapshot, its name and its history do not.
    fs.overlay_write("src/math.rs", MODE_FILE, b"pub fn sub() {}\n")
        .unwrap();
    fs.overlay_write("new/file.rs", MODE_FILE, b"fn added() {}\n")
        .unwrap();
    fs.overlay_remove("src/shop.rs").unwrap();
    assert!(
        fs.overlay_write("src", MODE_FILE, b"").is_err()
            && fs.overlay_write("src/main.rs/x", MODE_FILE, b"").is_err(),
        "a file is no folder"
    );
    assert!(matches!(
        fs.stat("src/math.rs").unwrap(),
        Stat::File {
            dirty: true,
            len: 16,
            ..
        }
    ));
    assert_eq!(
        names(fs.list_dir("").unwrap()),
        ["logo.bin", "new/", "notes/", "src/"]
    );
    assert!(fs.read_file("src/shop.rs").is_err());
    assert_eq!(
        find(
            &fs,
            Grep {
                text: "fn sub".into(),
                ..Grep::default()
            }
        ),
        ["src/math.rs:1:4"]
    );
    let changes: Vec<(String, bool)> = was
        .diff_snapshots(&fs)
        .unwrap()
        .into_iter()
        .map(|(path, change)| (path, matches!(change, Difference::Changed { .. })))
        .collect();
    assert_eq!(
        changes,
        [
            ("new/file.rs".to_owned(), false),
            ("src/math.rs".to_owned(), true),
            ("src/shop.rs".to_owned(), false)
        ]
    );
    assert_eq!(fs.fork_hash(), was.fork_hash());
    assert_ne!(fs.dirty_hash(), was.fork_hash());
    fs.overlay_clear();
    assert_eq!(
        (fs.dirty_hash(), fs.read_file("src/math.rs").unwrap()),
        (was.fork_hash(), MATH.as_bytes().to_vec())
    );
    drop(fs);
    assert_eq!(
        GraphFs::pinned(&weave, was.fork_hash())
            .unwrap()
            .read_file("src/shop.rs")
            .unwrap(),
        SHOP.as_bytes()
    );
}

#[test]
fn code_weave_l0_the_name_of_a_tree_is_its_manifest_and_nothing_else() {
    let a = ("a", MODE_FILE, [1; 32]);
    let b = ("b", MODE_FILE, [2; 32]);
    assert_eq!(
        ForkHash::of([a, b]),
        ForkHash::of([b, a]),
        "in the order of the paths"
    );
    for other in [
        vec![a],
        vec![a, ("b", MODE_EXEC, [2; 32])],
        vec![a, ("b", MODE_FILE, [3; 32])],
        vec![a, ("c", MODE_FILE, [2; 32])],
    ] {
        assert_ne!(ForkHash::of(other), ForkHash::of([a, b]));
    }
    // The same tree by another road: another vault, other acts, one name.
    let (one, at) = tree();
    let (two, then) = tree();
    assert_eq!(
        GraphFs::of_frontier(&one, at).unwrap().fork_hash(),
        GraphFs::of_frontier(&two, then).unwrap().fork_hash()
    );
}

#[test]
fn code_weave_l1_l2_words_rank_symbols_and_an_update_reads_only_what_changed() {
    let (mut weave, first) = tree();
    let mut index = CodeIndex::default();
    let all = index
        .update(&GraphFs::of_frontier(&weave, first).unwrap())
        .unwrap();
    assert_eq!(
        (
            all.files_read,
            all.files_kept,
            all.chunks_kept,
            all.chunks_dropped
        ),
        (5, 0, 0, 0)
    );
    let best = |index: &CodeIndex, query: &str| {
        index
            .search(query, 3)
            .into_iter()
            .map(|found| found.qualified)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        best(&index, "add")[0],
        "add",
        "a name counts for more than a mention in a body"
    );
    assert_eq!(best(&index, "total grow")[0], "Total::grow");
    let price = index.search("price", 1).remove(0);
    assert_eq!(
        (
            price.path.as_str(),
            price.span.first_line,
            price.span.last_line
        ),
        ("src/shop.rs", 3, 5)
    );
    assert!(index.search("nowhere", 9).is_empty());

    let act = agent("bo", "work", 2);
    weave
        .write_file(
            "src/math.rs",
            MODE_FILE,
            MATH.replace("    a + b\n", "    b + a\n").as_bytes(),
            &act,
        )
        .unwrap();
    let second = weave.commit("one function", None, &act).unwrap();
    let one = index
        .update(&GraphFs::of_frontier(&weave, second).unwrap())
        .unwrap();
    assert_eq!(
        one,
        Reindexed {
            files_read: 1,
            files_kept: 4,
            chunks_indexed: 1,
            chunks_kept: 5,
            chunks_dropped: 1
        },
        "one function changed"
    );

    weave.rename("src/math.rs", "src/sums.rs", &act).unwrap();
    let third = weave.commit("a rename", None, &act).unwrap();
    let moved = index
        .update(&GraphFs::of_frontier(&weave, third).unwrap())
        .unwrap();
    assert_eq!(
        (moved.chunks_indexed, moved.chunks_dropped),
        (0, 0),
        "a file that moved has no new piece"
    );
    assert_eq!(index.search("sums add", 1)[0].path, "src/sums.rs");
    assert_eq!(
        index
            .update(&GraphFs::of_frontier(&weave, third).unwrap())
            .unwrap()
            .files_read,
        0
    );

    // An index taken along reads as one made new.
    let mut fresh = CodeIndex::default();
    fresh
        .update(&GraphFs::of_frontier(&weave, third).unwrap())
        .unwrap();
    for query in ["add", "total", "price n u32", "plan", "main bill"] {
        assert_eq!(index.search(query, 99), fresh.search(query, 99), "{query}");
    }
    let found = ast_grep(
        &GraphFs::of_frontier(&weave, third).unwrap(),
        "pub fn $NAME($$$ARGS) -> $RET",
        Language::Rust,
    )
    .unwrap();
    let seen: Vec<(&str, &str, usize)> = found
        .iter()
        .map(|(path, one)| {
            (
                path.as_str(),
                one.captures["NAME"].text.as_str(),
                one.span.first_line,
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("src/shop.rs", "price", 3),
            ("src/sums.rs", "add", 4),
            ("src/sums.rs", "twice", 9)
        ]
    );
}

#[test]
fn code_weave_l3_a_symbol_stays_on_its_code_through_edits_above_edits_within_and_renames() {
    let (mut weave, first) = tree();
    let graph = CodeGraph::of_frontier(&weave, first).unwrap();
    let twice = graph.named("src/math.rs", "twice").unwrap();
    let anchor = twice.anchor.unwrap();
    let code = "/// Doubles.\npub fn twice(a: u32) -> u32 {\n    add(a, a)\n}";
    assert_eq!(anchor.text(&weave, None).unwrap(), code);

    let act = agent("bo", "work", 2);
    let above = MATH
        .replace(
            "//! Sums.\n",
            "//! Sums, and more of them.\n//! Another line.\n",
        )
        .replace("/// Doubles.", "pub fn just_before() {}\n\n/// Doubles.");
    weave
        .write_file("src/math.rs", MODE_FILE, above.as_bytes(), &act)
        .unwrap();
    weave.rename("src/math.rs", "lib/sums.rs", &act).unwrap();
    assert_eq!(
        anchor.text(&weave, None).unwrap(),
        code,
        "what was typed above and just before it is not in it"
    );
    let within = above
        .replace("    add(a, a)\n}", "    let b = a;\n    add(a, b)\n}")
        .replace("fn twice", "fn double");
    weave
        .write_file("lib/sums.rs", MODE_FILE, within.as_bytes(), &act)
        .unwrap();
    assert_eq!(
        anchor.text(&weave, None).unwrap(),
        code.replace("    add(a, a)", "    let b = a;\n    add(a, b)")
            .replace("twice", "double"),
        "what was typed in it is, its own new name too"
    );
    weave
        .write_file(
            "lib/sums.rs",
            MODE_FILE,
            within.replace("/// Doubles.\n", "").as_bytes(),
            &act,
        )
        .unwrap();
    assert!(
        anchor
            .text(&weave, None)
            .unwrap()
            .starts_with("pub fn double"),
        "its first letter is gone and its place is not"
    );

    let second = weave.commit("moved", None, &act).unwrap();
    let Entry::Document { version, .. } =
        weave.frontier(first).unwrap().entries["src/math.rs"].clone()
    else {
        panic!("a document")
    };
    assert_eq!(
        anchor.text(&weave, Some(&version)).unwrap(),
        code,
        "and the older version reads as it did"
    );
    let later = CodeGraph::of_frontier(&weave, second).unwrap();
    assert_eq!(
        later.named("lib/sums.rs", "add").unwrap().id,
        graph.named("src/math.rs", "add").unwrap().id,
        "the same symbol at another path"
    );

    weave
        .write_file("lib/sums.rs", MODE_FILE, b"", &act)
        .unwrap();
    assert_eq!(anchor.text(&weave, None), None, "nothing of it is left");
}

#[test]
fn code_weave_l3_edges_say_who_calls_imports_uses_and_holds_what() {
    let (weave, first) = tree();
    let graph = CodeGraph::of_frontier(&weave, first).unwrap();
    let said = |node: &Node| match node {
        Node::File(path) => path.clone(),
        Node::Symbol(id) => graph.symbol(*id).unwrap().qualified.clone(),
    };
    let edges = |kind| {
        graph
            .edges()
            .into_iter()
            .filter(|edge| edge.kind == kind)
            .map(|edge| format!("{} > {}", said(&edge.from), said(&edge.to)))
            .collect::<BTreeSet<_>>()
    };
    let set = |said: &[&str]| {
        said.iter()
            .map(|one| (*one).to_owned())
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(
        edges(EdgeKind::Calls),
        set(&[
            "twice > add",
            "Total::grow > add",
            "price > twice",
            "bill > price",
            "bill > Total::grow",
            "main > bill",
            "main > Total"
        ])
    );
    assert_eq!(
        edges(EdgeKind::Imports),
        set(&[
            "src/shop.rs > src/math.rs",
            "src/shop.rs > Total",
            "src/shop.rs > twice",
            "src/main.rs > src/shop.rs",
            "src/main.rs > bill"
        ])
    );
    assert_eq!(
        edges(EdgeKind::Refs),
        set(&["bill > Total", "Total > Total", "main > math"]),
        "the impl names its type"
    );
    assert!(
        edges(EdgeKind::Defines).is_superset(&set(&["src/math.rs > add", "Total > Total::grow"]))
    );
    assert!(
        graph.edges().iter().all(|edge| edge.among == 1),
        "every name here means one symbol"
    );
}

#[test]
fn code_weave_l3_an_impact_counts_what_a_change_reaches_with_the_shortest_chain_to_each() {
    let (weave, first) = tree();
    let graph = CodeGraph::of_frontier(&weave, first).unwrap();
    let id = |path: &str, name: &str| graph.named(path, name).unwrap().id;
    let add = id("src/math.rs", "add");
    let impact = graph.impact(&[add]);
    let (twice, price, bill, main) = (
        id("src/math.rs", "twice"),
        id("src/shop.rs", "price"),
        id("src/shop.rs", "bill"),
        id("src/main.rs", "main"),
    );
    let grow = id("src/math.rs", "Total::grow");
    assert_eq!(impact.symbols, [twice, grow, price, bill, main].into());
    assert_eq!(
        impact.files,
        ["src/main.rs", "src/math.rs", "src/shop.rs"]
            .map(str::to_owned)
            .into()
    );
    let chain = |to| {
        impact
            .calls
            .iter()
            .find(|chain| chain.last() == Some(&Node::Symbol(to)))
            .unwrap()
            .clone()
    };
    assert_eq!(
        chain(main),
        [add, grow, bill, main].map(Node::Symbol),
        "by the method, one step nearer than by twice and price"
    );
    let files = |names: &[&str]| {
        names
            .iter()
            .map(|name| Node::File((*name).to_owned()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        impact.imports,
        [
            files(&["src/math.rs", "src/shop.rs"]),
            files(&["src/math.rs", "src/shop.rs", "src/main.rs"])
        ]
    );
    assert!(
        graph
            .impact(&[id("src/main.rs", "idle")])
            .symbols
            .is_empty()
    );
    assert!(
        impact
            .ranked
            .iter()
            .all(|(node, _)| *node != Node::Symbol(add))
    );
}

/// The rank by plain repetition, every node stepped every round: what the push must come near to.
fn by_iteration(graph: &CodeGraph, start: &Node, settings: PushSettings) -> BTreeMap<Node, f64> {
    let users = graph.users_weighed(settings.same_file);
    let mut waits: BTreeMap<Node, f64> = [(start.clone(), 1.0)].into();
    let mut rank: BTreeMap<Node, f64> = BTreeMap::new();
    for _ in 0..400 {
        let mut next: BTreeMap<Node, f64> = BTreeMap::new();
        for (node, mass) in waits {
            let users = users.get(&node).map_or(&[][..], Vec::as_slice);
            let stays = if users.is_empty() {
                mass
            } else {
                settings.stop * mass
            };
            *rank.entry(node).or_default() += stays;
            for (user, weight) in users {
                *next.entry(user.clone()).or_default() += (mass - stays) * weight;
            }
        }
        waits = next;
    }
    rank
}

#[test]
fn code_weave_l3_forward_push_keeps_its_mass_comes_near_the_exact_rank_and_favours_the_same_file() {
    let (weave, first) = tree();
    let graph = CodeGraph::of_frontier(&weave, first).unwrap();
    let id = |path: &str, name: &str| Node::Symbol(graph.named(path, name).unwrap().id);
    let add = id("src/math.rs", "add");
    for enough in [1e-2, 1e-4, 1e-8] {
        let settings = PushSettings {
            enough,
            ..PushSettings::default()
        };
        let pushed = graph.push(std::slice::from_ref(&add), settings);
        let (rank, waits): (f64, f64) = (pushed.rank.values().sum(), pushed.waiting.values().sum());
        assert!(
            (rank + waits - 1.0).abs() < 1e-12,
            "no mass is made or lost"
        );
        let exact = by_iteration(&graph, &add, settings);
        for (node, exact) in &exact {
            let near = pushed.rank.get(node).copied().unwrap_or(0.0);
            assert!(
                near <= exact + 1e-9 && exact - near <= waits + 1e-9,
                "{node:?}: {near} of {exact}, {waits} waits"
            );
        }
        assert!(pushed.pushes as f64 <= 1.0 / (settings.stop * enough));
    }
    // One function calls `add` in its own file and one in another: the near one ranks higher, and not without the boost.
    let mut weave = vault();
    let act = agent("ada", "start", 1);
    weave
        .write_file(
            "a.rs",
            MODE_FILE,
            b"pub fn add() {}\nfn near() { add() }\n",
            &act,
        )
        .unwrap();
    weave
        .write_file(
            "b.rs",
            MODE_FILE,
            b"use crate::a::add;\nfn far() { add() }\n",
            &act,
        )
        .unwrap();
    let at = weave.commit("two", None, &act).unwrap();
    let graph = CodeGraph::of_frontier(&weave, at).unwrap();
    let id = |path: &str, name: &str| Node::Symbol(graph.named(path, name).unwrap().id);
    let rank = |same_file| {
        graph
            .push(
                &[id("a.rs", "add")],
                PushSettings {
                    same_file,
                    ..PushSettings::default()
                },
            )
            .rank
    };
    let (boosted, plain) = (rank(1.5), rank(1.0));
    let (near, far) = (id("a.rs", "near"), id("b.rs", "far"));
    assert!(
        (boosted[&near] / boosted[&far] - 1.5).abs() < 1e-9
            && (plain[&near] - plain[&far]).abs() < 1e-9
    );
}

#[test]
fn code_weave_l3_a_script_follows_its_imports_by_path() {
    let mut weave = vault();
    let act = agent("ada", "start", 1);
    weave
        .write_file(
            "web/lib/sum.ts",
            MODE_FILE,
            b"export const sum = (a: number) => { return a }\n",
            &act,
        )
        .unwrap();
    weave
        .write_file(
            "web/other/sum.ts",
            MODE_FILE,
            b"export function sum() {}\n",
            &act,
        )
        .unwrap();
    let app = b"import { sum as total } from './lib/sum.js'\n\
        export function run() { return `${total(1)}` }\n";
    weave
        .write_file("web/app.ts", MODE_FILE, app, &act)
        .unwrap();
    let at = weave.commit("web", None, &act).unwrap();
    let graph = CodeGraph::of_frontier(&weave, at).unwrap();
    let id = |path: &str, name: &str| graph.named(path, name).unwrap().id;
    assert_eq!(
        graph.impact(&[id("web/lib/sum.ts", "sum")]).symbols,
        [id("web/app.ts", "run")].into()
    );
    assert!(
        graph
            .impact(&[id("web/other/sum.ts", "sum")])
            .symbols
            .is_empty(),
        "the other function of that name is not touched"
    );
}
