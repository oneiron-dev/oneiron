//! Short references in a model's calls and answers ([`super::Forms::with_model_ids`],
//! [`super::Forms::with_model_places`]): where a verb's form holds an [`Id`] or a [`Place`], a model
//! may write the reference it was shown (`m3`, `sp2`), and the answer made for a model
//! ([`super::Forms::model_output`]) shows it that reference again.
//!
//! What holds an id is asked of the form's type, never guessed from a field's name or a text: a call
//! is read and an answer written through a walk of the type's own serde code ([`Reader`],
//! [`Writer`]), and a value is an id when `Id`'s own reader or writer is what calls ([`Lines`]). So
//! an id in a list, an option, a variant, a newtype or the key of a map is found, while a caption
//! that spells a reference, a public key of the same 33 bytes and a struct that only looks like a
//! place are left alone.
//!
//! For a call the walk only WRITES OUT the references in its JSON; the bytes are then made by the
//! ordinary reading, which alone says what the form takes. A whole id is never looked up, and a text
//! the lookups do not know stays as it was written and is refused there. Every host's forms carry
//! their own lookups ([`ModelIds`]); nothing here is the process's.

use core_base::Id;
use core_rows::scope::Place;
use serde::de::value::{
    BorrowedStrDeserializer, MapAccessDeserializer, MapDeserializer, SeqDeserializer,
};
use serde::de::{
    self, Deserialize, DeserializeOwned, Deserializer, Expected, IntoDeserializer, Unexpected,
    Visitor,
};
use serde::ser::{self, Serialize, Serializer};
use serde_json::{Map, Value};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::panic::Location;
use std::sync::{Arc, OnceLock};

/// What a reference stands for.
type Long<T> = Arc<dyn Fn(&str) -> Option<T> + Send + Sync>;
/// The reference of a thing, when it has one.
type Short<T> = Arc<dyn Fn(T) -> Option<String> + Send + Sync>;

/// The lookups of one host's forms, both ways, for its ids and for its places.
#[derive(Clone, Default)]
pub(super) struct ModelIds {
    pub(super) ids: Option<(Long<Id>, Short<Id>)>,
    pub(super) places: Option<(Long<Place>, Short<Place>)>,
}

impl ModelIds {
    pub(super) fn is_empty(&self) -> bool {
        self.ids.is_none() && self.places.is_none()
    }

    /// The id that `text` names where an id stands. A whole id is itself, and `spN` names a place.
    fn long_id(&self, text: &str) -> Option<Id> {
        let (long, _) = self.ids.as_ref()?;
        if text.is_empty() || whole_id(text).is_some() || is_space(text) {
            return None;
        }
        long(text)
    }

    /// The place that `text` names where a place stands: `spN`, and nothing else.
    fn long_place(&self, text: &str) -> Option<Place> {
        let (long, _) = self.places.as_ref()?;
        if is_space(text) { long(text) } else { None }
    }

    fn short_id(&self, id: Id) -> Option<String> {
        (self.ids.as_ref()?.1)(id)
    }

    fn short_place(&self, place: Place) -> Option<String> {
        (self.places.as_ref()?.1)(place).filter(|short| is_space(short))
    }

    /// `typed` as its JSON, each id and place that has a reference written as that reference.
    pub(super) fn write<T: Serialize>(&self, typed: &T) -> Result<Value, serde_json::Error> {
        typed.serialize(Writer(&Walk::over(self, Some(lines()))))
    }

    /// Writes out, in the JSON of a call, every reference that stands where `T` holds an id or a
    /// place. `Ok(Some(_))`: the reading stopped at a reference nobody knows. `Err`: why the call
    /// cannot be written out ([`READ_AGAIN`]).
    pub(super) fn write_out<T: Serialize + DeserializeOwned>(
        &self,
        call: &mut Value,
    ) -> Result<Option<Unknown>, String> {
        if self.is_empty() {
            return Ok(None);
        }
        let found = self.read::<T>(call);
        if found.buried.is_empty() {
            let unknown = found.unknown_in(call);
            put(call, &found.open);
            return Ok(unknown);
        }
        put(call, &found.open);
        self.dig(call, found)
    }

