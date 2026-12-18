//! The isolated adapter, not the Nebius HTTP API. Only the host can reconcile by effect id.
use super::{API, DELETE, GET, POST, refuse};
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};
use core_pack_api::{CoreCalls, FarAnswer, OutsideOutcome, PortCall, RequestFrame, RequestKey};
use serde::Deserialize;
use serde_json::Value;

const HOST: &str = "nebius.example";
const SNAPSHOT: &str = "/v1/snapshot";
const ORDERS: &str = "/v1/orders";

pub(super) fn requests() -> RequestTable {
    let shape = |method: &str, path: &str, class| RequestShape {
        host: HOST.into(),
        method: method.into(),
        path: path.into(),
        class,
    };
    RequestTable {
        shapes: vec![
            shape("GET", SNAPSHOT, RequestClass::Read),
            shape("POST", ORDERS, RequestClass::Pay),
            shape("DELETE", "/v1/resources/*", RequestClass::Destructive),
        ],
    }
}

fn frame(method: &str, path: &str) -> RequestFrame {
    RequestFrame {
        host: HOST.into(),
        method: method.into(),
        path: path.into(),
        ..RequestFrame::default()
    }
}

pub(super) fn snapshot(core: &dyn CoreCalls) -> Result<Snapshot, Refusal> {
    let request = frame("GET", SNAPSHOT);
    let bytes = core
        .call_port(&PortCall::new(API, GET), &request.encode(), None)
        .answered()?;
    let far = FarAnswer::read(&bytes)
        .filter(|far| far.status == 200)
        .ok_or_else(|| refuse("no provider snapshot"))?;
    serde_json::from_slice(&far.body).map_err(|_| refuse("malformed snapshot"))
}

pub(super) fn post(core: &dyn CoreCalls, order: Value) -> Result<RequestKey, Refusal> {
    // No pack-shaped LookUpFrame: the host asks by the original Gate effect id.
    let mut request = frame("POST", ORDERS);
    request.body = order.to_string().into_bytes();
    core.call_port(&PortCall::new(API, POST), &request.encode(), None)
        .journalled()
}

pub(super) fn delete(core: &dyn CoreCalls, id: &str) -> Result<RequestKey, Refusal> {
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    {
        return Err(refuse("invalid resource id"));
    }
    let request = frame("DELETE", &format!("/v1/resources/{id}"));
    core.call_port(&PortCall::new(API, DELETE), &request.encode(), None)
        .journalled()
}

#[derive(Deserialize)]
pub(super) struct Class {
    pub class: String,
    pub region: String,
    pub cents: u64,
}

#[derive(Deserialize)]
pub(super) struct Pod {
    pub account: String,
    pub key: String,
    pub id: String,
    pub disk: String,
    pub rate: u64,
    pub state: String,
    pub billed_ms: u64,
}

#[derive(Deserialize)]
pub(super) struct Disk {
    pub account: String,
    pub key: String,
    pub id: String,
    pub until: u64,
    pub verified: bool,
    pub failed: bool,
}

#[derive(Deserialize)]
pub(super) struct Bill {
    pub id: String,
    pub cents: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Snapshot {
    pub catalogue: Vec<Class>,
    pub expires: u64,
    pub end: bool,
    pub max: bool,
    pub disk_end: bool,
    pub balance: Option<u64>,
    pub disk_micros: u64,
    pub address_micros: u64,
    pub fixed: u64,
    pub pods: Vec<Pod>,
    pub disks: Vec<Disk>,
    pub bills: Vec<Bill>,
}

impl Snapshot {
    pub fn supported(&self) -> bool {
        self.end && self.max && self.disk_end
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Confirmation {
    Created { id: String, disk: String },
    Reconciled(Snapshot),
    Extended { id: String },
}

pub(super) fn confirmation(outcome: &OutsideOutcome) -> Option<Confirmation> {
    let OutsideOutcome::Sent { answer } = outcome else {
        return None;
    };
    let far = FarAnswer::read(answer).filter(|far| far.status == 200)?;
    serde_json::from_slice(&far.body).ok()
}
