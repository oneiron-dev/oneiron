//! The requests to AWS and the reading of its answers, as pure functions: the Query API of EC2 (version 2016-11-15), whose
//! answers are XML, and the JSON of Budgets and of EventBridge Scheduler.
//!
//! EC2 names its action in the query or the body, and its path is always `/`. A row of the request table sees neither (need
//! COMPUTE-N3), so the classes are kept apart by host and method: what makes is a POST to `ec2.<region>.amazonaws.com`, what
//! deletes is a POST to the same service's second host, `ec2.<region>.api.aws`, and what asks is a GET to that one.
//! [`ec2_request`] is the one place where an action meets its host and its method.

use crate::price::Listed;
use crate::xml::{self, Element};
use crate::{purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};
use core_pack_api::rows::scope::Moment;
use core_pack_api::{FarAnswer, LookUpFrame, RequestFrame};
use forms_compute::kit::{label, moment, money};
use forms_compute::names::unit;
use forms_compute::rent::{BoxObs, BoxPhase, ResourceRef, VolumeObs};
use serde::Serialize;
use serde_json::{Value, json};

pub const BUDGETS: &str = "budgets.amazonaws.com";

/// The regions whose hosts stand in the table. A request to any other does not leave.
#[rustfmt::skip]
pub const REGIONS: [&str; 6] = [
    "us-east-1", "us-east-2", "us-west-2", "eu-west-1", "eu-central-1", "ap-northeast-1",
];

/// The host of a region that makes, and is asked what became of a create.
pub fn ec2(region: &str) -> String {
    format!("ec2.{region}.amazonaws.com")
}

/// The same service at its second host: it is asked, and what stops or deletes is sent there.
pub fn ec2_end(region: &str) -> String {
    format!("ec2.{region}.api.aws")
}

pub fn scheduler(region: &str) -> String {
    format!("scheduler.{region}.amazonaws.com")
}

/// Every request that may leave, by its host, method and path. What is not here does not leave.
pub fn requests() -> RequestTable {
    use RequestClass::{Destructive, Pay, Read, Write};
    let shape = |host: &str, method: &str, path: &str, class| RequestShape {
        host: host.into(),
        method: method.into(),
        path: path.into(),
        class,
    };
    let mut shapes = vec![shape(BUDGETS, "POST", "/", Read)];
    for region in REGIONS {
        let (ec2, end, scheduler) = (ec2(region), ec2_end(region), scheduler(region));
        shapes.extend([
            shape(&ec2, "GET", "/", Read),
            shape(&ec2, "POST", "/", Pay),
            shape(&end, "GET", "/", Read),
            shape(&end, "POST", "/", Destructive),
            shape(&scheduler, "GET", "/schedules/*", Read),
            shape(&scheduler, "POST", "/schedules/*", Write),
            shape(&scheduler, "DELETE", "/schedules/*", Destructive),
        ]);
    }
    RequestTable { shapes }
}

// ---- The requests. None names a login: the body adds the handle. ----

/// What EC2 is asked to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    DescribeInstances,
    DescribeVolumes,
    RunInstances,
    TerminateInstances,
    DeleteVolume,
}

impl Action {
    pub fn name(self) -> &'static str {
        match self {
            Action::DescribeInstances => "DescribeInstances",
            Action::DescribeVolumes => "DescribeVolumes",
            Action::RunInstances => "RunInstances",
            Action::TerminateInstances => "TerminateInstances",
            Action::DeleteVolume => "DeleteVolume",
        }
    }
}

type Fields = Vec<(String, String)>;

fn fields(action: Action, more: &[(&str, &str)]) -> Fields {
    let first = [("Action", action.name()), ("Version", "2016-11-15")];
    let all = first.iter().chain(more);
    all.map(|(name, value)| (name.to_string(), value.to_string()))
        .collect()
}

/// A form body: everything but letters, digits and `-._~` by its bytes.
fn form(fields: &Fields) -> Vec<u8> {
    let written = |text: &str| -> String {
        let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b);
        let one = |b: u8| match plain(b) {
            true => char::from(b).to_string(),
            false => format!("%{b:02X}"),
        };
        text.bytes().map(one).collect()
    };
    let pair = |(name, value): &(String, String)| format!("{}={}", written(name), written(value));
    let pairs: Vec<String> = fields.iter().map(pair).collect();
    pairs.join("&").into_bytes()
}

