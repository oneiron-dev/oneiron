//! A pack's kind that turns `Holders`, and back, by an upgrade: the word sums move its records out of the open facet,
//! and back, in the moment of the Owner's `pack.accept_upgrade`, never at the open of the build that links it.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_decls::grant::powers;
use core_decls::pack::keys::ASK_ON_EVERY_UPGRADE;
use core_decls::setting::Value;
use core_gate::core_body::part_a::memory::{SEARCH, SearchHit, SearchQuery};
use core_memory::index::term_id;
use core_pack::verbs::ACCEPT_UPGRADE;
use core_pack_api::{ActInput, Version};
use core_rows::memory::TABLE_RECORD;
use core_rows::store::{KindDecl, ReaderRule, RowKey, Shape, View};
use laboratory::*;

const SIGHTING: Name = Name::new("fieldbook.sighting");
const MARGIN: Name = Name::new("fieldbook.margin");
const TERM: &str = "kingfisher";

/// The fieldbook's `minor` version: sightings anybody may read, and margin notes read by `margin`.
fn fieldbook(minor: u32, margin: ReaderRule) -> Pack {
    let mut d = declared(Name::new("fieldbook"), &[]);
    d.version = Version::new(1, minor as _, 0);
    for (name, readers) in [(SIGHTING, ReaderRule::Undeclared), (MARGIN, margin)] {
        let mut kind = KindDecl::new(name, TABLE_RECORD, Shape::Record).read_by(readers);
        kind.indexed.words = true;
        d.kinds.push(kind);
    }
    pack_of(d, |_| Ok(Default::default()))
}

/// The rows the word sums file under the term in an open facet, then in every other.
fn filed(lab: &Lab) -> [Vec<RowKey>; 2] {
    let rows = lab.rows();
    let mut sides: [Vec<RowKey>; 2] = Default::default();
    for (facet, counts) in rows.word_index().unwrap().facets() {
        let side = &mut sides[usize::from(facet.held_by.is_some() || facet.individual)];
        for run in counts.runs(&term_id(TERM)) {
            side.extend(run.rows.map(|(_, row)| row.clone()));
        }
    }
    sides.map(sorted)
}

fn sorted(mut rows: Vec<RowKey>) -> Vec<RowKey> {
    rows.sort();
    rows
}

#[test]
fn a_compiled_packs_new_build_refiles_only_at_the_owners_accept_narrowing_then_widening() {
    let mut lab = Lab::with_packs(vec![fieldbook(0, ReaderRule::Undeclared)]);
    let home = world("home");
    let reader = lab.let_in("Reader", &[powers::READ]);
    let mut keep = |kind, text| lab.keep(OWNER, kind, text, home);
    let sighting = keep(SIGHTING, "a kingfisher on the willow");
    let margin = keep(MARGIN, "kingfisher nest, keep it quiet");
    let check = |lab: &mut Lab, held: bool| {
        let open = match held {
            true => vec![sighting.clone()],
            false => sorted(vec![sighting.clone(), margin.clone()]),
        };
        let aside = held.then(|| margin.clone()).into_iter().collect();
        assert_eq!(filed(lab), [open.clone(), aside]);
        let query = SearchQuery {
            words: Some(TERM.into()),
            vector: None,
            tables: vec![TABLE_RECORD],
            limit: 0,
            inside: Vec::new(),
        };
        for who in [OWNER, Some(&reader)] {
            let hits: Vec<SearchHit> = decode(&done(lab.call_at(who, SEARCH, &query, home)).0);
            assert_eq!(sorted(hits.into_iter().map(|h| h.key).collect()), open);
        }
    };
    check(&mut lab, false);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let steps = [
        (1, ReaderRule::Holders, true),
        (2, ReaderRule::Undeclared, false),
    ];
    for (minor, margin, held) in steps {
        let next = fieldbook(minor, margin);
        lab = lab.reopen_with(vec![next.clone()]);
        assert_eq!(lab.gate.changed_packs().len(), 1);
        check(&mut lab, !held);
        let frame = ActInput {
            args: next.0.encode(),
            ..ActInput::default()
        };
        let place = core_gate::open::vault_place();
        let accept = lab.request(ACCEPT_UPGRADE, frame.encode(), place);
        done(lab.tell(OWNER, &accept));
        check(&mut lab, held);
        lab = lab.reopen();
        assert!(lab.gate.changed_packs().is_empty());
        check(&mut lab, held);
    }
}
