//! The rungs of the lookup as pure functions: values in, values out. Ported from the old linker (`T/save.rs`,
//! `Linker::link`, `role_rung`, `Linker::hinted`, `Linker::ranked`; `T/role.rs`, `role_word`; `T/vector.rs`,
//! `ranked_in_txn`; `T/save/lane.rs`, the link served to one reader). The body gathers the candidates through the
//! view; these functions decide, in the old order of the rungs.

use crate::forms::{Binding, Choice, Earlier, Link, LinkState, Rung};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{EntityBody, EntityId};
use core_pack_api::rows::store::Row;
use std::collections::{BTreeMap, BTreeSet};

/// The most bytes of the role words file this code reads (a ceiling in code; the file is the pack's own).
pub const ROLE_WORDS_CEILING: usize = 64 * 1024;

/// The words of role and kinship (`files/role_words.txt`): the possessive words and the role words of every
/// language the file lists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoleWords {
    pub possessive: BTreeSet<String>,
    pub roles: BTreeSet<String>,
}

impl RoleWords {
    /// Reads the file: one language per line, `<tag> <possessive> <role words...>`; `#` begins a comment line.
    pub fn read(text: &str) -> RoleWords {
        let mut words = RoleWords::default();
        let text = &text[..floor_char_boundary(text, ROLE_WORDS_CEILING)];
        for line in text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')) {
            let mut parts = line.split_whitespace().skip(1);
            if let Some(possessive) = parts.next() {
                words.possessive.insert(possessive.to_lowercase());
                words.roles.extend(parts.map(str::to_lowercase));
            }
        }
        words
    }

    /// The role word of a person mention that names someone by their relationship to the speaker: `my <word>`,
    /// any case, exactly two parts, `<word>` one of the fixed role words (no synonym is read). `None` otherwise.
    pub fn role_word(&self, mention: &str) -> Option<String> {
        let mut parts = mention.split_whitespace();
        let (Some(possessive), Some(word), None) = (parts.next(), parts.next(), parts.next()) else { return None };
        if !self.possessive.contains(&possessive.to_lowercase()) {
            return None;
        }
        let word = word.to_lowercase();
        self.roles.contains(&word).then_some(word)
    }
}

fn floor_char_boundary(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// The role rung's answer over the persons the speaker's role edges name, each with whether a settled Approved
/// edge names them (old `role_rung`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoleRung {
    /// Two or more persons (candidates), or one a settled Approved edge names (the link).
    Link(Vec<EntityId>),
    /// One person only an unsure edge names: the mention keeps its provisional entity.
    Unsure,
    /// No edge names anyone.
    Abstain,
}

pub fn role_rung(hits: &BTreeMap<EntityId, bool>) -> RoleRung {
    let sure = hits.len() == 1 && hits.values().all(|approved| *approved);
    if hits.len() >= 2 || sure {
        RoleRung::Link(hits.keys().copied().collect())
    } else if hits.len() == 1 {
        RoleRung::Unsure
    } else {
        RoleRung::Abstain
    }
}

/// What the rungs were handed for one mention: the key's hits (real entities, archived ones included, and the
/// provisional rows of this name and possessor), the role word and its hits, the persons whose names sound alike.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lookup {
    pub keyed: Vec<EntityId>,
    pub provisional: Vec<Id>,
    pub role_word: bool,
    pub role_hits: BTreeMap<EntityId, bool>,
    pub sounds_like: Vec<EntityId>,
}

/// What the lookup decided for one mention, before the hint and the vector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decided {
    Bound(Binding, Rung),
    /// Nothing named it: a provisional entity is made.
    Mint,
}

/// The binding of a list of entities: one is known, two or more are candidates.
pub fn binding_of(mut entities: Vec<EntityId>) -> Binding {
    entities.dedup();
    match entities.as_slice() {
        [one] => Binding::Known(*one),
        _ => Binding::Candidates(entities),
    }
}