fn ec2_request(region: &str, action: Action, fields: Fields) -> RequestFrame {
    let (host, method) = match action {
        Action::DescribeInstances | Action::DescribeVolumes => (ec2_end(region), "GET"),
        Action::RunInstances => (ec2(region), "POST"),
        Action::TerminateInstances | Action::DeleteVolume => (ec2_end(region), "POST"),
    };
    let mut frame = request(host, method, "/".into());
    if method == "GET" {
        frame.query = fields;
    } else {
        let kind = "application/x-www-form-urlencoded; charset=utf-8";
        frame.headers = vec![("Content-Type".into(), kind.into())];
        frame.body = form(&fields);
    }
    frame
}

fn request(host: String, method: &str, path: String) -> RequestFrame {
    RequestFrame {
        host,
        method: method.into(),
        path,
        ..RequestFrame::default()
    }
}

/// The question, sent to the host of the change itself, that tells what became of it.
fn seen_by(question: RequestFrame) -> Option<LookUpFrame> {
    Some(LookUpFrame {
        method: question.method,
        path: question.path,
        query: question.query,
        ..LookUpFrame::default()
    })
}

/// Every instance of the region, a page at a time.
pub fn instances(region: &str, page: &str) -> RequestFrame {
    let next = [("NextToken", page)];
    let next = &next[usize::from(page.is_empty())..];
    let action = Action::DescribeInstances;
    ec2_request(region, action, fields(action, next))
}

/// The instances that carry this lease's tag, whoever made them.
pub fn instances_of(region: &str, lease: &str) -> RequestFrame {
    let action = Action::DescribeInstances;
    let tag = format!("tag:{}", label::LEASE);
    let asked = [("Filter.1.Name", tag.as_str()), ("Filter.1.Value.1", lease)];
    ec2_request(region, action, fields(action, &asked))
}

/// The instances one create made: EC2 itself compares the key, the vault's tag and the account.
fn made_by(ask: &Run) -> RequestFrame {
    let action = Action::DescribeInstances;
    let (lease, vault) = (
        format!("tag:{}", label::LEASE),
        format!("tag:{}", label::VAULT),
    );
    let asked = [
        ("Filter.1.Name", lease.as_str()),
        ("Filter.1.Value.1", ask.lease),
        ("Filter.2.Name", &vault),
        ("Filter.2.Value.1", ask.vault_tag),
        ("Filter.3.Name", "owner-id"),
        ("Filter.3.Value.1", ask.owner_id),
    ];
    ec2_request(&ask.listed.region, action, fields(action, &asked))
}

pub fn instance(region: &str, id: &str) -> RequestFrame {
    let action = Action::DescribeInstances;
    ec2_request(region, action, fields(action, &[("InstanceId.1", id)]))
}

/// The volumes no instance holds: each of ours was made with one instance, and goes with it, so one that stands alone was
/// left behind.
pub fn lone_volumes(region: &str, page: &str) -> RequestFrame {
    let action = Action::DescribeVolumes;
    let asked = [
        ("Filter.1.Name", "status"),
        ("Filter.1.Value.1", "available"),
        ("NextToken", page),
    ];
    let asked = &asked[..3 - usize::from(page.is_empty())];
    ec2_request(region, action, fields(action, asked))
}

pub fn volume(region: &str, id: &str) -> RequestFrame {
    let action = Action::DescribeVolumes;
    ec2_request(region, action, fields(action, &[("VolumeId.1", id)]))
}

/// What an instance is made with.
pub struct Run<'a> {
    pub listed: &'a Listed,
    pub image: &'a str,
    /// The label of the create's key.
    pub lease: &'a str,
    pub vault_tag: &'a str,
    pub create_key: &'a Id,
    /// The number of the account it is made in.
    pub owner_id: &'a str,
}

/// The tag of a volume that was made with one instance, to be thrown away with it. A lease's tag alone says no such thing.
pub const SCRATCH: &str = "oneiron-scratch";

/// The token EC2 knows one create by: 64 characters at the most.
pub fn client_token(create_key: &Id) -> String {
    Id::of(purposes::CLIENT_TOKEN, &[create_key.as_bytes()]).to_hex()
}

