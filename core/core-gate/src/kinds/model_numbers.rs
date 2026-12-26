//! The short numbers a model writes in place of a full id: `no1`, `tn1`, `sp1`. A number names one thing of this
//! vault, or one whole place of it, for good (row vault-ids-bind-a-number-once).
//!
//! Three tables of ordinary rows that travel:
//! - `gate.model_long`: a token, to what it names;
//! - `gate.model_short`: what is named, to its token;
//! - `gate.model_number`: a prefix, to the number it gave last.
//!
//! A pair stands while each of its two rows names the other. One row alone, or two rows of different pairs, is no
//! pair, in whatever order the rows came in. A hard erase takes both rows of the thing it erases, even if only
//! one has arrived. The high water stays: the number is never given again.
//!
//! A token is no power: what it resolves to is read under the reader's own scope, as a full id is. The planners
//! propose a batch and land nothing; `tick::model_ids` says when a machine gives a number, and in which commit.

use crate::Gate;
use core_base::fingerprint::canonical_bytes;
use core_base::{Id, register::Name};
use core_rows::readers::Readers;
use core_rows::scope::Place;
use core_rows::store::{
    Batch, Draft, Expected, KindDecl, OverLive, Row, RowIndex, RowKey, Shape, View, Want,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::fmt;
use std::num::NonZeroU64;

pub(super) const NUMBER: Name = Name::new("gate.model_number");
pub(super) const LONG: Name = Name::new("gate.model_long");
pub(super) const SHORT: Name = Name::new("gate.model_short");

/// The three tables.
pub(crate) fn tables() -> [Name; 3] {
    [NUMBER, LONG, SHORT]
}

/// The prefix of the places' numbers. It names nothing else.
const PLACE: &str = "sp";

/// One of the three kinds. A restore over a live vault takes none of these rows from the image: the live high water
/// and the live pairs stand, so no number given since the image was taken is given again.
pub(super) fn declaration(name: Name) -> KindDecl {
    let mut kind = KindDecl::new(name.clone(), name, Shape::Table);
    kind.over_live = OverLive::Live;
    kind
}

/// The rows of `gate.model_long` by what they name, in memory beside them. Where the row of `gate.model_short` is
/// gone, the half that is left is found by one read, however many numbers the vault gave.
pub const LONG_BY_NAMED: RowIndex = RowIndex {
    name: Name::new("gate.model_long_by_named"),
    table: LONG,
    keys: filed_under,
};

fn filed_under(row: &Row) -> BTreeSet<Vec<u8>> {
    let named: Option<Named> = body(row, &LONG);
    named.map(|named| named.key().key).into_iter().collect()
}

/// A token has one spelling: a prefix, then a number from 1 up in plain decimal.
struct Token<'a> {
    prefix: &'a str,
    number: NonZeroU64,
}

impl<'a> Token<'a> {
    fn read(word: &'a str) -> Option<Token<'a>> {
        let end = word.find(|c: char| !c.is_ascii_lowercase())?;
        let (prefix, number) = word.split_at(end);
        let number = number.parse().ok()?;
        let token = Token { prefix, number };
        (token.to_string() == word).then_some(token)
    }
}

impl fmt::Display for Token<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.prefix, self.number)
    }
}

/// True when tokens of `letters` name things: any run of `a-z` but [`PLACE`].
pub(crate) fn name_a_thing(letters: &str) -> bool {
    let run = !letters.is_empty() && letters.bytes().all(|b| b.is_ascii_lowercase());
    run && letters != PLACE
}

/// What a token names: a thing by its id, or a place by all four of its axes.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Named {
    Thing(Id),
    Place(Place),
}

impl Named {
    /// True when tokens of `prefix` name this sort: [`PLACE`] names places alone, any other run of `a-z` things alone.
    fn takes(&self, prefix: &str) -> bool {
        match self {
            Named::Thing(_) => name_a_thing(prefix),
            Named::Place(_) => prefix == PLACE,
        }
    }

    /// The key of its row in `gate.model_short`: the canonical bytes of the whole value, its sort first. So a thing and
    /// a place never share a key, and no key starts with a stored id: a row under an erased id's key is kept out of
    /// every other copy (`core_memory::admit_way_in`), which would leave half of the pair there.
    fn key(&self) -> RowKey {
        let whole = canonical_bytes(self).expect("a sort and its ids have canonical bytes");
        RowKey::new(SHORT, whole)
    }
}

/// What `row` holds, where it is a row of `kind` and reads.
fn body<T: Serialize + DeserializeOwned>(row: &Row, kind: &Name) -> Option<T> {
    if row.kind != *kind {
        return None;
    }
    row.read_in_form().ok()
}

