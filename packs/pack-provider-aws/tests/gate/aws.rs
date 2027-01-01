//! AWS on loopback ports: EC2 at its two hosts in two regions, and Budgets, for two accounts. It answers as EC2 does, in
//! XML, and checks no signature: the core makes none (need G5). What was made stands between calls, and one fault at a time
//! is laid on it.

use core_pack_api::rows::scope::Moment;
use forms_compute::kit::moment;
use proofs_outside_service::{Answer, Route, Seen, Service};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

pub const OWNERS: [&str; 2] = ["acct-0001", "acct-0002"];
pub const REGIONS: [&str; 2] = ["us-east-1", "us-west-2"];
/// Made-up logins: no such key exists.
pub const KEYS: [&str; 2] = ["stand-in-key-0001", "stand-in-key-0002"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    Create,
    End,
    Find,
    Budgets,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Answers this status with this code, and takes nothing.
    Error(u16, &'static str),
    /// Takes the request, and its reply is lost.
    ReplyLost,
    /// Closes the connection, and takes nothing.
    Dropped,
}

pub type Fields = BTreeMap<String, String>;

pub struct Instance {
    pub id: String,
    pub asked: Fields,
    pub state: &'static str,
    pub reason: &'static str,
    made_at: u64,
}

pub struct Volume {
    pub id: String,
    pub holder: String,
    pub asked: Fields,
    made_at: u64,
}

pub struct Account {
    /// The number it answers as the owner of what stands in it.
    pub answers_as: String,
    pub budgets: Value,
    /// Each thing is shown twice.
    pub twins: bool,
    pub instances: Vec<Instance>,
    pub volumes: Vec<Volume>,
}

pub struct Far {
    /// Amazon's clock, which the test moves beside the vault's.
    pub now: u64,
    pub held: [Account; 2],
    /// How many things one page of a listing holds.
    pub page: usize,
    /// What was made is not shown yet, in any listing nor by its id.
    pub hidden: bool,
    /// Actions that came to a host or by a method that is not theirs.
    pub crossed: usize,
    faults: VecDeque<(On, Fault)>,
    numbers: u64,
}

pub fn budgets(gross: &str, net: &str) -> Value {
    let one = |name: &str, credit: bool, limit: &str, spent: &str| {
        json!({
            "BudgetName": name, "BudgetType": "COST", "TimeUnit": "MONTHLY",
            "BudgetLimit": { "Amount": limit, "Unit": "USD" },
            "CostTypes": { "IncludeCredit": credit, "IncludeRefund": credit, "IncludeTax": true },
            "CalculatedSpend": { "ActualSpend": { "Amount": spent, "Unit": "USD" } },
        })
    };
    let net = one("oneiron-net", true, "1.0", net);
    // No service of Amazon's says the last of these.
    json!({ "OneironStandIn": true, "Budgets": [net, one("oneiron-gross", false, "1000.0", gross)] })
}

fn written(at: u64) -> String {
    moment::write(Moment(at)).unwrap()
}

fn error(status: u16, code: &str) -> Answer {
    let said = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Response><Errors><Error><Code>{code}</Code><Message>It \
         failed &amp; made nothing.</Message></Error></Errors><RequestID>r-1</RequestID></Response>"
    );
    Answer::new(status, said)
}

fn document(name: &str, inside: &str) -> Answer {
    let space = "http://ec2.amazonaws.com/doc/2016-11-15/";
    let said = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<{name}Response xmlns=\"{space}\">\n  <requestId>r-1</requestId>\n  \
         {inside}\n</{name}Response>"
    );
    Answer::new(200, said)
}

/// What a form or a query says, as the far side reads it.
pub fn fields(text: &str) -> Fields {
    let read = |text: &str| {
        let (mut out, mut rest) = (Vec::new(), text.as_bytes());
        while let Some((&first, more)) = rest.split_first() {
            rest = more;
            if first == b'%' {
                let hex = std::str::from_utf8(&more[..2]).unwrap();
                out.push(u8::from_str_radix(hex, 16).unwrap());
                rest = &more[2..];
            } else {
                out.push(if first == b'+' { b' ' } else { first });
            }
        }
        String::from_utf8(out).unwrap()
    };
    let pairs = text.split('&').filter_map(|pair| pair.split_once('='));
    pairs
        .map(|(name, value)| (read(name), read(value)))
        .collect()
}

