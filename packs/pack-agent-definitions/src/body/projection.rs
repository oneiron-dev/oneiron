//! What a version says once everything it stands on is read with it ([`Content`]); how a save says the next one, as one
//! text, as entries or as blocks of every kind; and how two changes of one version become one. Pure: no Memory and no
//! Gate, and nothing a block asks for is asked here.

use super::document::Sheet;
use crate::definition_forms::Patch;
use crate::forms::{Bound, Definition, DefinitionWithEntries, EntryLabel};
use crate::rules::tree::{Change, Entry, Item, LEGACY_ID, What, fitting, planned, rendered};
use core_pack_api::ContentHash;
use core_pack_api::base::register::Refusal;
use core_pack_api::definition::{Block, Fields};
use core_pack_api::rows::text_diff::{changed_words, smallest_change};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

/// A whole definition: its fields, and what its instructions are made of.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Content {
    /// `instructions` is the rendering of `items`.
    pub fields: Definition,
    /// What its models are called: one for each of them, or none for a list of ids alone.
    pub labels: Vec<EntryLabel>,
    /// In their one order.
    pub items: Vec<Item>,
    /// How the whole of it is shown: what is said of no entry alone.
    pub whole: Fields,
}

/// What becomes of a change that no longer fits what it is made on, which a followed base or another machine moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fit {
    /// It is refused: nothing is launched, and no one admitted, on a part of what was written.
    Whole,
    /// It is left out: what stands can be read, and mended.
    Rest,
}

impl Content {
    /// The fields and the labels of their models, with the instructions as one text.
    pub(super) fn of_text((fields, labels): (Definition, Vec<EntryLabel>)) -> Content {
        let items = vec![Item::one_text(fields.instructions.clone())];
        Content {
            fields,
            labels,
            items,
            whole: Fields::default(),
        }
    }

    /// The fields as a save takes them and `agentdef.get` answers them.
    pub(super) fn answered(&self) -> DefinitionWithEntries {
        let fields = &self.fields;
        let labelled = DefinitionWithEntries::labelled(fields.clone(), self.labels.clone());
        labelled.unwrap_or_else(|| fields.clone().into())
    }

    /// This with what a document says of it.
    pub(super) fn with(self, sheet: &Sheet, fit: Fit) -> Result<Content, Refusal> {
        let changes = put_together(&self.items, &sheet.changes);
        let changes = match fit {
            Fit::Whole => changes,
            Fit::Rest => fitting(&self.items, changes),
        };
        self.changed_by(sheet, changes)
    }

    /// This after a change that is given now: its edits are made in the order they were given in.
    pub(super) fn changed(self, change: &Patch) -> Result<Content, Refusal> {
        let sheet = Sheet::one_shot(change);
        self.changed_by(&sheet, sheet.changes.clone())
    }

    fn changed_by(mut self, sheet: &Sheet, changes: Vec<Change>) -> Result<Content, Refusal> {
        let described = self.fields.description.clone();
        sheet.said.lay(&mut self);
        for too in &sheet.described_too {
            let said = &self.fields.description;
            self.fields.description = joined_words(&described, said, too);
        }
        self.items = planned(self.items, changes)?;
        self.fields.instructions = rendered(&self.items);
        Ok(self)
    }

    /// What a save of `fields` as they are makes of this: the one text stands in the entries it stood in.
    pub(super) fn retold(&self, fields: DefinitionWithEntries) -> Result<Content, Refusal> {
        let items = retold(&self.items, &fields.instructions);
        Content::made_of(fields.into_parts(), items, self.whole.clone())
    }