/// What `word` names by its own row; the other half is not asked.
fn long(view: &dyn View, word: &str) -> Option<Named> {
    let token = Token::read(word)?;
    let named: Named = body(&view.get(&RowKey::new(LONG, word))?, &LONG)?;
    named.takes(token.prefix).then_some(named)
}

/// The token of `named` by its own row; the other half is not asked.
fn short(view: &dyn View, named: &Named) -> Option<String> {
    body(&view.get(&named.key())?, &SHORT)
}

/// The token of `named`, where the pair stands.
fn token_of(view: &dyn View, named: Named) -> Option<String> {
    short(view, &named).filter(|word| long(view, word) == Some(named))
}

/// What `word` names, where the pair stands.
fn named_by(view: &dyn View, word: &str) -> Option<Named> {
    long(view, word).filter(|named| short(view, named).as_deref() == Some(word))
}

/// All the tokens that name this thing or place, even if its own row is missing or disagrees.
fn long_keys(view: &dyn View, named: Named, short: &RowKey) -> impl Iterator<Item = RowKey> {
    view.indexed(&LONG_BY_NAMED, &short.key)
        .unwrap_or_else(|| view.scan(&LONG, b""))
        .into_iter()
        .filter(move |(_, row)| body(row, &LONG) == Some(named))
        .map(|(word, _)| RowKey::new(LONG, word))
}

/// True when a row of either table is about `named`: where no pair stands, half of one is left.
fn is_named(view: &dyn View, named: Named) -> bool {
    let key = named.key();
    view.get(&key).is_some() || long_keys(view, named, &key).next().is_some()
}

/// Drop each half independently. A token in a mismatched short row may belong to another thing.
pub(crate) fn erased_with(gate: &Gate, view: &dyn View, erased: &[RowKey]) -> Batch {
    let mut gone = BTreeSet::new();
    for key in erased {
        // After a delete the mark keeps the kind. Even without it, Memory's shared tables
        // and conversation rows give the object's own id by their layout.
        let kind = view
            .get(key)
            .map(|row| row.kind)
            .or_else(|| core_memory::mark_of(view, key)?.kept_kind().cloned())
            .unwrap_or_else(|| key.table.clone());
        let Some((_, id)) = Gate::model_subject(&gate.tables, &kind, key) else {
            continue;
        };
        let named = Named::Thing(id);
        let short = named.key();
        gone.extend(long_keys(view, named, &short));
        if view.get(&short).is_some() {
            gone.insert(short);
        }
    }
    gone.into_iter().fold(Batch::new(), Batch::delete)
}

/// True when a token of `prefix` has a row. Its number starts with a digit, and `:` comes right after `9`.
fn has_tokens(view: &dyn View, prefix: &str) -> bool {
    let (from, to) = (format!("{prefix}0"), format!("{prefix}:"));
    let first = view.scan_range(&LONG, from.as_bytes(), Some(to.as_bytes()), 1);
    !first.is_empty()
}

/// The batch that gives `named` the next number of `prefix`, each row expected as `view` holds it: the pair, at
/// `place`, and the high water, at the vault's own place, where it stays when the rows of a place go. Empty where
/// `named` has its token.
///
/// `None`, and nothing may be written: `prefix` names another sort; `named` has a token of another prefix, or half of
/// a pair; the next token has a row already; the high water is missing beside its tokens (they came in first), does
/// not read, or is the last number there is.
fn plan(view: &dyn View, prefix: &str, named: Named, place: Place) -> Option<Batch> {
    if !named.takes(prefix) {
        return None;
    }
    if let Some(word) = token_of(view, named) {
        return (Token::read(&word)?.prefix == prefix).then(Batch::new);
    }
    let high = RowKey::new(NUMBER, prefix);
    let (number, held) = match view.get(&high) {
        None if has_tokens(view, prefix) => return None,
        None => (NonZeroU64::MIN, Expected::Absent),
        Some(row) => {
            let last: NonZeroU64 = body(&row, &NUMBER)?;
            (last.checked_add(1)?, Expected::Version(row.version()))
        }
    };
    let word = Token { prefix, number }.to_string();
    let (long, short) = (RowKey::new(LONG, word.as_str()), named.key());
    if view.get(&long).is_some() || is_named(view, named) {
        return None;
    }
    let batch = Batch::new()
        .expect(high.clone(), held)
        .expect(long.clone(), Expected::Absent)
        .expect(short.clone(), Expected::Absent)
        .put(Draft::in_form(high, NUMBER, crate::open::vault_place(), &number).ok()?)
        .put(Draft::in_form(long, LONG, place, &named).ok()?)
        .put(Draft::in_form(short, SHORT, place, &word).ok()?);
    Some(batch)
}

