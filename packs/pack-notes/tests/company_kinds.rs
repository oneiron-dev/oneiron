//! One kind's name in two companies of one world. A company is a project of the vault: each keeps its own
//! registration, and a listed note has the defaults of its own place, wherever the list is asked.

mod laboratory;

use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET_AT_ROW};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use laboratory::*;
use pack_notes::forms::*;
use pack_notes::note_kinds::Level;
use pack_notes::{keys, kinds, verbs, words};
use proofs_host::{LetIn, done, refused};

const BRIEF: &str = "brief";

struct Companies {
    n: Notes,
    root: Place,
    acme: Place,
    birch: Place,
}

fn companies() -> Companies {
    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();
    let root = core_vault::log::log_place();
    let acme = n.v.start_project("Acme", root.world);
    let birch = n.v.start_project("Birch", root.world);
    Companies {
        n,
        root,
        acme,
        birch,
    }
}

impl Companies {
    fn at(&mut self, at: Place) -> &mut Notes {
        self.n.at = at;
        &mut self.n
    }

    fn register(&mut self, level: Level, at: Place) {
        let _: KindNamed = self
            .at(at)
            .call(None, verbs::KIND_REGISTER, &kind(BRIEF, level));
    }

    /// The kind's level as it is listed at a place, to the Owner or a member.
    fn level(&mut self, who: Who, at: Place) -> Option<Level> {
        let kinds: Vec<KindSeen> = self.at(at).call(who, verbs::KIND_LIST, &Nothing {});
        kinds
            .into_iter()
            .find(|one| one.kind == BRIEF)
            .map(|one| one.level)
    }

    fn write(&mut self, who: Who, title: &str, at: Place) -> Id {
        self.at(at).write(who, &note(BRIEF, title, title))
    }

    fn list(&mut self, who: Who, at: Place, count: u32, order: ListOrder) -> Vec<Id> {
        let (count, order) = (Some(count), Some(order));
        let args = ListArgs {
            count,
            order,
            ..ListArgs::default()
        };
        let seen: Vec<NoteSeen> = self.at(at).call(who, verbs::LIST, &args);
        seen.into_iter().map(|note| note.note).collect()
    }

    /// The key of the kind's registration at exactly this place.
    fn row(&mut self, at: Place) -> RowKey {
        let rows = self.n.v.rows_and_reopen().into_iter();
        let mut rows = rows.filter(|(key, row)| key.table == kinds::KIND && row.place == at);
        rows.next().unwrap().0
    }

    fn set_level(&mut self, level: &str, at: Place) {
        let slot = RowSlot {
            key: keys::KIND_LEVEL,
            kind: kinds::KIND,
            row: self.row(at),
            person: None,
        };
        let value = Value::Text(level.into());
        let set = RowSlotValue { at: slot, value };
        done(self.n.v.owner_answer(SET_AT_ROW, &set, at), &SET_AT_ROW);
    }
}

