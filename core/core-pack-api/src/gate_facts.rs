//! The core's facts port (`gate.facts`): narrow read-only queries a compiled pack may ask of the Gate.
//!
//! Every operation is declared in the core's own tables ([`port_decl`]) with its forms ([`form_decls`]),
//! and answered inside the vault by the Gate itself (no filler pack). A verb whose body calls any
//! operation here MUST list `ports: gate.facts gate.facts.<operation>` in its declaration; an undeclared
//! call stops the act with `gate.port_operation_not_declared`, and the Owner sees every new line when
//! accepting an upgrade.
//!
//! The place is always the calling act's, never an argument, except [`EFFECT_MONEY`], where a pack's own
//! act may name the place its row stands at.

use crate::declaration::{FieldDecl, FormDecl, FormShape, PortDecl, PortOperation, Reach};
use crate::outside::RequestFrame;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_decls::grant::Holder;
use core_decls::setting::Value;
use core_rows::form;
use core_rows::scope::{Moment, Place};
use core_rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The core-offered facts port, answered directly by the Gate (callers name no filler).
pub const PORT: Name = Name::new("gate.facts");

/// Local vault id (if rooted) and this machine's id. Anyone who declares the line may ask.
pub const HOME_IDENTITY: Name = Name::new("gate.facts.home_identity");
/// Local issuer meter settlement record for an effect at the act's place. Direct local machine act only.
pub const METER_SETTLEMENT: Name = Name::new("gate.facts.meter_settlement");
/// Outcome and changed rows of a named call by the proved caller at its place. Direct caller only.
pub const CALL_OUTCOME: Name = Name::new("gate.facts.call_outcome");
/// Home `ComputeSeconds` meter booking `(hold, booked_seconds)` for an effect at the act's place.
pub const METER_BOOKING: Name = Name::new("gate.facts.meter_booking");
/// Read-only probe for whether an unbooked bound placement currently hits `gate.meter_no_room`.
/// Scoped to orders whose authorizing receipt belongs to a verb of the asking pack.
pub const METER_SHORTAGE: Name = Name::new("gate.facts.meter_shortage");
/// How money stands for an effect at this issuer. Direct act at its place (or a pack's own act naming
/// the place its row stands at).
pub const EFFECT_MONEY: Name = Name::new("gate.facts.effect_money");
/// Explicit-grant check (empty role table) for a power under the asking pack's own name at the act's place.
pub const HOLDS_POWER: Name = Name::new("gate.facts.holds_power");
/// Effective value and revision of one of the asking pack's own Setting keys for a person whose named
/// Grant stands at the act's place with a power of the pack this fill serves.
pub const PERSON_SETTING: Name = Name::new("gate.facts.person_setting");
/// Verification of a conversation keeper's opening turn and receipt at the act's place.
/// Direct local machine act only; the verb named must belong to the conversation keeper pack.
pub const OPENING_INTAKE: Name = Name::new("gate.facts.opening_intake");

/// Form names of [`PORT`], declared in [`form_decls`].
pub mod forms {
    use core_base::register::Name;

    pub const HOME_IDENTITY_REQUEST: Name = Name::new("gate.facts.home_identity_request");
    pub const HOME_IDENTITY_ANSWER: Name = Name::new("gate.facts.home_identity_answer");
    pub const METER_SETTLEMENT_REQUEST: Name = Name::new("gate.facts.meter_settlement_request");
    pub const METER_SETTLEMENT_ANSWER: Name = Name::new("gate.facts.meter_settlement_answer");
    pub const CALL_OUTCOME_REQUEST: Name = Name::new("gate.facts.call_outcome_request");
    pub const CALL_OUTCOME_ANSWER: Name = Name::new("gate.facts.call_outcome_answer");
    pub const METER_BOOKING_REQUEST: Name = Name::new("gate.facts.meter_booking_request");
    pub const METER_BOOKING_ANSWER: Name = Name::new("gate.facts.meter_booking_answer");
    pub const METER_SHORTAGE_REQUEST: Name = Name::new("gate.facts.meter_shortage_request");
    pub const METER_SHORTAGE_ANSWER: Name = Name::new("gate.facts.meter_shortage_answer");
    pub const EFFECT_MONEY_REQUEST: Name = Name::new("gate.facts.effect_money_request");
    pub const EFFECT_MONEY_ANSWER: Name = Name::new("gate.facts.effect_money_answer");
    pub const HOLDS_POWER_REQUEST: Name = Name::new("gate.facts.holds_power_request");
    pub const HOLDS_POWER_ANSWER: Name = Name::new("gate.facts.holds_power_answer");
    pub const PERSON_SETTING_REQUEST: Name = Name::new("gate.facts.person_setting_request");
    pub const PERSON_SETTING_ANSWER: Name = Name::new("gate.facts.person_setting_answer");
    pub const OPENING_INTAKE_REQUEST: Name = Name::new("gate.facts.opening_intake_request");
    pub const OPENING_INTAKE_ANSWER: Name = Name::new("gate.facts.opening_intake_answer");
}

