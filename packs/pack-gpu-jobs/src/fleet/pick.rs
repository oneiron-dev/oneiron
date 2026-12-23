//! Where a pinned workload would run now, and why it would not on every other machine.
//!
//! It is the placing loop's own check and its own PLACE rule, put to an order that is not there: no decider is asked,
//! no port is called and no row is written. Like the loop it goes by the Settings of the machine it runs on, and it
//! looks at this moment alone: the orders that already wait do not count.

use super::super::body::{Call, answer, blockers_at, is_paid_box, rented_from, unplaced};
use super::cache::Warm;
use super::disk::{Asker, Book};
use super::{HEAD, Snapshot, cut, reads_whole};
use crate::forms::{
    Blocker, Decision, Limits, OfferRow, OrderClass, OrderRow, PlaceArgs, Request, Wait, Wishes,
    WorkloadRow,
};
use crate::{blocker, keys, place, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::{Answer, Declaration, FormWalker, VerbDecl};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// It places nothing, books nothing, and spends nothing.
///
/// It says which machine would take a pinned workload now, which others could, and why the rest could not.
pub const PICK: Name = Name::new("gpu.machine.pick");

const ASK_FORM: Name = Name::new("gpu.form.pick_ask");
const SEEN_FORM: Name = Name::new("gpu.form.pick_seen");

/// The input of `gpu.machine.pick`. The workload's pin bounds the request; the rest only narrows the choice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickAsk {
    pub workload: Id,
    /// `None` takes the workload's.
    pub request: Option<Request>,
    pub wishes: Wishes,
    pub capabilities: Capabilities,
    /// This machine and no other: it is answered alone, whether it fits or not. A wish for a machine names none.
    pub machine: Option<Id>,
    /// Only these devices, by their ids. Empty: any.
    pub devices: Vec<String>,
    pub avoid: Vec<Id>,
    pub locality: Locality,
    /// The page of [`PickSeen::candidates`].
    pub offset: u32,
    pub limit: u32,
}

/// What a machine must have reported of itself (`Load::strengths`). An empty list asks nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Capabilities {
    All(Vec<Name>),
    Any(Vec<Name>),
}

/// A rented box is in the cloud, every other machine is at home.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Locality {
    Any,
    Home,
    Cloud,
}

/// The answer of `gpu.machine.pick`, over the machines the caller may know of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickSeen {
    /// What PLACE decides while no decider is asked; `None`: nothing fits. Its options are the ones the decision
    /// slot lists, `candidates` holds every one.
    pub default: Option<Decision>,
    /// How many fit.
    pub fits: u32,
    /// How many candidates there are to page through.
    pub count: u32,
    /// The page: of the ones that fit in the rule's order, then the others by id.
    pub candidates: Vec<Candidate>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    pub machine: Id,
    /// Every reason it does not fit; empty: it does.
    pub blocked: Vec<Blocker>,
    /// When the machine made its offer; `None`: it offers nothing.
    pub offered_at: Option<Moment>,
    /// When its published report was sampled; `None`: it was never measured, which is not "idle".
    pub sampled_at: Option<Moment>,
}

pub(super) fn walk(w: &mut impl FormWalker) {
    w.form::<PickAsk>(ASK_FORM);
    w.form::<PickSeen>(SEEN_FORM);
}

pub(super) fn declare(d: &mut Declaration) {
    // In no preset, as the inventory: a Grant names it.
    d.verbs.push(VerbDecl::read(PICK, ASK_FORM, SEEN_FORM));
}

pub(super) fn call(name: &Name, c: &Call) -> Option<Result<Answer, Refusal>> {
    (name == &PICK).then(|| pick(c))
}

impl PickAsk {
    /// The order this question would be, were it placed.
    fn order(&self) -> PlaceArgs {
        PlaceArgs {
            workload: self.workload,
            request: self.request.clone(),
            cutoff_ms: None,
            limits: Limits {
                machines: self.machine.into_iter().collect(),
                devices: self.devices.clone(),
                caps: Vec::new(),
            },
            wishes: self.wishes.clone(),
            class: OrderClass::Normal,
            wait: Wait::Open,
            retry_on: Vec::new(),
            rent_from: None,
            after: None,
            output_to: None,
        }
    }
}

impl Capabilities {
    /// Whether the machine has what is asked; `None`: no report of it says.
    fn held(&self, report: Option<&Snapshot>) -> Option<bool> {
        let (Self::All(names) | Self::Any(names)) = self;
        if names.is_empty() {
            return Some(true);
        }
        let reported = &report?.load.strengths;
        let mut each = names.iter().map(|name| reported.contains(name));
        Some(match self {
            Self::All(_) => each.all(|held| held),
            Self::Any(_) => each.any(|held| held),
        })
    }
}

/// What the caller may know of one machine: its offer as the order meets it, and its report.
#[derive(Default)]
struct Known {
    offer: Option<OfferRow>,
    report: Option<Snapshot>,
}

/// The machines the caller may know of. Whoever reads reports whole knows each one that offers or reports; anyone
/// else those alone whose report the cut leaves something of, and nothing tells them that there are others.
fn known(c: &Call, whole: bool, offers: Vec<(Id, OfferRow)>) -> BTreeMap<Id, Known> {
    let mut machines: BTreeMap<Id, Known> = BTreeMap::new();
    for (key, row) in c.view.scan(&HEAD, &[]) {
        if let Some(machine) = Id::from_stored(&key) {
            let head = row.read_in_form::<Snapshot>().ok();
            machines.entry(machine).or_default().report = head.and_then(|h| cut(c, whole, h));
        }
    }
    for (machine, offer) in offers {
        machines.entry(machine).or_default().offer = Some(offer);
    }
    machines.retain(|_, known| whole || known.report.is_some());
    machines
}