    /// One reading of `call` as a `T`, with the references it came upon.
    fn read<T: DeserializeOwned>(&self, call: &Value) -> Found<T> {
        let walk = Walk::over(self, Some(lines()));
        let (typed, refused) = refusals(|| T::deserialize(walk.value(call)).ok());
        let mut found = Found {
            typed,
            open: walk.written_out.into_inner(),
            buried: WrittenOut::new(),
            unknown: None,
        };
        for refusal in refused {
            let text = &refusal.text;
            let (long, named) = if refusal.of_place {
                let long = self.long_place(text).and_then(whole_place);
                (long, reference(text).is_some_and(is_space))
            } else if Some(refusal.line) == lines().id_refused {
                let long = self.long_id(text).map(|id| id.to_hex().into());
                (long, reference(text).is_some())
            } else {
                continue;
            };
            if let Some(long) = long {
                found.buried.insert(refusal.spot, long);
            } else if named {
                found.unknown = Some((refusal.spot, refusal.text));
            }
        }
        found
    }

    /// Goes on with a call whose form refused a known reference in a part it reads by a reader of
    /// its own (an untagged enum keeps its JSON aside; a version's pin is read from a text): the
    /// reference is written out where it was refused and the call read again, until none is refused.
    /// What the form takes as words instead, once written out, goes back to what the call said.
    fn dig<T: Serialize + DeserializeOwned>(
        &self,
        call: &mut Value,
        mut found: Found<T>,
    ) -> Result<Option<Unknown>, String> {
        let as_written = call.clone();
        let read_as_written = found.typed.is_some();
        let mut wholes = BTreeSet::new();
        let mut readings = READ_AGAIN / values_in(call);
        while !found.buried.is_empty() {
            if readings == 0 {
                return Err(TOO_MANY.to_owned());
            }
            readings -= 1;
            wholes.extend(
                found
                    .buried
                    .values()
                    .filter_map(Value::as_str)
                    .map(str::to_owned),
            );
            if put(call, &found.buried) == 0 {
                break;
            }
            found = self.read::<T>(call);
            put(call, &found.open);
        }
        let taken = match &found.typed {
            Some(typed) => !took_as_words(typed, &wholes, &as_written),
            None => !read_as_written,
        };
        if !taken {
            *call = as_written;
            return Ok(None);
        }
        Ok(found.unknown_in(call))
    }
}

/// How many values the readings again of one call may pass over in all. A reference in a part that a
/// form reads by itself stops the reading, so each of them costs one reading more: a thousand in a
/// call of a thousand values, and a handful in one as large as the door takes.
const READ_AGAIN: usize = 1 << 20;

const TOO_MANY: &str = "more short references than one call of this size may hold in a part that \
    the form reads by itself: write the ids there in full";

/// The id `text` is the whole text of.
fn whole_id(text: &str) -> Option<Id> {
    Id::from_stored(&core_base::hex::decode::<33>(text)?)
}

/// `place` as the object every form reads.
fn whole_place(place: Place) -> Option<Value> {
    serde_json::to_value(place).ok()
}

