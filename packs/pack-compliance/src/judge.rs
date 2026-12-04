//! The evaluator: which rows bind a send to one receiver, and which of them it fails. Pure: the same rows, dials
//! and facts give the same verdict. Port of the old `gate/dispatch_compliance/evaluate.rs`, its file of lawful-basis clauses and
//! `observations.rs`: the rows of the receiver's place, of its parents and of the channel all bind, so the strictest
//! wins (COMP-I1); a stale or failing row asks and never passes in silence (COMP-I3).

use crate::forms::{
    AskReason, B2bExemption, BasisFacts, CHANNEL_ANY, BasisFact, BasisRequirement, ExemptionEvidence, FactName, Finding, PLACE_NONE,
    PlaceObservation, ReceiverFacts, RuleKind, RuleRow, SenderFacts, Verdict,
};
use std::collections::BTreeMap;

/// The most receivers one call judges: a ceiling that keeps the process alive, not a policy.
pub const MOST_RECEIVERS: usize = 10_000;

/// The Setting values a verdict reads (`compliance.strict_place`, `.place.floor`, `.verified_max_age_secs`,
/// `.contact_without_recorded_objection`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dials {
    pub strict_place: String,
    pub place_floor: i64,
    pub verified_max_age_secs: u64,
    pub contact_without_recorded_objection: bool,
}

/// One send to one receiver.
pub struct Send<'a> {
    pub channel: &'a str,
    pub sender: &'a SenderFacts,
    pub receiver: &'a ReceiverFacts,
    /// The act's moment, Unix seconds.
    pub now_secs: u64,
}

/// The verdict for one receiver: the rows that bind and every reason it asks, in the old evaluator's order (the
/// stale rows, then a place and channel no lawful-basis row covers, then each row in key order). `asks[0]` is
/// the block the old evaluator returned.
pub fn judge(rows: &[RuleRow], dials: &Dials, send: &Send<'_>) -> Verdict {
    judge_at(&ByPlace::of(rows), dials, send)
}

/// The rows of each named place (the disposition row's `none` apart), read once for a set of rows: the rows of a
/// send are looked up by its place and that place's parents, never searched for once per receiver or per lane.
pub struct ByPlace<'a>(BTreeMap<&'a str, Vec<&'a RuleRow>>);

impl<'a> ByPlace<'a> {
    pub fn of(rows: &'a [RuleRow]) -> Self {
        let mut at: BTreeMap<&str, Vec<&RuleRow>> = BTreeMap::new();
        for row in rows.iter().filter(|row| row.place != PLACE_NONE) {
            at.entry(row.place.as_str()).or_default().push(row);
        }
        ByPlace(at)
    }

    /// Whether a row names this place.
    pub fn names(&self, place: &str) -> bool {
        self.0.contains_key(place)
    }

    /// Every place a row names.
    pub fn places(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.0.keys().copied()
    }

    /// The rows that govern a place and a channel, in key order: the rows of the place and of each of its
    /// parents, of every channel or of this one. The disposition row (`none`) is left out: it says what to do
    /// with an unknown place, and [`effective_place`] has applied it.
    pub fn lane(&self, place: &str, channel: &str) -> Vec<&'a RuleRow> {
        let channel = normalize_token(channel);
        let on_chain = place_chain(place).into_iter().filter_map(|step| self.0.get(step.as_str())).flatten().copied();
        let mut bound: Vec<&RuleRow> = on_chain.filter(|row| row.channel == CHANNEL_ANY || row.channel == channel).collect();
        bound.sort_unstable_by(|left, right| (&left.place, &left.channel, left.kind).cmp(&(&right.place, &right.channel, right.kind)));
        bound
    }
}

/// [`judge`] over rows already grouped by place: one call judges many receivers against one grouping.
pub fn judge_at(rows: &ByPlace<'_>, dials: &Dials, send: &Send<'_>) -> Verdict {
    let place = effective_place(rows, dials, &send.receiver.places);
    let bound = rows.lane(&place, send.channel);
    let mut asks = Vec::new();
    for row in bound.iter().filter(|row| is_stale(row, send.now_secs, dials.verified_max_age_secs)) {
        asks.push(Finding { reason: AskReason::StaleRule, rule: Some(row.rule_ref()) });
    }
    // A place that has no lawful-basis row for this channel cannot be judged; with no row at all no row is named.
    if !bound.iter().any(|row| row.kind == RuleKind::LawfulBasis) {
        asks.push(Finding { reason: AskReason::RuleViolation, rule: bound.first().map(|row| row.rule_ref()) });
    }
    for row in &bound {
        if let Some(reason) = judge_row(row, send) {
            asks.push(Finding { reason, rule: Some(row.rule_ref()) });
        }
    }
    let basis = &send.receiver.basis;
    if !dials.contact_without_recorded_objection && !(basis.recorded && basis.explicit_opt_in) {
        asks.push(Finding { reason: AskReason::NoRecordedOptIn, rule: None });
    }
    Verdict { place_judged: place, bound: bound.iter().map(|row| row.rule_ref()).collect(), asks }
}

