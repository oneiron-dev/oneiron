//! The row the fill of an attempt is bound to: the place's fill turn wherever one stands (a walk's bind puts it), so
//! that ANY change of the catalogue on this machine, at the place or at one it is inside, ends a held fill with
//! nothing sent; the offer's own row only where no turn stands. The turn is one machine's: a change that arrives
//! from another machine does not end a fill bound to it (the need MR-10, pinned here as today's).

use super::fillers::*;
use pack_model_routing::forms::{CallKind, OfferRow, PaidBy};

fn asks_first(pack: &'static str) -> Offered {
    Offered { asks_first: true, ..offered(pack, serves) }
}

fn offer_row(pack: &str, wire_model: &str, outside_agent: bool) -> OfferRow {
    OfferRow {
        name: offer_of(pack),
        model: format!("family/{pack}"),
        provider: pack.to_string(),
        wire_model: wire_model.to_string(),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Free,
        outside_agent,
        question_prefix: String::new(),
        document_prefix: String::new(),
        question_fields: Default::default(),
        document_fields: Default::default(),
    }
}
