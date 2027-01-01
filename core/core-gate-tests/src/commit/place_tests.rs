use super::words::OUTSIDE_THE_PLACE;
use crate::laboratory::{
    Device, Lab, declared, done, grant_of, pack_of, refused, table, world, writes,
};
use core_base::register::Name;
use core_decls::grant::powers;
use core_decls::schedule::{JobDecl, When};
use core_pack_api::Answer;
use core_rows::store::{Batch, Draft, Expectation, Expected, RowKey, View};

const SHELF: Name = Name::new("shelf");
const BOOK: Name = Name::new("shelf.book");
const PUT_AT: Name = Name::new("shelf.put_at");
const TIDY: Name = Name::new("shelf.tidy");

fn book(name: &str) -> RowKey {
    RowKey::new(BOOK, name.as_bytes().to_vec())
}

fn shelf() -> (Lab, Device) {
    let mut d = declared(SHELF, &[]);
    d.kinds.push(table(&BOOK));
    d.verbs = vec![writes(&SHELF, &PUT_AT), writes(&SHELF, &TIDY)];
    d.jobs.push(
        JobDecl::new(
            TIDY,
            When::Every {
                period_ms: 3_600_000,
            },
        )
        .under_power(powers::WORK),
    );
    d.grant_asked.powers.insert(powers::WORK);

    let pack = pack_of(d, |run| {
        let mut batch = Batch::new();
        if run.verb == &TIDY {
            for (key, row) in run.view.scan(&BOOK, b"") {
                let tidied = RowKey::new(BOOK, [b"tidied ", key.as_slice()].concat());
                batch = batch.put(Draft::of(tidied, BOOK, row.place, &true));
                if key == b"plant" {
                    batch = batch.put(Draft::of(book("planted"), BOOK, world("elsewhere"), &true));
                }
            }
        } else {
            let (name, probe): (String, Option<Expectation>) = run.args();
            if let Some(probe) = probe {
                batch = batch.expect(probe.key, probe.is);
            }
            batch = batch.put(Draft::of(book(&name), BOOK, run.cx.place, &name));
        }
        Ok(Answer {
            batch,
            ..Answer::default()
        })
    });
    let mut lab = Lab::with_packs(vec![pack]);
    let bob = lab.let_in("Bob", &[]);
    let mut give = grant_of(bob.holder(), &[PUT_AT]);
    give.reach = core_grant::Reach::At(world("home"));
    lab.owner(Name::new("grant.give"), &give);
    (lab, bob)
}

#[test]
fn a_packs_expectation_at_a_key_it_neither_writes_nor_was_shown_tells_nothing() {
    let (mut lab, bob) = shelf();
    let (_, receipt) =
        done(lab.call_at(&bob, PUT_AT, &("atlas", None::<Expectation>), world("home")));
    let key = super::receipt_key(&receipt.id);
    assert!(lab.rows().get(&key).is_some());
    for is in [Expected::Present, Expected::Absent] {
        let probe = Some(Expectation {
            key: key.clone(),
            is,
        });
        let result = lab.call_at(&bob, PUT_AT, &("probe", probe), world("home"));
        assert_eq!(refused(result).word, crate::words::NOT_YOUR_TABLE);
        assert!(lab.rows().get(&book("probe")).is_none());
    }
}

#[test]
fn a_job_at_the_vaults_level_writes_no_new_row_at_a_place_its_view_served_nothing_at() {
    let (mut lab, bob) = shelf();
    done(lab.call_at(&bob, PUT_AT, &("plant", None::<Expectation>), world("home")));
    let mut refusals = lab.tick().refused;
    lab.clock += 3_700_000;
    refusals.extend(lab.tick().refused);
    assert!(
        refusals.iter().any(|r| r.word == OUTSIDE_THE_PLACE),
        "{refusals:?}"
    );
    let rows = lab.rows();
    assert_eq!(rows.get(&book("plant")).unwrap().place, world("home"));
    assert!(rows.get(&book("planted")).is_none());
    assert!(
        rows.get(&book("tidied plant")).is_none(),
        "the batch is atomic"
    );
}