/// What EC2 was asked, in the query or in the body.
pub fn asked(seen: &Seen) -> Fields {
    match seen.path.split_once('?') {
        Some((_, query)) => fields(query),
        None => fields(std::str::from_utf8(&seen.body).unwrap()),
    }
}

/// The tags a create gave this kind of thing.
fn tags(asked: &Fields, at: u32) -> Vec<(String, String)> {
    let tag = |n: u32| {
        let of = |what: &str| asked.get(&format!("TagSpecification.{at}.Tag.{n}.{what}"));
        Some((of("Key")?.clone(), of("Value")?.clone()))
    };
    (1..).map_while(tag).collect()
}

fn tag_set(tags: &[(String, String)]) -> String {
    let one = |(key, value): &(String, String)| {
        format!("<item><key>{key}</key><value>{value}</value></item>")
    };
    format!(
        "<tagSet>{}</tagSet>",
        tags.iter().map(one).collect::<String>()
    )
}

/// Whether a thing of this owner with these tags and this state passes every filter it was asked by.
fn passes(asked: &Fields, owner: &str, tags: &[(String, String)], status: &str) -> bool {
    (1..)
        .map_while(|n| {
            let name = asked.get(&format!("Filter.{n}.Name"))?;
            Some((name, &asked[&format!("Filter.{n}.Value.1")]))
        })
        .all(|(name, wanted)| match name.strip_prefix("tag:") {
            Some(key) => tags.iter().any(|(k, v)| k == key && v == wanted),
            None if name == "owner-id" => owner == wanted,
            None => name == "status" && status == wanted,
        })
}

impl Instance {
    fn shown(&self, region: &str) -> String {
        let asked = |name: &str| self.asked.get(name).cloned().unwrap_or_default();
        let spot = match asked("InstanceMarketOptions.MarketType").as_str() {
            "spot" => "<instanceLifecycle>spot</instanceLifecycle>",
            _ => "",
        };
        let reason = match self.reason {
            "" => String::new(),
            code => format!("<stateReason><code>{code}</code><message/></stateReason>"),
        };
        format!(
            "<item><instanceId>{}</instanceId><instanceState><code>16</code><name>{}</name></instanceState>\
             <instanceType>{}</instanceType><launchTime>{}</launchTime><placement><availabilityZone>{region}a\
             </availabilityZone></placement><ipAddress>192.0.2.7</ipAddress>{reason}{spot}{}</item>",
            self.id,
            self.state,
            asked("InstanceType"),
            written(self.made_at),
            tag_set(&tags(&self.asked, 1)),
        )
    }
}

impl Volume {
    fn status(&self) -> &'static str {
        if self.holder.is_empty() {
            "available"
        } else {
            "in-use"
        }
    }

    fn shown(&self) -> String {
        format!(
            "<item><volumeId>{}</volumeId><size>{}</size><status>{}</status><createTime>{}</createTime>{}</item>",
            self.id,
            self.asked["BlockDeviceMapping.1.Ebs.VolumeSize"],
            self.status(),
            written(self.made_at),
            tag_set(&tags(&self.asked, 2)),
        )
    }
}

impl Far {
    pub fn lay(&mut self, on: On, fault: Fault) {
        self.faults.push_back((on, fault));
    }

    fn fault(&mut self, on: On) -> Option<Fault> {
        let at = self.faults.iter().position(|(about, _)| *about == on)?;
        self.faults.remove(at).map(|(_, fault)| fault)
    }

    pub fn first(&mut self) -> &mut Account {
        &mut self.held[0]
    }

    /// An instance ends, for this reason; its volume goes with it when it was made to.
    pub fn ends(&mut self, whose: usize, id: &str, reason: &'static str) {
        let held = &mut self.held[whose];
        let one = held.instances.iter_mut().find(|one| one.id == id).unwrap();
        (one.state, one.reason) = ("terminated", reason);
        let goes = one.asked["BlockDeviceMapping.1.Ebs.DeleteOnTermination"] == "true";
        held.volumes.retain(|volume| !(goes && volume.holder == id));
        let left = held.volumes.iter_mut().filter(|volume| volume.holder == id);
        left.for_each(|volume| volume.holder.clear());
    }