/// The order of the rungs (old `Linker::link`): a real entity the key finds; else, for a role phrase, the role
/// rung's link when it decides one; else the key's provisional row; else the persons who sound like the name when
/// there are TWO OR MORE (one alone is an unsure match: the mention mints, and the late pass asks); else mint. One
/// person only an unsure role edge names is the same unsure match, and the sound rung is not asked.
pub fn decide(lookup: &Lookup) -> Decided {
    if !lookup.keyed.is_empty() {
        return Decided::Bound(binding_of(lookup.keyed.clone()), Rung::ExactKey);
    }
    let unsure_role = match lookup.role_word.then(|| role_rung(&lookup.role_hits)) {
        Some(RoleRung::Link(entities)) => return Decided::Bound(binding_of(entities), Rung::Role),
        Some(RoleRung::Unsure) => true,
        Some(RoleRung::Abstain) | None => false,
    };
    if let Some(id) = lookup.provisional.first() {
        return Decided::Bound(Binding::Provisional(*id), Rung::ExactKey);
    }
    if !unsure_role && lookup.sounds_like.len() >= 2 {
        return Decided::Bound(Binding::Candidates(lookup.sounds_like.clone()), Rung::SoundsLike);
    }
    Decided::Mint
}

/// A binding narrowed to the one candidate a saved hint picks (old `Linker::hinted`): only a binding of two or more
/// candidates, and only to a candidate that is among them.
pub fn hinted(binding: Binding, pick: Option<EntityId>) -> (Binding, bool) {
    match (binding, pick) {
        (Binding::Candidates(entities), Some(pick)) if entities.len() >= 2 && entities.contains(&pick) => (Binding::Known(pick), true),
        (binding, _) => (binding, false),
    }
}

/// The cosine of two vectors; NaN when either is empty, of another length or all zero.
pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return f32::NAN;
    }
    let (dot, na, nb) = a.iter().zip(b).fold((0.0f32, 0.0f32, 0.0f32), |(d, x, y), (p, q)| (d + p * q, x + p * p, y + q * q));
    dot / (na.sqrt() * nb.sqrt())
}

/// The vector rung (old `ranked_in_txn`): the candidates with the one nearest `query` moved first and the rest in
/// their order, when the rung decides. `None` when it does not: fewer than two candidates, one with no vector (a
/// person with no public description outranks nobody), a winner under `floor`, or a lead under the margin (in
/// thousandths). A tie keeps the key's order; a NaN cosine fails both comparisons. It never removes a candidate.
pub fn rank_by_vector(query: &[f32], candidates: &[(EntityId, Option<Vec<f32>>)], floor: f32, margin_milli: i64) -> Option<Vec<EntityId>> {
    if candidates.len() < 2 {
        return None;
    }
    let mut scores = Vec::with_capacity(candidates.len());
    for (index, (_, vector)) in candidates.iter().enumerate() {
        scores.push((cosine(query, vector.as_deref()?), index));
    }
    scores.sort_by(|left, right| right.0.total_cmp(&left.0).then(left.1.cmp(&right.1)));
    let ((best, winner), (next, _)) = (scores[0], scores[1]);
    let decides = best >= floor && f64::from(best - next) >= margin_milli as f64 / 1000.0;
    if !decides {
        return None;
    }
    let mut ranked = vec![candidates[winner].0];
    ranked.extend(candidates.iter().enumerate().filter(|(index, _)| *index != winner).map(|(_, (id, _))| *id));
    Some(ranked)
}

/// The link served to one reader (old `T/save/lane.rs`): a contact the reader may not read counts as absent. A
/// binding that names only entities the reader reads is served as stored; one that names an entity the reader does
/// not read is narrowed to those it reads: one left is known, none left is `Candidates([])` (where the save would
/// have made a provisional row: the vault holds none for this reader). A provisional row shows with its mention.
pub fn for_reader(binding: &Binding, reads: impl Fn(&EntityId) -> bool) -> Binding {
    match binding {
        Binding::Known(entity) if reads(entity) => binding.clone(),
        Binding::Known(_) => Binding::Candidates(Vec::new()),
        Binding::Candidates(entities) => {
            let kept: Vec<EntityId> = entities.iter().copied().filter(|entity| reads(entity)).collect();
            if kept.len() == entities.len() {
                binding.clone()
            } else {
                binding_of(kept)
            }
        }
        Binding::Provisional(_) => binding.clone(),
    }
}

/// A stored link as one reader is answered it: its binding, and the binding it keeps from before a settle, each
/// narrowed by `for_reader`. A settled link whose binding was narrowed (its entity is erased, or is not the reader's
/// to read) is no answer any more: it is served unsure, never as settled.
pub fn served(link: Link, reads: impl Fn(&EntityId) -> bool) -> Link {
    let binding = for_reader(&link.binding, &reads);
    let before = link.before.map(|earlier| Earlier { binding: for_reader(&earlier.binding, &reads), ..earlier });
    let state = if binding != link.binding && link.state == LinkState::Settled { LinkState::Unsure } else { link.state };
    Link { binding, before, state, ..link }
}

