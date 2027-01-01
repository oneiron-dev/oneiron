//! The service of the stand-in provider, on a loopback port, with one book for each login. It takes each change once,
//! and lays one fault at a time. It speaks the few fields the stand-in's pack reads and writes, by hand: this crate
//! has no reader of JSON.

use forms_compute::kit::label;
use proofs_host::{Answer, Route, Seen, Service};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

/// What a request is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum On {
    Quote,
    Meter,
    List,
    OneBox,
    Ended,
    Create,
    End,
    Exec,
    ExecRead,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Answers this status, and takes nothing.
    Status(u16),
    /// Takes the request, and its reply is lost.
    ReplyLost,
    /// Closes the connection with no answer, and takes nothing.
    Dropped,
    Refuses,
    /// A listing or a meter that is not whole, and says so.
    Partial,
}

#[derive(Clone, Debug)]
pub struct FarBox {
    pub id: String,
    pub vault_tag: String,
    pub name: String,
    pub class: String,
    pub phase: &'static str,
    pub created: u64,
    pub since: u64,
    pub last_used: Option<u64>,
    pub ends_at: u64,
    pub per_hour: u64,
}

#[derive(Clone, Debug)]
pub struct FarVolume {
    pub id: String,
    pub vault_tag: String,
    pub name: String,
    pub bytes: u64,
    pub mounted: bool,
    pub scratch: bool,
    pub created: u64,
    pub last_used: u64,
}

#[derive(Clone, Debug)]
pub struct Fund {
    pub granted: u64,
    pub remaining: u64,
    pub order: u16,
    pub ends_at: Option<u64>,
}

/// What one customer of the service holds.
#[derive(Clone, Debug, Default)]
pub struct Book {
    pub boxes: Vec<FarBox>,
    pub volumes: Vec<FarVolume>,
    pub funds: Vec<Fund>,
    /// Ended boxes: id, name, when, how long.
    pub ends: Vec<(String, String, u64, u64)>,
    /// Name, amount, when.
    pub postings: Vec<(String, u64, u64)>,
    pub per_hour: u64,
    pub cash: &'static str,
    pub auto_top_up: bool,
}

#[derive(Default)]
pub struct Far {
    pub now: u64,
    pub books: BTreeMap<String, Book>,
    pub taken: BTreeMap<(String, On), usize>,
    pub faults: VecDeque<(On, Fault)>,
    replies: BTreeMap<String, String>,
    made: usize,
    execs: BTreeMap<String, String>,
    closed: Vec<String>,
}

fn field(body: &str, name: &str) -> String {
    let from = format!("\"{name}\":");
    let rest = body.split_once(&from).map_or("", |(_, rest)| rest);
    let text = rest.strip_prefix('"').and_then(|rest| rest.split_once('"'));
    let number = || rest.chars().take_while(char::is_ascii_digit).collect();
    text.map_or_else(number, |(text, _)| text.to_owned())
}

fn maybe(n: Option<u64>) -> String {
    n.map_or("null".into(), |n| n.to_string())
}

fn labels(tag: &str, name: &str) -> String {
    format!(
        r#"{{"{}":"{tag}","{}":"{name}"}}"#,
        label::VAULT,
        label::LEASE
    )
}

impl FarBox {
    fn json(&self) -> String {
        format!(
            r#"{{"id":"{0}","incarnation":"{0}-1","labels":{1},"class":"{2}","region":"here","phase":"{3}","address":"{0}.example.invalid","created":{4},"since":{5},"last_used":{6}}}"#,
            self.id,
            labels(&self.vault_tag, &self.name),
            self.class,
            self.phase,
            self.created,
            self.since,
            maybe(self.last_used)
        )
    }
}

impl FarVolume {
    fn json(&self) -> String {
        format!(
            r#"{{"id":"{0}","incarnation":"{0}-1","labels":{1},"bytes":{2},"bytes_max":null,"mounted":{3},"scratch":{4},"created":{5},"last_used":{6}}}"#,
            self.id,
            labels(&self.vault_tag, &self.name),
            self.bytes,
            self.mounted,
            self.scratch,
            self.created,
            self.last_used
        )
    }
}

fn joined(items: impl Iterator<Item = String>) -> String {
    format!("[{}]", items.collect::<Vec<_>>().join(","))
}

fn path(seen: &Seen) -> &str {
    seen.path.split('?').next().unwrap()
}

fn query(seen: &Seen, name: &str) -> String {
    let pairs = seen.path.split_once('?').map_or("", |(_, pairs)| pairs);
    let mut values = pairs.split('&').filter_map(|pair| pair.split_once('='));
    values
        .find(|(called, _)| *called == name)
        .map_or(String::new(), |(_, v)| v.to_owned())
}