/// Request of [`HOME_IDENTITY`]: empty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeIdentityRequest {}

/// Answer of [`HOME_IDENTITY`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeIdentityAnswer {
    pub vault: Option<Id>,
    pub machine: Id,
}

/// Request of [`METER_SETTLEMENT`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeterSettlementRequest {
    pub effect: Id,
}

/// Settled measurement of one metered reservation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettledMeasure {
    pub evidence: Id,
    pub start: Moment,
    pub empty: Moment,
    pub charged: u64,
    pub receipt: Id,
    pub cash: Option<u64>,
}

/// Local issuer meter record for an effect.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeterSettlement {
    pub line: Id,
    pub generation: u64,
    pub hold: Id,
    pub take: u32,
    pub effect: Id,
    pub unit: String,
    pub compute_seconds: bool,
    pub quantum_ms: u64,
    pub units: u64,
    pub settled: Option<SettledMeasure>,
}

/// Answer of [`METER_SETTLEMENT`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeterSettlementAnswer {
    pub settlement: Option<MeterSettlement>,
}

/// Request of [`CALL_OUTCOME`]. The caller and place are always the calling act's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallOutcomeRequest {
    pub call_name: String,
    pub verb: Name,
    pub input_frame: Vec<u8>,
    pub changed_table: Name,
    pub changed_prefix: Vec<u8>,
}

/// Answer of [`CALL_OUTCOME`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CallOutcomeAnswer {
    NotFound,
    RequestMismatch,
    NotApplied,
    Applied {
        receipt: Id,
        changed: Vec<(Vec<u8>, Vec<u8>)>,
    },
}

/// Request of [`METER_BOOKING`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeterBookingRequest {
    pub effect: Id,
}

/// A verified home `ComputeSeconds` meter admission covering the act's place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeterBooking {
    pub hold: Id,
    pub booked_seconds: u64,
}

/// Answer of [`METER_BOOKING`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeterBookingAnswer {
    pub held: Option<MeterBooking>,
}

/// Request of [`METER_SHORTAGE`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeterShortageRequest {
    pub effect: Id,
    pub ticket_key: RowKey,
    pub operation: Name,
    pub frame: RequestFrame,
}

/// Answer of [`METER_SHORTAGE`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeterShortageAnswer {
    pub short: bool,
}

/// Request of [`EFFECT_MONEY`]. `place` may differ from the act's place only for a pack's own act.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectMoneyRequest {
    pub effect: Id,
    pub place: Option<Place>,
}

/// What a pack may read of one effect it reserves money for: the lease and the facts it was admitted with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseSeen {
    pub line: Id,
    pub generation: u64,
    pub hold: Id,
    pub take: u32,
    pub amount: u64,
    pub unit: Name,
    pub payer: Id,
    pub person: Id,
    pub account: String,
    pub provider: String,
    pub under: Vec<Id>,
    pub restrictions: Vec<(RowKey, Id)>,
    pub own: bool,
}

/// How money stands for one effect at this issuer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EffectMoney {
    None,
    NoRoom,
    Reserved(LeaseSeen),
    Returned,
    Settled(LeaseSeen),
}

/// Answer of [`EFFECT_MONEY`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectMoneyAnswer {
    pub money: EffectMoney,
}

/// Request of [`HOLDS_POWER`]. `power` must sit under the asking pack's own name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldsPowerRequest {
    pub holder: Holder,
    pub power: Name,
}

/// Answer of [`HOLDS_POWER`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldsPowerAnswer {
    pub holds: bool,
}

