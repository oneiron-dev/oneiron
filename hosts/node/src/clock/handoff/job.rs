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

// Only the delivery form crosses this boundary. H7 owns the frozen bytes,
// including the verdict, and the transition from Due/Unknown to Applied.
#[derive(serde::Serialize, serde::Deserialize)]
enum Delivery {
    Due,
    Unknown,
    Applied { receipt: Id, turn: Id },
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Report {
    id: Id,
    order: Id,
    call: String,
    args: Vec<u8>,
    status: Delivery,
}

// Decode only the canonical bound case. Talk independently requires these
// bytes to equal the result issuer's report, under this exact named call.
#[derive(serde::Deserialize)]
struct BoundJobEnd {
    placing: Placing,
    parts: Vec<(String, Option<()>)>,
    end: End,
    level: Option<u8>,
    order: Id,
    request: Id,
    result: Id,
    report: Id,
}
#[derive(serde::Deserialize)]
struct Placing {
    room: Id,
    thread: Option<Id>,
    head: Option<Id>,
    answers: Option<Id>,
    addressed: Vec<Addressed>,
    once_for: Option<()>,
    continues: Option<Id>,
    regenerates: Option<Id>,
    started_session: Option<Id>,
}
#[derive(serde::Deserialize)]
enum Addressed {
    Person(Id),
}
#[derive(serde::Deserialize)]
enum End {
    Complete,
}

impl Report {
    fn matches(&self, b: &Binding, order: Id) -> Option<()> {
        let (bound, rest) = postcard::take_from_bytes::<BoundJobEnd>(&self.args).ok()?;
        let Placing {
            room,
            thread: None,
            head: None,
            answers: None,
            addressed,
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        } = bound.placing
        else {
            return None;
        };
        let [Addressed::Person(lead)] = addressed.as_slice() else {
            return None;
        };
        let [(text, None)] = bound.parts.as_slice() else {
            return None;
        };
        let End::Complete = bound.end;
        let prefix = format!(
            "answer to request {} (job): {}\n",
            b.key.item.to_hex(),
            bound.result.to_hex()
        );
        let verdict = text.strip_prefix(&prefix)?;
        (rest.is_empty()
            && bound.level.is_none()
            && self.order == order
            && bound.order == order
            && bound.request == b.key.item
            && bound.report == self.id
            && room == b.key.room
            && *lead == b.lead
            && !verdict.trim().is_empty()
            && !verdict.contains(['\n', '\r'])
            && self.call == format!("job-end/{}/{}", b.key.vault.to_hex(), order.to_hex()))
        .then_some(())
    }
}

pub(super) fn deliver(p: &Profile, b: &Binding, order: Id, home: Id, stop: &str) -> Option<()> {
    let args = json!({"order":order});
    let read = |verb| projection::read(p, &p.carrier_key, &p.carrier, verb, args.clone());
    let delivery = read("gpu.result.delivery")?;
    let report: Option<Report> = serde_json::from_value(delivery["output"].clone()).ok()?;
    let raw = postcard::to_allocvec(&report).ok()?;
    let report = report?;
    if matches!(report.status, Delivery::Applied { .. })
        || delivery["receipt"]["machine"] != json!(home)
        || delivery["output_raw"] != core_base::hex::encode(&raw)
    {
        return None;
    }
    report.matches(b, order)?;
    if matches!(report.status, Delivery::Due) {
        // A crash after the post may already have closed the request. In that
        // case reconcile directly instead of inferring success from closure.
        let open = projection::open(p)?;
        if open["output"]["items"]
            .as_array()?
            .iter()
            .any(|i| i["id"] == json!(b.key.item))
        {
            projection::returning(p, b, home, stop, false)?;
            let key = host_door_client::OwnKey::open(&p.carrier_key).ok()?;
            let params = json!({"place":p.place,"call":report.call,"verb":"talk.turn.job_end",
                "args_raw":core_base::hex::encode(&report.args)});
            let (reply, _) = host_door_client::call_as(&p.seats, &key, &params.to_string()).ok()?;
            if reply["result"]["answer"] == "held" {
                return None;
            }
        }
    }
    // Never decide delivery from Posted alone. Reconcile checks the named
    // frame, Applied receipt and marked turn together on the issuing home.
    read("gpu.result.reconcile")?;
    Some(())
}
