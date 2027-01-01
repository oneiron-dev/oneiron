//! A repeated write can leave its lineage under an older stamp. The winning
//! row still needs its own sources for erase propagation on both machines.

use crate::tests::{Copy, NOTE, Vault, exchange, memo, memo_kind, note_key, world};
use core_memory::{SideRows, erase_statement, lineage_of, put_table_row, redact};
use core_rows::store::{Draft, RowKey, View};

fn card(c: &mut Copy, at: u64, shown: impl Fn(&RowKey) -> bool, sources: &[RowKey]) {
    let view = c.view();
    let kind = c.kinds.get(&NOTE).unwrap();
    let draft = Draft::of(
        note_key("card"),
        NOTE,
        world("w1"),
        &format!("numbers at {at}"),
    );
    let batch = put_table_row(
        &view,
        SideRows(&view),
        &shown,
        kind,
        &c.cx(at),
        draft,
        sources,
    )
    .unwrap();
    c.write(at, batch);
}

#[test]
fn the_winning_write_keeps_its_sources_in_both_delivery_orders_even_after_redaction() {
    let v = Vault::of(&["a", "b"]);
    let key = note_key("card");
    for (a_first, redacted) in [(true, false), (false, false), (false, true), (true, true)] {
        let mut a = Copy::new("a", true, true);
        let mut b = Copy::new("b", true, true);
        let [s, u, n] = [(1, "s"), (2, "u"), (3, "n")].map(|(at, name)| {
            let (key, batch) = memo(&a, at, name, &format!("the memo {name}"));
            a.write(at, batch);
            key
        });
        card(&mut a, 10, |_| true, &[s.clone(), u.clone()]);
        exchange(&v, &a, &mut b);
        card(&mut b, 20, |_| true, std::slice::from_ref(&n));
        // The writer sees S but not U. The prior lineage must survive the edit.
        card(
            &mut a,
            30,
            |k| if redacted { k == &s } else { k != &u },
            std::slice::from_ref(&s),
        );
        if redacted {
            let batch =
                redact(&a.view(), &memo_kind(), &a.cx(31), &n, "[redacted]".into()).unwrap();
            a.write(31, batch);
        }
        let (first, second) = if a_first {
            (&mut a, &mut b)
        } else {
            (&mut b, &mut a)
        };
        exchange(&v, first, second);
        exchange(&v, second, first);
        let [left, right] = [&a, &b].map(|c| {
            let view = c.view();
            let row = view.get(&key).unwrap();
            assert_eq!(row.read::<String>().as_deref(), Some("numbers at 30"));
            let lin = lineage_of(&view, &key).unwrap();
            for source in [&s, &u] {
                assert!(lin.sources.contains_key(source));
                assert!(erase_statement(&view, source).keys().contains(&key));
            }
            if !redacted {
                assert!(!lin.sources.contains_key(&n));
            }
            lin
        });
        if !redacted {
            assert_eq!(left.sources, right.sources);
        } else if !a_first {
            assert_eq!(left.sealed, None);
        }
    }
}