/// Request of [`PERSON_SETTING`]. `key` must belong to the asking pack; `power` must sit under the
/// pack that this fill serves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonSettingRequest {
    pub key: Name,
    pub person: Id,
    pub grant: Id,
    pub power: Name,
}

/// Effective value and revision of a Setting read under a standing Grant.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonSettingSeen {
    pub value: Option<Value>,
    pub revision: Option<Id>,
}

/// Answer of [`PERSON_SETTING`]: `None` when the named Grant does not stand here with `power`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonSettingAnswer {
    pub setting: Option<PersonSettingSeen>,
}

/// Request of [`OPENING_INTAKE`]. `verb` must belong to the pack that keeps conversations.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpeningIntakeRequest {
    pub conversation: Id,
    pub turn: Id,
    pub author: Id,
    pub room_id: Id,
    pub verb: Name,
    pub receipt: Id,
    pub published_at: Moment,
}

/// Answer of [`OPENING_INTAKE`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpeningIntakeAnswer {
    Denied,
    NotReady,
    Complete,
}

macro_rules! form_wire {
    ($($form:ty),* $(,)?) => {$(
        impl $form {
            /// Reads `bytes` strictly as the canonical stored form of this type.
            pub fn read(bytes: &[u8]) -> Option<$form> {
                form::decode(bytes).ok()
            }
            /// Encodes this form to its canonical stored bytes (matching `core_pack_api::runner`).
            pub fn encode(&self) -> Vec<u8> {
                form::encode(self).expect("a gate.facts form is plain data")
            }
        }
    )*};
}

form_wire!(
    HomeIdentityRequest,
    HomeIdentityAnswer,
    MeterSettlementRequest,
    MeterSettlementAnswer,
    CallOutcomeRequest,
    CallOutcomeAnswer,
    MeterBookingRequest,
    MeterBookingAnswer,
    MeterShortageRequest,
    MeterShortageAnswer,
    EffectMoneyRequest,
    EffectMoneyAnswer,
    HoldsPowerRequest,
    HoldsPowerAnswer,
    PersonSettingRequest,
    PersonSettingAnswer,
    OpeningIntakeRequest,
    OpeningIntakeAnswer,
);

/// The core's declaration of [`PORT`]: all nine operations, each inside the vault's machines.
pub fn port_decl() -> PortDecl {
    let op = |name: Name, request: Name, answer: Name| {
        PortOperation::new(name, Reach::Inside, request, answer)
    };
    PortDecl::new(
        PORT,
        forms::HOME_IDENTITY_REQUEST,
        forms::HOME_IDENTITY_ANSWER,
    )
    .with(op(
        HOME_IDENTITY,
        forms::HOME_IDENTITY_REQUEST,
        forms::HOME_IDENTITY_ANSWER,
    ))
    .with(op(
        METER_SETTLEMENT,
        forms::METER_SETTLEMENT_REQUEST,
        forms::METER_SETTLEMENT_ANSWER,
    ))
    .with(op(
        CALL_OUTCOME,
        forms::CALL_OUTCOME_REQUEST,
        forms::CALL_OUTCOME_ANSWER,
    ))
    .with(op(
        METER_BOOKING,
        forms::METER_BOOKING_REQUEST,
        forms::METER_BOOKING_ANSWER,
    ))
    .with(op(
        METER_SHORTAGE,
        forms::METER_SHORTAGE_REQUEST,
        forms::METER_SHORTAGE_ANSWER,
    ))
    .with(op(
        EFFECT_MONEY,
        forms::EFFECT_MONEY_REQUEST,
        forms::EFFECT_MONEY_ANSWER,
    ))
    .with(op(
        HOLDS_POWER,
        forms::HOLDS_POWER_REQUEST,
        forms::HOLDS_POWER_ANSWER,
    ))
    .with(op(
        PERSON_SETTING,
        forms::PERSON_SETTING_REQUEST,
        forms::PERSON_SETTING_ANSWER,
    ))
    .with(op(
        OPENING_INTAKE,
        forms::OPENING_INTAKE_REQUEST,
        forms::OPENING_INTAKE_ANSWER,
    ))
}

fn field(name: &str, shape: FormShape) -> FieldDecl {
    FieldDecl {
        name: name.to_string(),
        shape,
    }
}