    /// What a save of `fields` with its instructions as `entries` makes of this. A list of entries has no place for a
    /// live block and says nothing of how an entry is shown: both stay as they are.
    pub(super) fn with_entries(
        &self,
        fields: DefinitionWithEntries,
        entries: Vec<Entry>,
    ) -> Result<Content, Refusal> {
        let was: BTreeMap<&str, &Item> = by_id(&self.items);
        let mut items: Vec<Item> = entries.into_iter().map(Item::from).collect();
        for item in &mut items {
            if let Some(was) = was.get(item.id.as_str())
                && was.words().is_some() == item.words().is_some()
            {
                item.fields = was.fields.clone();
            }
        }
        let named: BTreeSet<String> = items.iter().map(|item| item.id.clone()).collect();
        let live = self
            .items
            .iter()
            .filter(|item| matches!(item.what, What::Live(_)) && !named.contains(&item.id));
        let zones: BTreeSet<String> = items
            .iter()
            .filter(|item| item.what == What::Zone)
            .map(|item| item.id.clone())
            .collect();
        items.extend(live.cloned().map(|mut item| {
            item.parent = item.parent.filter(|zone| zones.contains(zone));
            item
        }));
        Content::made_of(fields.into_parts(), items, self.whole.clone())
    }

    /// What a save of `fields` with its instructions as `blocks`, in the order they are listed in, makes of this.
    pub(super) fn with_blocks(
        &self,
        fields: DefinitionWithEntries,
        blocks: Vec<Block>,
    ) -> Result<Content, Refusal> {
        let (whole, blocks): (Vec<Block>, Vec<Block>) =
            blocks.into_iter().partition(|block| block.id.is_whole());
        let whole = whole.into_iter().next().map(|whole| whole.fields);
        let items = in_listed_order(&self.items, blocks.into_iter().map(Item::from).collect());
        Content::made_of(fields.into_parts(), items, whole.unwrap_or_default())
    }

    fn made_of(
        (fields, labels): (Definition, Vec<EntryLabel>),
        items: Vec<Item>,
        whole: Fields,
    ) -> Result<Content, Refusal> {
        let items = planned(items, Vec::new())?;
        let instructions = rendered(&items);
        let fields = Definition {
            instructions,
            ..fields
        };
        Ok(Content {
            fields,
            labels,
            items,
            whole,
        })
    }

    /// The instructions as entries; a live block is none.
    pub(super) fn entries(&self) -> Vec<Entry> {
        self.items.iter().filter_map(Item::entry).collect()
    }

    /// All of it that a reader of definitions lays out, a zone before what it holds.
    pub(super) fn blocks(&self) -> Vec<Block> {
        let whole = (self.whole != Fields::default()).then(|| Block {
            fields: self.whole.clone(),
            ..Block::whole()
        });
        let items = self.items.iter().map(Item::block);
        whole.into_iter().chain(items).collect()
    }

    /// The digest the Gate records of a launch on this. What the models are called is not in it: a launch names none.
    pub(super) fn digest(&self) -> ContentHash {
        ContentHash::of(&super::encoded(&(&self.fields, self.entries())))
    }

    /// The models and what they are called: one value, for a label is that of the id beside it.
    fn models(&self) -> (Vec<String>, Vec<EntryLabel>) {
        (self.fields.models.clone(), self.labels.clone())
    }

    /// How far this is from `other`: in letters where words differ, and one for each other thing that does.
    pub(super) fn apart(&self, other: &Content) -> usize {
        let (one, two) = (&self.fields, &other.fields);
        let values = [
            one.voice != two.voice,
            one.persona_hole != two.persona_hole,
            one.skills != two.skills,
            one.connectors != two.connectors,
            (&one.models, &self.labels) != (&two.models, &other.labels),
            one.seat != two.seat,
            one.bound != two.bound,
            one.dials != two.dials,
            self.whole != other.whole,
        ];
        let (items, others) = (by_id(&self.items), by_id(&other.items));
        let ids: BTreeSet<&str> = items.keys().chain(others.keys()).copied().collect();
        let items = ids
            .into_iter()
            .map(|id| match (items.get(id), others.get(id)) {
                (Some(one), Some(two)) => {
                    let words = |item: &Item| item.words().unwrap_or_default().to_owned();
                    let what = two.what.clone();
                    let elsewhere = Item {
                        what,
                        ..(*one).clone()
                    } != **two;
                    letters_apart(&words(one), &words(two)) + usize::from(elsewhere)
                }
                (one, two) => {
                    let words = one.or(two).and_then(|item| item.words());
                    1 + words.map_or(0, |words| words.chars().count())
                }
            });
        letters_apart(&one.name, &two.name)
            + letters_apart(&one.description, &two.description)
            + values.into_iter().filter(|differs| *differs).count()
            + items.sum::<usize>()
    }