/// Whether a binding has no candidate left: nothing the lookup found is the mention's, so "someone new" and an entity
/// of the label's kind may be chosen for it.
pub fn no_candidate_left(binding: &Binding) -> bool {
    matches!(binding, Binding::Candidates(none) if none.is_empty())
}

/// The entities a binding names.
pub fn entities(binding: &Binding) -> Vec<EntityId> {
    match binding {
        Binding::Known(entity) => vec![*entity],
        Binding::Candidates(entities) => entities.clone(),
        Binding::Provisional(_) => Vec::new(),
    }
}

/// A person's answer applied to a link (old `I/settlement.rs`): a choice makes the link known and settled and keeps
/// the link before it (the lookup's, or the person's answer it replaces); "apart" takes one entity out of the candidates. `someone` is the entity put for
/// "someone new". `of_its_kind`: the body found the chosen entity to be of the mention's kind, for a provisional
/// mention or a link with no candidate left. `None` when the choice does not apply (apart from an entity the link
/// does not name).
pub fn settled(link: &Link, choice: &Choice, someone: Option<EntityId>, of_its_kind: bool, at: core_pack_api::rows::scope::Moment) -> Option<Link> {
    let binding = match choice {
        // Only one of the ask's candidates (old `I/settlement.rs` lines 34 to 43): the link's, or those it had before
        // an earlier answer. A provisional mention, and a link with no candidate left, takes an entity of its kind,
        // which the body checks.
        Choice::Entity(entity) if !of_its_kind && !candidates_of(link).contains(entity) => return None,
        Choice::Entity(entity) => Binding::Known(*entity),
        Choice::SomeoneNew => Binding::Known(someone?),
        Choice::Apart(entity) => {
            let named = entities(&link.binding);
            if !named.contains(entity) {
                return None;
            }
            binding_of(named.into_iter().filter(|other| other != entity).collect())
        }
    };
    // ONE step back for one take-back: a link that already holds a person's answer is itself what the next answer
    // keeps, so a take-back never goes past a person's answer ("not that entity") to what the lookup had bound. The
    // same answer given again changes nothing and keeps what the first one kept.
    let own = Earlier { binding: link.binding.clone(), rung: link.rung, confidence: link.confidence, state: link.state };
    let before = match link.state {
        LinkState::Settled if binding == link.binding => link.before.clone(),
        LinkState::Settled => Some(own),
        LinkState::Suggested | LinkState::Unsure => Some(link.before.clone().unwrap_or(own)),
    };
    Some(Link { binding, rung: Rung::Settled, confidence: 1.0, state: LinkState::Settled, before, at, ..link.clone() })
}

/// Whether a link, by its own fields, could be one the lookup made THROUGH a provisional row that named an entity:
/// not a person's answer, and made by the key, a saved hint or taken from an antecedent.
/// A link this says no to is not the row's, and its turn need not be read; one it says yes to is read to find out.
/// The link's moment is NOT asked: a row may have named the entity before the answer that is taken back (an earlier
/// confirm whose first turn went), and a link made then must go back with it.
pub fn could_be_through_the_row(link: &Link) -> bool {
    link.state != LinkState::Settled
        && matches!(link.rung, Rung::ExactKey | Rung::Hint | Rung::Context)
}

/// The entities a person may choose for a link: those it names and those the link before its last answer named.
pub fn candidates_of(link: &Link) -> Vec<EntityId> {
    let mut named = entities(&link.binding);
    named.extend(link.before.iter().flat_map(|before| entities(&before.binding)));
    named
}

/// A link taken back (old `I/settle_undo.rs`, ENTRES-I1). A settled one: the binding before is restored only when
/// the link is still the settled one (nothing changed it since) and that binding was kept. A KNOWN link the lookup
/// made: the mention is not that entity, which is a person's answer (it stands over a replay, and a second take-back
/// restores the known link); no candidate is left. `None`: nothing to take back.
pub fn unsettled(link: &Link, at: core_pack_api::rows::scope::Moment) -> Option<Link> {
    match (&link.binding, link.state) {
        (_, LinkState::Settled) if link.rung == Rung::Settled => {
            let Earlier { binding, rung, confidence, state } = link.before.clone()?;
            Some(Link { binding, rung, confidence, state, before: None, at, ..link.clone() })
        }
        // Only a link no settle ever touched: one changed since a settle keeps its `before` and is not taken back.
        (Binding::Known(entity), LinkState::Suggested | LinkState::Unsure) if link.before.is_none() => settled(link, &Choice::Apart(*entity), None, false, at),
        _ => None,
    }
}

