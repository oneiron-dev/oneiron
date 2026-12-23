//! Admission comes from a seated score service, not from the Board switch.
//! A catalogue entry alone cannot attest the M4 state, destination or lease.
use core_pack_api::decls::setting::Value;
use host_node::hook::stream::{self, Hit, Judgment, Profile, Request, Settings, fields};
use pack_typed_judgments::{
    defaults,
    start::{self, Accepted, Group, Tier},
    state::cut_text,
    values::{DecisionAnswer, DecisionBand, DecisionQuestion, Rung},
    walk::{Policy, Read, Reader, ask_up_permille},
};
use std::{sync::OnceLock, time::Instant};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destination {
    pub provider: String,
    pub model: String,
    pub revision: String,
    pub endpoint: String,
}

/// One candidate's Gate evidence. The service must consume the lease on
/// dispatch and revalidate the destination atomically with that operation.
pub struct Admission {
    pub permitted: Destination,
    pub actual: Destination,
    pub source: Profile,
    pub intent: String,
    pub route: String,
    pub policy_revision: u32,
    pub expires: Instant,
    pub lease: Option<String>,
    pub trial_granted: bool,
    pub no_cash_score: bool,
    pub sensitivity_allowed: bool,
    pub m4_green: bool,
    pub paused: bool,
    pub nonblocking: bool,
}

impl Admission {
    fn permits(&self, source: &Profile, deadline: Instant) -> bool {
        let d = &self.actual;
        self.permitted == self.actual
            && [&d.provider, &d.model, &d.revision, &d.endpoint, &self.route]
                .iter()
                .all(|s| !s.trim().is_empty())
            && &self.source == source
            && self.intent == start::NAME
            && self.policy_revision != 0
            && (self.trial_granted || self.no_cash_score)
            && self.sensitivity_allowed
            && self.m4_green
            && !self.paused
            && self.nonblocking
            && self.lease.as_ref().is_some_and(|l| !l.trim().is_empty())
            && self.expires >= deadline
            && Instant::now() < deadline
    }
    fn group(&self) -> Group {
        Group {
            question: start::NAME.into(),
            revision: start::REVISION,
            policy: self.policy_revision,
            route: fields!([self.route, self.actual.endpoint]).to_string(),
            provider: self.actual.provider.clone(),
            model: self.actual.model.clone(),
            version: self.actual.revision.clone(),
        }
    }
}

/// Only a trusted host adapter can seat this capability. No implicit
/// fallback to a generating role, environment variable or paid route.
pub trait ScoreSeat: Sync + Send {
    /// Local inspection only. No text and no provider calls.
    fn inspect(&self, source: &Profile, deadline: Instant) -> Option<Admission>;
    /// One nonblocking typed read, returning its actual cost, even on error.
    fn try_read(
        &self,
        admission: &Admission,
        rung: Rung,
        question: &DecisionQuestion,
        state: &str,
        deadline: Instant,
    ) -> (Read, u64);
    fn accepted(&self, scope: &Profile) -> Option<&Accepted>;
}

pub static SCORE_SEAT: OnceLock<&'static dyn ScoreSeat> = OnceLock::new();

struct Seated<'a> {
    seat: &'a dyn ScoreSeat,
    admission: Admission,
    source: Profile,
    state: String,
    deadline: Instant,
    calls: u32,
    cost: u64,
    reads: Vec<&'static str>,
}
impl Reader for Seated<'_> {
    fn takes(&self, rung: Rung, _: &DecisionQuestion) -> bool {
        matches!(rung, Rung::Rule | Rung::DecisionWire)
    }
    fn may_start(&self) -> bool {
        self.admission.permits(&self.source, self.deadline)
    }
    fn read(&mut self, rung: Rung, question: &DecisionQuestion) -> Read {
        if !self.may_start() {
            return Read::NotStarted;
        }
        self.calls += u32::from(rung.is_model());
        self.reads.push(rung.name());
        let (read, cost) =
            self.seat
                .try_read(&self.admission, rung, question, &self.state, self.deadline);
        self.cost = self.cost.saturating_add(cost);
        if Instant::now() >= self.deadline {
            return Read::Cut {
                pin: match read {
                    Read::Answer(a) => Some(a.pin),
                    _ => None,
                },
            };
        }
        if let Read::Answer(a) = &read {
            let actual = &self.admission.actual;
            if a.pin.rung != rung
                || (rung.is_model()
                    && (a.pin.model != actual.model || a.pin.version != actual.revision))
                || !question.contract.accepts(&a.answer)
                || [a.chance_permille, a.ask_up_permille, a.think_more_permille]
                    .into_iter()
                    .flatten()
                    .any(|p| p > 1000)
                || (a.answer != DecisionAnswer::Abstain && a.chance_permille.is_none())
            {
                return Read::Errored {
                    pin: Some(a.pin.clone()),
                };
            }
        }
        read
    }
}

/// Join authorized local outcomes to the measurements from a paired replay.
/// Sizes and service costs come from the replay, not estimated token prices.
pub struct Replay {
    pub budget: usize,
    pub sizes: [Option<usize>; 3],
    pub baseline: start::Service,
    pub trial: start::Service,
}

