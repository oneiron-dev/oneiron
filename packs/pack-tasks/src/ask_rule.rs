//! The ask's rule: its form (options with `then`, `rec` with one line of why, `default`, until), whose words count,
//! and when and how it settles (the first answer, all of a set, at least N; a collection settles only on counted
//! words). Pure: values in, values out.
// PORTED FROM crates/oneiron/src/task_verb/ask_types.rs, ask_types/, ask_settlement.rs, ask_settlement/ and ask_guard.rs @ fc850abbb26

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// One option of an ask: its stable id and what happens next if it is picked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskOption {
    pub id: String,
    pub then: String,
}

/// The option the asker recommends, with one line of why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rec {
    pub option: String,
    pub why: String,
}

/// The asker's branch when nobody answers by "until": never an approval.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DefaultBranch {
    Proceed,
    Hold,
    AskMe,
}

/// How an ask's words decide it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Decide {
    /// The first counted word decides.
    First,
    /// Decided as `answer` when every one asked gave it; any other counted word decides it is not.
    All { answer: String },
    /// Decided as `answer` when at least `count` of those asked gave it.
    AtLeast { count: u16, answer: String },
}

/// The form of an ask.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskSpec {
    /// The question.
    pub what: String,
    pub options: Vec<AskOption>,
    pub rec: Option<Rec>,
    /// Who is asked. Each counts once.
    pub who: Vec<Id>,
    /// With no `decide`: how many counted words a collection needs (0 reads as every one asked).
    pub need: u16,
    pub decide: Option<Decide>,
    pub until: Option<Moment>,
    pub default: DefaultBranch,
    /// A consult: the answer is evidence, or "I cannot tell"; at "until" it settles as "no answer came".
    pub consult: bool,
    /// The person or agent the ask is about, when it is about one: the ask is written from that one's row and goes
    /// with its erase. A read gives the form without it. (Added at the end of the form after its first
    /// publication; the first form, which ends at `consult`, still calls and reads.)
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::forms::tail")]
    pub about: Option<Id>,
}

/// The first published form of [`AskSpec`], which ends at `consult`: what a caller built against it sends, what an
/// ask stored before the field holds, and what a read gives (a form inside a longer answer has no field to leave out).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskSpecFirst {
    pub what: String,
    pub options: Vec<AskOption>,
    pub rec: Option<Rec>,
    pub who: Vec<Id>,
    pub need: u16,
    pub decide: Option<Decide>,
    pub until: Option<Moment>,
    pub default: DefaultBranch,
    pub consult: bool,
}

impl From<AskSpecFirst> for AskSpec {
    fn from(first: AskSpecFirst) -> AskSpec {
        let AskSpecFirst { what, options, rec, who, need, decide, until, default, consult } = first;
        AskSpec { what, options, rec, who, need, decide, until, default, consult, about: None }
    }
}

impl From<AskSpec> for AskSpecFirst {
    fn from(spec: AskSpec) -> AskSpecFirst {
        let AskSpec { what, options, rec, who, need, decide, until, default, consult, about: _ } = spec;
        AskSpecFirst { what, options, rec, who, need, decide, until, default, consult }
    }
}

impl AskSpec {
    /// An ask's form from its stored bytes: today's form, or the first (an ask stored before `about`).
    pub fn from_stored(bytes: &[u8]) -> Option<AskSpec> {
        postcard::from_bytes(bytes).ok().or_else(|| postcard::from_bytes::<AskSpecFirst>(bytes).ok().map(Into::into))
    }
}

/// The ceilings of an ask's form, which no Setting lifts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AskLimits {
    pub options: usize,
    pub asked: usize,
    pub text_bytes: usize,
    pub option_id_bytes: usize,
}

/// The ceilings in force.
pub const ASK_LIMITS: AskLimits = AskLimits { options: 16, asked: 256, text_bytes: 4_096, option_id_bytes: 64 };

/// Why an ask's form does not hold together; `why` is one plain sentence with no word of the ask's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskFault {
    pub why: String,
}