/// Whether `text` is written as the reference of a place: `sp` and a number.
fn is_space(text: &str) -> bool {
    text.strip_prefix("sp")
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

/// The reference in `text`, when it is written as one: one to four small letters and a number, alone
/// or with the name of another vault (`laptop:m3`, `m3@laptop`). Only such a text is named in a
/// refusal; any other that stands in an id's place may be a secret, and is never repeated.
fn reference(text: &str) -> Option<&str> {
    let bare = |part: &str| {
        let number = part.trim_start_matches(|c: char| c.is_ascii_lowercase());
        (1..=4).contains(&(part.len() - number.len()))
            && (1..=9).contains(&number.len())
            && number.bytes().all(|b| b.is_ascii_digit())
    };
    let vault = |part: &str| {
        (1..=32).contains(&part.len())
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    if bare(text) {
        return Some(text);
    }
    let (before, after) = text.split_once([':', '/', '#', '@'])?;
    if vault(before) && bare(after) {
        Some(after)
    } else if text[before.len()..].starts_with('@') && bare(before) && vault(after) {
        Some(before)
    } else {
        None
    }
}

/// A reference that stands where the form holds an id or a place, and that this host does not know.
pub(super) struct Unknown {
    /// The path of fields to it; empty: the form itself.
    at: String,
    text: String,
}

impl Unknown {
    /// Whether serde's `sentence` is about this reference: it quotes it, or it is the sentence of an
    /// untagged enum, which does not say why none of its variants took the value.
    pub(super) fn explains(&self, sentence: &str) -> bool {
        let quoted = format!("string {:?}, expected ", self.text);
        ["invalid value: ", "invalid type: "]
            .iter()
            .filter_map(|head| sentence.strip_prefix(head))
            .any(|rest| rest.starts_with(&quoted))
            || sentence.starts_with("data did not match any variant of untagged enum ")
    }
}

impl std::fmt::Display for Unknown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if !self.at.is_empty() {
            write!(f, "the field {}: ", self.at)?;
        }
        write!(f, "unknown reference `{}`", self.text)
    }
}

/// Where a text of the call lies in memory while the call is read: what tells one `m3` in it from
/// another. No empty text has a spot of its own; none is ever looked up.
type Spot = (usize, usize);

fn spot(text: &str) -> Spot {
    (text.as_ptr().addr(), text.len())
}

/// What stands, written out, for the reference at each spot.
type WrittenOut = BTreeMap<Spot, Value>;

/// Puts what is written out in the place of each reference, and says how many it put. A key whose
/// whole form the same object already has stays as it is: the ordinary reading refuses it, where
/// one of the two entries would else be lost.
fn put(call: &mut Value, written_out: &WrittenOut) -> usize {
    match call {
        Value::String(text) => match written_out.get(&spot(text)) {
            Some(long) => {
                *call = long.clone();
                1
            }
            None => 0,
        },
        Value::Array(items) => items.iter_mut().map(|item| put(item, written_out)).sum(),
        Value::Object(fields) => {
            let within: usize = fields
                .values_mut()
                .map(|field| put(field, written_out))
                .sum();
            within + put_keys(fields, written_out)
        }
        _ => 0,
    }
}

fn put_keys(fields: &mut Map<String, Value>, written_out: &WrittenOut) -> usize {
    if !fields
        .keys()
        .any(|key| written_out.contains_key(&spot(key)))
    {
        return 0;
    }
    let mut taken: BTreeSet<String> = fields.keys().cloned().collect();
    let mut placed = 0;
    *fields = std::mem::take(fields)
        .into_iter()
        .map(|(key, field)| match written_out.get(&spot(&key)) {
            Some(Value::String(long)) if taken.insert(long.clone()) => {
                placed += 1;
                (long.clone(), field)
            }
            _ => (key, field),
        })
        .collect();
    placed
}

/// The path of fields to the text at `spot` in `call`, as the door's sentences write it; a key
/// stands at the object it is a key of.
fn path_to(call: &Value, wanted: Spot, path: &str) -> Option<String> {
    match call {
        Value::String(text) => (spot(text) == wanted).then(|| path.to_owned()),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .find_map(|(at, item)| path_to(item, wanted, &format!("{path}[{at}]"))),
        Value::Object(fields) => fields.iter().find_map(|(name, field)| {
            if spot(name) == wanted {
                return Some(path.to_owned());
            }
            if path.is_empty() {
                path_to(field, wanted, name)
            } else {
                path_to(field, wanted, &format!("{path}.{name}"))
            }
        }),
        _ => None,
    }
}

/// How many values `value` holds, itself among them.
fn values_in(value: &Value) -> usize {
    1 + match value {
        Value::Array(items) => items.iter().map(values_in).sum(),
        Value::Object(fields) => fields.values().map(values_in).sum(),
        _ => 0,
    }
}