/// A name in its normal form: lower case, its parts joined by one space.
pub fn normal_form(name: &str) -> String {
    name.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>().join(" ")
}

/// Two names are one key when they are equal with case and runs of white space set aside.
pub fn same_name(a: &str, b: &str) -> bool {
    normal_form(a) == normal_form(b)
}

/// Every name an entity goes by, each an exact key: its label, then its aliases, which are the values of its fields
/// `alias.<decimal ordinal>` (a former name is one). A field that merely begins so holds no name.
pub fn names_of(body: &EntityBody) -> impl Iterator<Item = &str> {
    matched_names(body, true)
}

pub(crate) fn matched_names(body: &EntityBody, include_aliases: bool) -> impl Iterator<Item = &str> {
    let is_alias = |field: &str| {
        let ordinal = field.strip_prefix("alias.").unwrap_or_default();
        !ordinal.is_empty() && ordinal.bytes().all(|byte| byte.is_ascii_digit())
    };
    let fields = include_aliases.then_some(&body.fields).into_iter().flatten();
    let aliases = fields.filter(move |(field, _)| is_alias(field));
    std::iter::once(body.label.as_str()).chain(aliases.map(|(_, name)| name.as_str()))
}

/// The mention label that names a person in the tagger's label map.
pub const PERSON_LABEL: &str = "person";
/// The people pack kind that names a person.
pub const PEOPLE_PERSON_KIND: &str = "people.person";

/// Whether a mention or provisional row matches `alias.<decimal ordinal>` in addition to its
/// label: only for person mentions (label `"person"` or mapped kind `"people.person"`). All
/// non-person kinds match strictly by label.
pub fn matches_aliases(label: &str, kind: &str) -> bool {
    label == PERSON_LABEL || kind == PEOPLE_PERSON_KIND
}

/// Whether the key finds an entity by a name: one of its own names is that name.
pub fn is_called(body: &EntityBody, name: &str) -> bool {
    names_of(body).any(|own| same_name(own, name))
}

/// Whether the key finds an entity by a name: label and `alias.<decimal ordinal>` when
/// `include_aliases` is true (person mentions), or strictly label-only otherwise.
pub fn matches_name(body: &EntityBody, name: &str, include_aliases: bool) -> bool {
    matched_names(body, include_aliases).any(|own| same_name(own, name))
}

/// Whether the key finds an entity for a mention: the entity is of the kind the label map gives the
/// mention's `label`, and goes by its name as the names of THAT label are matched
/// (`matches_aliases`). Two labels of one kind may match by two rules, so the label asked is always
/// the mention's own. The lookup and the take-back ask this one question.
pub fn finds(entity: &Row, label: &str, kind: &str, name: &str) -> bool {
    entity.kind.as_str() == kind
        && entity
            .read::<EntityBody>()
            .is_some_and(|body| matches_name(&body, name, matches_aliases(label, kind)))
}

/// Whether the key finds an entity by a name under EVERY label the map gives a kind: whatever the
/// label of a mention of that name, its link is then the key's own.
pub fn finds_under_every_label(
    entity: &Row,
    labels: &BTreeMap<String, String>,
    kind: &str,
    name: &str,
) -> bool {
    let mut of_the_kind = labels.iter().filter(|(_, named)| *named == kind).peekable();
    // With no label of the kind in force there is no rule to go by but the strictest: the label.
    let aliases = of_the_kind.peek().is_some()
        && of_the_kind.all(|(label, kind)| matches_aliases(label, kind));
    entity.kind.as_str() == kind
        && entity
            .read::<EntityBody>()
            .is_some_and(|body| matches_name(&body, name, aliases))
}

/// One mention's decision: its binding, the rung, how sure. `None`: the mention names nothing to link.
pub type Decision = Option<(Binding, Rung, f32)>;