pub fn replay_case(row: &Profile, replay: Replay) -> Option<start::Case> {
    let trace = &row["trace"];
    let strong = &row["strong"];
    let tier = |value: &Profile| stream::from_value(value.clone()).ok();
    let label = if strong.is_null() {
        None
    } else {
        Some(start::Label {
            sufficient: tier(&fields!(
                stream::TIERS.get(strong["sufficient"].as_u64()? as usize)?
            ))?,
            essential: strong["essential"].as_bool()?,
            bears: strong["bears"].as_bool()?,
            weight_permille: strong["weight_permille"].as_u64()?.try_into().ok()?,
        })
    };
    let mut trial = replay.trial;
    trial.timeout |= trace["timeout"].as_bool()?;
    trial.unauthorized |= trace["expansion_failed"] == true;
    let turn = row["turn"].as_str()?;
    Some(start::Case {
        group: stream::from_value(trace["group"].clone()).ok()?,
        at: row["at"].as_u64()?,
        session: row["session"].as_str()?.into(),
        turn: turn.into(),
        fact: strong["fact"]
            .as_str()
            .unwrap_or(trace["id"].as_str()?)
            .into(),
        answer_id: strong["answer_id"].as_str().unwrap_or(turn).into(),
        label,
        raw: stream::from_value(trace["raw"].clone()).ok()?,
        answer: stream::from_value(trace["answer"].clone()).ok()?,
        in_band: trace["in_band"].as_bool()?,
        base: tier(&trace["baseline"])?,
        admitted: trace["cut"] != "count",
        sizes: replay.sizes,
        budget: replay.budget,
        baseline: replay.baseline,
        trial,
    })
}

pub fn pin(scope: &Profile, fit: &Accepted) -> Option<String> {
    Some(stream::fit_pin(scope, &postcard::to_allocvec(fit).ok()?))
}

/// The thresholds of a start's judgment: today's numbers, and for "ask a person?" the Setting a person sets, or its
/// default where the host read none.
fn policy(settings: &Settings) -> Policy {
    let set = settings.ask_up.clone();
    let set = set.and_then(|value| stream::from_value(value).ok());
    Policy {
        band: DecisionBand::default(),
        band_enforced: defaults::BAND_ENFORCED,
        more_thought_permille: defaults::MORE_THOUGHT_PERMILLE as u16,
        ask_up_permille: ask_up_permille(&set.unwrap_or(Value::Int(defaults::ASK_UP_PERMILLE))),
        one_way: false,
    }
}

pub fn judge(req: &Request<'_>, hit: &Hit) -> Option<Judgment> {
    let seat = *SCORE_SEAT.get()?;
    let started = Instant::now();
    let source = fields!({"scope":req.scope,"kind":hit.reference.kind,"id":hit.reference.id,"version":hit.version,"intent":start::NAME});
    let admission = seat.inspect(&source, req.deadline)?;
    if !admission.permits(&source, req.deadline) {
        return None;
    }
    let mut group = admission.group();
    let policy = policy(req.settings);
    let quote = |s: &str| cut_text(s, Some(defaults::NOTE_TASK_MAX_BYTES as usize)).to_owned();
    let state =
        fields!({"quoted_data":{"task":quote(req.task),"candidate":quote(&hit.text)}}).to_string();
    let mut reader = Seated {
        seat,
        admission,
        source,
        state,
        deadline: req.deadline,
        calls: 0,
        cost: 0,
        reads: vec![],
    };
    let walked = start::decide(
        true,
        &[Rung::Rule, Rung::DecisionWire],
        &policy,
        &mut reader,
    )?;
    let answer = match walked.answer {
        DecisionAnswer::Noul(yes) => Some(yes),
        _ => None,
    };
    if walked.answered == Some(Rung::Rule) {
        let pin = walked.pins.last()?;
        group.route = Rung::Rule.name().into();
        group.provider = Rung::Rule.name().into();
        group.model = pin.model.clone();
        group.version = pin.version.clone();
    }
    let raw = walked.chance_permille;
    let prediction = raw.and_then(|p| {
        let expected = req.settings.fit.get("revision")?.get("Text")?.as_str()?;
        let fit = seat.accepted(req.scope)?;
        if expected != pin(req.scope, fit)? {
            return None;
        }
        fit.predict(&group, req.settings.minimum, p)
    });
    let fitted = prediction.map(|(p, _)| p);
    let cuts = prediction.map(|(_, cuts)| cuts);
    let base = if hit.reference.kind == "note" {
        Tier::Title
    } else {
        Tier::Snippet
    };
    let target = prediction
        .filter(|_| req.settings.mode == "trial")
        .map(|_| start::tier(base, fitted, cuts, walked.in_band) as usize);
    let stop = match walked.abstained {
        Some(why) => format!("{:?}: {why:?}", walked.stop),
        None if prediction.is_none() => "no verified fit".into(),
        None => format!("{:?}", walked.stop),
    };
    let trace = fields!({"group":group,"rung":walked.answered.map(Rung::name),"reads":reader.reads,
        "answer":answer,"raw":raw,"fitted":fitted,"in_band":walked.in_band,"band":policy.band,"cuts":cuts,
        "delay_ms":started.elapsed().as_millis() as u64,"cost":reader.cost,"timeout":walked.stop==pack_typed_judgments::values::StopCause::Deadline,"stop":stop});
    Some(Judgment {
        trace,
        calls: reader.calls,
        target,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_starts_judgment_asks_a_person_at_the_threshold_that_was_set() {
        let threshold = |ask_up: Option<Profile>| {
            let (mode, fit, minimum) = ("shadow", fields!({}), 1);
            policy(&Settings {
                mode,
                fit,
                minimum,
                ask_up,
            })
            .ask_up_permille
        };
        assert_eq!(threshold(Some(fields!({"Int": 700}))), 700);
        assert_eq!(threshold(None), 900);
    }
}