/// How many texts of `value`, keys among them, are one of `texts`.
fn times(value: &Value, texts: &BTreeSet<String>) -> usize {
    match value {
        Value::String(text) => usize::from(texts.contains(text)),
        Value::Array(items) => items.iter().map(|item| times(item, texts)).sum(),
        Value::Object(fields) => fields
            .iter()
            .map(|(key, field)| usize::from(texts.contains(key)) + times(field, texts))
            .sum(),
        _ => 0,
    }
}

/// Whether the form took an id that was written out as words, not as an id: one of `wholes` is then
/// a text of the form that `Id`'s own writer did not write, and the call itself did not hold it.
fn took_as_words<T: Serialize>(typed: &T, wholes: &BTreeSet<String>, as_written: &Value) -> bool {
    let marked = ModelIds {
        ids: Some((
            Arc::new(|_: &str| None),
            Arc::new(|id: Id| Some(format!("id {}", id.to_hex()))),
        )),
        places: None,
    };
    marked
        .write(typed)
        .is_ok_and(|words| times(&words, wholes) > times(as_written, wholes))
}

/// What one reading of a call found.
struct Found<T> {
    /// The form, when the call was read to its end.
    typed: Option<T>,
    /// The references the reading wrote out as it came to them.
    open: WrittenOut,
    /// The known references a reader of the form's own refused.
    buried: WrittenOut,
    /// The last refused reference that nobody knows.
    unknown: Option<(Spot, String)>,
}

impl<T> Found<T> {
    /// The unknown reference the reading stopped at, if it did stop.
    fn unknown_in(&self, call: &Value) -> Option<Unknown> {
        let (spot, text) = self.unknown.as_ref().filter(|_| self.typed.is_none())?;
        let at = path_to(call, *spot, "")?;
        Some(Unknown {
            at,
            text: text.clone(),
        })
    }
}

/// A line of the source that calls.
type Line = &'static Location<'static>;

/// The lines at which `Id` and `Place` ask for their own value, refuse a text and write themselves.
/// Whatever type wraps them, and whatever the field is called, it is these lines that call.
struct Lines {
    id_read: Option<Line>,
    id_refused: Option<Line>,
    id_written: Option<Line>,
    place_read: Option<Line>,
    place_written: Option<Line>,
}

/// The [`Lines`], learnt once by watching each read and written.
fn lines() -> &'static Lines {
    static LINES: OnceLock<Lines> = OnceLock::new();
    LINES.get_or_init(|| {
        let nobody = ModelIds::default();
        let no_id = Value::from("none");
        let (id, place) = (Walk::over(&nobody, None), Walk::over(&nobody, None));
        let (_, refused) = refusals(|| Id::deserialize(id.value(&no_id)).is_ok());
        let _ = Place::deserialize(place.value(&no_id));
        let (to_id, to_place) = (Walk::over(&nobody, None), Walk::over(&nobody, None));
        if let Some(any) = Id::from_stored(&[1; 33]) {
            let _ = any.serialize(Writer(&to_id));
            let _ = Place::whole_world(any).serialize(Writer(&to_place));
        }
        Lines {
            id_read: id.first.get(),
            id_refused: refused.first().map(|refusal| refusal.line),
            id_written: to_id.first.get(),
            place_read: place.first.get(),
            place_written: to_place.first.get(),
        }
    })
}

/// What one reading or writing of a form goes by.
struct Walk<'m> {
    model: &'m ModelIds,
    /// `None` while the lines are being learnt.
    lines: Option<&'static Lines>,
    /// The first line that asked for a value or wrote one: what the lines are learnt from.
    first: Cell<Option<Line>>,
    written_out: RefCell<WrittenOut>,
}

