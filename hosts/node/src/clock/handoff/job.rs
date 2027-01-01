//! H2 owns the frozen dispatch, brief, limits and return path checks. The
//! carrier supplies only the exact handle; the lead alone can reconcile it.
use super::{Binding, Fault, Id, Profile, projection};
use crate::vault_ids::whole_id;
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


#[derive(serde::Serialize, serde::Deserialize)]
struct PendingAck {
    report: Id,
    intake: Id,
}

fn ack_dir(store: &crate::clock::Store, vault: &str) -> std::path::PathBuf {
    store.dir.join("report-acks").join(vault)
}

fn save_pending_ack(dir: &std::path::Path, pending: &PendingAck) -> std::io::Result<()> {
    let mut cur = std::path::PathBuf::new();
    for comp in dir.components() {
        cur.push(comp);
        if cur.as_os_str() != "/" && !cur.exists() {
            let _ = crate::clock::record::create_dir(&cur);
        }
    }
    let tmp = dir.join(format!(".{}.tmp", pending.report.to_hex()));
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::os::unix::fs::OpenOptionsExt::mode(
        std::fs::OpenOptions::new().create_new(true).write(true),
        0o600,
    )
    .open(&tmp)?;
    std::io::Write::write_all(&mut f, &serde_json::to_vec(pending)?)?;
    f.sync_all()?;
    std::fs::rename(&tmp, dir.join(pending.report.to_hex()))?;
    std::fs::File::open(dir)?.sync_all()
}

fn send_report_ack(p: &Profile, key: &host_door_client::OwnKey, report: Id, intake: Id) -> bool {
    let ack = pack_gpu_jobs::forms::ReportAck {
        report,
        intake,
        key: report.to_stored().to_vec(),
    };
    let Ok(raw_args) = postcard::to_allocvec(&ack) else {
        return false;
    };
    let call_name = format!("job-ack/{}/{}", p.vault, report.to_hex());
    let params = json!({
        "place": p.place,
        "call": call_name,
        "verb": pack_gpu_jobs::verbs::REPORT_ACK.as_str(),
        "args_raw": core_base::hex::encode(&raw_args),
    });
    let Ok((reply, _)) = host_door_client::call_as(&p.seats, key, &params.to_string()) else {
        return false;
    };
    if reply.pointer("/result/answer").and_then(|v| v.as_str()) != Some("done") {
        return false;
    }
    let Some(out_hex) = reply.pointer("/result/output_raw").and_then(|v| v.as_str()) else {
        return false;
    };
    if out_hex.is_empty() {
        return false;
    }
    let Some(bytes) = core_base::hex::decode_vec(out_hex) else {
        return false;
    };
    postcard::from_bytes::<Id>(&bytes).is_ok_and(|id| id == report)
}

fn parse_next_cursor(val: Option<&serde_json::Value>) -> Option<(core_rows::scope::Moment, Id)> {
    let arr = val?.as_array()?;
    if arr.len() != 2 {
        return None;
    }
    let at = arr[0].as_u64()?;
    let report = arr[1].as_str().and_then(whole_id)?;
    Some((core_rows::scope::Moment(at), report))
}

/// Fetches every `Received` `(report, intake)` pair for the consuming lead across all pages of
/// `report_intake_for` (following `next` past the first 64-item page).
fn fetch_received_intakes(
    p: &Profile,
    lead_key: &host_door_client::OwnKey,
) -> Vec<(Id, Id)> {
    let mut found = Vec::new();
    let mut seen_cursors = std::collections::BTreeSet::new();
    let mut after: Option<(core_rows::scope::Moment, Id)> = None;
    loop {
        let Ok(proofs) = crate::door::fresh_proofs_as(&p.seats, lead_key, 1) else {
            break;
        };
        let calls_json: Vec<serde_json::Value> = proofs
            .into_iter()
            .map(|(call, as_)| json!({"call": call, "as": as_}))
            .collect();
        let ask = pack_gpu_jobs::forms::ReportPageAsk { after, limit: 64 };
        let Ok(ask_raw) = postcard::to_allocvec(&ask) else {
            break;
        };
        let req = json!({
            "place": p.place,
            "calls": calls_json,
            "args_raw": core_base::hex::encode(&ask_raw),
        })
        .to_string();
        let Ok(reply) = crate::door::ask_raw(&p.seats, "report_intake_for", &req) else {
            break;
        };
        if reply.pointer("/result/status").and_then(|v| v.as_str()) != Some("ok") {
            break;
        }
        let Some(items) = reply.pointer("/result/items").and_then(|v| v.as_array()) else {
            break;
        };
        for item in items {
            let Some(report) = item["report"].as_str().and_then(whole_id) else {
                continue;
            };
            let Some(intake) = item["intake"].as_str().and_then(whole_id) else {
                continue;
            };
            found.push((report, intake));
        }
        let Some(next) = parse_next_cursor(reply.pointer("/result/next")) else {
            break;
        };
        if !seen_cursors.insert(next) {
            break;
        }
        after = Some(next);
    }
    found
}