    /// `wanted`, which was made of `read`, made of what `stands` instead: what it changed of `read` is changed, and all
    /// else is as it stands. Where both changed the words of one entry, what each wrote is in it.
    pub(super) fn joined(
        read: &Content,
        wanted: Content,
        stands: &Content,
    ) -> Result<Content, Refusal> {
        let (models, labels) = either(&read.models(), wanted.models(), &stands.models());
        let (was, now, is) = (&read.fields, wanted.fields, &stands.fields);
        let fields = Definition {
            name: either(&was.name, now.name, &is.name),
            description: joined_words(&was.description, &is.description, &now.description),
            instructions: String::new(),
            skills: either(&was.skills, now.skills, &is.skills),
            connectors: either(&was.connectors, now.connectors, &is.connectors),
            models,
            voice: either(&was.voice, now.voice, &is.voice),
            persona_hole: either(&was.persona_hole, now.persona_hole, &is.persona_hole),
            seat: either(&was.seat, now.seat, &is.seat),
            bound: Bound {
                verbs: either(&was.bound.verbs, now.bound.verbs, &is.bound.verbs),
                places: either(&was.bound.places, now.bound.places, &is.bound.places),
                propose_only: either(
                    &was.bound.propose_only,
                    now.bound.propose_only,
                    &is.bound.propose_only,
                ),
            },
            dials: either(&was.dials, now.dials, &is.dials),
        };
        let (read_items, items) = (by_id(&read.items), by_id(&wanted.items));
        let standing = by_id(&stands.items);
        let ids: BTreeSet<&str> = items.keys().chain(standing.keys()).copied().collect();
        let of = |id: &str| {
            let (read, now) = (read_items.get(id).copied(), items.get(id).copied());
            joined_item(read, now, standing.get(id).copied())
        };
        let items = ids.into_iter().filter_map(of).map(Change::Add).collect();
        // An entry may have lost its zone to the other change: it is kept, where it is seen.
        let items = fitting(&[], items)
            .into_iter()
            .filter_map(|change| match change {
                Change::Add(item) => Some(item),
                Change::Replace(..) | Change::Drop(_) => None,
            });
        let whole = either(&read.whole, wanted.whole, &stands.whole);
        Content::made_of((fields, labels), items.collect(), whole)
    }
}

impl Sheet {
    /// All of `content`, said of nothing else.
    pub(super) fn whole(content: &Content) -> Sheet {
        Sheet::default().saying(content, &Content::default())
    }

    /// What the document must say for `wanted` to be read over `under`, where it says this now. What it said and still
    /// holds stays said though `under` says the same: a base that is followed may say another thing tomorrow.
    pub(super) fn saying(&self, wanted: &Content, under: &Content) -> Sheet {
        Sheet {
            base: self.base.clone(),
            from_child: self.from_child,
            said: self.said.of(wanted, under),
            described_too: Vec::new(),
            changes: difference(&under.items, &wanted.items, &self.changes),
            context: self.context.clone(),
        }
    }
}

fn by_id(items: &[Item]) -> BTreeMap<&str, &Item> {
    items.iter().map(|item| (item.id.as_str(), item)).collect()
}

fn either<T: Clone + PartialEq>(read: &T, wanted: T, stands: &T) -> T {
    if wanted == *read {
        stands.clone()
    } else {
        wanted
    }
}