fn opt(shape: FormShape) -> FormShape {
    FormShape::Optional(Box::new(shape))
}

fn list(shape: FormShape) -> FormShape {
    FormShape::List(Box::new(shape))
}

fn row_key_shape() -> FormShape {
    FormShape::Record(vec![
        field("table", FormShape::Text),
        field("key", FormShape::Bytes),
    ])
}

fn axis_shape() -> FormShape {
    FormShape::OneOf(vec![
        field("Whole", FormShape::Nothing),
        field("One", FormShape::Bytes),
    ])
}

fn place_shape() -> FormShape {
    FormShape::Record(vec![
        field("world", FormShape::Bytes),
        field("facet", axis_shape()),
        field("relationship", axis_shape()),
        field("project", axis_shape()),
    ])
}

fn holder_shape() -> FormShape {
    FormShape::Record(vec![
        field("kind", FormShape::U8),
        field("id", FormShape::Bytes),
    ])
}

fn lease_seen_shape() -> FormShape {
    FormShape::Record(vec![
        field("line", FormShape::Bytes),
        field("generation", FormShape::U64),
        field("hold", FormShape::Bytes),
        field("take", FormShape::U32),
        field("amount", FormShape::U64),
        field("unit", FormShape::Text),
        field("payer", FormShape::Bytes),
        field("person", FormShape::Bytes),
        field("account", FormShape::Text),
        field("provider", FormShape::Text),
        field("under", list(FormShape::Bytes)),
        field(
            "restrictions",
            list(FormShape::Tuple(vec![row_key_shape(), FormShape::Bytes])),
        ),
        field("own", FormShape::Bool),
    ])
}

