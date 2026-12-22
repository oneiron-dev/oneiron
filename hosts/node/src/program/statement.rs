//! What the host knows of a switched book from outside the vault (row
//! seat-one-book-across-the-switch): the old writer's signed last book, the providers' signed
//! statements, the signed billing intervals of the policy, and the authority's fencing proofs.
//!
//! Each document is bytes with a signature under the one key pinned for its kind. This module
//! checks the signature, refuses what is not whole, and maps it to the plain values of
//! [`core_gate::switch`]. It adds up no money, holds nothing and sends nothing: the core admits
//! and counts, and it alone compares.
//!
//! [`digest`] gives the one grouped exception of a digest read as a value. Whoever makes that
//! read asks for it. There is no schedule here, no hook, and no way to address the Owner.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_gate::switch::{
    Authority, Charge, CutProof, Difference, Fence, Finding, Live, Part, Period, Readback, Share,
    Usage,
};
use core_line::LineId;
use core_rows::scope::Moment;
use core_secret::{PublicKey, Signature};
use pack_budget_presets::policy::{Kind, Limit, Snapshot, Window};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// What a provider's statement is signed under.
pub const PURPOSE_STATEMENT: Purpose = Purpose::new("host.book_statement");
/// What the last book of a writer is signed under.
pub const PURPOSE_CUT: Purpose = Purpose::new("host.book_cut");
/// What a fencing proof is signed under.
pub const PURPOSE_FENCE: Purpose = Purpose::new("host.book_fence");

const UNSIGNED: Name = Name::new("host.book_unsigned");
const NOT_WHOLE: Name = Name::new("host.book_not_whole");
const WRONG_WINDOW: Name = Name::new("host.book_wrong_window");
const OLD_PROOF: Name = Name::new("host.book_old_proof");

fn not_whole(why: impl Into<String>) -> Refusal {
    Refusal::new(NOT_WHOLE, why.into())
}
fn wrong_window(why: impl Into<String>) -> Refusal {
    Refusal::new(WRONG_WINDOW, why.into())
}

/// A document as it came, and the signature over exactly these bytes.
#[derive(Clone, Debug)]
pub struct Signed {
    pub document: Vec<u8>,
    pub signature: Signature,
}

/// The keys the host pinned: one for each provider's statements, one for the books.
#[derive(Clone, Debug)]
pub struct Keys {
    pub providers: BTreeMap<String, PublicKey>,
    pub books: PublicKey,
}

fn verified<'a>(
    key: Option<&PublicKey>,
    purpose: Purpose,
    signed: &'a Signed,
) -> Result<&'a [u8], Refusal> {
    let key = key.filter(|k| core_secret::verify(k, purpose, &signed.document, &signed.signature));
    key.map(|_| signed.document.as_slice()).ok_or_else(|| {
        Refusal::new(
            UNSIGNED,
            "the document is not signed by the key pinned for it",
        )
    })
}

/// The last book of the writer that is shut out. The core compares its head with what the
/// authority says.
pub fn cut(keys: &Keys, signed: &Signed) -> Result<CutProof, Refusal> {
    let bytes = verified(Some(&keys.books), PURPOSE_CUT, signed)?;
    match postcard::take_from_bytes::<CutProof>(bytes) {
        Ok((proof, [])) if proof.digest() == proof.head => Ok(proof),
        _ => Err(not_whole("the book does not read whole to its own head")),
    }
}