    fn run(&mut self, whose: usize, region: &str, asked: Fields) -> Answer {
        let now = self.now;
        let held = &mut self.held[whose];
        let token = |one: &&Instance| one.asked["ClientToken"] == asked["ClientToken"];
        if held.instances.iter().find(token).is_none() {
            self.numbers += 1;
            let id = format!("i-{:017x}", self.numbers);
            held.volumes.push(Volume {
                id: format!("vol-{:017x}", self.numbers),
                holder: id.clone(),
                asked: asked.clone(),
                made_at: now,
            });
            held.instances.push(Instance {
                id,
                asked: asked.clone(),
                state: "running",
                reason: "",
                made_at: now,
            });
        }
        let one = held.instances.iter().find(token).unwrap();
        let inside = format!(
            "<reservationId>r-0001</reservationId><ownerId>{}</ownerId><instancesSet>{}</instancesSet>",
            held.answers_as,
            one.shown(region)
        );
        document("RunInstances", &inside)
    }

    /// One page of what was found, by the token it was asked with.
    fn page(&self, asked: &Fields, found: Vec<String>) -> (String, String) {
        let from: usize = asked.get("NextToken").map_or(0, |at| at.parse().unwrap());
        let to = (from + self.page).min(found.len());
        let next = match to < found.len() {
            true => format!("<nextToken>{to}</nextToken>"),
            false => String::new(),
        };
        (found[from.min(to)..to].concat(), next)
    }

    fn describe(&self, whose: usize, region: &str, asked: &Fields) -> Answer {
        let held = &self.held[whose];
        if asked["Action"] == "DescribeVolumes" {
            let wanted = asked.get("VolumeId.1");
            let shown = held.volumes.iter().filter(|_| !self.hidden);
            let mut all: Vec<&Volume> = shown.collect();
            all.retain(|one| wanted.is_none_or(|id| *id == one.id));
            if wanted.is_some() && all.is_empty() {
                return error(400, "InvalidVolume.NotFound");
            }
            all.retain(|one| passes(asked, &held.answers_as, &tags(&one.asked, 2), one.status()));
            let all = all.repeat(1 + usize::from(held.twins));
            let (items, next) = self.page(asked, all.iter().map(|one| one.shown()).collect());
            let inside = format!("<volumeSet>{items}</volumeSet>{next}");
            return document("DescribeVolumes", &inside);
        }
        let wanted = asked.get("InstanceId.1");
        let shown = held.instances.iter().filter(|_| !self.hidden);
        let mut all: Vec<&Instance> = shown.collect();
        all.retain(|one| wanted.is_none_or(|id| *id == one.id));
        if wanted.is_some() && all.is_empty() {
            return error(400, "InvalidInstanceID.NotFound");
        }
        all.retain(|one| passes(asked, &held.answers_as, &tags(&one.asked, 1), one.state));
        let all = all.repeat(1 + usize::from(held.twins));
        let reserved = |one: &&Instance| {
            format!(
                "<item><ownerId>{}</ownerId><instancesSet>{}</instancesSet></item>",
                held.answers_as,
                one.shown(region)
            )
        };
        let (items, next) = self.page(asked, all.iter().map(reserved).collect());
        let inside = format!("<reservationSet>{items}</reservationSet>{next}");
        document("DescribeInstances", &inside)
    }

    fn end(&mut self, whose: usize, asked: &Fields) -> Answer {
        if let Some(id) = asked.get("InstanceId.1") {
            if !self.held[whose].instances.iter().any(|one| one.id == *id) {
                return error(400, "InvalidInstanceID.NotFound");
            }
            self.ends(whose, id, "Client.UserInitiatedShutdown");
            return document("TerminateInstances", "<instancesSet/>");
        }
        self.held[whose]
            .volumes
            .retain(|one| one.id != asked["VolumeId"]);
        document("DeleteVolume", "<return>true</return>")
    }

