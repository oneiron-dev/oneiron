//! The worker on a pooled runtime, as this host reaches it: a port that is asked and that answers. It runs the job it
//! is started with, in a scope it knows and under the bounds it says it enforces. It is no shell: what a job runs is
//! the workload its order pinned, and no request here carries a command. [`crate::pool`] is its one caller.

use crate::pool_io::{Card, Member, PortError, Status};
use core_base::fingerprint::{Id, file_hash};
use core_rows::scope::Moment;
use pack_gpu_jobs::fleet::card::Facts;
use pack_gpu_jobs::fleet::pool::Account;
use pack_gpu_jobs::forms::{ScopeLaunch, StopKind};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// One runtime, at the account it was assigned to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    pub account: Account,
    /// The provider's own name for it.
    pub runtime: String,
}

pub trait Worker: Send + Sync {
    /// What the worker shows and holds a job to now; none when it did not say.
    fn facts(&self, site: &Site) -> Option<Facts>;
    /// How the runtime and the job of this key stand.
    fn status(&self, site: &Site, job: Id, now: Moment) -> Status;
    /// Starts the job. The pool calls it once for one key, whatever it answers.
    fn start(&self, site: &Site, job: &ScopeLaunch) -> Result<(), PortError>;
    /// Follows the job's two streams again, from the bytes that came.
    fn attach(&self, site: &Site, job: Id, out: u64, err: u64) -> Result<(), PortError>;
    /// How many bytes of the two streams came.
    fn received(&self, site: &Site, job: Id) -> (u64, u64);
    /// Readies the runtime for the next job, after this one ended.
    fn replace_dispatcher(&self, site: &Site, job: Id) -> Result<(), PortError>;
    /// Asks the job to stop: gracefully, in the time its workload pins for its state to be saved, or by force, at
    /// once. The pool asks at every look while the job runs, so a repeat changes nothing, and a force takes the place
    /// of a graceful stop under way. Only the end in [`Worker::status`] says that the job stopped.
    fn stop(&self, site: &Site, job: Id, kind: StopKind);
    /// The files the job left; none when the worker did not say.
    fn members(&self, site: &Site, job: Id) -> Option<Vec<Member>>;
    fn read(&self, site: &Site, job: Id, part: &str) -> Result<Vec<u8>, PortError>;
    /// Asks for the runtime to be let go. Only the provider's own reading says that it is gone.
    fn let_go(&self, site: &Site);
}

/// One request that changes something at a worker, as it was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Exchange {
    Started(Site, ScopeLaunch),
    Attached(Site, Id),
    Replaced(Site, Id),
    Stopped(Site, Id, StopKind),
    LetGo(Site),
}

/// What a job does at the recording worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acts {
    Runs,
    Ended(i32),
}

#[derive(Default)]
struct Kept {
    facts: BTreeMap<String, Facts>,
    jobs: BTreeMap<Id, Acts>,
    files: BTreeMap<Id, Vec<(Member, Vec<u8>)>>,
    exchanges: Vec<Exchange>,
}

/// A worker that runs nothing: it keeps every request, and answers what it was given to answer. A runtime it was
/// shown nothing of is not ready, and a job runs from its start until it is told otherwise.
#[derive(Default)]
pub struct Recording(Mutex<Kept>);

impl Recording {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The runtime is ready from now on, and its worker shows this.
    pub fn show(&self, runtime: &str, facts: Facts) {
        self.kept().facts.insert(runtime.into(), facts);
    }

    /// The runtime cannot be reached from now on, until it is shown again. What runs there runs on.
    pub fn hide(&self, runtime: &str) {
        self.kept().facts.remove(runtime);
    }

    /// The job ends with this code, and leaves these files.
    pub fn end(&self, job: Id, code: i32, files: &[(&str, &[u8])]) {
        let file = |(name, bytes): &(&str, &[u8])| {
            let member = Member {
                part: format!("part of {name}"),
                name: (*name).into(),
                len: bytes.len() as u64,
                hash: file_hash(bytes),
                link: None,
            };
            (member, bytes.to_vec())
        };
        let mut kept = self.kept();
        kept.jobs.insert(job, Acts::Ended(code));
        kept.files.insert(job, files.iter().map(file).collect());
    }

    pub fn exchanges(&self) -> Vec<Exchange> {
        self.kept().exchanges.clone()
    }

    /// Every job that was started, with the runtime it was started on.
    pub fn starts(&self) -> Vec<(String, ScopeLaunch)> {
        let started = |exchange| match exchange {
            Exchange::Started(site, job) => Some((site.runtime, job)),
            _ => None,
        };
        self.exchanges().into_iter().filter_map(started).collect()
    }

    /// Every runtime that was let go, once for each time it was asked.
    pub fn let_go(&self) -> Vec<String> {
        let gone = |exchange| match exchange {
            Exchange::LetGo(site) => Some(site.runtime),
            _ => None,
        };
        self.exchanges().into_iter().filter_map(gone).collect()
    }
}

impl Worker for Recording {
    fn facts(&self, site: &Site) -> Option<Facts> {
        self.kept().facts.get(&site.runtime).cloned()
    }

    fn status(&self, site: &Site, job: Id, now: Moment) -> Status {
        let kept = self.kept();
        let Some(facts) = kept.facts.get(&site.runtime) else {
            return Status::default();
        };
        let acts = kept.jobs.get(&job);
        Status {
            card: Card::Present,
            ready: true,
            gpu: !facts.devices.is_empty(),
            stream: acts == Some(&Acts::Runs),
            heartbeat: acts.map(|_| now.0 / 1_000),
            end: match acts {
                Some(Acts::Ended(code)) => Some(*code),
                _ => None,
            },
        }
    }

    fn start(&self, site: &Site, job: &ScopeLaunch) -> Result<(), PortError> {
        let mut kept = self.kept();
        kept.exchanges
            .push(Exchange::Started(site.clone(), job.clone()));
        kept.jobs.insert(job.key, Acts::Runs);
        Ok(())
    }

    fn attach(&self, site: &Site, job: Id, _out: u64, _err: u64) -> Result<(), PortError> {
        self.kept()
            .exchanges
            .push(Exchange::Attached(site.clone(), job));
        Ok(())
    }

    fn received(&self, _site: &Site, _job: Id) -> (u64, u64) {
        (0, 0)
    }

    fn replace_dispatcher(&self, site: &Site, job: Id) -> Result<(), PortError> {
        self.kept()
            .exchanges
            .push(Exchange::Replaced(site.clone(), job));
        Ok(())
    }

    fn stop(&self, site: &Site, job: Id, kind: StopKind) {
        self.kept()
            .exchanges
            .push(Exchange::Stopped(site.clone(), job, kind));
    }

    fn members(&self, _site: &Site, job: Id) -> Option<Vec<Member>> {
        let kept = self.kept();
        let files = kept.files.get(&job)?;
        Some(files.iter().map(|(member, _)| member.clone()).collect())
    }

    fn read(&self, _site: &Site, job: Id, part: &str) -> Result<Vec<u8>, PortError> {
        let kept = self.kept();
        let files = kept.files.get(&job).ok_or(PortError)?;
        let mut named = files.iter().filter(|(member, _)| member.part == part);
        named
            .next()
            .map(|(_, bytes)| bytes.clone())
            .ok_or(PortError)
    }

    fn let_go(&self, site: &Site) {
        self.kept().exchanges.push(Exchange::LetGo(site.clone()));
    }
}
