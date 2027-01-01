//! Direct signed policy inputs shared by the quote and limit tests.
use core_pack_api::{
    SigningAct,
    base::{Id, Purpose, register::Name},
    decls::grant::Holder,
    rows::scope::{Moment, Place},
};
use pack_budget_presets::policy::*;
pub use proofs_host::models::encode;

pub fn id(name: &str) -> Id {
    Id::of(Purpose::new("test.provider.identity"), &[name.as_bytes()])
}

pub fn person(name: &str) -> Holder {
    Holder::person(id(name))
}

#[derive(Default)]
pub struct Evidence(pub Vec<(SigningAct, Vec<u8>)>);

impl Evidence {
    pub fn record(&mut self, who: Holder, bytes: &[u8]) -> Id {
        self.record_at(who, Moment(100 + self.0.len() as u64), bytes)
    }
    pub fn record_at(&mut self, who: Holder, at: Moment, bytes: &[u8]) -> Id {
        let act = Id::of(Purpose::new("test.provider.act"), &[&encode(&(who, at)), bytes]);
        self.0.push((SigningAct { act, at, who }, bytes.to_vec()));
        act
    }
}

impl Acts for Evidence {
    fn authenticate(&self, act: Id, payload: &[u8]) -> Option<SigningAct> {
        self.0.iter().find(|(s, bytes)| s.act == act && bytes == payload).map(|(s, _)| *s)
    }
    fn owners_at(&self, act: Id) -> Vec<Id> {
        if self.0.iter().any(|(s, _)| s.act == act) { vec![id("owner")] } else { vec![] }
    }
}

pub fn submit(copy: &mut Snapshot, signer: &str, change: &Change) -> Result<Entry, Error> {
    let bytes = encode(change);
    let mut acts = Evidence::default();
    let act = acts.record(person(signer), &bytes);
    import(copy, &acts, act, &bytes)
}

pub fn place() -> Place {
    Place::whole_world(id("home"))
}

pub fn scope() -> Scope {
    Scope {
        line: LineKey {
            provider: "Acorn".into(),
            payer: id("house"),
            class: Class::Cash,
            unit: Name::new("usd.cent"),
        },
        place: place(),
        account: None,
        person: None,
        tree: None,
        project: None,
        purpose: None,
    }
}

pub fn rate(units: u64, quantum_ms: u64) -> Tariff {
    Tariff { units, quantum_ms }
}

pub fn limit(kind: Kind, cap: u64) -> Limit {
    Limit {
        scope: scope(),
        aliases: vec!["ac".into()],
        owner: id("owner"),
        kind,
        from: Moment(10),
        until: Moment(500),
        zone: "Europe/London".into(),
        windows: vec![],
        cap,
        max_price: None,
        slots: None,
        permission: id("approval"),
    }
}

pub fn document(source: &str, limits: Vec<Limit>) -> Change {
    Change {
        source: source.into(),
        place: place(),
        revision: 1,
        replaces: None,
        words: "Warn after credits; keep the account inside the cap.".into(),
        spoken_at: Moment(9),
        limits,
    }
}

pub fn next(entry: &Entry) -> Change {
    Change { revision: entry.change.revision + 1, replaces: Some(entry.signed.act), ..entry.change.clone() }
}