    fn answer(&mut self, host: Host, seen: &Seen) -> Answer {
        let login = seen.header("authorization").unwrap_or_default();
        let whose = KEYS.iter().position(|key| login == format!("Bearer {key}"));
        let Some(whose) = whose else {
            return error(401, "AuthFailure");
        };
        let (on, asked) = match host {
            Host::Budgets => (On::Budgets, Fields::new()),
            _ => match asked(seen) {
                asked if seen.method == "GET" => (On::Find, asked),
                asked if asked["Action"] == "RunInstances" => (On::Create, asked),
                asked => (On::End, asked),
            },
        };
        let fault = self.fault(on);
        match fault {
            Some(Fault::Error(status, code)) => return error(status, code),
            Some(Fault::Dropped) => return Answer::as_written(vec![]),
            _ => {}
        }
        let action = asked.get("Action").map_or("", String::as_str);
        let said = match (host, seen.method.as_str(), action) {
            (Host::Budgets, "POST", _) => {
                let body: Value = serde_json::from_slice(&seen.body).unwrap();
                let target = seen.header("x-amz-target").unwrap_or_default();
                assert_eq!(target, "AWSBudgetServiceGateway.DescribeBudgets");
                match body["AccountId"] == OWNERS[whose] {
                    true => Answer::new(200, self.held[whose].budgets.to_string()),
                    false => error(403, "AccessDenied"),
                }
            }
            (
                Host::Asks(region) | Host::Ends(region),
                "GET",
                "DescribeInstances" | "DescribeVolumes",
            ) => self.describe(whose, region, &asked),
            (Host::Asks(region), "POST", "RunInstances") => self.run(whose, region, asked),
            (Host::Ends(_), "POST", "TerminateInstances" | "DeleteVolume") => {
                self.end(whose, &asked)
            }
            _ => {
                self.crossed += 1;
                error(400, "InvalidAction")
            }
        };
        match fault {
            Some(Fault::ReplyLost) => Answer::as_written(vec![]),
            _ => said,
        }
    }
}

/// Which of Amazon's hosts a loopback port stands for.
#[derive(Clone, Copy, Debug)]
pub enum Host {
    Asks(&'static str),
    Ends(&'static str),
    Budgets,
}

pub struct Aws {
    /// The port of each region that is asked and makes, and of its second host, which ends.
    pub asks: [Service; 2],
    pub ends: [Service; 2],
    pub budgets: Service,
    far: Arc<Mutex<Far>>,
}

impl Aws {
    pub fn start() -> Aws {
        let account = |owner_id: &str| Account {
            answers_as: owner_id.into(),
            budgets: budgets("18.42", "0.0"),
            twins: false,
            instances: Vec::new(),
            volumes: Vec::new(),
        };
        let far = Arc::new(Mutex::new(Far {
            now: 0,
            held: OWNERS.map(account),
            page: 100,
            hidden: false,
            crossed: 0,
            faults: VecDeque::new(),
            numbers: 0,
        }));
        let host = |host: Host| {
            let route = |method: &str| {
                let far = Arc::clone(&far);
                Route::new(method, "/*", move |seen| {
                    far.lock().unwrap().answer(host, seen)
                })
            };
            Service::start(["GET", "POST", "DELETE", "PUT", "PATCH"].map(route).into())
        };
        Aws {
            asks: REGIONS.map(|region| host(Host::Asks(region))),
            ends: REGIONS.map(|region| host(Host::Ends(region))),
            budgets: host(Host::Budgets),
            far,
        }
    }

    pub fn far(&self) -> MutexGuard<'_, Far> {
        self.far.lock().unwrap()
    }

    /// Every request so far, whatever host it came to.
    pub fn seen(&self) -> Vec<Seen> {
        let hosts = self.asks.iter().chain(&self.ends).chain([&self.budgets]);
        hosts.flat_map(Service::seen).collect()
    }

    /// The paid creates so far, as they were asked.
    pub fn creates(&self) -> Vec<Fields> {
        let posts = self.asks.iter().flat_map(Service::seen);
        let posts = posts.filter(|seen| seen.method == "POST");
        posts.map(|seen| asked(&seen)).collect()
    }

    pub fn ended(&self) -> Vec<Fields> {
        let posts = self.ends.iter().flat_map(Service::seen);
        let posts = posts.filter(|seen| seen.method == "POST");
        posts.map(|seen| asked(&seen)).collect()
    }
}
