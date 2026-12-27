//! Signed payloads and grant rows are positional. Guest rows are named records,
//! even though the row reader can also accept older positional bodies.

use crate::fold::{self, Give};
use crate::rows::{self, GrantRow, TABLE_GRANT, TABLE_GUEST};
use crate::{
    CircleRef, EndChoice, GiveV2, Giver, Grant, GrantId, GrantKind, GrantState, GrantTarget, Holder, Pact, PactId,
    Reach, Regime,
};
use core_base::{Id, register::Name};
use core_people::PersonId;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Row, RowKey, Stamp};

fn id(fill: u8) -> Id {
    let mut bytes = [fill; 33];
    bytes[0] = 1;
    Id::from_stored(&bytes).unwrap()
}

#[test]
fn give_preserves_power_order_maxima_and_widening() {
    let give = Give {
        holder: Holder::machine(id(1)),
        role: None,
        powers: [Name::new("write"), Name::new("read")].into(),
        reach: Reach::Vault,
        kind: GrantKind::OrdinaryEnding { end: EndChoice::At(Moment(128)) },
        line_maxima: [(id(2), 300)].into(),
        widens: Some(GrantId(id(3))),
    };
    let fields: &[&[u8]] = &[
        &[1, 33],
        &[1; 33],
        b"\x00\x02\x04read\x05write",
        &[0, 4, 1, 0x80, 1],
        &[1, 33, 1],
        &[2; 32],
        &[0xac, 2, 1, 33, 1],
        &[3; 32],
    ];
    let bytes = fields.concat();
    assert_eq!(fold::payload(&give), bytes);
    assert_eq!(fold::decode::<Give>(&bytes).unwrap(), give);
}

#[test]
fn conditional_give_keeps_the_bound_regime_and_proposal_tags() {
    let give = GiveV2 {
        target: GrantTarget::Conditional(CircleRef(id(1))),
        powers: [Name::new("edit")].into(),
        reach: Reach::Vault,
        regime: Regime::Bound { sponsor_basis: GrantId(id(2)) },
        authored_under: GrantId(id(3)),
        parents: [id(4)].into(),
        change_set_id: id(5),
        kind: GrantKind::Proposal { end: EndChoice::Never },
    };
    let fields: &[&[u8]] = &[
        &[1, 33],
        &[1; 33],
        b"\x01\x04edit",
        &[0, 1, 33, 1],
        &[2; 32],
        &[33, 1],
        &[3; 32],
        &[1, 33, 1],
        &[4; 32],
        &[33, 1],
        &[5; 32],
        &[6, 2],
    ];
    let bytes = fields.concat();
    assert_eq!(fold::payload(&give), bytes);
    assert_eq!(fold::decode::<GiveV2>(&bytes).unwrap(), give);
}

#[track_caller]
fn row_body<T>(table: Name, kind: Name, value: T, fields: &[&[u8]])
where
    T: serde::Serialize + serde::de::DeserializeOwned + std::fmt::Debug + PartialEq,
{
    let key = RowKey::by_id(table, id(1));
    let place = Place::whole_world(id(4));
    let draft = rows::draft(key, kind.clone(), place, &value);
    let bytes = fields.concat();
    assert_eq!(draft.body, bytes);
    let stamp = Stamp { who: id(3), when: Moment(1), basis: id(5), machine: id(6) };
    let row = Row::new(kind, place, stamp, bytes);
    assert_eq!(rows::read_body::<T>(&row), Some(value));
}

#[test]
fn projected_grants_keep_old_and_appended_variant_numbers() {
    let grant = Grant::new(
        GrantId(id(1)),
        Holder::person(id(2)),
        None,
        [Name::new("read")].into(),
        Reach::Vault,
        Giver::Person(PersonId(id(3))),
        Some(GrantId(id(4))),
        GrantKind::Delegate { ends: Moment(300) },
    );
    row_body(
        TABLE_GRANT,
        rows::KIND_GRANT,
        GrantRow::vault(grant, GrantState::Standing),
        &[
            &[0, 33],
            &[1; 33],
            &[0, 33, 1],
            &[2; 32],
            b"\x00\x01\x04read",
            &[0, 2, 33, 1],
            &[3; 32],
            &[1, 33, 1],
            &[4; 32],
            &[1, 0xac, 2, 0, 0, 1], // delegate until 300, no maxima or narrowings, Standing
        ],
    );
    let translated = GrantRow::TranslatedGrant { grant: GrantId(id(1)), powers: Default::default() };
    row_body(TABLE_GRANT, rows::KIND_GRANT, translated, &[&[4, 33], &[1; 33], &[0]]);
}

#[test]
fn guest_pact_keeps_the_named_empty_move_sets() {
    let pact = Pact {
        id: PactId(id(1)),
        peer_vault: id(2),
        made_by: PersonId(id(3)),
        standing: true,
        guests: Default::default(),
        moves: Default::default(),
    };
    row_body(
        TABLE_GUEST,
        rows::KIND_GUEST,
        pact,
        &[
            b"\x01\x86\xa2id\xc4\x21",
            &[1; 33],
            b"\xa5moves\x84\xa6signed\x90\xa7endings\x90\xa7offered\x90\xa8narrowed\x90",
            b"\xa6guests\x80\xa7made_by\xc4\x21\x01",
            &[3; 32],
            b"\xa8standing\xc3\xaapeer_vault\xc4\x21\x01",
            &[2; 32],
        ],
    );
}