/// One instance, its volume deleted with it, and both tagged as it is made. A Spot instance never pays more than its listed
/// rate, which [`Listed`] holds to the rate on demand.
pub fn run(ask: &Run) -> RequestFrame {
    let (one, action) = (ask.listed, Action::RunInstances);
    let (token, size) = (client_token(ask.create_key), one.disk_gb.to_string());
    let mut asked = fields(
        action,
        &[
            ("ClientToken", &token),
            ("ImageId", ask.image),
            ("InstanceType", one.instance_type()),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("InstanceInitiatedShutdownBehavior", "terminate"),
            ("BlockDeviceMapping.1.DeviceName", "/dev/sda1"),
            ("BlockDeviceMapping.1.Ebs.VolumeSize", &size),
            ("BlockDeviceMapping.1.Ebs.DeleteOnTermination", "true"),
        ],
    );
    let mut add = |name: String, value: &str| asked.push((name, value.to_owned()));
    for (at, kind) in [(1usize, "instance"), (2, "volume")] {
        add(format!("TagSpecification.{at}.ResourceType"), kind);
        let tags = [
            (label::VAULT, ask.vault_tag),
            (label::LEASE, ask.lease),
            (SCRATCH, "true"),
        ];
        for (tag, (key, value)) in tags.into_iter().take(at + 1).enumerate() {
            let tag = format!("TagSpecification.{at}.Tag.{}", tag + 1);
            add(format!("{tag}.Key"), key);
            add(format!("{tag}.Value"), value);
        }
    }
    if one.spot() {
        let spot = "InstanceMarketOptions.SpotOptions";
        add("InstanceMarketOptions.MarketType".into(), "spot");
        add(format!("{spot}.MaxPrice"), &dollars(one.per_hour));
        add(format!("{spot}.SpotInstanceType"), "one-time");
        add(format!("{spot}.InstanceInterruptionBehavior"), "terminate");
    }
    RequestFrame {
        look_up: seen_by(made_by(ask)),
        ..ec2_request(&one.region, action, asked)
    }
}

/// Millionths of a dollar as EC2 reads a price.
pub fn dollars(micro: u64) -> String {
    format!("{}.{:06}", micro / 1_000_000, micro % 1_000_000)
}

pub fn terminate(region: &str, id: &str) -> RequestFrame {
    let action = Action::TerminateInstances;
    RequestFrame {
        look_up: seen_by(instance(region, id)),
        ..ec2_request(region, action, fields(action, &[("InstanceId.1", id)]))
    }
}

pub fn delete_volume(region: &str, id: &str) -> RequestFrame {
    let action = Action::DeleteVolume;
    RequestFrame {
        look_up: seen_by(volume(region, id)),
        ..ec2_request(region, action, fields(action, &[("VolumeId", id)]))
    }
}

pub fn budgets(owner_id: &str) -> RequestFrame {
    let target = "AWSBudgetServiceGateway.DescribeBudgets";
    let kind = "application/x-amz-json-1.1";
    let mut frame = request(BUDGETS.into(), "POST", "/".into());
    let headers = [("Content-Type", kind), ("X-Amz-Target", target)];
    let header = |(name, value): (&str, &str)| (name.to_owned(), value.to_owned());
    frame.headers = headers.map(header).into();
    frame.body = json!({ "AccountId": owner_id }).to_string().into_bytes();
    frame
}

/// The one-time schedule by which AWS itself would end an instance. No entry sends it: it can only follow the create as a
/// second request, and may fail alone.
pub fn end_schedule(
    region: &str,
    name: &str,
    at: Moment,
    instance: &str,
    role: &str,
) -> Option<RequestFrame> {
    // To the second: what stands behind it is a zone, which has a field of its own.
    let at = moment::write(at)?;
    let input = json!({ "InstanceIds": [instance] }).to_string();
    let body = json!({
        "ScheduleExpression": format!("at({})", at.get(..19)?),
        "ScheduleExpressionTimezone": "UTC",
        "FlexibleTimeWindow": { "Mode": "OFF" },
        "ActionAfterCompletion": "DELETE",
        "ClientToken": name,
        "Target": {
            "Arn": "arn:aws:scheduler:::aws-sdk:ec2:terminateInstances", "RoleArn": role, "Input": input,
        },
    });
    let mut frame = request(scheduler(region), "POST", format!("/schedules/{name}"));
    frame.headers = vec![("Content-Type".into(), "application/json".into())];
    frame.body = body.to_string().into_bytes();
    Some(frame)
}