impl<'m> Walk<'m> {
    fn over(model: &'m ModelIds, lines: Option<&'static Lines>) -> Walk<'m> {
        Walk {
            model,
            lines,
            first: Cell::new(None),
            written_out: RefCell::default(),
        }
    }

    /// Whether `line` is the one that `which` names.
    fn is(&self, line: Line, which: fn(&Lines) -> Option<Line>) -> bool {
        self.first.set(self.first.get().or(Some(line)));
        self.lines.is_some_and(|lines| which(lines) == Some(line))
    }

    /// Notes what the reference `text` of the call stands for.
    fn write_out(&self, text: &str, whole: Value) {
        self.written_out.borrow_mut().insert(spot(text), whole);
    }

    fn value<'de>(&self, value: &'de Value) -> Reader<'_, 'de> {
        Reader {
            walk: self,
            node: Node::Value(value),
        }
    }
}

/// A text refused while a form was read.
struct Refusal {
    line: Line,
    /// Whether `Place` refused it (a derived struct refuses a text on a line of serde's own, so it
    /// is told by what it says it expects).
    of_place: bool,
    spot: Spot,
    text: String,
}

thread_local! {
    /// The texts refused in the reading under way on this thread. An untagged enum drops the errors
    /// of its variants, so they are noted as they are made.
    static REFUSED: RefCell<Vec<Refusal>> = const { RefCell::new(Vec::new()) };
}

/// `read`, and the texts refused in it.
fn refusals<T>(read: impl FnOnce() -> T) -> (T, Vec<Refusal>) {
    let around = REFUSED.take();
    let read = read();
    (read, REFUSED.replace(around))
}

/// Why a reading of the walk stopped. It says nothing: the ordinary reading gives the reason.
#[derive(Debug)]
struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the call is not the form")
    }
}

impl std::error::Error for Stopped {}

impl de::Error for Stopped {
    fn custom<T: std::fmt::Display>(_: T) -> Stopped {
        Stopped
    }

    #[track_caller]
    fn invalid_value(found: Unexpected<'_>, _: &dyn Expected) -> Stopped {
        match found {
            Unexpected::Str(text) => note(text, Location::caller(), false),
            _ => Stopped,
        }
    }

    #[track_caller]
    fn invalid_type(found: Unexpected<'_>, expected: &dyn Expected) -> Stopped {
        match found {
            Unexpected::Str(text) if expected.to_string() == "struct Place" => {
                note(text, Location::caller(), true)
            }
            _ => Stopped,
        }
    }
}

/// Notes that `text` was refused at `line`, by a `Place` or not.
fn note(text: &str, line: Line, of_place: bool) -> Stopped {
    let refusal = Refusal {
        line,
        of_place,
        spot: spot(text),
        text: text.to_owned(),
    };
    REFUSED.with_borrow_mut(|refused| refused.push(refusal));
    Stopped
}

/// One value of a call's JSON, or one key of an object in it.
#[derive(Clone, Copy)]
enum Node<'de> {
    Key(&'de str),
    Value(&'de Value),
}

/// Gives a form its JSON as serde_json does, and in the place of a reference what it stands for.
#[derive(Clone, Copy)]
struct Reader<'w, 'de> {
    walk: &'w Walk<'w>,
    node: Node<'de>,
}

impl<'w, 'de> Reader<'w, 'de> {
    fn on(self, node: Node<'de>) -> Reader<'w, 'de> {
        Reader { node, ..self }
    }

    fn text(self) -> Option<&'de str> {
        match self.node {
            Node::Key(text) => Some(text),
            Node::Value(value) => value.as_str(),
        }
    }

    /// The entries of an object, key and value.
    fn entries(
        self,
        fields: &'de Map<String, Value>,
    ) -> MapDeserializer<'de, impl Iterator<Item = (Self, Self)>, Stopped> {
        MapDeserializer::new(fields.iter().map(move |(key, value)| {
            let key = self.on(Node::Key(key));
            (key, self.on(Node::Value(value)))
        }))
    }

    /// The value as it stands.
    fn as_it_is<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Stopped> {
        let value = match self.node {
            Node::Key(text) => return visitor.visit_borrowed_str(text),
            Node::Value(value) => value,
        };
        match value {
            Value::String(text) => visitor.visit_borrowed_str(text),
            Value::Array(items) => {
                let items = items.iter().map(|item| self.on(Node::Value(item)));
                let mut list = SeqDeserializer::new(items);
                let read = visitor.visit_seq(&mut list)?;
                list.end().map(|()| read)
            }
            Value::Object(fields) => {
                let mut entries = self.entries(fields);
                let read = visitor.visit_map(&mut entries)?;
                entries.end().map(|()| read)
            }
            scalar => scalar.deserialize_any(visitor).map_err(de::Error::custom),
        }
    }
}

