//! An order is placed, followed and taken back by the one it is for. Where it runs is the loop's to choose
//! ([`super::place`]): a submit writes one waiting attempt and asks nobody.

use super::book::Book;
use super::home_gpu::may_run_at_home;
use super::offers::Work;
use super::{Cut, Entry, Settings, answer, not_found, refuse, written};
use crate::forms::kit::{idem, whole};
use crate::forms::seen::{
    FundingView, OrderCancelArgs, OrderStatusArgs, OrderStatusSeen, OrderSubmitArgs, Plan,
};
use crate::forms::stored::{self, Kept};
use crate::forms::{
    AttemptKey, AttemptPhase, DrawRuleRow, LeaseRow, PermitRow, Revision, Route, RouteRow, V1,
    WorkRequest, encode,
};
use crate::names::{verb, words};
use crate::permit::{self, Move};
use crate::{ORDER_HOME, purposes, spec};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Row};
use core_pack_api::{Answer, ArmMove};

/// The longest key a caller names an order by, and the longest label of one.
const KEY_MAX: usize = 256;
const PURPOSE_MAX: usize = 200;

/// The id of an order: another place, another person or another key is another order.
pub fn order_id(place: &Place, actor: &Id, key: &[u8]) -> Id {
    Id::of(purposes::ORDER, &[&encode(place), &actor.to_stored(), key])
}