pub fn delete_schedule(region: &str, name: &str) -> RequestFrame {
    request(scheduler(region), "DELETE", format!("/schedules/{name}"))
}

// ---- The answers. What does not read whole says nothing. ----

/// An id of an instance or of a volume, by the prefix of its kind.
pub fn is_id(id: &str, prefix: &str) -> bool {
    let rest = id.strip_prefix(prefix);
    let fits = |rest: &str| {
        (1..=32).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_alphanumeric())
    };
    rest.is_some_and(fits)
}

fn document(far: &FarAnswer, name: &str) -> Option<Element> {
    let document = xml::read(&far.body).filter(|_| far.status == 200)?;
    (document.name == name).then_some(document)
}

/// EC2's own code says that there is no such thing (any more).
pub fn is_gone(far: &FarAnswer) -> bool {
    let document = xml::read(&far.body).filter(|_| far.status == 400);
    let code = document
        .as_ref()
        .and_then(|one| one.text(&["Errors", "Error", "Code"]));
    let gone = ["InvalidInstanceID.NotFound", "InvalidVolume.NotFound"];
    code.is_some_and(|code| gone.contains(&code))
}

/// One page of a listing. Not whole by itself when a page follows.
pub struct Listing<T> {
    pub items: Vec<T>,
    pub next: Option<String>,
}

fn next_of(document: &Element) -> Option<String> {
    document.text(&["nextToken"]).map(str::to_owned)
}

/// An instance as EC2 shows it, and the account it says it is of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instance {
    pub seen: BoxObs,
    pub owner_id: String,
    pub address: String,
    /// It is no more, and is shown for a while.
    pub ended: bool,
    /// Amazon took it back.
    pub taken: bool,
}

fn tag_of(element: &Element, key: &str) -> String {
    let mut tags = element.items("tagSet");
    let tag = tags.find(|tag| tag.text(&["key"]) == Some(key));
    let value = tag.and_then(|tag| tag.text(&["value"]));
    value.unwrap_or_default().to_owned()
}

fn read_instance(element: &Element, owner_id: &str) -> Option<Instance> {
    let text = |path: &[&str]| element.text(path).unwrap_or_default();
    let id = element.text(&["instanceId"]).filter(|id| is_id(id, "i-"))?;
    let state = element.text(&["instanceState", "name"])?;
    let zone = text(&["placement", "availabilityZone"]);
    let spot = text(&["instanceLifecycle"]) == "spot";
    let class = text(&["instanceType"]).to_owned();
    Some(Instance {
        seen: BoxObs {
            id: id.to_owned(),
            incarnation: id.to_owned(),
            vault_tag: tag_of(element, label::VAULT),
            lease_tag: tag_of(element, label::LEASE),
            class: if spot { class + Listed::SPOT } else { class },
            region: zone
                .trim_end_matches(|c: char| c.is_ascii_lowercase())
                .to_owned(),
            phase: match state {
                "pending" => BoxPhase::Starting,
                "running" => BoxPhase::Running,
                "stopping" | "stopped" => BoxPhase::Stopped,
                "shutting-down" | "terminated" => BoxPhase::Deleting,
                _ => BoxPhase::Unknown,
            },
            created_at: element.text(&["launchTime"]).and_then(moment::read),
            last_activity: None,
        },
        owner_id: owner_id.to_owned(),
        address: text(&["ipAddress"]).to_owned(),
        ended: state == "terminated",
        taken: text(&["stateReason", "code"]) == "Server.SpotInstanceTermination",
    })
}

/// The instances of one reservation, each with the account the reservation is of.
fn reserved(reservation: &Element) -> Option<Vec<Instance>> {
    let owner_id = reservation.text(&["ownerId"])?;
    let items = reservation.items("instancesSet");
    items.map(|one| read_instance(one, owner_id)).collect()
}

pub fn instances_seen(far: &FarAnswer) -> Option<Listing<Instance>> {
    let document = document(far, "DescribeInstancesResponse")?;
    document.child("reservationSet")?;
    let all: Option<Vec<_>> = document.items("reservationSet").map(reserved).collect();
    Some(Listing {
        items: all?.concat(),
        next: next_of(&document),
    })
}

/// The one instance a whole listing shows, when its own tags name a vault and a lease.
pub fn the_one(far: &FarAnswer) -> Option<Instance> {
    let listed = instances_seen(far).filter(|listed| listed.next.is_none())?;
    let [one] = <[Instance; 1]>::try_from(listed.items).ok()?;
    let tagged = !one.seen.vault_tag.is_empty() && !one.seen.lease_tag.is_empty();
    tagged.then_some(one)
}