fn joined_item(read: Option<&Item>, wanted: Option<&Item>, stands: Option<&Item>) -> Option<Item> {
    if wanted == read || wanted == stands {
        return stands.cloned();
    }
    if stands == read {
        return wanted.cloned();
    }
    // One of the two took it out and the other changed it: what was written stands.
    let (Some(now), Some(is)) = (wanted, stands) else {
        return wanted.or(stands).cloned();
    };
    let words = |old: Option<&str>| match (old, is.words(), now.words()) {
        (Some(old), Some(is), Some(now)) => Some(What::Words(joined_words(old, is, now))),
        _ => None,
    };
    let what = words(read.and_then(Item::words));
    let Some(was) = read else {
        // Two new entries under one id.
        let mut both = is.clone();
        both.and_the_words_of(now);
        return Some(both);
    };
    Some(Item {
        id: now.id.clone(),
        parent: either(&was.parent, now.parent.clone(), &is.parent),
        key: either(&was.key, now.key.clone(), &is.key),
        labels: either(&was.labels, now.labels.clone(), &is.labels),
        what: what.unwrap_or_else(|| either(&was.what, now.what.clone(), &is.what)),
        fields: either(&was.fields, now.fields.clone(), &is.fields),
    })
}

/// `stands` with what `wanted` changed of `read`: what either took out of it is out, and what each put into it is in,
/// once where both put in the same.
fn joined_words(read: &str, stands: &str, wanted: &str) -> String {
    if wanted == read || wanted == stands {
        return stands.to_owned();
    }
    if stands == read {
        return wanted.to_owned();
    }
    let letters: Vec<char> = read.chars().collect();
    let mut gone = vec![false; letters.len()];
    let mut put_in: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for text in [stands, wanted] {
        let written: Vec<char> = text.chars().collect();
        for run in changed_words(read, text) {
            gone[run.base.0..run.base.1].fill(true);
            let new: String = written[run.text.0..run.text.1].iter().collect();
            let here = put_in.entry(run.base.0).or_default();
            if !here.contains(&new) {
                here.push(new);
            }
        }
    }
    let mut joined = String::with_capacity(stands.len().max(wanted.len()));
    for at in 0..=letters.len() {
        joined.extend(put_in.remove(&at).unwrap_or_default());
        joined.extend(letters.get(at).filter(|_| !gone[at]));
    }
    joined
}

fn letters_apart(one: &str, other: &str) -> usize {
    let runs = changed_words(one, other).into_iter();
    let letters = runs.map(|run| run.base.1 - run.base.0 + run.text.1 - run.text.0);
    letters.sum()
}

/// The changes a document says, as they can be made one after another: what is dropped without being added again is
/// not worded too, and two wordings or additions of one entry — each saved where nobody knew of the other — meet as
/// one, keeping every machine's words over `base`.
fn put_together(base: &[Item], changes: &[Change]) -> Vec<Change> {
    let under = by_id(base);
    let mut dropped: Vec<&str> = Vec::new();
    let mut gone: BTreeSet<&str> = BTreeSet::new();
    let mut added: Vec<Item> = Vec::new();
    let mut added_at: BTreeMap<&str, usize> = BTreeMap::new();
    let mut worded: BTreeMap<&str, Cow<'_, str>> = BTreeMap::new();
    for change in changes {
        match change {
            Change::Drop(id) if gone.insert(id.as_str()) => dropped.push(id.as_str()),
            Change::Drop(_) => {}
            Change::Replace(id, words) => {
                put_words(&under, id, words, &mut added, &added_at, &mut worded);
            }
            Change::Add(item) => {
                put_added(&under, item, &mut added, &mut added_at, &mut worded);
            }
        }
    }
    let worded = worded
        .into_iter()
        .filter(|(id, _)| !gone.contains(id))
        .map(|(id, words)| Change::Replace(id.to_owned(), words.into_owned()));
    dropped
        .into_iter()
        .map(|id| Change::Drop(id.to_owned()))
        .chain(worded)
        .chain(added.into_iter().map(Change::Add))
        .collect()
}

