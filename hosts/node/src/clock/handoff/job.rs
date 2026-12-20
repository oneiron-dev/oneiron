//! H2 owns the frozen dispatch, brief, limits and return path checks. The
//! carrier supplies only the exact handle; the lead alone can reconcile it.
use super::{Binding, Fault, Id, Profile, projection};
use serde_json::json;

pub(super) fn place(p: &Profile, b: &Binding, ticket: Id) -> Result<Id, Fault> {
    let key = &b.key;
    let name = format!("place-bound/{}/{}", p.vault, key.item.to_hex());
    let args = json!({"ticket":ticket,"request":key.item,"expected":null});
    let verb = "gpu.order.place_bound";
    let reply = p
        .call(&p.carrier_key, verb, args, &name)
        .map_err(|_| Fault::Unknown)?;
    if reply["error"]["data"]["word"].is_string() {
        return Err(Fault::Denied);
    }
    let receipt = projection::receipt(p, &p.carrier, verb, &name, &reply).ok_or(Fault::Unknown)?;
    let result = &reply["result"];
    let order: Id =
        serde_json::from_value(result["output"]["order"].clone()).map_err(|_| Fault::Unknown)?;
    let raw = result["output_raw"]
        .as_str()
        .and_then(core_base::hex::decode_vec)
        .ok_or(Fault::Unknown)?;
    let (placed, state) = postcard::take_from_bytes::<Id>(&raw).map_err(|_| Fault::Unknown)?;
    if placed != order || state.is_empty() || result["output"]["state"].is_null() {
        return Err(Fault::Unknown);
    }
    // A successful replay can have an empty change set. In either case the
    // consumer's order must be at the lead's request key, not the carrier's.
    if !receipt.changed.is_empty()
        && !receipt
            .changed
            .iter()
            .any(|k| k.table.as_str() == "gpu.order" && k.key == order.to_stored())
    {
        return Err(Fault::Mismatch);
    }
    lookup(p, b, ticket)
        .filter(|id| *id == order)
        .ok_or(Fault::Unknown)
}

pub(super) fn lookup(p: &Profile, b: &Binding, ticket: Id) -> Option<Id> {
    let read = |verb, args| projection::read(p, &p.lead_key, &p.lead, verb, args);
    let seen = read("gpu.order.by_key", json!(b.key.item.to_stored().to_vec()))?;
    let order: Id = serde_json::from_value(seen["output"]["order"].clone()).ok()?;
    let result = read("gpu.order.bound", json!({"order":order}))?;
    let bound = &result["output"];
    let t = &bound["ticket"];
    let path = &t["target"];
    let addressed = path["request"] == json!(b.key.item)
        && path["room"] == p.room
        && path["place"] == json!(p.place);
    let parties =
        path["lead"] == p.lead && path["carrier"] == p.carrier && t["recipient"] == p.lead;
    let matching = bound["order"]["order"] == json!(order) && t["ticket"] == json!(ticket);
    let _: Id = serde_json::from_value(bound["authorised_by"].clone()).ok()?;
    (addressed && parties && matching).then_some(order)
}