/// What a create answers: its own reservation, or the listing in which a question about it looks.
pub fn made(far: &FarAnswer) -> Option<Vec<Instance>> {
    let own = document(far, "RunInstancesResponse");
    match own {
        Some(reservation) => reserved(&reservation),
        None => Some(instances_seen(far)?.items),
    }
}

pub fn volumes_seen(far: &FarAnswer) -> Option<Listing<VolumeObs>> {
    let document = document(far, "DescribeVolumesResponse")?;
    document.child("volumeSet")?;
    let read = |element: &Element| {
        let id = element.text(&["volumeId"]).filter(|id| is_id(id, "vol-"))?;
        let gib: u64 = element.text(&["size"])?.parse().ok()?;
        let bytes = gib.checked_mul(1 << 30)?;
        Some(VolumeObs {
            id: id.to_owned(),
            incarnation: id.to_owned(),
            vault_tag: tag_of(element, label::VAULT),
            bytes,
            bytes_max: Some(bytes),
            mounted: Some(element.text(&["status"])? != "available"),
            scratch: tag_of(element, SCRATCH) == "true",
            lease_tag: tag_of(element, label::LEASE),
            created_at: element.text(&["createTime"]).and_then(moment::read),
            last_used_at: None,
        })
    };
    let items: Option<Vec<_>> = document.items("volumeSet").map(read).collect();
    Some(Listing {
        items: items?,
        next: next_of(&document),
    })
}

/// Whether this volume is the very one that is held: its id and both its tags.
pub fn is_it(one: &VolumeObs, held: &ResourceRef) -> bool {
    let lease = label::key_label(&held.create_key);
    one.id == held.id && one.vault_tag == held.owner_tag && one.lease_tag == lease
}

/// What a budget of the Owner's counted this month, in millionths of a dollar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Spent {
    pub limit: u64,
    pub actual: u64,
}

/// The two budgets, by their names: before credits and after them. One that is missing, in another currency, or set to count
/// credits the other way is not known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Budgets {
    pub gross: Option<Spent>,
    pub net: Option<Spent>,
}

pub const UNIT: Name = unit::USD_MICRO;

/// The far side says that it is a stand-in of AWS, in a field Amazon's Budgets has not.
pub fn is_stand_in(far: &FarAnswer) -> bool {
    let said: Option<Value> = serde_json::from_slice(&far.body).ok();
    said.is_some_and(|said| said["OneironStandIn"] == true)
}

pub fn budgets_seen(far: &FarAnswer) -> Option<Budgets> {
    let said: Value = serde_json::from_slice(&far.body).ok()?;
    let listed = said
        .get("Budgets")?
        .as_array()
        .filter(|_| far.status == 200)?;
    let named = |name: &str, with_credit: bool| {
        let mut all = listed.iter();
        let one = all.find(|one| one["BudgetName"] == name)?;
        let counts = one.pointer("/CostTypes/IncludeCredit")?.as_bool()?;
        let monthly = one["TimeUnit"] == "MONTHLY" && one["BudgetType"] == "COST";
        let dollars = |path: &str| {
            let amount = one.pointer(path).filter(|amount| amount["Unit"] == "USD")?;
            // Less than nothing was spent when a refund came: that is no cost.
            let text = amount["Amount"].as_str()?;
            match text.starts_with('-') {
                true => Some(0),
                false => money::decimal_up(text, 6),
            }
        };
        let (limit, actual) = (
            dollars("/BudgetLimit")?,
            dollars("/CalculatedSpend/ActualSpend")?,
        );
        (monthly && counts == with_credit).then_some(Spent { limit, actual })
    };
    Some(Budgets {
        gross: named("oneiron-gross", false),
        net: named("oneiron-net", true),
    })
}

/// Why an instance is not this create's, when it is not: another account's, or another create's.
pub fn not_ours(one: &Instance, owner_id: &str, tag: &str, lease: &str) -> Option<Name> {
    if one.owner_id != owner_id {
        return Some(words::WRONG_ACCOUNT);
    }
    let ours = one.seen.vault_tag == tag && one.seen.lease_tag == lease;
    (!ours).then_some(words::NOT_ITS_OWN)
}