fn put_words<'a>(
    under: &BTreeMap<&str, &Item>,
    id: &'a str,
    words: &'a str,
    added: &mut [Item],
    added_at: &BTreeMap<&str, usize>,
    worded: &mut BTreeMap<&'a str, Cow<'a, str>>,
) {
    let was = under.get(id).and_then(|item| item.words());
    if let Some(&at) = added_at.get(id) {
        join_item_words(was, &mut added[at], words);
        return;
    }
    match worded.get_mut(id) {
        Some(said) => *said = Cow::Owned(combine_words(was, said, words)),
        None => {
            worded.insert(id, Cow::Borrowed(words));
        }
    }
}

fn put_added<'a>(
    under: &BTreeMap<&str, &Item>,
    item: &'a Item,
    added: &mut Vec<Item>,
    added_at: &mut BTreeMap<&'a str, usize>,
    worded: &mut BTreeMap<&'a str, Cow<'a, str>>,
) {
    let id = item.id.as_str();
    let was_item = under.get(id).copied();
    let was = was_item.and_then(Item::words);
    if let Some(&at) = added_at.get(id) {
        merge_metadata(&mut added[at], item, was_item);
        if let Some(words) = item.words() {
            join_item_words(was, &mut added[at], words);
        }
        return;
    }
    let mut copied = item.clone();
    if let Some(said) = worded.remove(id)
        && let What::Words(words) = &mut copied.what
    {
        *words = combine_words(was, &said, words);
    }
    added_at.insert(id, added.len());
    added.push(copied);
}

fn join_item_words(was: Option<&str>, item: &mut Item, next: &str) {
    if let What::Words(said) = &mut item.what {
        *said = combine_words(was, said, next);
    }
}

fn merge_metadata(kept: &mut Item, other: &Item, was: Option<&Item>) {
    fn take<T: Clone + PartialEq>(kept: &mut T, other: &T, was: &T) {
        if kept == was && other != was {
            *kept = other.clone();
        }
    }
    let Some(was) = was else { return };
    take(&mut kept.parent, &other.parent, &was.parent);
    take(&mut kept.key, &other.key, &was.key);
    take(&mut kept.labels, &other.labels, &was.labels);
    take(&mut kept.fields, &other.fields, &was.fields);
}

fn combine_words(was: Option<&str>, stands: &str, next: &str) -> String {
    match was {
        Some(was) => joined_words(was, stands, next),
        None if stands == next => stands.to_owned(),
        None => format!("{stands}\n{next}"),
    }
}

/// The changes that make `base` into `wanted`. One that was said `before` and still holds stays said.
fn difference(base: &[Item], wanted: &[Item], before: &[Change]) -> Vec<Change> {
    let (under, now) = (by_id(base), by_id(wanted));
    let gone = base
        .iter()
        .filter(|item| !now.contains_key(item.id.as_str()));
    let mut changes: Vec<Change> = gone.map(|item| Change::Drop(item.id.clone())).collect();
    let mut said: BTreeMap<&str, Vec<&Change>> = BTreeMap::new();
    for change in before {
        said.entry(change.id()).or_default().push(change);
    }
    for item in wanted {
        let said = said
            .get(item.id.as_str())
            .map(Vec::as_slice)
            .unwrap_or_default();
        let added = Change::Add(item.clone());
        let Some(was) = under.get(item.id.as_str()) else {
            changes.push(added);
            continue;
        };
        let worded = item.words().zip(was.words());
        let what = item.what.clone();
        let only_worded = worded.is_some()
            && Item {
                what,
                ..(*was).clone()
            } == *item;
        if said.contains(&&added) || !(only_worded || **was == *item) {
            changes.extend([Change::Drop(item.id.clone()), added]);
        } else if let Some((words, before)) = worded {
            let change = Change::Replace(item.id.clone(), words.to_owned());
            if words != before || said.contains(&&change) {
                changes.push(change);
            }
        }
    }
    changes
}