fn about(seen: &Seen) -> Option<On> {
    let parts: Vec<&str> = path(seen).split('/').skip(2).collect();
    Some(match (seen.method.as_str(), parts.as_slice()) {
        ("GET", ["quote"]) => On::Quote,
        ("GET", ["meter"]) => On::Meter,
        ("GET", ["boxes"]) => On::List,
        ("GET", ["boxes", _]) => On::OneBox,
        ("GET", ["boxes", _, "exec", _]) => On::ExecRead,
        ("GET", ["ends", _]) => On::Ended,
        ("POST", ["boxes"]) => On::Create,
        ("POST", ["boxes", _, "exec"]) => On::Exec,
        ("POST", ["boxes", _, "stop"]) | ("DELETE", ["boxes" | "volumes", _]) => On::End,
        _ => return None,
    })
}

impl Book {
    fn end(&mut self, at: usize, now: u64) {
        let one = self.boxes.remove(at);
        let stood = now - one.created;
        let amount = stood * one.per_hour / 3_600_000;
        self.postings.push((one.name.clone(), amount, now));
        // The grant is drawn by what was posted.
        let mut due = amount;
        for fund in &mut self.funds {
            let part = due.min(fund.remaining);
            fund.remaining -= part;
            due -= part;
        }
        self.ends.push((one.id, one.name, now, stood));
    }
}

impl Far {
    pub fn lay(&mut self, on: On, fault: Fault) {
        self.faults.push_back((on, fault));
    }

    pub fn took(&self, login: &str, on: On) -> usize {
        self.taken
            .get(&(login.to_owned(), on))
            .copied()
            .unwrap_or(0)
    }

    fn change(&mut self, login: &str, on: On, seen: &Seen) -> Option<String> {
        let body = String::from_utf8_lossy(&seen.body).into_owned();
        let key = match on {
            On::Create => field(&body, "name"),
            On::Exec => field(&body, "id"),
            _ => query(seen, "op"),
        };
        if let Some(reply) = self.replies.get(&key) {
            return Some(reply.clone());
        }
        let now = self.now;
        let id = path(seen).split('/').nth(3).unwrap_or("").to_owned();
        let book = self.books.get_mut(login)?;
        let reply = match on {
            On::Create if self.closed.contains(&key) => r#"{"refused":true}"#.to_owned(),
            On::Create => {
                let run: u64 = field(&body, "run_ms").parse().unwrap();
                let one = FarBox {
                    id: format!("box-{}", self.made),
                    vault_tag: field(&body, label::VAULT),
                    name: key.clone(),
                    class: field(&body, "class"),
                    phase: "running",
                    created: now,
                    since: now,
                    last_used: None,
                    ends_at: now + run,
                    per_hour: book.per_hour,
                };
                self.made += 1;
                book.boxes.push(one.clone());
                one.json()
            }
            On::Exec => {
                let ran = r#"{"state":"exited","exit":0,"took_ms":12,"out":"ran\n"}"#.to_owned();
                self.execs.insert(key.clone(), ran.clone());
                ran
            }
            _ if seen.path.starts_with("/v1/volumes/") => {
                let at = book.volumes.iter().position(|one| one.id == id)?;
                book.volumes.remove(at);
                r#"{"deleted":true}"#.to_owned()
            }
            _ => {
                let at = book.boxes.iter().position(|one| one.id == id)?;
                if seen.method == "POST" {
                    (book.boxes[at].phase, book.boxes[at].since) = ("stopped", now);
                } else {
                    book.end(at, now);
                }
                r#"{"deleted":true}"#.to_owned()
            }
        };
        *self.taken.entry((login.to_owned(), on)).or_default() += 1;
        self.replies.insert(key, reply.clone());
        Some(reply)
    }

