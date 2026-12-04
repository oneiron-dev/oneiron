//! The lineage beside a row is decided by which write that row is, on every path of a unit's receive: two machines
//! put a card, put it again with nothing added to its lineage, redact a source and exchange, in random orders. After
//! every step the lineage of each standing card names every source its words came from, and the erase of any of
//! them takes the card, on both machines.

use crate::behind::units_for_peer;
use crate::tests::{Copy, NOTE, Vault, memo, memo_kind, mid, note_key, pack_kinds, world};
use core_memory::{SideRows, erase_statement, lineage_of, put_table_row, redact};
use core_rows::store::{Draft, KindDecl, RowKey, View};
use std::collections::{BTreeMap, BTreeSet};

fn note_decl() -> KindDecl {
    pack_kinds().into_iter().find(|kind| kind.name == NOTE).expect("the note's kind")
}

/// The card on `c`, written at `at` from `from` by an act shown only what `shown` names: a put again that adds
/// nothing to the lineage where `shown` leaves sources of it out. The words it gives the card: `text`.
fn put_card(c: &mut Copy, at: u64, text: &str, shown: &BTreeSet<RowKey>, from: &[RowKey]) -> bool {
    let view = c.view();
    let card = Draft::of(note_key("card"), NOTE, world("w1"), &text.to_string());
    let shown = |key: &RowKey| shown.contains(key);
    match put_table_row(&view, SideRows(&view), &shown, &note_decl(), &c.cx(at), card, from) {
        Ok(batch) => {
            c.write(at, batch);
            true
        }
        Err(_) => false,
    }
}

/// On `c`: the card that stands, if any, names in its lineage every source its words came from (`words`, by the
/// card's text), and the erase of each of them takes it.
fn covers(c: &Copy, name: &str, words: &BTreeMap<String, BTreeSet<RowKey>>, step: &str) {
    let view = c.view();
    let Some(row) = view.get(&note_key("card")) else { return };
    let text = row.read::<String>().expect("the card reads");
    let from = &words[&text];
    let lineage = lineage_of(&view, &note_key("card")).unwrap_or_else(|| panic!("on {name} after {step} the card {text:?} stands with no lineage"));
    for source in from {
        assert!(lineage.sources.contains_key(source), "on {name} after {step} the card {text:?} stands beside a lineage without {source:?}: {lineage:?}");
        assert!(erase_statement(&view, source).keys().contains(&note_key("card")), "on {name} after {step} the erase of {source:?} misses the card {text:?}");
    }
}

/// A small generator of the steps, the same on every run for one seed.
struct Draw(u64);