/// `items` whose entries read `text`. An entry the change does not touch stays as it is; those it touches become the
/// first of them, for one text does not say where one ends and the next begins. Where there is no entry the text is one,
/// under an id that nothing else stands under.
fn retold(items: &[Item], text: &str) -> Vec<Item> {
    let was = rendered(items);
    let mut items = items.to_vec();
    if was == text && !items.is_empty() {
        return items;
    }
    let (from, to, new) = smallest_change(&was, text);
    // Where the words of each touched entry stand in the text they make, in letters.
    let mut touched: Vec<(usize, usize, usize)> = Vec::new();
    let mut start = 0;
    for (place, item) in items.iter().enumerate() {
        let Some(words) = item.words() else {
            continue;
        };
        let end = start + words.chars().count();
        if from <= end && start <= to {
            touched.push((place, start, end));
        }
        start = end + 1;
    }
    let (Some(&(first, start, _)), Some(&(_, _, end))) = (touched.first(), touched.last()) else {
        let mut id = LEGACY_ID.to_owned();
        while items.iter().any(|item| item.id == id) {
            id.push('+');
        }
        let new = Item::one_text(text.to_owned());
        items.push(Item { id, ..new });
        return items;
    };
    let letters: Vec<char> = was.chars().collect();
    let before = letters[start..from].iter().copied();
    let after = letters[to..end].iter().copied();
    items[first].what = What::Words(before.chain(new.chars()).chain(after).collect());
    for (place, ..) in touched[1..].iter().rev() {
        items.remove(*place);
    }
    items
}

