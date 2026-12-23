//! Crash boundary for an external send. The clock directory's lifetime lock
//! serializes publishers. The binding and acceptance are shared by all returns.
use super::answer::{Carry, Frame};
use super::{
    Binding, Fault, Id, ItemKey, Profile, Receiver, Reply, Request, Status, job, peer, projection,
};
use crate::clock::{Store, current_euid, record, stopping};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

#[derive(Serialize, Deserialize)]
pub(super) enum Destination {
    Person(Receiver),
    Ticket(Id),
}
#[derive(Serialize, Deserialize, PartialEq, Eq, Clone)]
enum Evidence {
    Unknown(Fault),
    Accepted(Id),
    Finished {
        receipt: Id,
        answer: Id,
        status: Status,
    },
    Order(Id),
}

#[derive(Serialize, Deserialize)]
pub(super) struct Intent {
    name: String,
    binding: Binding,
    pub destination: Destination,
    evidence: Evidence,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    returns: Vec<Carry>,
}

fn name(k: &ItemKey) -> String {
    format!(
        "handoff/{}/{}/{}/{}",
        k.vault.to_hex(),
        k.room.to_hex(),
        k.kind,
        k.item.to_hex()
    )
}

fn check(ok: bool) -> io::Result<()> {
    ok.then_some(())
        .ok_or_else(|| io::ErrorKind::InvalidData.into())
}

fn check_dir(dir: &Path) -> io::Result<()> {
    let m = dir.symlink_metadata()?;
    check(m.is_dir() && m.uid() == current_euid() && m.mode() & 0o077 == 0)
}

pub(super) fn recover(
    p: &Profile,
    store: &Store,
    home: Id,
    stop: &str,
) -> io::Result<Vec<ItemKey>> {
    let mut keys = Vec::new();
    let mut dir = store.dir.clone();
    for part in ["handoff", &p.vault, &p.room] {
        dir.push(part);
        if !dir.try_exists()? {
            return Ok(keys);
        }
        check_dir(&dir)?;
    }
    for kind in fs::read_dir(dir)? {
        let path = kind?.path();
        check_dir(&path)?;
        for entry in fs::read_dir(path)? {
            let path = entry?.path();
            if path.ends_with(".writing") {
                continue;
            }
            let mut intent = Intent::load(&path, store, p)?;
            intent.reconcile(p, store, home, stop)?;
            keys.push(intent.binding.key);
        }
    }
    Ok(keys)
}

impl Intent {
    pub(super) fn new(binding: Binding, destination: Destination) -> Self {
        Self {
            name: name(&binding.key),
            binding,
            destination,
            evidence: Evidence::Unknown(Fault::Unknown),
            returns: Vec::new(),
        }
    }

    fn load(path: &Path, store: &Store, p: &Profile) -> io::Result<Self> {
        let m = path.symlink_metadata()?;
        check(m.is_file() && m.uid() == current_euid() && m.mode() & 0o077 == 0 && m.nlink() == 1)?;
        let i: Self = serde_json::from_slice(&fs::read(path)?)?;
        let key = &i.binding.key;
        check(
            i.name == name(key)
                && store.dir.join(&i.name) == path
                && key.place == p.place
                && key.vault.to_hex() == p.vault
                && key.room.to_hex() == p.room,
        )?;
        match &i.destination {
            Destination::Person(r) => check(r.person == i.binding.handler && key.kind != "job")?,
            Destination::Ticket(_) => {
                check(key.kind == "job" && i.binding.handler == i.binding.lead)?
            }
        }
        Ok(i)
    }