/// Where a mention takes its link from before its own name is looked up (old `Coref` of `T/save.rs`).
#[derive(Clone, Debug, PartialEq)]
pub enum Inherit {
    /// An EARLIER mention of this turn.
    InTurn(usize),
    /// A mention of an earlier turn, and its link as this act is shown it (`None`: not shown, or none).
    Link(Option<Binding>),
    /// The one visible person named by a speaker link, and that link's confidence.
    Speaker(EntityId, f32),
    /// The turn's speaker or addressee, when no one person is it.
    Nobody,
}

/// The old order of `Coref`: the antecedent in the turn (only an earlier mention), then a link to an earlier turn,
/// then a speaker link; a later one stands over an earlier one for the same mention. An index past the mentions is
/// passed over.
pub fn inherited_from(antecedents: Vec<Option<u32>>, context: &[(u32, Option<Binding>)], speakers: &[u32]) -> Vec<Option<Inherit>> {
    let mut slots: Vec<Option<Inherit>> =
        antecedents.iter().enumerate().map(|(index, at)| at.filter(|at| (*at as usize) < index).map(|at| Inherit::InTurn(at as usize))).collect();
    for (mention, binding) in context {
        if let Some(slot) = slots.get_mut(*mention as usize) {
            *slot = Some(Inherit::Link(binding.clone()));
        }
    }
    for mention in speakers {
        if let Some(slot) = slots.get_mut(*mention as usize) {
            *slot = Some(Inherit::Nobody);
        }
    }
    slots
}

/// A mention's stored link as the mentions that go back to it take it.
#[derive(Clone, Debug, PartialEq)]
pub struct Stored {
    /// Its binding as this act is shown it (`for_reader`): what they take.
    pub shown: Binding,
    /// The link as it is stored: whether a person's answer stands in it, and whom that took out.
    pub link: Link,
}

impl Stored {
    /// The link where a person's answer stands in it.
    fn answer(&self) -> Option<&Stored> {
        (self.link.state == LinkState::Settled).then_some(self)
    }
}

/// Whether a person's answer that stands in a link took an entity out of it, so that no mention
/// that goes back to the link may be that entity either. An "apart" (it leaves several, or nobody)
/// took out all it does not leave. An answer that leaves ONE took out the others the link named
/// before it. A link keeps one step: where that step is an earlier answer, or is not kept, whom the
/// earlier answers took out is told no more, and everyone but the one left counts as taken out. The
/// first answer to a mention nobody was found for (a confirm, "someone new") took out nobody.
pub fn took_out(answer: &Link, entity: &EntityId) -> bool {
    let names = |binding: &Binding| entities(binding).contains(entity);
    if answer.state != LinkState::Settled || names(&answer.binding) {
        return false;
    }
    match (&answer.binding, &answer.before) {
        (Binding::Known(_), Some(before)) => {
            before.state == LinkState::Settled || names(&before.binding)
        }
        _ => true,
    }
}

/// Look up each mention without a visible stored/settled binding, including any antecedent.
pub fn owed(inherit: &[Option<Inherit>], stored: &[Option<Stored>]) -> Vec<bool> {
    (0..inherit.len())
        .map(|at| stored.get(at).is_none_or(Option::is_none))
        .collect()
}

/// The arms of the old save for each mention, in order (`T/save.rs` lines 260 to 338), inheriting
/// any visible stored/settled binding in `stored` before deciding dependent mentions. `context`
/// holds, for each context link, the stored link of the earlier turn's mention it names.
///
/// A PERSON'S ANSWER STANDS OVER THE KEY: a name whose antecedent's link stands on an answer keeps
/// its own hits only while the answer took none of them out (`took_out`), else it takes the answer
/// as a pronoun does. The answer reaches it through every mention between them whose link was taken
/// from there in turn; a mention that kept its own hits is somebody by itself and passes none on.
pub fn decide_mentions_with_stored<N: Copy>(
    inherit: &[Option<Inherit>],
    stored: &[Option<Stored>],
    context: &[(u32, Option<Stored>)],
    names: &[Option<N>],
    confidences: &[f32],
    keyed: impl Fn(N) -> Vec<EntityId>,
    by_name: impl FnMut(N) -> (Binding, Rung, f32),
) -> Vec<Decision> {
    decide_with_ranking(
        inherit, stored, context, names, confidences, keyed, by_name,
        |hits, _| (binding_of(hits), Rung::ExactKey, 1.0),
    )
}