    fn read(&mut self, login: &str, on: On, seen: &Seen, whole: bool) -> Option<String> {
        let now = self.now;
        let last = path(seen).rsplit('/').next()?.to_owned();
        let book = self.books.get(login)?;
        Some(match on {
            On::Quote => format!(
                r#"{{"as_of":{now},"offers":[{{"class":"small","region":"here","threads":4,"memory_mib":8192,"disk_mib":20480,"per_hour":{},"disk_per_hour":1000,"rounding_ms":1000,"startup_ms":30000,"teardown_ms":60000,"expires":4000000000000,"cash":"{}"}}]}}"#,
                book.per_hour, book.cash
            ),
            On::List => {
                let name = query(seen, "name");
                let here = book.boxes.iter().filter(|one| one.name == name && whole);
                format!(
                    r#"{{"as_of":{now},"whole":{whole},"boxes":{}}}"#,
                    joined(here.map(FarBox::json))
                )
            }
            On::OneBox => book
                .boxes
                .iter()
                .find(|one| one.id == last || one.name == last)?
                .json(),
            On::Ended => match book.ends.iter().find(|end| end.0 == last || end.1 == last) {
                Some((id, name, at, stood)) => {
                    format!(r#"{{"id":"{id}","name":"{name}","at":{at},"billed_ms":{stood}}}"#)
                }
                None => self.replies.get(&last)?.clone(),
            },
            On::ExecRead => self.execs.get(&last)?.clone(),
            On::Meter => {
                let unit = r#""unit_class":"credit","unit":"compute.credit.usd_micro""#;
                let postings = book.postings.iter().enumerate().map(|(i, (name, amount, at))| {
                    format!(r#"{{"id":"posting-{i}","lease":"{name}",{unit},"amount":{amount},"at":{at},"settled":true}}"#)
                });
                let funds = book.funds.iter().map(|f| {
                    format!(
                        r#"{{"tranche":"t{0}",{unit},"granted":{1},"remaining":{2},"drain_order":{0},"ends_at":{3}}}"#,
                        f.order, f.granted, f.remaining, maybe(f.ends_at)
                    )
                });
                format!(
                    r#"{{"sequence":{now},"as_of":{now},"through":{now},"whole":{whole},"next":null,"postings":{},"funds":{},"boxes":{},"volumes":{},"cash":"{}","auto_top_up":{},"tariff":"the tariff"}}"#,
                    joined(postings),
                    joined(funds),
                    joined(book.boxes.iter().map(FarBox::json)),
                    joined(book.volumes.iter().map(FarVolume::json)),
                    book.cash,
                    book.auto_top_up
                )
            }
            _ => return None,
        })
    }

    fn answer(&mut self, on: On, seen: &Seen) -> Answer {
        let now = self.now;
        for book in self.books.values_mut() {
            while let Some(at) = book.boxes.iter().position(|one| one.ends_at <= now) {
                let end = book.boxes[at].ends_at;
                book.end(at, end);
            }
        }
        let login = seen
            .header("Authorization")
            .and_then(|held| held.strip_prefix("Bearer "));
        let Some(login) = login
            .filter(|login| self.books.contains_key(*login))
            .map(str::to_owned)
        else {
            return Answer::new(401, "");
        };
        let laid = self.faults.iter().position(|(about, _)| *about == on);
        let fault = laid
            .and_then(|at| self.faults.remove(at))
            .map(|(_, fault)| fault);
        match fault {
            Some(Fault::Status(status)) => return Answer::new(status, "{}"),
            Some(Fault::Dropped) => return Answer::as_written(vec![]),
            Some(Fault::Refuses) => return Answer::new(200, r#"{"refused":true}"#),
            _ => {}
        }
        let said = match on {
            On::Create | On::End | On::Exec => self.change(&login, on, seen),
            _ => self.read(&login, on, seen, fault != Some(Fault::Partial)),
        };
        if fault == Some(Fault::ReplyLost) {
            return Answer::as_written(vec![]);
        }
        let Some(said) = said else {
            let name = path(seen).rsplit('/').next().unwrap().to_owned();
            // Of a name nothing stands under, it says for certain that nothing will.
            if matches!(on, On::OneBox | On::Ended) && name.starts_with('l') {
                self.closed.push(name);
                return Answer::new(404, r#"{"never":true}"#);
            }
            return Answer::new(404, "{}");
        };
        Answer::new(200, said)
    }
}

pub struct StandIn {
    pub service: Service,
    far: Arc<Mutex<Far>>,
}

impl StandIn {
    /// A service that knows these logins, each with 5 units of credit.
    pub fn start(logins: &[&str]) -> StandIn {
        let book = Book {
            funds: vec![Fund {
                granted: 5_000_000,
                remaining: 5_000_000,
                order: 1,
                ends_at: None,
            }],
            per_hour: 90_000,
            cash: "impossible",
            ..Book::default()
        };
        let books = logins
            .iter()
            .map(|login| (login.to_string(), book.clone()))
            .collect();
        let far = Arc::new(Mutex::new(Far {
            books,
            ..Far::default()
        }));
        let route = |method: &str| {
            let far = far.clone();
            Route::new(method, "/v1/*", move |seen: &Seen| {
                let mut far = far.lock().unwrap();
                about(seen).map_or_else(|| Answer::new(404, ""), |on| far.answer(on, seen))
            })
        };
        let service = Service::start(["GET", "POST", "DELETE"].map(route).into());
        StandIn { service, far }
    }

    pub fn far(&self) -> MutexGuard<'_, Far> {
        self.far.lock().unwrap()
    }

    /// How many requests about this arrived, taken or not.
    pub fn asked(&self, on: On) -> usize {
        self.service
            .seen()
            .iter()
            .filter(|seen| about(seen) == Some(on))
            .count()
    }
}