/// Checks the form of an ask against the rule and the ceilings.
pub fn check(spec: &AskSpec, limits: &AskLimits) -> Result<(), AskFault> {
    let fault = |why: &str| Err(AskFault { why: why.to_string() });
    let text_fits = |text: &str| text.len() <= limits.text_bytes;
    if spec.what.trim().is_empty() || !text_fits(&spec.what) {
        return fault("the question is empty or over its ceiling");
    }
    if spec.options.is_empty() || spec.options.len() > limits.options {
        return fault("an ask has at least one option and at most the ceiling");
    }
    let mut ids = BTreeSet::new();
    for option in &spec.options {
        let id_fits = !option.id.is_empty() && option.id.len() <= limits.option_id_bytes && option.id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
        if !id_fits || !text_fits(&option.then) {
            return fault("an option's id is a short token of letters, digits, '_', '-' and '.', and its `then` is under the ceiling");
        }
        if !ids.insert(option.id.as_str()) {
            return fault("an option is named twice");
        }
    }
    if let Some(rec) = &spec.rec {
        // The recommendation names an option of the ask, with ONE line of why.
        if !ids.contains(rec.option.as_str()) || rec.why.trim().is_empty() || rec.why.contains('\n') || !text_fits(&rec.why) {
            return fault("the recommendation names an option of the ask and gives one line of why");
        }
    }
    let asked: BTreeSet<Id> = spec.who.iter().copied().collect();
    if asked.is_empty() || spec.who.len() > limits.asked || asked.len() != spec.who.len() {
        return fault("an ask names at least one to ask, each once, and at most the ceiling");
    }
    if usize::from(spec.need) > asked.len() {
        return fault("the ask needs more words than it asks people");
    }
    match &spec.decide {
        Some(Decide::All { answer }) if !ids.contains(answer.as_str()) => fault("the rule's answer is no option of the ask"),
        Some(Decide::AtLeast { count, answer }) if !ids.contains(answer.as_str()) || *count == 0 || usize::from(*count) > asked.len() => fault("the rule's answer is an option of the ask, and its number is between one and the number asked"),
        _ => Ok(()),
    }
}

/// One word on an ask, as the rule reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordSeen {
    /// The answer's own row id.
    pub id: Id,
    pub by: Id,
    pub option: String,
    pub at: Moment,
}

/// How an ask settled. It holds no go for any effect.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Settled {
    Decided { option: String },
    /// No rule: the counted words, by person, once they met the need.
    Collected { words: Vec<(Id, String)> },
    /// The cutoff came first: the asker's default branch.
    ByDefault { branch: DefaultBranch },
    /// A consult's cutoff: no answer came.
    NoAnswer,
    /// The rule's answer was not given and can no longer be: one asked said otherwise (all of a set), or too few
    /// are left to reach the number (at least N).
    No,
    /// The words disagree past the rule: as many for the answer as against it (all of a set), or two options each
    /// reached the number (at least N). Nobody is picked.
    Conflict,
    /// The answer is the ask's closing result. No option was picked.
    InWords,
}

/// True when `who` is one of those the ask names.
pub fn may_answer(spec: &AskSpec, who: Id) -> bool {
    spec.who.contains(&who)
}

/// The words that can count: of one asked, for an option of the ask.
fn admitted<'a>(spec: &'a AskSpec, words: &'a [WordSeen]) -> impl Iterator<Item = &'a WordSeen> {
    words.iter().filter(|word| spec.who.contains(&word.by) && spec.options.iter().any(|option| option.id == word.option))
}

/// The counted words: of each one asked the NEWEST word (by moment, then by row id) that names an option of the
/// ask: before an ask settles, a person's later word stands in place of their earlier one. A word of someone not
/// asked and a word for no option are not counted. In the order of their moments.
pub fn counted(spec: &AskSpec, words: &[WordSeen]) -> Vec<WordSeen> {
    let mut newest: BTreeMap<Id, &WordSeen> = BTreeMap::new();
    for word in admitted(spec, words) {
        if newest.get(&word.by).is_none_or(|held| (held.at, held.id) < (word.at, word.id)) {
            newest.insert(word.by, word);
        }
    }
    let mut counted: Vec<WordSeen> = newest.into_values().cloned().collect();
    counted.sort_by_key(|word| (word.at, word.id));
    counted
}

/// The settlement the words give, with the ids of the answers that settled it; `None` while the rule is not met.
/// The same words give the same settlement in any order.
pub fn settle(spec: &AskSpec, words: &[WordSeen]) -> Option<(Settled, Vec<Id>)> {
    decide(spec, &counted(spec, words), admitted(spec, words).min_by_key(|word| (word.at, word.id)))
}