impl Entry<'_> {
    /// The row is the caller's to follow and to end: he placed it, it is for him, or he is an Owner.
    pub(super) fn holds(&self, actor: &Id, beneficiary: &Id) -> bool {
        let his = [self.cx.actor.id, self.cx.for_whom.id];
        his.contains(actor) || his.contains(beneficiary) || self.is_owner()
    }

    /// The rule of this id that lets one of these persons draw at the place now.
    pub(super) fn rule(
        &self,
        place: &Place,
        id: &Id,
        persons: &[Id],
    ) -> Option<(Row, DrawRuleRow)> {
        let rules = self.all::<DrawRuleRow>(&[], Cut::Around(place)).into_iter();
        let mut stand = rules.filter(|(_, rule)| {
            rule.id == *id
                && persons.contains(&rule.subject)
                && !rule.revoked
                && rule.expires > self.cx.at
        });
        stand.next()
    }

    /// The last attempt of an order, when it is here and the caller's.
    fn order(&self, order: &Id) -> Result<(Row, PermitRow), Refusal> {
        let mut attempts = self.all::<PermitRow>(&order.to_stored(), Cut::Inside);
        attempts
            .pop()
            .filter(|(_, permit)| self.holds(&permit.actor, &permit.beneficiary))
            .ok_or_else(|| not_found("order"))
    }

    pub(super) fn submit_order(&self) -> Result<Answer, Refusal> {
        Settings(self.cx).must_be_enabled()?;
        let a: OrderSubmitArgs = self.args()?;
        let bad = |why: &str| refuse(words::BAD_FORM, why);
        if a.order_key.is_empty() || a.order_key.len() > KEY_MAX {
            return Err(bad("an order is named by a key of 1 to 256 bytes"));
        }
        whole::text(&a.purpose, PURPOSE_MAX)
            .ok_or_else(|| bad("the label is empty, too long or holds a control character"))?;
        spec::well_formed(&a.spec).map_err(|why| {
            refuse(
                why.word,
                "the workload cannot run anywhere as it is written",
            )
        })?;
        let (actor, whom) = (self.cx.actor.id, self.cx.for_whom.id);
        let key = AttemptKey {
            place: self.cx.place,
            order: order_id(&self.cx.place, &actor, &a.order_key),
            attempt: 0,
        };
        let work = WorkRequest {
            v: V1,
            order: key.order,
            attempt: key.attempt,
            workload_pin: a.workload_pin,
            spec: a.spec,
            limits: a.limits,
            class: a.class,
            draw_rule: a.draw_rule,
            purpose: a.purpose,
            output_to: a.output_to,
        };
        // The same key is the same order, and never a second one.
        if let Some((_, placed)) = self.find::<PermitRow>(&stored::permit(&key), Cut::Inside) {
            return if placed.work == work {
                Ok(written(key.order, words::PLACED, Batch::new()))
            } else {
                let why = "the key names another order already";
                Err(refuse(words::BUSY, why))
            };
        }
        if !spec_in_time(&work, self.cx.at.0) {
            let why = "the workload cannot end before its deadline";
            return Err(refuse(words::DEADLINE, why));
        }
        let (rule_row, rule) = self
            .rule(&key.place, &work.draw_rule, &[actor, whom])
            .ok_or_else(|| {
                let why = "no draw rule of this id stands here for the caller";
                refuse(words::NO_DRAW_RULE, why)
            })?;
        let permit = PermitRow {
            key,
            work,
            trust: spec::trust_of(self.by_the_owner().is_ok()),
            round: 0,
            phase: AttemptPhase::Waiting,
            order_version: 1,
            draw_rule_rev: Revision {
                row: rule.row_key(),
                version: rule_row.version(),
            },
            actor,
            beneficiary: whom,
            submitted_at: self.cx.at,
            since: self.cx.at,
            plan: None,
            effect: None,
            domains: Vec::new(),
            meter: None,
            yes: None,
            rejected: Vec::new(),
            cancel: None,
        };
        let said = written(key.order, words::PLACED, permit.over(key.place, None));
        Ok(match may_run_at_home(&Work::of(&permit)) {
            Ok(()) => said.arming(ORDER_HOME, permit.row_key(), self.cx.at),
            Err(_) => said,
        })
    }

    /// Takes the order back. Where nobody was asked it is over at once; else what stands is ended first.
    pub(super) fn cancel_order(&self) -> Result<Answer, Refusal> {
        let a: OrderCancelArgs = self.args()?;
        let (row, permit) = self.order(&a.order)?;
        if permit::is_over(permit.phase) || permit.cancel.is_some() {
            return Ok(written(a.order, words::CANCELLED, Batch::new()));
        }
        let (batch, arms) = self.cancelled(&row, &permit, a.why)?;
        Ok(Answer {
            arms,
            ..written(a.order, words::CANCELLED, batch)
        })
    }

    pub(super) fn order_status(&self) -> Result<Answer, Refusal> {
        let a: OrderStatusArgs = self.args()?;
        let (_, permit) = self.order(&a.order)?;
        let book = Book::read(self);
        let plan = (permit.phase == AttemptPhase::Waiting).then(|| self.known_of(&permit, &book));
        let route = self.find::<RouteRow>(&stored::route(&permit.key), Cut::Inside);
        let lease = permit.effect.map(|effect| lease_id(&effect));
        let stands = |id: &Id| {
            self.find::<LeaseRow>(&stored::lease(id), Cut::Inside)
                .is_some()
        };
        let mut blocked = Vec::new();
        for one in plan
            .iter()
            .flat_map(|plan| &plan.candidates)
            .flat_map(|one| &one.blocked)
        {
            if !blocked.contains(one) {
                blocked.push(one.clone());
            }
        }
        let seen = OrderStatusSeen {
            v: V1,
            key: permit.key,
            round: permit.round,
            phase: permit.phase,
            blocked,
            denied: permit.rejected,
            gpu_order: route.and_then(|(_, route)| match route.to {
                Route::LocalGpu { gpu_order, .. } => Some(gpu_order),
                Route::RemoteCompute { .. } => None,
            }),
            lease: lease.filter(stands),
            free_by: plan.and_then(|plan| plan.free_by),
        };
        Ok(answer(&seen, Batch::new()))
    }

    /// What is known of an attempt's chances without asking a provider.
    fn known_of(&self, permit: &PermitRow, book: &Book) -> Plan {
        let rule = self.rule_of(permit);
        let work = Work {
            rule: rule.as_ref(),
            ..Work::of(permit)
        };
        let mut plan = self.plan_for(work, book, FundingView::NonCash, None);
        if !self.is_owner() {
            super::offers::without_figures(&mut plan);
        }
        plan
    }

    /// The rule the attempt draws under, as it stands now: one that was revoked since lets nothing through.
    pub(super) fn rule_of(&self, permit: &PermitRow) -> Option<DrawRuleRow> {
        let persons = [permit.actor, permit.beneficiary];
        let found = self.rule(&permit.key.place, &permit.work.draw_rule, &persons);
        found.map(|(_, rule)| rule)
    }

    fn cancelled(
        &self,
        row: &Row,
        permit: &PermitRow,
        why: Name,
    ) -> Result<(Batch, Vec<ArmMove>), Refusal> {
        let over = || refuse(words::BUSY, "the order is over");
        let next = permit::step(permit, Move::Cancel(why), self.cx.at).map_err(|_| over())?;
        let next = PermitRow {
            order_version: permit.order_version.saturating_add(1),
            ..next
        };
        let mut batch = next.over(row.place, Some(row));
        for domain in &permit.domains {
            let held = self.find(&stored::domain(domain), Cut::Inside);
            let held = held.or_else(|| self.find(&stored::domain(domain), Cut::Around(&row.place)));
            let Some((row, domain)) = held else { continue };
            if let Some(freed) = permit::unlock(&domain, &permit.key) {
                batch = batch.and(freed.over(row.place, Some(&row)));
            }
        }
        // What may stand for it is ended by the lease's own end, now.
        let made = permit
            .effect
            .map(|effect| stored::box_usage(&idem::create_key(&effect)));
        let ends = made.filter(|_| permit::may_stand(permit.phase));
        let ends = ends.map(|about| (verb::LEASE_EXPIRE, about));
        let home = permit.phase == AttemptPhase::LocalChosen;
        let home = home.then(|| (ORDER_HOME, permit.row_key()));
        let now = |(job, about)| ArmMove::Arm {
            job,
            about,
            due_at: self.cx.at,
        };
        Ok((batch, ends.into_iter().chain(home).map(now).collect()))
    }
}

/// The lease of an effect.
pub fn lease_id(effect: &Id) -> Id {
    let create = idem::create_key(effect);
    Id::of(purposes::LEASE, &[&create.to_stored()])
}

fn spec_in_time(work: &WorkRequest, now: u64) -> bool {
    let ends = now.checked_add(work.spec.ext.run_ms);
    ends.is_some_and(|ends| ends <= work.spec.ext.deadline.0)
}

impl<'a> Work<'a> {
    /// The work of an attempt, with no rule: the entry finds the one that stands.
    pub fn of(permit: &'a PermitRow) -> Work<'a> {
        Work {
            place: &permit.key.place,
            workload: Some(&permit.work.workload_pin),
            spec: &permit.work.spec,
            trust: permit.trust,
            class: permit.work.class,
            limits: &permit.work.limits,
            rule: None,
            permit: Some(permit),
        }
    }
}