// Amounts are read as signed numbers, so that a negative one is refused and not misread.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStatement {
    source: String,
    provider: String,
    from: u64,
    until: u64,
    at: u64,
    mark: u64,
    charges: Vec<RawCharge>,
    live: Vec<RawLive>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCharge {
    event: String,
    resource: String,
    account: String,
    from: u64,
    until: u64,
    amount: i64,
    terminal: bool,
    #[serde(default)]
    shares: Vec<RawShare>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawShare {
    from: u64,
    until: u64,
    amount: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLive {
    resource: String,
    account: String,
    since: u64,
    accrued: i64,
    #[serde(default)]
    bound: Option<i64>,
}

fn amount(raw: i64, of: &str) -> Result<u64, Refusal> {
    u64::try_from(raw).map_err(|_| not_whole(format!("a negative amount for {of}")))
}

/// One provider's statement for the core. `periods` are the signed billing intervals of that
/// provider ([`periods`]).
pub fn part(
    keys: &Keys,
    provider: &str,
    signed: &Signed,
    periods: &[Period],
) -> Result<Part, Refusal> {
    let bytes = verified(keys.providers.get(provider), PURPOSE_STATEMENT, signed)?;
    let raw: RawStatement = serde_json::from_slice(bytes)
        .map_err(|e| not_whole(format!("the statement does not read: {e}")))?;
    if raw.provider != provider || raw.source.trim().is_empty() {
        return Err(not_whole("the statement is another provider's"));
    }
    let share = |s: &RawShare, of: &str| {
        Ok(Share {
            from: Moment(s.from),
            until: Moment(s.until),
            amount: amount(s.amount, of)?,
        })
    };
    let charge = |c: RawCharge| {
        let shares = c.shares.iter().map(|s| share(s, &c.event));
        Ok(Charge {
            shares: shares.collect::<Result<_, Refusal>>()?,
            amount: amount(c.amount, &c.event)?,
            event: c.event,
            resource: c.resource,
            account: c.account,
            from: Moment(c.from),
            until: Moment(c.until),
            terminal: c.terminal,
        })
    };
    let live = |l: RawLive| {
        Ok(Live {
            accrued: amount(l.accrued, &l.resource)?,
            bound: l.bound.map(|b| amount(b, &l.resource)).transpose()?,
            resource: l.resource,
            account: l.account,
            since: Moment(l.since),
        })
    };
    let evidence = Id::of(PURPOSE_STATEMENT, &[bytes]);
    let part = Part {
        source: raw.source,
        provider: raw.provider,
        from: Moment(raw.from),
        until: Moment(raw.until),
        at: Moment(raw.at),
        mark: raw.mark,
        evidence,
        periods: periods.to_vec(),
        charges: raw
            .charges
            .into_iter()
            .map(charge)
            .collect::<Result<_, Refusal>>()?,
        live: raw
            .live
            .into_iter()
            .map(live)
            .collect::<Result<_, Refusal>>()?,
        digest: evidence,
    };
    Ok(part.sealed())
}

// --- Billing intervals in the provider's time ---------------------------------------------------

/// The time a provider bills in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Utc,
    /// America/Los_Angeles, with the daylight rule in force since 2007.
    Pacific,
}

const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;

impl Zone {
    pub fn named(name: &str) -> Option<Zone> {
        match name {
            "UTC" | "Etc/UTC" => Some(Zone::Utc),
            "America/Los_Angeles" => Some(Zone::Pacific),
            _ => None,
        }
    }

    /// The zone a provider is known to bill in. Others bill in the one their policy signed.
    pub fn of_provider(provider: &str) -> Option<Zone> {
        match provider {
            "google" => Some(Zone::Pacific),
            "aws" | "modal" => Some(Zone::Utc),
            _ => None,
        }
    }

    /// The moment a day begins there.
    pub fn midnight(self, year: u16, month: u8, day: u8) -> Option<Moment> {
        let days = days_since_1970(year, month, day)?;
        let behind = match self {
            Zone::Utc => 0,
            Zone::Pacific if year < 2007 => return None,
            Zone::Pacific => {
                // The clocks move at two in the morning, so both days begin in the time before.
                let begins = sunday(year, 3, 2)?;
                let ends = sunday(year, 11, 1)?;
                if begins < days && days <= ends { 7 } else { 8 }
            }
        };
        Some(Moment(days * DAY + behind * HOUR))
    }

    /// The bounds of a calendar interval by its label, `YYYY-MM` or `YYYY-MM-DD`, half-open. None
    /// for a label that names no calendar interval.
    pub fn interval(self, label: &str) -> Option<(Moment, Moment)> {
        let mut parts = label.split('-');
        let (year, month) = (number(parts.next()?, 4)?, number(parts.next()?, 2)? as u8);
        let day = parts
            .next()
            .map(|d| number(d, 2))
            .map_or(Some(None), |d| d.map(Some))?;
        if parts.next().is_some() {
            return None;
        }
        let next_month = if month == 12 {
            (year + 1, 1)
        } else {
            (year, month + 1)
        };
        let month_after = self.midnight(next_month.0, next_month.1, 1)?;
        let Some(day) = day else {
            return Some((self.midnight(year, month, 1)?, month_after));
        };
        let from = self.midnight(year, month, day as u8)?;
        let until = self
            .midnight(year, month, day as u8 + 1)
            .unwrap_or(month_after);
        Some((from, until))
    }
}

fn number(text: &str, digits: usize) -> Option<u16> {
    let plain = text.len() == digits && text.bytes().all(|b| b.is_ascii_digit());
    plain.then(|| text.parse().ok()).flatten()
}

/// Days from 1970-01-01 to a date of the calendar in use; none for a day that does not exist.
fn days_since_1970(year: u16, month: u8, day: u8) -> Option<u64> {
    let leap = year.is_multiple_of(4) && !year.is_multiple_of(100) || year.is_multiple_of(400);
    let lengths = [
        31,
        28 + u8::from(leap),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let length = *lengths.get(usize::from(month).checked_sub(1)?)?;
    if year < 1970 || day == 0 || day > length {
        return None;
    }
    let before = u64::from(year) - 1;
    let years = before * 365 + before / 4 - before / 100 + before / 400;
    let months: u64 = lengths[..usize::from(month) - 1]
        .iter()
        .map(|l| u64::from(*l))
        .sum();
    // 719,162 days lie before 1970 in the same count.
    Some(years + months + u64::from(day) - 1 - 719_162)
}

/// The `nth` Sunday of a month, as days since 1970 (which began on a Thursday).
fn sunday(year: u16, month: u8, nth: u64) -> Option<u64> {
    let first = days_since_1970(year, month, 1)?;
    let to_sunday = (3 + 7 - first % 7) % 7;
    Some(first + to_sunday + 7 * (nth - 1))
}

fn checked(limit: &Limit, window: &Window) -> Result<(), Refusal> {
    let provider = limit.scope.line.provider.as_str();
    let signed = Zone::named(&limit.zone)
        .ok_or_else(|| wrong_window(format!("no such billing time here: {}", limit.zone)))?;
    if Zone::of_provider(provider).is_some_and(|zone| zone != signed) {
        return Err(wrong_window(format!(
            "{provider} does not bill in {}",
            limit.zone
        )));
    }
    let stated = (window.from, window.until);
    if window.from >= window.until || signed.interval(&window.label).is_some_and(|i| i != stated) {
        return Err(wrong_window(format!(
            "{} is not {} in {}",
            window.label, provider, limit.zone
        )));
    }
    Ok(())
}

/// The signed billing intervals of a provider: each window of the newest revision of each policy
/// document, and the whole time of each limit under its document's name. `history` is the
/// snapshot M1 authenticated.
pub fn periods(history: &Snapshot, provider: &str) -> Result<Vec<Period>, Refusal> {
    let mut newest = BTreeMap::new();
    for entry in &history.history {
        newest.insert((&entry.change.source, entry.change.place), entry);
    }
    let mut periods = Vec::new();
    for entry in newest.values() {
        let (policy, revision) = (entry.signed.act, entry.change.revision);
        for limit in &entry.change.limits {
            let of = &limit.scope.line.provider;
            if of != provider && !limit.aliases.iter().any(|a| a == provider) {
                continue;
            }
            let whole = Window {
                label: entry.change.source.clone(),
                from: limit.from,
                until: limit.until,
                cap: limit.cap,
            };
            for window in limit.windows.iter().chain([&whole]) {
                checked(limit, window)?;
                let period = Period {
                    label: window.label.clone(),
                    from: window.from,
                    until: window.until,
                    policy,
                    revision,
                };
                if !periods.contains(&period) {
                    periods.push(period);
                }
            }
        }
    }
    Ok(periods)
}

// --- Who may write ------------------------------------------------------------------------------

/// The fencing proofs the host verified, kept outside every copy of the vault. It is the
/// [`Authority`] the Gate asks at each decision.
pub struct Books {
    key: PublicKey,
    known: Mutex<Known>,
}

#[derive(Default)]
struct Known {
    managed: BTreeSet<LineId>,
    /// The newest epoch of each line, and its proof; none where two proofs of it disagree.
    fences: BTreeMap<LineId, (u64, Option<Fence>)>,
}

impl Books {
    /// `key` is the authority's. No key of the vault, and no row of it, can stand in for it.
    pub fn new(key: PublicKey) -> Books {
        Books {
            key,
            known: Mutex::default(),
        }
    }

    /// Says that a line's one book is switched between writers. That is never taken back here.
    pub fn manage(&self, line: LineId) {
        self.known().managed.insert(line);
    }

    /// Takes one signed proof. An epoch before the newest is refused. The newest again may only
    /// change the time it stands in; two proofs of one epoch that differ in more shut the line
    /// until a later epoch.
    pub fn accept(&self, signed: &Signed) -> Result<(), Refusal> {
        let bytes = verified(Some(&self.key), PURPOSE_FENCE, signed)?;
        let Ok((fence, [])) = postcard::take_from_bytes::<Fence>(bytes) else {
            return Err(not_whole("the proof does not read whole"));
        };
        let mut known = self.known();
        let old = |why| Err(Refusal::new(OLD_PROOF, why));
        match known.fences.get(&fence.line) {
            Some((epoch, _)) if fence.epoch < *epoch => {
                return old("a later epoch of this book is known");
            }
            Some((epoch, before)) if fence.epoch == *epoch => {
                let same = before
                    .as_ref()
                    .is_some_and(|b| (b.writer, b.sealed) == (fence.writer, fence.sealed));
                if !same {
                    known.fences.insert(fence.line, (fence.epoch, None));
                    return old("two proofs of one epoch differ: the book is shut");
                }
                if before.as_ref().is_some_and(|b| fence.until < b.until) {
                    return old("a proof of this epoch that stands longer is known");
                }
            }
            _ => {}
        }
        known.managed.insert(fence.line);
        known.fences.insert(fence.line, (fence.epoch, Some(fence)));
        Ok(())
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Authority for Books {
    fn manages(&self, line: &LineId) -> bool {
        self.known().managed.contains(line)
    }
    fn fence(&self, line: &LineId) -> Option<Fence> {
        self.known().fences.get(line)?.1.clone()
    }
}

// --- The grouped exception of a digest read -----------------------------------------------------

/// Why a scope is not healthy. A stop nobody could measure is never told as a measured one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// Counted whole, and over what the policy allows.
    Measured {
        used: u64,
        cap: u64,
    },
    /// Counted whole, and held by its signed pause.
    Paused {
        used: u64,
        cap: u64,
    },
    /// Some of what is needed did not come. What is known is no total.
    Partial {
        known: u64,
        missing: Vec<String>,
    },
    Unknown {
        why: Vec<String>,
    },
}

/// One scope in one billing interval.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub provider: String,
    pub account: String,
    pub period: String,
    pub id: LineId,
    pub stop: Option<Stop>,
}

/// The restriction a reading is of.
pub struct Restricted<'a> {
    pub provider: &'a str,
    pub account: &'a str,
    pub period: &'a str,
    pub id: LineId,
    pub kind: Kind,
    pub cap: u64,
}

/// Reads one restriction once: `usage` is what the core projects on its interval, `compared` what
/// the last comparison of the books found. An interval is never added to another one.
pub fn reading(
    of: &Restricted<'_>,
    usage: Option<&[Usage]>,
    compared: Option<&Readback>,
) -> Reading {
    let mine = |d: &&Difference| {
        (d.provider.is_empty() || d.provider == of.provider)
            && (d.account.is_empty() || d.account == of.account)
    };
    let used = usage.map(|all| {
        all.iter()
            .filter(|u| u.provider == of.provider && u.account == of.account)
            .fold(0u64, |n, u| {
                n.saturating_add(u.held).saturating_add(u.spent)
            })
    });
    let differences: Vec<&Difference> =
        compared.map_or(vec![], |c| c.differences.iter().filter(mine).collect());
    let absent = |d: &&Difference| {
        matches!(
            d.found,
            Finding::Incomplete | Finding::Stale | Finding::Missing
        )
    };
    let told = |all: &[&Difference]| -> Vec<String> {
        all.iter()
            .map(|d| format!("{:?}: {}", d.found, d.what))
            .collect()
    };
    let stop = match (used, compared) {
        (None, _) => Some(Stop::Unknown {
            why: vec!["the count was not read".into()],
        }),
        (_, None) => Some(Stop::Unknown {
            why: vec!["the books were not compared".into()],
        }),
        (Some(_), _) if !differences.iter().all(absent) => Some(Stop::Unknown {
            why: told(&differences),
        }),
        (Some(known), _) if !differences.is_empty() => Some(Stop::Partial {
            known,
            missing: told(&differences),
        }),
        (Some(used), _) => match of.kind {
            Kind::Pause if used >= of.cap => Some(Stop::Paused { used, cap: of.cap }),
            Kind::Authority | Kind::Ceiling if used > of.cap => {
                Some(Stop::Measured { used, cap: of.cap })
            }
            _ => None,
        },
    };
    Reading {
        provider: of.provider.to_owned(),
        account: of.account.to_owned(),
        period: of.period.to_owned(),
        id: of.id,
        stop,
    }
}

/// Who an exception is for. There is no other: the Owner hears of it from the orchestrator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recipient {
    Orchestrator,
}

/// Everything that is not healthy at one digest read, in one piece.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exception {
    pub to: Recipient,
    pub at: Moment,
    pub readings: Vec<Reading>,
}

/// The one exception of the digest read at `at`, by provider and account and then by period and
/// line; none where every reading is healthy.
pub fn digest(at: Moment, readings: impl IntoIterator<Item = Reading>) -> Option<Exception> {
    let mut readings: Vec<Reading> = readings.into_iter().filter(|r| r.stop.is_some()).collect();
    readings.sort_by(|a, b| {
        let key = |r: &Reading| {
            (
                r.provider.clone(),
                r.account.clone(),
                r.period.clone(),
                r.id,
            )
        };
        key(a).cmp(&key(b))
    });
    (!readings.is_empty()).then_some(Exception {
        to: Recipient::Orchestrator,
        at,
        readings,
    })
}
