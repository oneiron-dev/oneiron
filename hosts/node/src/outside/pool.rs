//! The provider of pooled accounts, as this host reaches it: a port that is asked and that answers. It runs nothing
//! for the vault, holds no key of it and is no member. [`crate::pool`] is its one caller.

use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::scope::Moment;
use pack_gpu_jobs::fleet::pool::{Account, Reading};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// One ask for one runtime.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    /// The provider keeps the ask under this key, and is looked up by it.
    pub key: Id,
    pub account: Account,
    pub kind: Name,
    /// The provider lets the runtime go no later than this.
    pub until: Moment,
}

/// What is known of the ask of one key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Assigned {
        runtime: String,
        at: Moment,
    },
    Refused {
        status: u16,
        why: String,
        at: Moment,
    },
    /// The provider holds no ask under the key and will take none under it any more.
    NotTaken,
    /// Nothing is proved: the ask may have been taken.
    Unknown,
}

pub trait Provider: Send + Sync {
    /// The account as it stands now; none when the provider did not say.
    fn read(&self, account: &Account, now: Moment) -> Option<Reading>;
    /// Asks for a runtime. The pool calls it once for one key, whatever it answers.
    fn ask(&self, ask: &Ask, now: Moment) -> Answer;
    /// What became of the ask under exactly this key. It asks for nothing.
    fn look_up(&self, account: &Account, key: Id, now: Moment) -> Answer;
}

/// One exchange with a provider, as it happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Exchange {
    Read(Account),
    Asked(Ask),
    LookedUp { account: Account, key: Id },
}

#[derive(Default)]
struct Kept {
    accounts: BTreeMap<Account, Reading>,
    answers: VecDeque<Answer>,
    found: BTreeMap<Id, Answer>,
    exchanges: Vec<Exchange>,
}

/// A provider that sends nothing: it keeps every exchange and answers what it was given to answer. An ask it has no
/// answer for, and a key it was told nothing of, are unknown.
#[derive(Default)]
pub struct Recording(Mutex<Kept>);

impl Recording {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the account shows from now on. Each read shows it as of the moment it is read.
    pub fn show(&self, reading: Reading) {
        self.kept()
            .accounts
            .insert(reading.account.clone(), reading);
    }

    /// The answer to the next ask that has none yet.
    pub fn answer(&self, answer: Answer) {
        self.kept().answers.push_back(answer);
    }

    /// What a look-up of the key finds from now on.
    pub fn find(&self, key: Id, answer: Answer) {
        self.kept().found.insert(key, answer);
    }

    pub fn exchanges(&self) -> Vec<Exchange> {
        self.kept().exchanges.clone()
    }

    pub fn asks(&self) -> Vec<Ask> {
        let asked = |exchange| match exchange {
            Exchange::Asked(ask) => Some(ask),
            _ => None,
        };
        self.exchanges().into_iter().filter_map(asked).collect()
    }
}

impl Provider for Recording {
    fn read(&self, account: &Account, now: Moment) -> Option<Reading> {
        let mut kept = self.kept();
        kept.exchanges.push(Exchange::Read(account.clone()));
        let shown = kept.accounts.get(account)?;
        Some(Reading {
            at: now,
            ..shown.clone()
        })
    }

    fn ask(&self, ask: &Ask, _now: Moment) -> Answer {
        let mut kept = self.kept();
        kept.exchanges.push(Exchange::Asked(ask.clone()));
        kept.answers.pop_front().unwrap_or(Answer::Unknown)
    }

    fn look_up(&self, account: &Account, key: Id, _now: Moment) -> Answer {
        let mut kept = self.kept();
        kept.exchanges.push(Exchange::LookedUp {
            account: account.clone(),
            key,
        });
        kept.found.get(&key).cloned().unwrap_or(Answer::Unknown)
    }
}