/// A row is trusted only inside the window that OPENS when a person verified it and closes one dial-width later.
/// The forward half matters: a row verified "after now" (a mistyped date) would otherwise keep the window open.
pub fn is_stale(row: &RuleRow, now_secs: u64, max_age_secs: u64) -> bool {
    row.verified_at > now_secs || now_secs > row.verified_at.saturating_add(max_age_secs)
}

/// The place the rows are selected for. An absent place, one below the floor and one no row names all take the
/// same road: the rows of `compliance.strict_place`, judged and not refused.
pub fn effective_place(rows: &ByPlace<'_>, dials: &Dials, observed: &[PlaceObservation]) -> String {
    trusted_place(rows, dials, observed).unwrap_or_else(|| dials.strict_place.clone())
}

fn trusted_place(rows: &ByPlace<'_>, dials: &Dials, observed: &[PlaceObservation]) -> Option<String> {
    let (place, per_mille) = select_place(observed)?;
    if place.is_empty() || place.eq_ignore_ascii_case(PLACE_NONE) {
        return None;
    }
    if per_mille.is_some_and(|sure| i64::from(sure) < dials.place_floor) {
        return None;
    }
    rows.names(&place).then_some(place)
}

/// The observation the evaluator trusts: the newest, and of two at one moment the first by its token, so the same
/// observations give the same place in any order. A per mille over 1000 is no confidence at all (as the old
/// fraction outside 0..=1 was none): the floor then does not apply.
pub fn select_place(observed: &[PlaceObservation]) -> Option<(String, Option<u16>)> {
    observed
        .iter()
        .map(|o| (o.observed_at, normalize_place(&o.place), o.per_mille))
        // Two observations of one place at one moment: the less sure one, so the order handed in never decides.
        .min_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)).then_with(|| left.2.cmp(&right.2)))
        .map(|(_, place, sure)| (place, (sure <= 1000).then_some(sure)))
}

/// `EU/DE` gives `["EU", "EU/DE"]`; `UK` gives `["UK"]`.
pub fn place_chain(place: &str) -> Vec<String> {
    let mut chain = Vec::new();
    let mut token = String::new();
    for segment in place.split('/') {
        if !token.is_empty() {
            token.push('/');
        }
        token.push_str(segment);
        chain.push(token.clone());
    }
    chain
}

fn judge_row(row: &RuleRow, send: &Send<'_>) -> Option<AskReason> {
    let sender = send.sender;
    let present = match row.kind {
        RuleKind::SenderId => sender.sender_identity_present,
        RuleKind::PhysicalAddress => sender.physical_address_present,
        RuleKind::OptoutMechanism => sender.optout_mechanism_present,
        RuleKind::ContentMarking => sender.commercial_marking_present,
        RuleKind::SourceHygiene => return judge_source(row, send.receiver),
        RuleKind::LawfulBasis => return judge_lawful_basis(row, send),
        RuleKind::OptoutDeadline | RuleKind::Records => return None,
    };
    (!present).then_some(AskReason::MissingMessageElement)
}

/// A row with a lawful basis as data is checked against it alone. A row without one keeps its conditional
/// exemption: the evidence the row names.
fn judge_lawful_basis(row: &RuleRow, send: &Send<'_>) -> Option<AskReason> {
    let receiver = send.receiver;
    if let Some(requirement) = &row.basis_requirement {
        if holds(requirement, receiver, send.sender) {
            return None;
        }
        return Some(if receiver.basis.recorded { AskReason::MissingLawfulBasis } else { AskReason::BasisEvidenceMissing });
    }
    if row.b2b_exemption != B2bExemption::Conditional {
        return None;
    }
    // A row that skipped validation cannot apply its own condition: it asks rather than guess the branch.
    match row.exemption_evidence {
        None => Some(AskReason::RuleViolation),
        Some(ExemptionEvidence::LegalForm) => receiver.legal_form.is_none().then_some(AskReason::UnknownLegalForm),
        Some(ExemptionEvidence::PublicationContext) => {
            (!receiver.publication.is_some_and(|p| p.exemption_holds())).then_some(AskReason::MissingPublicationContext)
        }
    }
}

fn judge_source(row: &RuleRow, receiver: &ReceiverFacts) -> Option<AskReason> {
    let Some(source) = receiver.list_source.as_ref() else {
        return Some(AskReason::UnknownListSource);
    };
    row.prohibited_list_sources.contains(source).then_some(AskReason::RuleViolation)
}

