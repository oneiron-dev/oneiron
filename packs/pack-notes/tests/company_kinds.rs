//! One kind's name in two companies of one world. A company is a project of the vault: each keeps its own
//! registration, and a listed note has the defaults of its own place, wherever the list is asked.

mod laboratory;

use core_gate::core_body::part_a::setting::SET_AT_ROW;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use laboratory::*;
use pack_notes::forms::*;
use pack_notes::note_kinds::Level;
use pack_notes::{keys, kinds, verbs, words};
use proofs_host::{done, log_place};

const BRIEF: &str = "brief";

fn companies() -> (Notes, Place, Place, Place) {
    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();
    let root = log_place();
    let [acme, birch] = ["Acme", "Birch"].map(|name| n.v.start_project(name, root.world));
    (n, root, acme, birch)
}

impl Notes {
    fn at(&mut self, at: Place) -> &mut Self {
        self.at = at;
        self
    }
    fn register(&mut self, who: Who, at: Place, level: Level) {
        let _: KindNamed = self
            .at(at)
            .call(who, verbs::KIND_REGISTER, &kind(BRIEF, level));
    }
    fn level(&mut self, who: Who, at: Place) -> Option<Level> {
        let kinds: Vec<KindSeen> = self.at(at).call(who, verbs::KIND_LIST, &Nothing {});
        kinds.into_iter().find(|k| k.kind == BRIEF).map(|k| k.level)
    }
    fn brief(&mut self, who: Who, title: &str, at: Place) -> Id {
        self.at(at).write(who, &note(BRIEF, title, title))
    }
    fn page(&mut self, who: Who, at: Place, count: u32, order: ListOrder) -> Vec<Id> {
        let args = ListArgs {
            count: Some(count),
            order: Some(order),
            ..Default::default()
        };
        self.at(at)
            .list(who, &args)
            .iter()
            .map(|row| row.note)
            .collect()
    }
    fn row(&mut self, at: Place) -> RowKey {
        let rows = self.v.rows_and_reopen();
        let mut found = rows
            .into_iter()
            .filter(|(key, row)| key.table == kinds::KIND && row.place == at);
        let key = found.next().unwrap().0;
        assert!(found.next().is_none());
        key
    }
    fn set_level(&mut self, level: &str, at: Place) {
        let row = self.row(at);
        let answer = self
            .at(at)
            .set_kind(&row, keys::KIND_LEVEL, Value::Text(level.into()));
        done(answer, &SET_AT_ROW);
    }
}

#[test]
fn a_registration_at_the_root_keeps_its_key_and_stands_for_a_company_that_made_none() {
    let (mut n, root, acme, birch) = companies();
    n.register(None, acme, Level::WriterOnly);
    for away in [birch, root] {
        assert_eq!(n.level(None, away), None);
        let word = n
            .at(away)
            .no(None, verbs::CREATE, &note(BRIEF, "Plan", "Plan"));
        assert_eq!(word, words::KIND_UNKNOWN);
    }
    n.register(None, root, Level::Vault);
    assert_eq!(
        n.row(root),
        RowKey::new(kinds::KIND, BRIEF.as_bytes().to_vec())
    );
    n.set_level("explicit_only", root);
    assert_eq!(n.level(None, birch), Some(Level::ExplicitOnly));
    assert_eq!(n.level(None, acme), Some(Level::WriterOnly));
    let at_root = n.brief(None, "House plan", root);
    let at_birch = n.brief(None, "Birch plan", birch);
    n.register(None, birch, Level::Relationship);
    let written = ListOrder::Written;
    assert_eq!(
        n.page(None, root, 8, written),
        [at_birch],
        "a note keeps its place's own level"
    );
    let named = ListArgs {
        kind: Some(BRIEF.into()),
        ..ListArgs::default()
    };
    let by_name = n.at(root).list(None, &named);
    let by_name: Vec<Id> = by_name.iter().map(|one| one.note).collect();
    assert_eq!(by_name, [at_birch, at_root]);

    n.register(None, birch, Level::Relationship);
    let other = kind(BRIEF, Level::Vault);
    assert_eq!(
        n.at(birch).no(None, verbs::KIND_REGISTER, &other),
        words::REFUSED_BY_RULE
    );
    let key = n.row(acme);
    let archive = KindNamed { kind: BRIEF.into() };
    let _: KindNamed = n.at(acme).call(None, verbs::KIND_ARCHIVE, &archive);
    n.at(acme)
        .no(None, verbs::CREATE, &note(BRIEF, "Plan", "Plan"));
    n.brief(None, "Birch goes on", birch);
    n.register(None, acme, Level::WriterOnly);
    assert_eq!(
        (n.row(acme), n.level(None, acme)),
        (key, Some(Level::WriterOnly))
    );
    n.brief(None, "Acme again", acme);
}

#[test]
fn the_owners_page_leaves_out_what_a_second_lead_keeps_for_himself_and_is_filled_from_older_notes()
{
    let (mut n, root, acme, birch) = companies();
    n.register(None, acme, Level::Vault);
    let [ada, bob, cal] = [("Ada", acme), ("Bob", birch), ("Cal", birch)].map(|(label, at)| {
        let who = n.v.let_in(label, Some(at));
        n.v.seat_on_project(at, who.person);
        who
    });
    n.at(birch).grant(bob, &[verbs::KIND_REGISTER]);
    assert_eq!(n.level(Some(bob), birch), None);
    n.register(Some(bob), birch, Level::Vault);
    let owners = n.brief(None, "The Owner's", birch);
    let [one, two] = ["Acme one", "Acme two"].map(|title| n.brief(Some(ada), title, acme));
    let his = n.brief(Some(bob), "Birch one", birch);
    let (written, edited) = (ListOrder::Written, ListOrder::Edited);
    assert_eq!(n.page(None, root, 8, written), [his, two, one, owners]);
    n.set_level("writer_only", birch);
    let text = "at dusk".into();
    let _: Edited = n
        .at(acme)
        .call(Some(ada), verbs::EDIT, &EditArgs { note: one, text });
    for (order, page) in [(written, [two, one, owners]), (edited, [one, two, owners])] {
        for count in [1, 2, 3, 8] {
            let shown = &page[..page.len().min(count)];
            assert_eq!(
                n.page(None, root, count as u32, order),
                shown,
                "{order:?} {count}"
            );
        }
    }
    assert_eq!(n.page(Some(bob), birch, 8, written), [his]);
    assert!(n.page(Some(cal), birch, 8, written).is_empty());
    for (who, away) in [(ada, birch), (bob, acme)] {
        let away = n.at(away);
        away.no(Some(who), verbs::LIST, &ListArgs::default());
        away.no(Some(who), verbs::KIND_LIST, &Nothing {});
    }
}