/// Walks `gpu.report.page` across all pages following `next` to determine `report`'s current
/// state. Returns `Some(Some(state))` if found on any page, `Some(None)` only after traversing
/// to `next == None` without finding it, or `None` if any page call failed (so callers never
/// discard a pending ack on incomplete pagination).
fn find_report_state(
    p: &Profile,
    lead_key: &host_door_client::OwnKey,
    report: Id,
) -> Option<Option<pack_gpu_jobs::forms::ReportState>> {
    let mut seen_cursors = std::collections::BTreeSet::new();
    let mut after: Option<(core_rows::scope::Moment, Id)> = None;
    loop {
        let ask = pack_gpu_jobs::forms::ReportPageAsk { after, limit: 64 };
        let raw_args = postcard::to_allocvec(&ask).ok()?;
        let params = json!({
            "place": p.place,
            "verb": pack_gpu_jobs::verbs::REPORT_PAGE.as_str(),
            "args_raw": core_base::hex::encode(&raw_args),
        });
        let (reply, _) = host_door_client::call_as(&p.seats, lead_key, &params.to_string()).ok()?;
        if reply.pointer("/result/answer").and_then(|v| v.as_str()) != Some("done") {
            return None;
        }
        let raw = reply.pointer("/result/output_raw").and_then(|v| v.as_str())?;
        let bytes = core_base::hex::decode_vec(raw)?;
        let page = postcard::from_bytes::<pack_gpu_jobs::forms::ReportPageSeen>(&bytes).ok()?;
        if let Some(item) = page.items.into_iter().find(|i| i.report == report) {
            return Some(Some(item.state));
        }
        let Some(next) = page.next else {
            return Some(None);
        };
        if !seen_cursors.insert(next) {
            return None;
        }
        after = Some(next);
    }
}

/// Reconciles completed durable report intake with the home host and executes the keyed,
/// named-call `gpu.report.ack` (`job-ack/<vault>/<report>`) as the consuming lead before any
/// next presentation or dispatch. Persists pending ack state so lost replies replay safely,
/// following `gpu.report.page` cursors across all pages beyond the first 64 items.
pub(in crate::clock::handoff) fn reconcile_reports(p: &Profile, store: &crate::clock::Store) {
    let Ok(lead_key) = host_door_client::OwnKey::open(&p.lead_key) else {
        return;
    };
    let dir = ack_dir(store, &p.vault);
    let mut pending: std::collections::BTreeMap<Id, Id> = std::collections::BTreeMap::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with('.'))
            {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&path)
                && let Ok(saved) = serde_json::from_slice::<PendingAck>(&bytes)
            {
                pending.insert(saved.report, saved.intake);
            }
        }
    }
    for (report, intake) in fetch_received_intakes(p, &lead_key) {
        if pending.get(&report) != Some(&intake) {
            let _ = save_pending_ack(&dir, &PendingAck { report, intake });
            pending.insert(report, intake);
        }
    }
    for (report, intake) in pending {
        if send_report_ack(p, &lead_key, report, intake) {
            let _ = std::fs::remove_file(dir.join(report.to_hex()));
        } else {
            match find_report_state(p, &lead_key, report) {
                Some(Some(pack_gpu_jobs::forms::ReportState::Received(_))) | None => {
                    // Still awaiting ack (or pagination failed); keep pending file for retry.
                }
                Some(Some(
                    pack_gpu_jobs::forms::ReportState::Acked(_)
                    | pack_gpu_jobs::forms::ReportState::Unread(_)
                    | pack_gpu_jobs::forms::ReportState::None,
                ))
                | Some(None) => {
                    let _ = std::fs::remove_file(dir.join(report.to_hex()));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::ItemKey;
    use core_base::fingerprint::Purpose;
    use core_rows::scope::Place;
    use pack_talk::forms::{
        Addressed, BoundJobEnd, End as TalkEnd, PartArgs, PostArgs, TurnPlacing,
    };

    fn id(n: u8) -> Id {
        Id::of(Purpose::new("clock.handoff.test"), &[&[n]])
    }

    // Guards against a report for another request being delivered as this item's result.
    #[test]
    fn a_job_end_report_for_another_request_is_not_delivered() {
        let (item, other, room, vault, lead, order, result, report) =
            (id(1), id(2), id(3), id(4), id(5), id(6), id(7), id(8));
        let binding = Binding {
            key: ItemKey {
                vault,
                place: Place::whole_world(id(9)),
                room,
                kind: "job".into(),
                item,
            },
            asker: id(10),
            source: [0; 32],
            messages: vec![],
            lead,
            carrier: id(11),
            handler: id(12),
            rule: id(13),
        };
        let report_for = |request| {
            let text = format!(
                "answer to request {} (job): {}\nverdict kept",
                item.to_hex(),
                result.to_hex()
            );
            let bound = BoundJobEnd {
                post: PostArgs {
                    placing: TurnPlacing {
                        room,
                        thread: None,
                        head: None,
                        answers: None,
                        addressed: vec![Addressed::Person(lead)],
                        once_for: None,
                        continues: None,
                        regenerates: None,
                        started_session: None,
                    },
                    parts: vec![PartArgs {
                        text,
                        quote: None,
                    }],
                    end: TalkEnd::Complete,
                    level: None,
                },
                order,
                request,
                result,
                report,
            };
            Report {
                id: report,
                order,
                call: format!("job-end/{}/{}", vault.to_hex(), order.to_hex()),
                args: postcard::to_allocvec(&bound).unwrap(),
                status: Delivery::Due,
            }
        };
        assert_eq!(report_for(item).matches(&binding, order), Some(()));
        assert_eq!(report_for(other).matches(&binding, order), None);
    }
}