/// The shapes of every request and answer form declared by [`port_decl`].
pub fn form_decls() -> Vec<FormDecl> {
    let decl = |name: Name, shape: FormShape| FormDecl { name, shape };
    let settled_measure = FormShape::Record(vec![
        field("evidence", FormShape::Bytes),
        field("start", FormShape::U64),
        field("empty", FormShape::U64),
        field("charged", FormShape::U64),
        field("receipt", FormShape::Bytes),
        field("cash", opt(FormShape::U64)),
    ]);
    let meter_settlement = FormShape::Record(vec![
        field("line", FormShape::Bytes),
        field("generation", FormShape::U64),
        field("hold", FormShape::Bytes),
        field("take", FormShape::U32),
        field("effect", FormShape::Bytes),
        field("unit", FormShape::Text),
        field("compute_seconds", FormShape::Bool),
        field("quantum_ms", FormShape::U64),
        field("units", FormShape::U64),
        field("settled", opt(settled_measure)),
    ]);
    let meter_booking = FormShape::Record(vec![
        field("hold", FormShape::Bytes),
        field("booked_seconds", FormShape::U64),
    ]);
    let effect_money = FormShape::OneOf(vec![
        field("None", FormShape::Nothing),
        field("NoRoom", FormShape::Nothing),
        field("Reserved", lease_seen_shape()),
        field("Returned", FormShape::Nothing),
        field("Settled", lease_seen_shape()),
    ]);
    let person_setting_seen = FormShape::Record(vec![
        field("value", opt(FormShape::Bytes)),
        field("revision", opt(FormShape::Bytes)),
    ]);
    vec![
        decl(forms::HOME_IDENTITY_REQUEST, FormShape::Record(Vec::new())),
        decl(
            forms::HOME_IDENTITY_ANSWER,
            FormShape::Record(vec![
                field("vault", opt(FormShape::Bytes)),
                field("machine", FormShape::Bytes),
            ]),
        ),
        decl(
            forms::METER_SETTLEMENT_REQUEST,
            FormShape::Record(vec![field("effect", FormShape::Bytes)]),
        ),
        decl(
            forms::METER_SETTLEMENT_ANSWER,
            FormShape::Record(vec![field("settlement", opt(meter_settlement))]),
        ),
        decl(
            forms::CALL_OUTCOME_REQUEST,
            FormShape::Record(vec![
                field("call_name", FormShape::Text),
                field("verb", FormShape::Text),
                field("input_frame", FormShape::Bytes),
                field("changed_table", FormShape::Text),
                field("changed_prefix", FormShape::Bytes),
            ]),
        ),
        decl(
            forms::CALL_OUTCOME_ANSWER,
            FormShape::OneOf(vec![
                field("NotFound", FormShape::Nothing),
                field("RequestMismatch", FormShape::Nothing),
                field("NotApplied", FormShape::Nothing),
                field(
                    "Applied",
                    FormShape::Record(vec![
                        field("receipt", FormShape::Bytes),
                        field(
                            "changed",
                            list(FormShape::Tuple(vec![FormShape::Bytes, FormShape::Bytes])),
                        ),
                    ]),
                ),
            ]),
        ),
        decl(
            forms::METER_BOOKING_REQUEST,
            FormShape::Record(vec![field("effect", FormShape::Bytes)]),
        ),
        decl(
            forms::METER_BOOKING_ANSWER,
            FormShape::Record(vec![field("held", opt(meter_booking))]),
        ),
        decl(
            forms::METER_SHORTAGE_REQUEST,
            FormShape::Record(vec![
                field("effect", FormShape::Bytes),
                field("ticket_key", row_key_shape()),
                field("operation", FormShape::Text),
                field("frame", FormShape::Bytes),
            ]),
        ),
        decl(
            forms::METER_SHORTAGE_ANSWER,
            FormShape::Record(vec![field("short", FormShape::Bool)]),
        ),
        decl(
            forms::EFFECT_MONEY_REQUEST,
            FormShape::Record(vec![
                field("effect", FormShape::Bytes),
                field("place", opt(place_shape())),
            ]),
        ),
        decl(
            forms::EFFECT_MONEY_ANSWER,
            FormShape::Record(vec![field("money", effect_money)]),
        ),
        decl(
            forms::HOLDS_POWER_REQUEST,
            FormShape::Record(vec![
                field("holder", holder_shape()),
                field("power", FormShape::Text),
            ]),
        ),
        decl(
            forms::HOLDS_POWER_ANSWER,
            FormShape::Record(vec![field("holds", FormShape::Bool)]),
        ),
        decl(
            forms::PERSON_SETTING_REQUEST,
            FormShape::Record(vec![
                field("key", FormShape::Text),
                field("person", FormShape::Bytes),
                field("grant", FormShape::Bytes),
                field("power", FormShape::Text),
            ]),
        ),
        decl(
            forms::PERSON_SETTING_ANSWER,
            FormShape::Record(vec![field("setting", opt(person_setting_seen))]),
        ),
        decl(
            forms::OPENING_INTAKE_REQUEST,
            FormShape::Record(vec![
                field("conversation", FormShape::Bytes),
                field("turn", FormShape::Bytes),
                field("author", FormShape::Bytes),
                field("room_id", FormShape::Bytes),
                field("verb", FormShape::Text),
                field("receipt", FormShape::Bytes),
                field("published_at", FormShape::U64),
            ]),
        ),
        decl(
            forms::OPENING_INTAKE_ANSWER,
            FormShape::OneOf(vec![
                field("Denied", FormShape::Nothing),
                field("NotReady", FormShape::Nothing),
                field("Complete", FormShape::Nothing),
            ]),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn port_decl_and_form_decls_cover_all_nine_operations() {
        let port = port_decl();
        assert_eq!(port.name, PORT);
        assert_eq!(port.operations.len(), 9);
        let decls: BTreeSet<Name> = form_decls().into_iter().map(|f| f.name).collect();
        assert_eq!(decls.len(), 18);
        for op in &port.operations {
            assert_eq!(op.reach, Reach::Inside);
            assert!(
                decls.contains(&op.request),
                "missing request form for {}",
                op.name
            );
            assert!(
                decls.contains(&op.answer),
                "missing answer form for {}",
                op.name
            );
        }
        let req = MeterShortageRequest {
            effect: Id::of(
                core_base::fingerprint::Purpose::new("test.gate_facts"),
                &[b"e"],
            ),
            ticket_key: RowKey::new(Name::new("test.ticket"), b"k".to_vec()),
            operation: Name::new("test.host.run"),
            frame: RequestFrame {
                host: "test.host".into(),
                method: "POST".into(),
                path: "/run".into(),
                body: vec![1, 2, 3],
                ..RequestFrame::default()
            },
        };
        assert_eq!(MeterShortageRequest::read(&req.encode()), Some(req));
    }
}