impl<'de> IntoDeserializer<'de, Stopped> for Reader<'_, 'de> {
    type Deserializer = Self;

    fn into_deserializer(self) -> Self {
        self
    }
}

/// A number or a truth value: as it stands, or read from the text a key writes it as.
macro_rules! read_scalars {
    ($($read:ident)*) => {$(
        fn $read<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Stopped> {
            match self.node {
                Node::Key(text) => (&mut serde_json::Deserializer::from_str(text))
                    .$read(visitor)
                    .map_err(de::Error::custom),
                Node::Value(_) => self.as_it_is(visitor),
            }
        }
    )*};
}

impl<'de> Deserializer<'de> for Reader<'_, 'de> {
    type Error = Stopped;

    #[track_caller]
    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Stopped> {
        if self.walk.is(Location::caller(), |lines| lines.id_read)
            && let Some(text) = self.text()
            && let Some(id) = self.walk.model.long_id(text)
        {
            let whole = id.to_hex();
            self.walk.write_out(text, whole.clone().into());
            return visitor.visit_str(&whole);
        }
        self.as_it_is(visitor)
    }

    #[track_caller]
    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        _: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Stopped> {
        let of_place = self.walk.is(Location::caller(), |lines| lines.place_read);
        let Some(text) = self.text() else {
            return self.as_it_is(visitor);
        };
        // No struct is read from a text, but a place from its reference: a struct that only looks
        // like one is refused here as serde_json refuses it, and nothing is noted for it.
        let long = self.walk.model.long_place(text).filter(|_| of_place);
        let Some(whole) = long.and_then(whole_place) else {
            return Err(note(text, Location::caller(), of_place));
        };
        self.walk.write_out(text, whole.clone());
        whole.deserialize_map(visitor).map_err(de::Error::custom)
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Stopped> {
        match self.node {
            Node::Value(Value::Null) => visitor.visit_none(),
            _ => visitor.visit_some(self),
        }
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, Stopped> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _: &'static str,
        _: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Stopped> {
        match self.node {
            Node::Value(Value::Object(fields)) if fields.len() == 1 => {
                visitor.visit_enum(MapAccessDeserializer::new(self.entries(fields)))
            }
            _ => match self.text() {
                Some(variant) => visitor.visit_enum(BorrowedStrDeserializer::new(variant)),
                None => Err(Stopped),
            },
        }
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Stopped> {
        visitor.visit_unit()
    }

    read_scalars! {
        deserialize_bool
        deserialize_i8 deserialize_i16 deserialize_i32 deserialize_i64 deserialize_i128
        deserialize_u8 deserialize_u16 deserialize_u32 deserialize_u64 deserialize_u128
        deserialize_f32 deserialize_f64
    }

    // These call from here, never from a line of `Id`'s or `Place`'s: the value stays as it is.
    serde::forward_to_deserialize_any! {
        char str string bytes byte_buf unit unit_struct seq tuple tuple_struct map identifier
    }
}

type Written = Result<Value, serde_json::Error>;

/// Writes a form as its JSON as serde_json does, and in the place of an id or a whole place its
/// reference.
#[derive(Clone, Copy)]
struct Writer<'w>(&'w Walk<'w>);

macro_rules! write_scalars {
    ($($write:ident($kind:ty))*) => {$(
        fn $write(self, value: $kind) -> Written {
            serde_json::value::Serializer.$write(value)
        }
    )*};
}

impl<'w> Serializer for Writer<'w> {
    type Ok = Value;
    type Error = serde_json::Error;
    type SerializeSeq = List<'w>;
    type SerializeTuple = List<'w>;
    type SerializeTupleStruct = List<'w>;
    type SerializeTupleVariant = List<'w>;
    type SerializeMap = Entries<'w>;
    type SerializeStruct = Fields<'w>;
    type SerializeStructVariant = Fields<'w>;

    write_scalars! {
        serialize_bool(bool)
        serialize_i8(i8) serialize_i16(i16) serialize_i32(i32) serialize_i64(i64)
        serialize_i128(i128)
        serialize_u8(u8) serialize_u16(u16) serialize_u32(u32) serialize_u64(u64)
        serialize_u128(u128)
        serialize_f32(f32) serialize_f64(f64)
        serialize_char(char) serialize_bytes(&[u8]) serialize_unit_struct(&'static str)
    }

    #[track_caller]
    fn serialize_str(self, text: &str) -> Written {
        if self.0.is(Location::caller(), |lines| lines.id_written)
            && let Some(short) = whole_id(text).and_then(|id| self.0.model.short_id(id))
        {
            return Ok(short.into());
        }
        Ok(text.into())
    }

    fn serialize_unit(self) -> Written {
        Ok(Value::Null)
    }

    fn serialize_none(self) -> Written {
        Ok(Value::Null)
    }

    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Written {
        value.serialize(self)
    }

    fn serialize_unit_variant(self, _: &'static str, _: u32, variant: &'static str) -> Written {
        Ok(variant.into())
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        value: &T,
    ) -> Written {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        value: &T,
    ) -> Written {
        Ok(under(Some(variant), value.serialize(self)?))
    }

    fn serialize_seq(self, len: Option<usize>) -> Result<List<'w>, serde_json::Error> {
        Ok(List::new(self, None, len.unwrap_or(0)))
    }

    fn serialize_tuple(self, len: usize) -> Result<List<'w>, serde_json::Error> {
        Ok(List::new(self, None, len))
    }

    fn serialize_tuple_struct(
        self,
        _: &'static str,
        len: usize,
    ) -> Result<List<'w>, serde_json::Error> {
        Ok(List::new(self, None, len))
    }

    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<List<'w>, serde_json::Error> {
        Ok(List::new(self, Some(variant), len))
    }

