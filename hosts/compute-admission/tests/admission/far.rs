//! The stand-in's service, as far as a paid create needs it: one listing, and the boxes it made. What it TOOK is
//! counted apart from what it was asked.

use forms_compute::kit::label;
use proofs_outside_service::{Answer, Route, Seen, Service};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Default)]
pub struct Held {
    pub now: u64,
    /// The name and the vault's tag of each box it made, one for each create it took.
    pub made: Vec<(String, String)>,
    /// The reply of the next create is lost, after it was taken.
    pub lose_reply: bool,
    /// It answers 500 when it is asked what became of one create; its list of boxes still answers.
    pub silent: bool,
}

pub struct Far {
    pub service: Service,
    held: Arc<Mutex<Held>>,
}

/// The value of one text field of a request. Every value the pack writes is plain.
fn field(body: &str, name: &str) -> String {
    let start = format!("\"{name}\":\"");
    let (_, rest) = body.split_once(&start).expect("the field");
    rest.split('"').next().unwrap().to_owned()
}

impl Held {
    fn a_box(&self, at: usize) -> String {
        let (name, tag) = &self.made[at];
        let (vault, lease, now) = (label::VAULT, label::LEASE, self.now);
        format!(
            r#"{{"id":"box-{at}","incarnation":"box-{at}-once","labels":{{"{vault}":"{tag}","{lease}":"{name}"}},
            "class":"small","region":"here","phase":"running","address":"box-{at}.example.invalid",
            "created":{now},"since":{now},"last_used":null}}"#
        )
    }

    fn named(&self, name: &str) -> Option<String> {
        let at = self.made.iter().position(|(made, _)| made == name)?;
        Some(self.a_box(at))
    }

    fn answer(&mut self, seen: &Seen) -> Answer {
        let now = self.now;
        let (path, query) = seen.path.split_once('?').unwrap_or((&seen.path, ""));
        match (seen.method.as_str(), path) {
            ("GET", "/v1/quote") => Answer::new(
                200,
                format!(
                    r#"{{"as_of":{now},"offers":[{{"class":"small","region":"here","threads":2,"memory_mib":4096,
                    "disk_mib":20480,"per_hour":90000,"disk_per_hour":1000,"rounding_ms":1000,"startup_ms":30000,
                    "teardown_ms":60000,"expires":4000000000000,"cash":"impossible"}}]}}"#
                ),
            ),
            ("GET", "/v1/boxes") => {
                let name = query.strip_prefix("name=").unwrap_or_default();
                let boxes = self.named(name).unwrap_or_default();
                Answer::new(
                    200,
                    format!(r#"{{"as_of":{now},"whole":true,"boxes":[{boxes}]}}"#),
                )
            }
            ("POST", "/v1/boxes") => {
                let body = String::from_utf8(seen.body.clone()).unwrap();
                let made = (field(&body, "name"), field(&body, label::VAULT));
                self.made.push(made);
                if std::mem::take(&mut self.lose_reply) {
                    return Answer::as_written(vec![]);
                }
                Answer::new(200, self.a_box(self.made.len() - 1))
            }
            _ if self.silent => Answer::new(500, ""),
            ("GET", _) => {
                let name = path.rsplit('/').next().unwrap();
                match self.named(name).filter(|_| path.starts_with("/v1/boxes/")) {
                    Some(one) => Answer::new(200, one),
                    None => Answer::new(404, "{}"),
                }
            }
            _ => Answer::new(404, "{}"),
        }
    }
}

impl Far {
    pub fn start() -> Far {
        let held = Arc::new(Mutex::new(Held::default()));
        let route = |method: &str| {
            let held = held.clone();
            Route::new(method, "/v1/*", move |seen: &Seen| {
                held.lock().unwrap().answer(seen)
            })
        };
        let service = Service::start(["GET", "POST", "DELETE"].map(route).into());
        Far { service, held }
    }

    pub fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap()
    }

    /// How many creates arrived, taken or not.
    pub fn creates_asked(&self) -> usize {
        let seen = self.service.seen();
        seen.iter().filter(|seen| seen.method == "POST").count()
    }
}