/// A name with an antecedent can still have hits of its own. Rank those here, before
/// the next mention inherits the result, and only after applying any rejections.
#[allow(clippy::too_many_arguments)]
pub(crate) fn decide_with_ranking<N: Copy>(
    inherit: &[Option<Inherit>],
    stored: &[Option<Stored>],
    context: &[(u32, Option<Stored>)],
    names: &[Option<N>],
    confidences: &[f32],
    keyed: impl Fn(N) -> Vec<EntityId>,
    mut by_name: impl FnMut(N) -> (Binding, Rung, f32),
    rank: impl Fn(Vec<EntityId>, Option<EntityId>) -> (Binding, Rung, f32),
) -> Vec<Decision> {
    let mut decisions: Vec<Decision> = Vec::with_capacity(names.len());
    // The answer each mention's link stands on: its own, or its antecedent's when taken from there.
    let mut answers: Vec<Option<&Stored>> = Vec::with_capacity(names.len());
    for (index, name) in names.iter().enumerate() {
        let from = inherit.get(index).and_then(Option::as_ref);
        let behind = match from {
            Some(Inherit::InTurn(at)) => answers.get(*at).copied().flatten(),
            Some(Inherit::Link(_)) => earlier_answer(context, index),
            Some(Inherit::Speaker(..) | Inherit::Nobody) | None => None,
        };
        if let Some(own) = stored.get(index).and_then(Option::as_ref) {
            let confidence = confidences.get(index).copied().unwrap_or(1.0);
            decisions.push(Some((own.shown.clone(), Rung::Settled, confidence)));
            let taken = behind.filter(|_| own.link.rung == Rung::Context);
            answers.push(own.answer().or(taken));
            continue;
        }
        let inherited = match (behind, from) {
            (Some(answer), _) => Some(answer.shown.clone()),
            (None, Some(Inherit::InTurn(at))) => decisions
                .get(*at)
                .and_then(Option::as_ref)
                .map(|(binding, _, _)| binding.clone()),
            (None, Some(Inherit::Link(binding))) => binding.clone(),
            (None, Some(Inherit::Speaker(entity, confidence))) => {
                decisions.push(Some((Binding::Known(*entity), Rung::Speaker, *confidence)));
                answers.push(None);
                continue;
            }
            (None, Some(Inherit::Nobody)) => {
                // Never fall through to a name lookup for a withheld speaker.
                decisions.push(None);
                answers.push(None);
                continue;
            }
            (None, None) => None,
        };
        let confidence = confidences.get(index).copied().unwrap_or(0.0);
        let decision = match (inherited, name) {
            (None, None) => None,
            (None, Some(name)) => Some(by_name(*name)),
            (Some(inherited), None) => Some((inherited, Rung::Context, confidence)),
            (Some(inherited), Some(name)) => {
                let hits = keyed(*name);
                let answered = |answer: &Stored| hits.iter().any(|hit| took_out(&answer.link, hit));
                if hits.is_empty() || behind.is_some_and(answered) {
                    Some((inherited, Rung::Context, confidence))
                } else {
                    let pick = behind.and_then(|answer| match answer.shown {
                        Binding::Known(id) if answer.link.binding == answer.shown => Some(id),
                        _ => None,
                    });
                    Some(rank(hits, pick))
                }
            }
        };
        answers.push(behind.filter(|_| matches!(decision, Some((_, Rung::Context, _)))));
        decisions.push(decision);
    }
    decisions
}

/// The answer that stands in the earlier turn's link a mention goes back to: of several context
/// links of one mention the last stands, as in `inherited_from`.
fn earlier_answer(context: &[(u32, Option<Stored>)], index: usize) -> Option<&Stored> {
    let (_, link) = context.iter().rfind(|(at, _)| *at as usize == index)?;
    link.as_ref()?.answer()
}

/// The arms of the old save for each mention, in order (`T/save.rs` lines 260 to 338): no link to take and no name:
/// nothing; a name alone: the rungs (`by_name`); a link to take and no name (a pronoun): that link; both: the key's
/// own hits when it finds any, else the link taken: a name the key misses never makes a twin of its antecedent.
/// The mentions are decided IN ORDER: `by_name` may keep what an earlier mention of the same act made.
pub fn decide_mentions<N: Copy>(
    inherit: &[Option<Inherit>],
    names: &[Option<N>],
    confidences: &[f32],
    keyed: impl Fn(N) -> Vec<EntityId>,
    by_name: impl FnMut(N) -> (Binding, Rung, f32),
) -> Vec<Decision> {
    decide_mentions_with_stored(inherit, &[], &[], names, confidences, keyed, by_name)
}