    fn serialize_map(self, len: Option<usize>) -> Result<Entries<'w>, serde_json::Error> {
        Ok(Entries {
            to: self,
            key: None,
            entries: Vec::with_capacity(len.unwrap_or(0)),
        })
    }

    #[track_caller]
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Fields<'w>, serde_json::Error> {
        let is_place = self.0.is(Location::caller(), |lines| lines.place_written);
        Ok(Fields {
            whole_place: (is_place && self.0.model.places.is_some()).then(Map::new),
            ..Fields::new(self, None)
        })
    }

    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<Fields<'w>, serde_json::Error> {
        Ok(Fields::new(self, Some(variant)))
    }
}

/// `value` as the content of `variant`; `None`: as itself.
fn under(variant: Option<&'static str>, value: Value) -> Value {
    match variant {
        None => value,
        Some(variant) => Value::Object(Map::from_iter([(variant.to_owned(), value)])),
    }
}

struct List<'w> {
    to: Writer<'w>,
    variant: Option<&'static str>,
    items: Vec<Value>,
}

impl<'w> List<'w> {
    fn new(to: Writer<'w>, variant: Option<&'static str>, capacity: usize) -> List<'w> {
        List {
            to,
            variant,
            items: Vec::with_capacity(capacity),
        }
    }
}

macro_rules! lists {
    ($($kind:ident::$add:ident)*) => {$(
        impl ser::$kind for List<'_> {
            type Ok = Value;
            type Error = serde_json::Error;

            fn $add<T: ?Sized + Serialize>(&mut self, item: &T) -> Result<(), serde_json::Error> {
                self.items.push(item.serialize(self.to)?);
                Ok(())
            }

            fn end(self) -> Written {
                Ok(under(self.variant, Value::Array(self.items)))
            }
        }
    )*};
}