/// A sibling's registration is nobody else's; the root's is everybody's until a company makes its own.
#[test]
fn a_registration_at_the_root_keeps_its_key_and_stands_for_a_company_that_made_none() {
    let mut c = companies();
    let (root, acme, birch) = (c.root, c.acme, c.birch);
    c.register(Level::WriterOnly, acme);
    for away in [birch, root] {
        assert_eq!(c.level(None, away), None);
        let word = c
            .at(away)
            .no(None, verbs::CREATE, &note(BRIEF, "Plan", "Plan"));
        assert_eq!(word, words::KIND_UNKNOWN);
    }
    c.register(Level::Vault, root);
    assert_eq!(
        c.row(root),
        RowKey::new(kinds::KIND, BRIEF.as_bytes().to_vec())
    );
    c.set_level("explicit_only", root);
    assert_eq!(c.level(None, birch), Some(Level::ExplicitOnly));
    assert_eq!(c.level(None, acme), Some(Level::WriterOnly));
    let at_root = c.write(None, "House plan", root);
    let at_birch = c.write(None, "Birch plan", birch);
    c.register(Level::Relationship, birch);
    let written = ListOrder::Written;
    assert_eq!(
        c.list(None, root, 8, written),
        [at_birch],
        "a note keeps its place's own level"
    );
    let named = ListArgs {
        kind: Some(BRIEF.into()),
        ..ListArgs::default()
    };
    let by_name: Vec<NoteSeen> = c.at(root).call(None, verbs::LIST, &named);
    let by_name: Vec<Id> = by_name.iter().map(|one| one.note).collect();
    assert_eq!(by_name, [at_birch, at_root]);

    // The same defaults again write nothing; others are refused. A kind archived in one company stands in the rest.
    c.register(Level::Relationship, birch);
    let other = kind(BRIEF, Level::Vault);
    assert_eq!(
        c.at(birch).no(None, verbs::KIND_REGISTER, &other),
        words::REFUSED_BY_RULE
    );
    let key = c.row(acme);
    let archive = KindNamed { kind: BRIEF.into() };
    let _: KindNamed = c.at(acme).call(None, verbs::KIND_ARCHIVE, &archive);
    c.at(acme)
        .no(None, verbs::CREATE, &note(BRIEF, "Plan", "Plan"));
    c.write(None, "Birch goes on", birch);
    c.register(Level::WriterOnly, acme);
    assert_eq!(
        (c.row(acme), c.level(None, acme)),
        (key, Some(Level::WriterOnly))
    );
    c.write(None, "Acme again", acme);
}

/// The Owner's page over both companies holds what each place's level shows him, filled from older notes, by the
/// order asked; a lead registers and reads at their own company alone.
#[test]
fn the_owners_page_leaves_out_what_a_second_lead_keeps_for_himself_and_is_filled_from_older_notes()
{
    let mut c = companies();
    let (root, acme, birch) = (c.root, c.acme, c.birch);
    c.register(Level::Vault, acme);
    let [ada, bob, cal]: [LetIn; 3] =
        [("Ada", acme), ("Bob", birch), ("Cal", birch)].map(|(label, at)| {
            let who = c.n.v.let_in(label, Some(at));
            c.n.v.seat_on_project(at, who.person);
            who
        });
    let holder = Holder::person(bob.person);
    c.n.v
        .give(holder, None, &[verbs::KIND_REGISTER], Reach::At(birch));
    assert_eq!(
        c.level(Some(bob), birch),
        None,
        "the sibling's row is not shown to him"
    );
    let _: KindNamed =
        c.at(birch)
            .call(Some(bob), verbs::KIND_REGISTER, &kind(BRIEF, Level::Vault));
    let owners = c.write(None, "The Owner's", birch);
    let [one, two] = ["Acme one", "Acme two"].map(|title| c.write(Some(ada), title, acme));
    let his = c.write(Some(bob), "Birch one", birch);
    let (written, edited) = (ListOrder::Written, ListOrder::Edited);
    assert_eq!(c.list(None, root, 8, written), [his, two, one, owners]);
    c.set_level("writer_only", birch);
    let text = "at dusk".into();
    let _: Edited = c
        .at(acme)
        .call(Some(ada), verbs::EDIT, &EditArgs { note: one, text });
    for (order, page) in [(written, [two, one, owners]), (edited, [one, two, owners])] {
        for count in [1, 2, 3, 8] {
            let shown = &page[..page.len().min(count)];
            assert_eq!(
                c.list(None, root, count as u32, order),
                shown,
                "{order:?} {count}"
            );
        }
    }
    assert_eq!(c.list(Some(bob), birch, 8, written), [his]);
    assert!(c.list(Some(cal), birch, 8, written).is_empty());
    for (who, away) in [(ada, birch), (bob, acme)] {
        refused(
            c.n.v
                .call_as(&who.key, verbs::LIST, &ListArgs::default(), away),
        );
        refused(c.n.v.call_as(&who.key, verbs::KIND_LIST, &Nothing {}, away));
    }
}