    pub(super) fn save(&self, store: &Store) -> io::Result<()> {
        let mut dir = store.dir.clone();
        for part in Path::new(&self.name).parent().unwrap() {
            dir.push(part);
            record::create_dir(&dir)?;
        }
        let tmp = dir.join(".writing");
        if tmp.try_exists()? {
            fs::remove_file(&tmp)?;
        }
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)?;
        file.write_all(&serde_json::to_vec(self)?)?;
        file.sync_all()?;
        fs::rename(tmp, store.dir.join(&self.name))?;
        File::open(dir)?.sync_all()
    }

    // Only called before the first byte could have left, never on a lost reply.
    pub(super) fn unsent(&self, store: &Store) -> io::Result<()> {
        let path = store.dir.join(&self.name);
        fs::remove_file(&path)?;
        File::open(path.parent().unwrap())?.sync_all()
    }

    pub(super) fn placed(&mut self, result: Result<Id, Fault>) {
        self.evidence = match result {
            Ok(order) => Evidence::Order(order),
            Err(reason) => Evidence::Unknown(reason),
        };
    }

    pub(super) fn observe(&mut self, result: Result<Reply, Fault>) -> Option<super::Outcome> {
        let prior = match self.evidence {
            Evidence::Accepted(id) | Evidence::Finished { receipt: id, .. } => Some(id),
            _ => None,
        };
        let verified = result.and_then(|r| peer::check(&r, &self.binding, prior).map(|()| r));
        match verified {
            Ok(Reply::Accepted(a)) if prior.is_none() => {
                self.evidence = Evidence::Accepted(a.receipt)
            }
            Ok(Reply::Finished(o)) => {
                self.evidence = Evidence::Finished {
                    receipt: o.accepted.receipt,
                    answer: o.answer,
                    status: o.status.clone(),
                };
                return Some(o);
            }
            Err(f) if prior.is_none() => self.evidence = Evidence::Unknown(f),
            _ => (),
        }
        None
    }

    fn reconcile(&mut self, p: &Profile, store: &Store, home: Id, stop: &str) -> io::Result<()> {
        if stopping()
            || self.binding.lead.to_hex() != p.lead
            || self.binding.carrier.to_hex() != p.carrier
        {
            return Ok(());
        }
        let before = self.evidence.clone();
        match &self.destination {
            Destination::Ticket(t) => {
                if !matches!(self.evidence, Evidence::Order(_))
                    && let Some(id) = job::lookup(p, &self.binding, *t)
                {
                    self.evidence = Evidence::Order(id);
                    self.save(store)?;
                }
                if let Evidence::Order(order) = self.evidence {
                    job::deliver(p, &self.binding, order, home, stop);
                }
            }
            Destination::Person(r) => {
                let request = Request::Lookup(self.binding.key.clone());
                let answer = peer::connect(p, r)
                    .map_err(|_| Fault::Unknown)
                    .and_then(|s| peer::exchange(s, request));
                let outcome = self.observe(answer);
                if before != self.evidence {
                    self.save(store)?;
                }
                if let Some(o) = outcome {
                    self.carry(p, store, Frame::new(home, &o), stop)?;
                }
                for i in 0..self.returns.len() {
                    if self.returns[i].confirm(p, &self.binding) {
                        self.save(store)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn carry(&mut self, p: &Profile, store: &Store, frame: Frame, stop: &str) -> io::Result<()> {
        let (i, allow_closed) = match self
            .returns
            .iter()
            .position(|c| c.frame.answer == frame.answer)
        {
            // The original call may have closed the item before its reply was saved.
            // Only that exact frozen frame can be retried across this boundary.
            Some(i) if self.returns[i].frame == frame => (i, true),
            Some(_) => return Ok(()), // never substitute changed words, status or home
            None => {
                // Check admission before publishing a retryable identity. Closure
                // by someone else is not evidence of our first return.
                let follow_up = self.returns.iter().any(Carry::applied);
                if projection::returning(p, &self.binding, frame.home, stop, follow_up).is_none() {
                    return Ok(());
                }
                self.returns.push(Carry::frozen(frame));
                self.save(store)?;
                (self.returns.len() - 1, follow_up)
            }
        };
        if self.returns[i].send(p, &self.binding, stop, allow_closed) {
            self.save(store)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::handoff::{Acceptance, Outcome};
    use core_base::fingerprint::Purpose;
    use core_rows::scope::Place;
    use std::path::PathBuf;

    fn id(n: u8) -> Id {
        Id::of(Purpose::new("clock.handoff.test"), &[&[n]])
    }

    // Guards against a planted intent naming a receiver other than the binding's handler.
    #[test]
    fn a_loaded_intent_whose_person_destination_is_not_the_handler_is_refused() {
        let binding = Binding {
            key: ItemKey {
                vault: id(1),
                place: Place::whole_world(id(2)),
                room: id(3),
                kind: "fetch".into(),
                item: id(4),
            },
            asker: id(5),
            source: [6; 32],
            messages: vec![],
            lead: id(5),
            carrier: id(7),
            handler: id(8),
            rule: id(9),
        };
        let place = binding.key.place;
        let profile: Profile = serde_json::from_value(serde_json::json!({
            "vault": id(1).to_hex(),
            "place": place,
            "room": id(3).to_hex(),
            "lead": id(5).to_hex(),
            "carrier": id(7).to_hex(),
            "seats": "/seats",
            "carrier_key": "/carrier-key",
            "new": "/new",
            "lead_key": "/lead-key",
        }))
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(
            dir.path(),
            &binding.key.vault.to_hex(),
            &place.world.to_hex(),
        )
        .unwrap();
        let good = Receiver {
            person: binding.handler,
            socket: PathBuf::from("/receiver"),
        };
        let intent = Intent::new(binding.clone(), Destination::Person(good));
        intent.save(&store).unwrap();
        let path = store.dir.join(&intent.name);
        assert!(Intent::load(&path, &store, &profile).is_ok());
        let wrong = Receiver {
            person: id(99),
            socket: PathBuf::from("/receiver"),
        };
        let planted = Intent::new(binding, Destination::Person(wrong));
        planted.save(&store).unwrap();
        assert!(Intent::load(&path, &store, &profile).is_err());
    }

    #[test]
    fn only_the_bound_receipt_can_finish_an_uncertain_send() {
        let binding = Binding {
            key: ItemKey {
                vault: id(1),
                place: Place::whole_world(id(2)),
                room: id(3),
                kind: "fetch".into(),
                item: id(4),
            },
            asker: id(5),
            source: [6; 32],
            messages: vec![],
            lead: id(5),
            carrier: id(7),
            handler: id(8),
            rule: id(9),
        };
        let receiver = Receiver {
            person: binding.handler,
            socket: PathBuf::from("/receiver"),
        };
        let mut intent = Intent::new(binding.clone(), Destination::Person(receiver));
        intent.observe(Err(Fault::Unknown));
        intent.observe(Ok(Reply::Missing));
        assert!(matches!(intent.evidence, Evidence::Unknown(Fault::Unknown)));
        let a = Acceptance {
            binding,
            receipt: id(10),
        };
        let mut wrong = a.clone();
        wrong.binding.rule = id(11);
        intent.observe(Ok(Reply::Accepted(wrong)));
        assert!(matches!(
            intent.evidence,
            Evidence::Unknown(Fault::Mismatch)
        ));
        intent.observe(Ok(Reply::Accepted(a.clone())));
        let result = Outcome {
            accepted: a.clone(),
            answer: id(12),
            status: Status::Failed,
            text: "Not found".into(),
        };
        let mut changed = result.clone();
        changed.accepted.receipt = id(13);
        for invalid in [
            changed,
            Outcome {
                answer: a.receipt,
                ..result.clone()
            },
            Outcome {
                text: "é".repeat(2049),
                ..result.clone()
            },
            Outcome {
                text: "   ".into(),
                ..result.clone()
            },
        ] {
            intent.observe(Ok(Reply::Finished(invalid)));
            assert!(intent.evidence == Evidence::Accepted(a.receipt));
        }
        intent.observe(Ok(Reply::Finished(result)));
        assert!(
            intent.evidence
                == Evidence::Finished {
                    receipt: a.receipt,
                    answer: id(12),
                    status: Status::Failed
                }
        );
    }
}
