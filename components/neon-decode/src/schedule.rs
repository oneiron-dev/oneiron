//! FIFO is an advertised house policy (minor 3, no live updates). Grant
//! revisions bind while a call holds them. No hidden priority overrides.
use crate::Result;
use serde_json::{Value, json};
use std::{collections::{HashMap, VecDeque}, sync::{Arc, Condvar, Mutex}, time::Instant};

const IN_FLIGHT: usize = 4;

pub struct Work {
    evidence: Value,
    deadline: Option<u64>,
    grant: Option<(u64,u64)>,
    received: Instant,
}
impl Work {
    pub fn read(body: &Value) -> Result<Self> {
        let class = match body["work_class"].as_str() {
            Some(c @ ("foreground" | "background")) => c,
            None if body["work_class"].is_null() => "foreground",
            _ => return Err("invalid_request".into()),
        };
        let priority = match body["priority"].as_u64() {
            Some(p @ 0..=1) => p,
            None if body["priority"].is_null() => 0,
            _ => return Err("invalid_request".into()),
        };
        let deadline = if body["deadline"].is_null() { None } else {
            Some(body["deadline"].as_u64().ok_or("invalid_request")?)
        };
        let mut evidence = json!({"policy":"fifo","work_class":class,"priority":priority,
                                  "revision":0,"paused":false});
        let a = &body["admission"];
        let grant = if a.is_null() { None } else {
            if a.as_object().map(|o| o.len()) != Some(5) || a["resource_class"] != "chat"
                || a["profile_id"].as_str().unwrap_or("").is_empty()
                || a["envelope_mib"].as_u64().unwrap_or(0) == 0 { return Err("invalid_grant".into()); }
            let id = a["grant_id"].as_u64().ok_or("invalid_grant")?;
            let rev = a["revision"].as_u64().ok_or("invalid_grant")?;
            for key in ["grant_id","revision","profile_id","envelope_mib"] { evidence[key] = a[key].clone(); }
            Some((id,rev))
        };
        Ok(Self { evidence, deadline, grant, received:Instant::now() })
    }
    pub fn receipt(&self) -> Value {
        let mut out = self.evidence.clone();
        if let Some(us) = self.deadline {
            out["deadline_remaining_us"] = json!(i128::from(us) - self.received.elapsed().as_micros() as i128);
        }
        out
    }
}

#[derive(Default)]
struct State {
    draining: bool,
    running: usize,
    queue: VecDeque<u64>,
    next: u64,
    grants: HashMap<u64,(u64,usize)>,
}
#[derive(Default)]
pub struct Scheduler { state: Mutex<State>, changed: Condvar }

pub struct Ticket { scheduler: Arc<Scheduler>, pub work: Work, pub id: u64, admitted: bool }
impl Scheduler {
    pub fn accept(self: &Arc<Self>, work: Work) -> Result<Ticket> {
        let mut s = self.state.lock().unwrap();
        if s.draining { return Err("draining".into()); }
        if let Some((id,revision)) = work.grant {
            let (latest, count) = s.grants.entry(id).or_default();
            if revision < *latest { return Err("stale_grant".into()); }
            *latest = revision;
            *count += 1;
        }
        s.next += 1;
        let id = s.next;
        s.queue.push_back(id);
        Ok(Ticket { scheduler:self.clone(), work, id, admitted:false })
    }
    pub fn drain(&self) {
        let mut s = self.state.lock().unwrap();
        s.draining = true;
        while s.running != 0 || !s.queue.is_empty() { s = self.changed.wait(s).unwrap(); }
    }
}
impl Ticket {
    pub fn admit(&mut self) {
        if self.admitted { return; }
        let mut s = self.scheduler.state.lock().unwrap();
        while s.running == IN_FLIGHT || s.queue.front() != Some(&self.id) {
            s = self.scheduler.changed.wait(s).unwrap();
        }
        s.queue.pop_front();
        s.running += 1;
        self.admitted = true;
        self.scheduler.changed.notify_all();
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        let mut s = self.scheduler.state.lock().unwrap();
        if self.admitted { s.running -= 1; } else { s.queue.retain(|n| *n != self.id); }
        if let Some((id,_)) = self.work.grant {
            let (_, count) = s.grants.get_mut(&id).unwrap();
            *count -= 1;
            if *count == 0 { s.grants.remove(&id); }
        }
        self.scheduler.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grant_lifetime() {
        let s = Arc::new(Scheduler::default());
        let grant = |rev:u64| Work::read(&json!({"admission":{"grant_id":1,"revision":rev,
            "resource_class":"chat","profile_id":"local","envelope_mib":4}})).unwrap();
        let mut t = s.accept(grant(2)).unwrap();
        t.admit();
        assert!(s.accept(grant(1)).is_err());
        drop(t);
        drop(s.accept(grant(1)).unwrap());
        assert!(Work::read(&json!({"priority":-1})).is_err());
        s.drain();
        assert!(s.accept(grant(2)).is_err());
    }
}