impl Draw {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

fn steps(seed: u64) {
    let mut draw = Draw(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let v = Vault::of(&["a", "b"]);
    let mut c = [Copy::new("a", true, true), Copy::new("b", true, true)];
    let names = ["a", "b"];
    let mut sources = Vec::new();
    for (at, origin) in [(1, "s"), (2, "u"), (3, "n"), (4, "x")] {
        let (key, batch) = memo(&c[0], at, origin, &format!("the memo {origin}"));
        c[0].write(at, batch);
        sources.push(key);
    }
    let all: BTreeSet<RowKey> = sources.iter().cloned().collect();
    let to_b = units_for_peer(&c[0].view(), &v.machines, &v.full(mid("b")), None);
    c[1].take_all(&v, mid("a"), &to_b);
    let mut words: BTreeMap<String, BTreeSet<RowKey>> = BTreeMap::new();
    let mut redacted: [BTreeSet<RowKey>; 2] = Default::default();
    let mut at = 10;
    let mut log = Vec::new();
    for _ in 0..10 {
        at += 10;
        let m = draw.below(2) as usize;
        let step = match draw.below(4) {
            // A put from some of the sources, shown all: the lineage is these sources.
            0 => {
                let from: Vec<RowKey> = sources.iter().filter(|_| draw.below(2) == 0).cloned().collect();
                let from = if from.is_empty() { vec![sources[draw.below(4) as usize].clone()] } else { from };
                let text = format!("the card at {at} on {}", names[m]);
                if put_card(&mut c[m], at, &text, &all, &from) {
                    words.insert(text, from.iter().cloned().collect());
                }
                format!("a put on {} from {from:?}", names[m])
            }
            // A put again from one source, by an act shown that source alone: it adds nothing to the lineage, which
            // keeps its older stamp (need HEALTH-PUT-AGAIN).
            1 => {
                let one = sources[draw.below(4) as usize].clone();
                let text = format!("the card again at {at} on {}", names[m]);
                if put_card(&mut c[m], at, &text, &BTreeSet::from([one.clone()]), std::slice::from_ref(&one)) {
                    words.insert(text, BTreeSet::from([one.clone()]));
                }
                format!("a put again on {} from {one:?}", names[m])
            }
            // A source redacted on one machine: a lineage that arrives naming it is sealed there (ME-7).
            2 => {
                let one = sources[draw.below(4) as usize].clone();
                if redacted[m].insert(one.clone()) {
                    let batch = redact(&c[m].view(), &memo_kind(), &c[m].cx(at), &one, "[redacted]".into()).expect("the redaction");
                    c[m].write(at, batch);
                }
                format!("a redaction on {} of {one:?}", names[m])
            }
            // One machine takes what the other holds.
            _ => {
                let (from, to) = (1 - m, m);
                let units = units_for_peer(&c[from].view(), &v.machines, &v.full(mid(names[to])), None);
                c[to].take_all(&v, mid(names[from]), &units);
                format!("{} takes from {}", names[to], names[from])
            }
        };
        log.push(step);
        let said = format!("seed {seed}: {}", log.join("; "));
        for (n, copy) in names.iter().zip(&c) {
            covers(copy, n, &words, &said);
        }
    }
}

#[test]
fn in_any_order_of_puts_redactions_and_exchanges_a_standing_row_names_every_source_of_its_words() {
    for seed in 1..=300 {
        steps(seed);
    }
}

/// The path before the join of two writes (the reading of run 3, HIGH): A holds the card it wrote again from S
/// alone (its lineage {S, U} under the older stamp); N is redacted on A; B's older write from N arrives. A's row
/// stands, so its own lineage stays beside it, never B's sealed {N} alone, and the erase of S takes the card on A.
#[test]
fn a_lineage_sealed_on_arrival_never_replaces_the_lineage_of_the_row_that_stands() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, true), Copy::new("b", true, true));
    let mut sources = Vec::new();
    for (at, origin) in [(1, "s"), (2, "u"), (3, "n")] {
        let (key, batch) = memo(&a, at, origin, &format!("the memo {origin}"));
        a.write(at, batch);
        sources.push(key);
    }
    let [s, u, n] = [sources[0].clone(), sources[1].clone(), sources[2].clone()];
    let all: BTreeSet<RowKey> = sources.iter().cloned().collect();
    assert!(put_card(&mut a, 10, "from S and U", &all, &[s.clone(), u.clone()]));
    b.take_all(&v, mid("a"), &units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None));
    assert!(put_card(&mut b, 20, "from N", &all, std::slice::from_ref(&n)));
    assert!(put_card(&mut a, 30, "from S", &BTreeSet::from([s.clone()]), std::slice::from_ref(&s)));
    let batch = redact(&a.view(), &memo_kind(), &a.cx(31), &n, "[redacted]".into()).expect("the redaction");
    a.write(31, batch);
    a.take_all(&v, mid("b"), &units_for_peer(&b.view(), &v.machines, &v.full(mid("a")), None));
    let view = a.view();
    assert_eq!(view.get(&note_key("card")).and_then(|r| r.read::<String>()).as_deref(), Some("from S"), "A's later write stands");
    let lineage = lineage_of(&view, &note_key("card")).expect("the card's lineage");
    assert!(lineage.sources.contains_key(&s) && lineage.sources.contains_key(&u), "A's own lineage stays beside its row: {lineage:?}");
    assert_eq!(lineage.sealed, None, "the card is not closed for a source its words never came from");
    assert!(erase_statement(&view, &s).keys().contains(&note_key("card")), "the erase of S takes the card on A");
    // On B the redaction of N seals B's own card from N; A's row then lands and B's sealed lineage is joined to its.
    b.take_all(&v, mid("a"), &units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None));
    let on_b = lineage_of(&b.view(), &note_key("card")).expect("the card's lineage on B");
    assert!(on_b.sources.contains_key(&s) && on_b.sources.contains_key(&u), "B names what A's words came from: {on_b:?}");
    assert!(erase_statement(&b.view(), &s).keys().contains(&note_key("card")), "the erase of S takes the card on B");
}