struct Question<'a> {
    c: &'a Call<'a>,
    ask: &'a PickAsk,
    pinned: WorkloadRow,
    order: OrderRow,
    asker: Asker<'a>,
    whole: bool,
}

impl Question<'_> {
    fn judge(&self, machine: Id, known: &Known) -> Result<Candidate, Refusal> {
        let mut blocked = self.blocked(machine, known)?;
        if !self.whole {
            // When a machine clears is read off the work that runs there, which the cut takes out.
            blocked.iter_mut().for_each(|why| why.clears_at = None);
        }
        Ok(Candidate {
            machine,
            blocked,
            offered_at: known.offer.as_ref().map(|offer| offer.seen_at),
            sampled_at: known.report.as_ref().map(|report| report.stamp.at),
        })
    }

    /// Every reason the order would not run on `machine` now: the placing loop's own, then the question's, which no
    /// order carries.
    fn blocked(&self, machine: Id, known: &Known) -> Result<Vec<Blocker>, Refusal> {
        let on = |word| blocker::because(word, Some(machine));
        let mut blocked = match (&known.offer, &known.report) {
            // As in the loop, the box a claim paid for runs that claim's attempt and nothing else.
            (Some(offer), _) if is_paid_box(offer) => vec![on(words::NOT_THIS_MACHINE)],
            (Some(offer), _) => blockers_at(
                self.c,
                &self.asker,
                || Some(self.c.cx.place),
                &self.order,
                // Only a lead binds terms, with a ticket, and a question has none.
                None,
                &self.pinned,
                machine,
                offer,
            )?,
            // As in the loop, a machine that offers nothing is not idle: it is not ready.
            (None, Some(_)) => vec![on(words::MACHINE_NOT_READY)],
            (None, None) => return Ok(vec![on(words::MACHINE_NOT_READY)]),
        };
        let held = self.ask.capabilities.held(known.report.as_ref());
        let left_out = held == Some(false) || self.leaves_out(machine, known)?;
        for (applies, word) in [
            (left_out, words::NOT_THIS_MACHINE),
            (held.is_none(), words::MACHINE_NOT_READY),
        ] {
            if applies && !blocked.contains(&on(word.clone())) {
                blocked.push(on(word));
            }
        }
        Ok(blocked)
    }

    fn leaves_out(&self, machine: Id, known: &Known) -> Result<bool, Refusal> {
        let is_rented = || -> Result<bool, Refusal> {
            let offer = known.offer.as_ref();
            Ok(offer.is_some_and(|offer| offer.rented.is_some())
                || rented_from(self.c, machine)?.is_some())
        };
        let elsewhere = match self.ask.locality {
            Locality::Any => false,
            Locality::Home => is_rented()?,
            Locality::Cloud => !is_rented()?,
        };
        Ok(elsewhere || self.ask.avoid.contains(&machine))
    }
}

/// `gpu.machine.pick`: the facts and the checks of one placing pass, for an order no row holds.
fn pick(c: &Call) -> Result<Answer, Refusal> {
    let ask: PickAsk = c.args()?;
    let (pinned, order) = unplaced(c, ask.order())?;
    let (whole, book, warm) = (reads_whole(c)?, Book::read(c), Warm::of(c));
    let mut offers = c.offers();
    book.charge_scalars(&mut offers);
    for (_, offer) in &mut offers {
        *offer = warm
            .meets_at(|| Some(c.cx.place), &order, offer)
            .into_owned();
    }
    let mut machines = known(c, whole, offers);
    if let Some(named) = ask.machine {
        // One the caller may not know of reads as one that is not there: nothing is known of either.
        machines = BTreeMap::from([(named, machines.remove(&named).unwrap_or_default())]);
    }
    let question = Question {
        c,
        ask: &ask,
        pinned,
        order,
        asker: Asker {
            book: &book,
            place: c.cx.place,
            placed: None,
        },
        whole,
    };
    let mut judged = BTreeMap::new();
    for (machine, known) in &machines {
        judged.insert(*machine, question.judge(*machine, known)?);
    }
    let fits: Vec<(Id, &OfferRow)> = machines
        .iter()
        .filter(|(machine, _)| judged[*machine].blocked.is_empty())
        .filter_map(|(machine, known)| Some((*machine, known.offer.as_ref()?)))
        .collect();
    let options_max = c.setting_int(&keys::PLACE_OPTIONS_MAX, i64::MAX) as usize;
    let (ranked, default) = place::ranked(&question.order, &fits, options_max).unzip();
    let ranked = ranked.iter().flatten();
    let mut all: Vec<Candidate> = ranked.filter_map(|m| judged.remove(m)).collect();
    all.extend(judged.into_values());
    let number = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let (fits, count) = (number(fits.len()), number(all.len()));
    let page = all.into_iter().skip(ask.offset as usize);
    Ok(answer(&PickSeen {
        default,
        fits,
        count,
        candidates: page.take(ask.limit as usize).collect(),
    }))
}