lists! {
    SerializeSeq::serialize_element
    SerializeTuple::serialize_element
    SerializeTupleStruct::serialize_field
    SerializeTupleVariant::serialize_field
}

struct Fields<'w> {
    to: Writer<'w>,
    variant: Option<&'static str>,
    fields: Map<String, Value>,
    /// The fields of a `Place` in full, to ask for the reference of the whole of it.
    whole_place: Option<Map<String, Value>>,
}

impl<'w> Fields<'w> {
    fn new(to: Writer<'w>, variant: Option<&'static str>) -> Fields<'w> {
        Fields {
            to,
            variant,
            fields: Map::new(),
            whole_place: None,
        }
    }
}

macro_rules! structs {
    ($($kind:ident)*) => {$(
        impl ser::$kind for Fields<'_> {
            type Ok = Value;
            type Error = serde_json::Error;

            fn serialize_field<T: ?Sized + Serialize>(
                &mut self,
                name: &'static str,
                field: &T,
            ) -> Result<(), serde_json::Error> {
                if let Some(whole) = &mut self.whole_place {
                    whole.insert(name.to_owned(), serde_json::to_value(field)?);
                }
                self.fields.insert(name.to_owned(), field.serialize(self.to)?);
                Ok(())
            }

            fn end(self) -> Written {
                let place = self
                    .whole_place
                    .and_then(|whole| serde_json::from_value(Value::Object(whole)).ok());
                if let Some(short) = place.and_then(|place| self.to.0.model.short_place(place)) {
                    return Ok(short.into());
                }
                Ok(under(self.variant, Value::Object(self.fields)))
            }
        }
    )*};
}

structs! { SerializeStruct SerializeStructVariant }

/// An entry of a map: its key as serde_json writes it, and as a model reads it.
struct Entry {
    whole: String,
    short: String,
    value: Value,
}

struct Entries<'w> {
    to: Writer<'w>,
    key: Option<(String, String)>,
    entries: Vec<Entry>,
}

/// The text serde_json writes `key` as.
fn key_text<T: ?Sized + Serialize>(key: &T) -> Result<String, serde_json::Error> {
    let mut one = serde_json::value::Serializer.serialize_map(Some(1))?;
    ser::SerializeMap::serialize_entry(&mut one, key, &())?;
    match ser::SerializeMap::end(one)? {
        Value::Object(fields) => Ok(fields.into_iter().map(|(key, _)| key).collect()),
        _ => Ok(String::new()),
    }
}

impl ser::SerializeMap for Entries<'_> {
    type Ok = Value;
    type Error = serde_json::Error;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), serde_json::Error> {
        let whole = key_text(key)?;
        let short = match key.serialize(self.to) {
            Ok(Value::String(short)) => short,
            _ => whole.clone(),
        };
        self.key = Some((whole, short));
        Ok(())
    }

    fn serialize_value<T: ?Sized + Serialize>(
        &mut self,
        value: &T,
    ) -> Result<(), serde_json::Error> {
        let (whole, short) = self.key.take().unwrap_or_default();
        let value = value.serialize(self.to)?;
        self.entries.push(Entry {
            whole,
            short,
            value,
        });
        Ok(())
    }

    /// A reference that is also another entry's key would lose one of the two: that key stays whole.
    fn end(self) -> Written {
        let mut uses: BTreeMap<String, usize> = BTreeMap::new();
        for entry in &self.entries {
            *uses.entry(entry.short.clone()).or_default() += 1;
            if entry.short != entry.whole {
                *uses.entry(entry.whole.clone()).or_default() += 1;
            }
        }
        let keyed = self.entries.into_iter().map(|entry| {
            let alone = uses.get(&entry.short) == Some(&1);
            let key = if alone { entry.short } else { entry.whole };
            (key, entry.value)
        });
        Ok(Value::Object(keyed.collect()))
    }
}