/// `batch`, of one of the planners, with its pair read by `readers` alone, as the row of the thing it names is. The
/// high water names nothing and stays open.
pub(crate) fn read_by(mut batch: Batch, readers: Option<Readers>) -> Batch {
    for want in &mut batch.wants {
        if let Want::Put(draft) = want
            && draft.kind != NUMBER
        {
            draft.readers = readers.clone();
        }
    }
    batch
}

/// The rows one planned batch put together with `row`, itself among them, as far as the row says: a half of a pair
/// says all three, and a high water its token's row beside itself. `None` where the row at `key` is none of the
/// planners' rows.
pub(crate) fn written_with(key: &RowKey, row: &Row) -> Option<Vec<RowKey>> {
    let pair = |word: &str, short: RowKey| {
        let high = RowKey::new(NUMBER, Token::read(word)?.prefix);
        Some(vec![high, RowKey::new(LONG, word), short])
    };
    let own = || std::str::from_utf8(&key.key).ok();
    if key.table == LONG {
        let named: Named = body(row, &LONG)?;
        let word = own().filter(|word| Token::read(word).is_some_and(|t| named.takes(t.prefix)))?;
        return pair(word, named.key());
    }
    if key.table == SHORT {
        return pair(&body::<String>(row, &SHORT)?, key.clone());
    }
    let (prefix, number) = (own()?, body(row, &NUMBER)?);
    let word = Token { prefix, number }.to_string();
    Token::read(&word)?;
    Some(vec![key.clone(), RowKey::new(LONG, word)])
}

/// The high water a token was given from, where `key` is that of a row of `gate.model_long`. It names the prefix alone,
/// so whoever is shown the token knows of it.
pub(crate) fn high_water_of(key: &RowKey) -> Option<RowKey> {
    let word = std::str::from_utf8(&key.key).ok()?;
    let token = Token::read(word).filter(|_| key.table == LONG)?;
    Some(RowKey::new(NUMBER, token.prefix))
}

/// True where `row` stands over `held`, both of one key and each written by a machine whose turn it was: the higher
/// high water, and of two equal ones, as of two pairs, the one that was given first. So a number that was given twice,
/// by a store that was put back in between, names on every copy what it named first.
pub(crate) fn outranks(row: &Row, held: &Row) -> bool {
    let first = |row: &Row| Reverse((row.stamp.when, row.stamp.basis));
    let rank = |row: &Row| (body::<NonZeroU64>(row, &NUMBER), first(row));
    rank(row) > rank(held)
}

/// The numbers of one vault, read from the view handed in and from nothing else.
impl Gate {
    /// The batch that gives the thing `id` the next number of `prefix` (`no`, `tn`), its rows at `place`, the thing's
    /// own. Empty where it has its number; `None` where the rows in `v` allow none. It expects the high water, which
    /// every other write shares: so it is the Gate's own, planned on the very rows its commit lands on, and never a part
    /// of a body's batch, which was made on older ones.
    pub fn number_subject(v: &dyn View, prefix: &str, id: Id, place: Place) -> Option<Batch> {
        plan(v, prefix, Named::Thing(id), place)
    }

    /// The token of the thing `id`, where it has one.
    pub fn model_id(v: &dyn View, id: Id) -> Option<String> {
        token_of(v, Named::Thing(id))
    }

    /// The thing `word` names. It gives no right to read that thing.
    pub fn resolve_model_id(v: &dyn View, word: &str) -> Option<Id> {
        match named_by(v, word)? {
            Named::Thing(id) => Some(id),
            Named::Place(_) => None,
        }
    }

    /// [`Gate::number_subject`] for a whole place, all four axes as they are, under the prefix `sp`.
    pub fn number_place(v: &dyn View, place: Place) -> Option<Batch> {
        plan(v, PLACE, Named::Place(place), place)
    }

    /// The token of exactly this place, where it has one.
    pub fn model_place(v: &dyn View, place: Place) -> Option<String> {
        token_of(v, Named::Place(place))
    }

    /// The place `word` names. It gives no right to anything at that place.
    pub fn resolve_model_place(v: &dyn View, word: &str) -> Option<Place> {
        match named_by(v, word)? {
            Named::Place(place) => Some(place),
            Named::Thing(_) => None,
        }
    }
}