/// Whether the facts satisfy any branch of the requirement.
pub fn holds(requirement: &BasisRequirement, receiver: &ReceiverFacts, sender: &SenderFacts) -> bool {
    requirement.any_of.iter().any(|branch| branch.all_of.iter().all(|fact| fact_holds(fact, receiver, sender)))
}

fn fact_holds(fact: &BasisFact, receiver: &ReceiverFacts, sender: &SenderFacts) -> bool {
    let b: &BasisFacts = &receiver.basis;
    let form = receiver.legal_form.as_deref();
    match fact.fact {
        FactName::ExplicitOptIn => b.explicit_opt_in,
        FactName::LegalFormIn => form.is_some_and(|form| names_legal_form(&fact.tokens, form)),
        FactName::LegalFormNotIn => form.is_some_and(|form| !names_legal_form(&fact.tokens, form)),
        FactName::LegalFormRecorded => form.is_some(),
        FactName::ObtainedInSale => b.obtained_in_sale,
        FactName::ObtainedInSaleOrNegotiation => b.obtained_in_sale || b.obtained_in_sale_negotiation,
        FactName::SimilarOffering => b.similar_offering,
        FactName::NoObjection => b.no_objection,
        FactName::OptOutOfferedAtCollection => b.optout_offered_at_collection,
        FactName::OptOutInMessage => sender.optout_mechanism_present,
        FactName::CharitablePurpose => b.charitable_purpose,
        FactName::ExpressedSupport => b.expressed_support,
        FactName::PublicationContext => receiver.publication.is_some_and(|p| p.exemption_holds()),
    }
}

/// Whether `stricter` admits only sends `weaker` also admits: each of its branches needs at least what some
/// branch of `weaker` needs. A proof, never a guess: `false` means not proven.
pub fn implies(stricter: &BasisRequirement, weaker: &BasisRequirement) -> bool {
    stricter.any_of.iter().all(|branch| weaker.any_of.iter().any(|held| held.all_of.iter().all(|need| branch.all_of.iter().any(|fact| proves(fact, need)))))
}

/// Whether `fact` holding proves `need` holds.
fn proves(fact: &BasisFact, need: &BasisFact) -> bool {
    use FactName::{LegalFormIn as In, LegalFormNotIn as NotIn, LegalFormRecorded, ObtainedInSale, ObtainedInSaleOrNegotiation};
    match (fact.fact, need.fact) {
        // Every form this one admits, `need` admits too.
        (In, In) => fact.tokens.iter().all(|token| names_legal_form(&need.tokens, token)),
        // No form this one admits is one `need` refuses.
        (In, NotIn) => !fact.tokens.iter().any(|token| names_legal_form(&need.tokens, token)),
        // Every form `need` refuses, this one refuses too.
        (NotIn, NotIn) => need.tokens.iter().all(|token| names_legal_form(&fact.tokens, token)),
        (In | NotIn, LegalFormRecorded) | (ObtainedInSale, ObtainedInSaleOrNegotiation) => true,
        _ => fact == need,
    }
}

/// The defect that keeps a requirement from judging the same way every time: no branch never holds, an empty
/// branch always does, an empty set of legal forms admits nothing.
pub fn shape_defect(requirement: &BasisRequirement) -> Option<&'static str> {
    if requirement.any_of.is_empty() {
        return Some("basis requirement names no branch");
    }
    for branch in &requirement.any_of {
        if branch.all_of.is_empty() {
            return Some("basis branch names no fact");
        }
        for fact in &branch.all_of {
            let names_forms = matches!(fact.fact, FactName::LegalFormIn | FactName::LegalFormNotIn);
            if names_forms && (fact.tokens.is_empty() || fact.tokens.iter().any(|token| token.trim().is_empty())) {
                return Some("legal-form fact needs non-blank tokens");
            }
            // The old form refused an unknown field: a fact that names no legal form carries no tokens.
            if !names_forms && !fact.tokens.is_empty() {
                return Some("only a legal-form fact carries tokens");
            }
        }
    }
    None
}

/// Whether `form` is one of `tokens`, compared as normalized tokens.
fn names_legal_form(tokens: &[String], form: &str) -> bool {
    let form = normalize_token(form);
    tokens.iter().any(|token| normalize_token(token) == form)
}

/// A channel or a legal form: trimmed, lower case, `-` read as `_`.
pub fn normalize_token(value: &str) -> String {
    value.trim().to_ascii_lowercase().replace('-', "_")
}

/// A place of law: trimmed and upper case, keeping the `/` tree, so `eu/de` and `EU/DE` name the same rows.
pub fn normalize_place(value: &str) -> String {
    value.trim().to_ascii_uppercase()
}
