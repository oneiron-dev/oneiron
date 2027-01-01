//! A spending authority for one payer and line. Narrow it at the call site when testing a restriction.
use core_base::Id;
use core_pack_api::rows::scope::{Moment, Place};
use pack_budget_presets::policy::{Kind, Limit, LineKey, Scope};

pub fn authority(line: LineKey, place: Place, cap: u64, permission: Id) -> Limit {
    Limit {
        owner: line.payer,
        scope: Scope {
            line,
            place,
            account: None,
            person: None,
            tree: None,
            project: None,
            purpose: None,
        },
        aliases: Vec::new(),
        kind: Kind::Authority,
        from: Moment(0),
        until: Moment(u64::MAX / 4),
        zone: "UTC".into(),
        windows: Vec::new(),
        cap,
        max_price: None,
        slots: None,
        permission,
    }
}