/// The rule itself, over the counted words and the earliest admitted word.
fn decide(spec: &AskSpec, counted: &[WordSeen], first: Option<&WordSeen>) -> Option<(Settled, Vec<Id>)> {
    let ids = |words: &[WordSeen]| words.iter().map(|word| word.id).collect::<Vec<Id>>();
    let seats = spec.who.len();
    match &spec.decide {
        // The first counted word decides: the earliest of all, by an order over the rows themselves.
        Some(Decide::First) => first.map(|first| (Settled::Decided { option: first.option.clone() }, vec![first.id])),
        // A collection settles only on counted words, once they meet the need.
        None => {
            let need = if spec.need == 0 { seats } else { usize::from(spec.need) };
            (counted.len() >= need).then(|| {
                let mut said: Vec<(Id, String)> = counted.iter().map(|word| (word.by, word.option.clone())).collect();
                said.sort();
                (Settled::Collected { words: said }, ids(counted))
            })
        }
        Some(Decide::All { answer }) => {
            let yes = counted.iter().filter(|word| &word.option == answer).count();
            let no = counted.len() - yes;
            if yes == seats {
                Some((Settled::Decided { option: answer.clone() }, ids(counted)))
            } else if yes > 0 && yes == no {
                Some((Settled::Conflict, ids(counted)))
            } else if no > 0 {
                Some((Settled::No, ids(counted)))
            } else {
                None
            }
        }
        Some(Decide::AtLeast { count, answer }) => {
            let threshold = usize::from(*count);
            let yes = counted.iter().filter(|word| &word.option == answer).count();
            let mut others: BTreeMap<&str, usize> = BTreeMap::new();
            for word in counted.iter().filter(|word| &word.option != answer) {
                *others.entry(word.option.as_str()).or_default() += 1;
            }
            if yes >= threshold && others.values().any(|votes| *votes >= threshold) {
                Some((Settled::Conflict, ids(counted)))
            } else if yes >= threshold {
                Some((Settled::Decided { option: answer.clone() }, ids(counted)))
            } else if yes + (seats - counted.len()) < threshold {
                Some((Settled::No, ids(counted)))
            } else {
                None
            }
        }
    }
}

/// What an ask settles to, asked ONCE, by the act that then writes its one settlement row (an answer, the
/// cutoff); a read never asks it, so a settlement that stands is never worked out again. The words are walked in
/// the order of their stamps and then of their ids. A word stamped after "until", or after the asker's withdrawal
/// (`withdrawn_at`), counts for nothing; one stamped in the same moment counts (a decision beats a timeout at the
/// same instant).
///
/// WHEN it settles is the old rule of `task_verb/ask_settlement.rs` (`settle_with_cutoff_in`): under "first" at the
/// first word; under every other rule when every one asked has spoken, or at "until" with the words that stand
/// then (the rule's answer if they meet it, else [`cut_off`]). So a tie is surfaced as a tie and is never broken by
/// which word came first, and until then a person's later word stands in place of their earlier one. A word after
/// the settlement changes nothing. `None`: the ask is open, or withdrawn.
pub fn settled_at(spec: &AskSpec, words: &[WordSeen], withdrawn_at: Option<Moment>, now: Moment) -> Option<(Settled, Vec<Id>)> {
    let last = [spec.until, withdrawn_at].into_iter().flatten().min();
    let mut in_time: Vec<&WordSeen> = admitted(spec, words).filter(|word| last.is_none_or(|last| word.at <= last)).collect();
    in_time.sort_by_key(|word| (word.at, word.id));
    let first = in_time.first().copied();
    let by_the_first_word = matches!(spec.decide, Some(Decide::First));
    // Of each one asked the newest word so far: one walk, the rule asked once it may settle.
    let mut newest: BTreeMap<Id, &WordSeen> = BTreeMap::new();
    let counted = |newest: &BTreeMap<Id, &WordSeen>| {
        let mut counted: Vec<WordSeen> = newest.values().map(|word| (*word).clone()).collect();
        counted.sort_by_key(|word| (word.at, word.id));
        counted
    };
    for word in &in_time {
        newest.insert(word.by, word);
        if by_the_first_word || newest.len() == spec.who.len() {
            if let Some(settled) = decide(spec, &counted(&newest), first) {
                return Some(settled);
            }
        }
    }
    let cut = spec.until.is_some_and(|until| until <= now && withdrawn_at.is_none_or(|withdrawn| until < withdrawn));
    cut.then(|| decide(spec, &counted(&newest), first).unwrap_or_else(|| (cut_off(spec), Vec::new())))
}

/// The settlement at "until" when the rule was not met: the asker's default branch, or for a consult "no answer
/// came".
pub fn cut_off(spec: &AskSpec) -> Settled {
    if spec.consult { Settled::NoAnswer } else { Settled::ByDefault { branch: spec.default } }
}