/// `listed`, blocks given in their order, as items that stand in it. An entry that stood in its zone before keeps its
/// key, and a new one gets a key after the one before it, so that two saves which each add one do not both move all.
/// Where the old keys do not give the order any more, each has its place for a key.
fn in_listed_order(before: &[Item], listed: Vec<Item>) -> Vec<Item> {
    let was = by_id(before);
    let mut zones: BTreeMap<Option<String>, Vec<(usize, Item)>> = BTreeMap::new();
    for (place, item) in listed.into_iter().enumerate() {
        let siblings = zones.entry(item.parent.clone()).or_default();
        siblings.push((place, item));
    }
    let mut items = Vec::new();
    for (_, mut siblings) in zones {
        let mut last = String::new();
        for (place, item) in &mut siblings {
            let stood = was.get(item.id.as_str());
            if let Some(stood) = stood {
                item.labels = stood.labels.clone();
            }
            item.key = match stood.filter(|stood| stood.parent == item.parent) {
                Some(stood) => stood.key.clone(),
                None => format!("{last}!{place:08}"),
            };
            last = item.key.clone();
        }
        let in_order = siblings
            .is_sorted_by(|(_, one), (_, next)| (&one.key, &one.id) < (&next.key, &next.id));
        items.extend(siblings.into_iter().map(|(place, item)| Item {
            key: if in_order {
                item.key
            } else {
                format!("{place:08}")
            },
            ..item
        }));
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::definition::BlockKind;
    use proptest::collection::vec;
    use proptest::prelude::*;

    /// Few ids and few words, so that what is made apart meets.
    const IDS: &str = "[a-d]|instructions";
    const WORDS: &str = "([ab]{1,2}[ \n]){0,3}[ab]?";

    prop_compose! {
        fn an_item()(
            id in IDS,
            parent in proptest::option::of(IDS),
            key in "[a-c]",
            labels in vec("[xy]", 0..2),
            what in prop_oneof![
                Just(What::Zone),
                WORDS.prop_map(What::Words),
                Just(What::Live(BlockKind::Query)),
            ],
        ) -> Item {
            Item { id, parent, key, labels, what, fields: Fields::default() }
        }
    }

    /// Items under ids of their own, each in whatever it names for its zone.
    fn loose() -> impl Strategy<Value = Vec<Item>> {
        vec(an_item(), 0..6).prop_map(|items| {
            let own = items.into_iter().map(|item| (item.id.clone(), item));
            own.collect::<BTreeMap<_, _>>().into_values().collect()
        })
    }

    prop_compose! {
        fn a_content()(
            items in loose(),
            name in "[ab]",
            description in WORDS,
            models in vec("[mn]", 0..2),
            called in proptest::option::of("[pq]"),
        ) -> Content {
            let label = |name: String| EntryLabel { name, when: "then".into() };
            let labels = models.iter().filter_map(|_| called.clone().map(label)).collect();
            let fields = Definition { name, description, models, ..Definition::default() };
            let added = items.into_iter().map(Change::Add).collect();
            let items = planned(Vec::new(), fitting(&[], added)).expect("what fits stands");
            Content::made_of((fields, labels), items, Fields::default()).expect("it stands")
        }
    }

    fn a_loose_change() -> impl Strategy<Value = Change> {
        prop_oneof![
            (IDS, WORDS).prop_map(|(id, words)| Change::Replace(id, words)),
            IDS.prop_map(Change::Drop),
        ]
    }

    proptest! {
        /// What a document says of `wanted`, whatever it said before, reads as `wanted` over what it is made on.
        #[test]
        fn a_document_says_what_was_wanted_whatever_it_said_before(
            wanted in a_content(),
            under in a_content(),
            said in a_content(),
            then in a_content(),
        ) {
            let before = Sheet::default().saying(&said, &then);
            let sheet = before.saying(&wanted, &under);
            prop_assert_eq!(under.with(&sheet, Fit::Whole), Ok(wanted));
        }

        /// A base that is followed, or another machine, can leave changes that fit nothing any more. The definition is
        /// read all the same, so that it can be mended.
        #[test]
        fn changes_that_no_longer_fit_leave_a_definition_that_reads(
            base in a_content(),
            changes in vec(a_loose_change(), 0..6),
            added in loose(),
        ) {
            let added = added.into_iter().map(Change::Add);
            let changes = changes.into_iter().chain(added).collect();
            let sheet = Sheet { changes, ..Sheet::default() };
            prop_assert!(base.with(&sheet, Fit::Rest).is_ok());
        }

        /// One text is read back to the letter, and takes nothing from what is no text.
        #[test]
        fn a_save_of_one_text_reads_as_it_and_leaves_the_other_blocks(
            stands in a_content(),
            text in WORDS,
        ) {
            let instructions = text.clone();
            let fields = Definition { instructions, ..stands.fields.clone() };
            let saved = stands.retold(fields.into()).unwrap();
            prop_assert_eq!(&saved.fields.instructions, &text);
            let others = |of: &Content| {
                let others = of.items.iter().filter(|item| item.words().is_none());
                others.cloned().collect::<Vec<Item>>()
            };
            prop_assert_eq!(others(&saved), others(&stands));
        }

        /// A change made of one version is made of another as it was meant: where one of the two changed nothing the
        /// other is the answer, and there always is one.
        #[test]
        fn a_change_is_joined_to_whatever_stands_by_then(
            read in a_content(),
            wanted in a_content(),
            stands in a_content(),
        ) {
            let joined = |wanted: &Content, stands: &Content| {
                Content::joined(&read, wanted.clone(), stands)
            };
            prop_assert_eq!(joined(&wanted, &read), Ok(wanted.clone()));
            prop_assert_eq!(joined(&read, &stands), Ok(stands.clone()));
            prop_assert_eq!(joined(&wanted, &wanted), Ok(wanted.clone()));
            prop_assert!(joined(&wanted, &stands).is_ok());
        }

        /// Two changes of one text, each of another word, both stand in it, and all else of it is as it was.
        #[test]
        fn two_changes_of_one_text_both_stand_in_it(one in 0usize..5, by in 1usize..5) {
            let other = (one + by) % 5;
            let text = |changed: &[(usize, &str)]| {
                let word = |at: usize| {
                    let new = changed.iter().find(|(place, _)| *place == at);
                    new.map_or_else(|| format!("w{at}"), |(_, new)| (*new).to_owned())
                };
                (0..5).map(word).collect::<Vec<String>>().join(" ")
            };
            let (ours, theirs) = ((one, "here"), (other, "there"));
            let joined = joined_words(&text(&[]), &text(&[ours]), &text(&[theirs]));
            prop_assert_eq!(joined, text(&[ours, theirs]));
        }
    }
}
