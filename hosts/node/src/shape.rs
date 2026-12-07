//! The fields of a form, read off the form's own Rust type (row hole-seat-tools): a JSON Schema of what the door reads
//! as that form, made by asking the type's `Deserialize` what it wants. No second list stands beside the type: a field
//! added to a form is in its schema at the next build.
//!
//! [`schema`] hands the type a deserializer that feeds it nothing real. Each ask of the type (a struct with these
//! fields, a text, an option of...) is written down in a tree, and answered with a stand-in value so the type goes on
//! to its next field. A type is asked several times: an enum shows one more variant each time, and a value the type
//! turns down (a text that is no name) is left out the next time, so that the fields after it are reached. A type that
//! holds itself is written once and named where it comes again.
//!
//! What the schema says: a struct is an object with its fields, each with its type, and `required` names the fields
//! the type does not read without: once a struct's fields are known it is handed fewer of them, and its own word
//! ("missing field") names the next one it needs, so a field with a default is not required and an `Option` never
//! is. Where the type's word cannot be had (a needed field no stand-in fits), every later field that is not an
//! `Option` counts as required. An enum is one of its variants as serde writes them (a text for a bare variant, an
//! object of one field for a variant with content); a list, a map, a number, a text and a boolean are themselves.
//! The door reads JSON as a human-readable format, and so does this.

use serde::de::value::Error;
use serde::de::{self, DeserializeOwned, DeserializeSeed, EnumAccess, IntoDeserializer, MapAccess, SeqAccess, VariantAccess, Visitor};
use serde_json::{Map, Value, json};

/// The most times one type is asked; a type whose asks bring nothing new is left earlier.
const ASKS: usize = 4096;

/// What a type asked for at one place.
#[derive(Default)]
enum Shape {
    #[default]
    Unknown,
    Any,
    Bool,
    Whole { signed: bool },
    Float,
    Text,
    Nothing,
    Opt(Box<Node>),
    List(Box<Node>),
    Tuple(Vec<Node>),
    Map(Box<Node>, Box<Node>),
    Struct(Vec<(&'static str, Node)>),
    Enum(Vec<(&'static str, Node)>),
    /// A type that holds itself, come to again inside itself: its name.
    Again(&'static str),
    /// A type that reads whatever it is handed but not null (it says "any of ..."): each kind of value it does not
    /// turn down, in the order asked.
    Either(Vec<Node>),
    /// A map such a type reads as fields it names itself: each field it said it does not read without.
    Named(Vec<(String, Node)>),
}

/// One place of a form: what the type asked for there, whether everything under it has been asked (`done`), and
/// whether the type turns down every stand-in there (`bad`).
#[derive(Default)]
struct Node {
    shape: Shape,
    done: bool,
    bad: bool,
    /// A variant with no content (an enum's own nodes alone).
    bare: bool,
    /// Of a struct: the fields the type said it does not read without.
    need: Vec<&'static str>,
    /// Of a struct: how many of its fields, from the first, `need` is the type's whole word for.
    sure: usize,
    /// Of a struct: nothing more is asked about what it needs.
    needs_asked: bool,
    /// Of a type that reads whatever it is handed (`deserialize_any`): what it says it expects, and how many kinds
    /// of stand-in it has turned down as not its type.
    says: Option<String>,
    tried: u8,
}

impl Node {
    fn leaf(&self) -> bool {
        !matches!(self.shape, Shape::Opt(_) | Shape::List(_) | Shape::Tuple(_) | Shape::Map(..) | Shape::Struct(_) | Shape::Enum(_) | Shape::Either(_) | Shape::Named(_) | Shape::Unknown)
    }
    fn avoid(&self) -> bool {
        self.done && self.bad
    }
    /// Sets a leaf's shape: asked once, it is done.
    fn is(&mut self, shape: Shape) {
        self.shape = shape;
        self.done = true;
    }
    /// How much is known under this node: grows with every ask that brought something new.
    fn known(&self) -> usize {
        let own = usize::from(!matches!(self.shape, Shape::Unknown)) + usize::from(self.done) + usize::from(self.bad) + self.need.len() + usize::from(self.needs_asked) + usize::from(self.tried);
        own + match &self.shape {
            Shape::Opt(n) | Shape::List(n) => n.known(),
            Shape::Map(k, v) => k.known() + v.known(),
            Shape::Tuple(items) => items.iter().map(Node::known).sum(),
            Shape::Struct(fields) | Shape::Enum(fields) => fields.iter().map(|(_, n)| n.known()).sum(),
            Shape::Either(kinds) => kinds.iter().map(Node::known).sum(),
            Shape::Named(fields) => fields.len() + fields.iter().map(|(_, n)| n.known()).sum::<usize>(),
            _ => 0,
        }
    }
}

/// The types an ask stands inside, by the name and the list of names serde hands for each.
#[derive(Clone, Copy)]
struct Inside<'a> {
    name: &'static str,
    names: *const &'static str,
    up: Option<&'a Inside<'a>>,
}

fn inside(mut at: Option<&Inside<'_>>, name: &'static str, names: &'static [&'static str]) -> bool {
    while let Some(frame) = at {
        if frame.name == name && std::ptr::eq(frame.names, names.as_ptr()) {
            return true;
        }
        at = frame.up;
    }
    false
}

/// The deserializer a form's type is handed: it writes each ask at `node`.
struct Probe<'a> {
    node: &'a mut Node,
    up: Option<&'a Inside<'a>>,
}

fn turned_down() -> Error {
    de::Error::custom("no stand-in here")
}

/// One ask under `node` through `ask`; a place that is done and still fails is marked so it is left out next time.
fn asked<T>(node: &mut Node, ask: impl FnOnce(&mut Node) -> Result<T, Error>) -> Result<T, Error> {
    let was_done = node.done;
    let answer = ask(node);
    if answer.is_err() && node.done && (was_done || node.leaf()) {
        node.bad = true;
    }
    answer
}

fn seed_at<'de, S: DeserializeSeed<'de>>(node: &mut Node, up: Option<&Inside<'_>>, seed: S) -> Result<S::Value, Error> {
    asked(node, |node| seed.deserialize(Probe { node, up }))
}

/// The fields of a struct (or of a variant written as one), given by name; a field that is turned down is left out,
/// and with `only`, every field it does not name.
struct Fields<'a> {
    fields: &'a mut Vec<(&'static str, Node)>,
    at: usize,
    only: Option<&'a [&'static str]>,
    /// Set when a field's own value failed: the struct's error is then not its word on its fields.
    value_failed: &'a std::cell::Cell<bool>,
    up: Option<&'a Inside<'a>>,
}

impl<'de> MapAccess<'de> for Fields<'_> {
    type Error = Error;
    fn next_key_seed<K: DeserializeSeed<'de>>(&mut self, seed: K) -> Result<Option<K::Value>, Error> {
        while let Some((name, node)) = self.fields.get(self.at) {
            if !node.avoid() && self.only.is_none_or(|only| only.contains(name)) {
                return seed.deserialize((*name).into_deserializer()).map(Some);
            }
            self.at += 1;
        }
        Ok(None)
    }
    fn next_value_seed<S: DeserializeSeed<'de>>(&mut self, seed: S) -> Result<S::Value, Error> {
        let (_, node) = &mut self.fields[self.at];
        self.at += 1;
        let value = seed_at(node, self.up, seed);
        self.value_failed.set(self.value_failed.get() || value.is_err());
        value
    }
}

/// The items of a tuple, each at its own node; of a list (`one`), a single item at one node.
struct Items<'a> {
    items: &'a mut [Node],
    at: usize,
    up: Option<&'a Inside<'a>>,
}

impl<'de> SeqAccess<'de> for Items<'_> {
    type Error = Error;
    fn next_element_seed<S: DeserializeSeed<'de>>(&mut self, seed: S) -> Result<Option<S::Value>, Error> {
        let Some(node) = self.items.get_mut(self.at) else { return Ok(None) };
        self.at += 1;
        if node.avoid() {
            return Err(turned_down());
        }
        seed_at(node, self.up, seed).map(Some)
    }
}

/// One entry of a map.
struct Entry<'a> {
    key: &'a mut Node,
    value: &'a mut Node,
    given: bool,
    up: Option<&'a Inside<'a>>,
}

impl<'de> MapAccess<'de> for Entry<'_> {
    type Error = Error;
    fn next_key_seed<K: DeserializeSeed<'de>>(&mut self, seed: K) -> Result<Option<K::Value>, Error> {
        if self.given || self.key.avoid() || self.value.avoid() {
            return Ok(None);
        }
        self.given = true;
        seed_at(self.key, self.up, seed).map(Some)
    }
    fn next_value_seed<S: DeserializeSeed<'de>>(&mut self, seed: S) -> Result<S::Value, Error> {
        seed_at(self.value, self.up, seed)
    }
    /// A map read as entries (serde's maps): when no stand-in fits the key (an id the type checks), the value is still
    /// asked, for its shape, and the map is handed no entry.
    fn next_entry_seed<K: DeserializeSeed<'de>, S: DeserializeSeed<'de>>(&mut self, key: K, value: S) -> Result<Option<(K::Value, S::Value)>, Error> {
        if self.given || self.value.avoid() {
            return Ok(None);
        }
        self.given = true;
        if self.key.avoid() {
            let _ = seed_at(self.value, self.up, value);
            return Ok(None);
        }
        let key = seed_at(self.key, self.up, key)?;
        Ok(Some((key, seed_at(self.value, self.up, value)?)))
    }
}

fn walk_struct<'de, V: Visitor<'de>>(node: &mut Node, fields: &'static [&'static str], up: Option<&Inside<'_>>, visitor: V) -> Result<V::Value, Error> {
    if !matches!(node.shape, Shape::Struct(_)) {
        node.shape = Shape::Struct(fields.iter().map(|f| (*f, Node::default())).collect());
    }
    let Shape::Struct(held) = &mut node.shape else { unreachable!() };
    let value_failed = std::cell::Cell::new(false);
    if !held.iter().all(|(_, n)| n.done) {
        // Its fields first: every one that takes a stand-in is given.
        let answer = visitor.visit_map(Fields { fields: held, at: 0, only: None, value_failed: &value_failed, up });
        node.done = node.needs_asked && held.iter().all(|(_, n)| n.done);
        return answer;
    }
    if node.needs_asked {
        return visitor.visit_map(Fields { fields: held, at: 0, only: None, value_failed: &value_failed, up });
    }
    // Then what it needs: handed only the fields it named so far, the type names the next it does not read without
    // (serde's "missing field", said of the first such field in the type's order), or reads what it was handed.
    let need = node.need.clone();
    let answer = visitor.visit_map(Fields { fields: held, at: 0, only: Some(&need), value_failed: &value_failed, up });
    let named = match &answer {
        Ok(_) => None,
        Err(e) if !value_failed.get() => e.to_string().strip_prefix("missing field `").and_then(|rest| rest.strip_suffix('`')).and_then(|name| held.iter().position(|(field, _)| *field == name)),
        Err(_) => None,
    };
    match (named, &answer) {
        // One more needed field, which a stand-in fits: asked again with it.
        (Some(at), _) if !node.need.contains(&held[at].0) && !held[at].1.avoid() => node.need.push(held[at].0),
        // A needed field no stand-in fits: the type's word ends at it.
        (Some(at), _) => {
            if !node.need.contains(&held[at].0) {
                node.need.push(held[at].0);
            }
            (node.sure, node.needs_asked) = (at + 1, true);
        }
        (None, Ok(_)) => (node.sure, node.needs_asked) = (held.len(), true),
        (None, Err(_)) => node.needs_asked = true,
    }
    node.done = node.needs_asked;
    answer
}

fn walk_tuple<'de, V: Visitor<'de>>(node: &mut Node, len: usize, up: Option<&Inside<'_>>, visitor: V) -> Result<V::Value, Error> {
    if !matches!(node.shape, Shape::Tuple(_)) {
        node.shape = Shape::Tuple((0..len).map(|_| Node::default()).collect());
    }
    let Shape::Tuple(held) = &mut node.shape else { unreachable!() };
    let answer = visitor.visit_seq(Items { items: held, at: 0, up });
    // An item that is turned down ends the tuple: the items after it are never asked.
    node.done = held.iter().all(|n| n.done) || held.iter().any(Node::avoid);
    answer
}

/// One variant of an enum, picked for this ask.
struct Variant<'a> {
    name: &'static str,
    node: &'a mut Node,
    up: Option<&'a Inside<'a>>,
}

impl<'de> EnumAccess<'de> for Variant<'_> {
    type Error = Error;
    type Variant = Self;
    fn variant_seed<S: DeserializeSeed<'de>>(self, seed: S) -> Result<(S::Value, Self), Error> {
        let name: de::value::StrDeserializer<'_, Error> = self.name.into_deserializer();
        Ok((seed.deserialize(name)?, self))
    }
}

impl<'de> VariantAccess<'de> for Variant<'_> {
    type Error = Error;
    fn unit_variant(self) -> Result<(), Error> {
        self.node.is(Shape::Nothing);
        self.node.bare = true;
        Ok(())
    }
    fn newtype_variant_seed<S: DeserializeSeed<'de>>(self, seed: S) -> Result<S::Value, Error> {
        seed.deserialize(Probe { node: self.node, up: self.up })
    }
    fn tuple_variant<V: Visitor<'de>>(self, len: usize, visitor: V) -> Result<V::Value, Error> {
        walk_tuple(self.node, len, self.up, visitor)
    }
    fn struct_variant<V: Visitor<'de>>(self, fields: &'static [&'static str], visitor: V) -> Result<V::Value, Error> {
        walk_struct(self.node, fields, self.up, visitor)
    }
}

macro_rules! leaves {
    ($($method:ident => $shape:expr, $visit:ident($($value:expr)?);)*) => {
        $(fn $method<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
            self.node.is($shape);
            visitor.$visit($($value)?)
        })*
    };
}

impl<'de> de::Deserializer<'de> for Probe<'_> {
    type Error = Error;

    /// A type that reads whatever it is handed (an id: its hex text, or its bytes) says what it expects, and is handed
    /// one kind of stand-in at each ask until it does not turn the kind down ("invalid type"): that kind is its type
    /// in JSON. A type that says it takes any value ("any ...") is handed every kind ([`open_any`]).
    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let says = said(&visitor);
        let open = says.starts_with("any ");
        self.node.says = Some(says);
        if open {
            return open_any(self.node, self.up, visitor);
        }
        let (shape, answer): (Shape, Result<V::Value, Error>) = match self.node.tried {
            0 => (Shape::Text, visitor.visit_str("a")),
            1 => (Shape::Whole { signed: false }, visitor.visit_u64(1)),
            2 => (Shape::Bool, visitor.visit_bool(false)),
            3 => (Shape::Float, visitor.visit_f64(1.0)),
            _ => (Shape::Any, visitor.visit_unit()),
        };
        if !matches!(shape, Shape::Any) && answer.as_ref().err().is_some_and(|e| e.to_string().starts_with("invalid type")) {
            self.node.tried += 1;
            return answer;
        }
        self.node.is(shape);
        answer
    }

    leaves! {
        deserialize_ignored_any => Shape::Any, visit_unit();
        deserialize_identifier => Shape::Text, visit_str("a");
        deserialize_bool => Shape::Bool, visit_bool(false);
        deserialize_i8 => Shape::Whole { signed: true }, visit_i8(1);
        deserialize_i16 => Shape::Whole { signed: true }, visit_i16(1);
        deserialize_i32 => Shape::Whole { signed: true }, visit_i32(1);
        deserialize_i64 => Shape::Whole { signed: true }, visit_i64(1);
        deserialize_i128 => Shape::Whole { signed: true }, visit_i128(1);
        deserialize_u8 => Shape::Whole { signed: false }, visit_u8(1);
        deserialize_u16 => Shape::Whole { signed: false }, visit_u16(1);
        deserialize_u32 => Shape::Whole { signed: false }, visit_u32(1);
        deserialize_u64 => Shape::Whole { signed: false }, visit_u64(1);
        deserialize_u128 => Shape::Whole { signed: false }, visit_u128(1);
        deserialize_f32 => Shape::Float, visit_f32(1.0);
        deserialize_f64 => Shape::Float, visit_f64(1.0);
        deserialize_char => Shape::Text, visit_char('a');
        deserialize_str => Shape::Text, visit_str("a");
        deserialize_string => Shape::Text, visit_str("a");
        deserialize_unit => Shape::Nothing, visit_unit();
    }

    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.node.is(Shape::List(Box::new(Node { shape: Shape::Whole { signed: false }, done: true, ..Node::default() })));
        visitor.visit_bytes(&[])
    }
    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_bytes(visitor)
    }
    fn deserialize_unit_struct<V: Visitor<'de>>(self, _name: &'static str, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_unit(visitor)
    }
    fn deserialize_newtype_struct<V: Visitor<'de>>(self, _name: &'static str, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_newtype_struct(self)
    }
    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        if !matches!(self.node.shape, Shape::Opt(_)) {
            self.node.shape = Shape::Opt(Box::default());
        }
        let Shape::Opt(inner) = &mut self.node.shape else { unreachable!() };
        let answer = if inner.avoid() { visitor.visit_none() } else { asked(inner, |inner| visitor.visit_some(Probe { node: inner, up: self.up })) };
        self.node.done = inner.done;
        answer
    }
    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        if !matches!(self.node.shape, Shape::List(_)) {
            self.node.shape = Shape::List(Box::default());
        }
        let Shape::List(item) = &mut self.node.shape else { unreachable!() };
        let answer = if item.avoid() { visitor.visit_seq(Items { items: &mut [], at: 0, up: self.up }) } else { visitor.visit_seq(Items { items: std::slice::from_mut(&mut **item), at: 0, up: self.up }) };
        self.node.done = item.done;
        answer
    }
    fn deserialize_tuple<V: Visitor<'de>>(self, len: usize, visitor: V) -> Result<V::Value, Error> {
        walk_tuple(self.node, len, self.up, visitor)
    }
    fn deserialize_tuple_struct<V: Visitor<'de>>(self, _name: &'static str, len: usize, visitor: V) -> Result<V::Value, Error> {
        walk_tuple(self.node, len, self.up, visitor)
    }
    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        if !matches!(self.node.shape, Shape::Map(..)) {
            self.node.shape = Shape::Map(Box::default(), Box::default());
        }
        let Shape::Map(key, value) = &mut self.node.shape else { unreachable!() };
        let answer = visitor.visit_map(Entry { key, value, given: false, up: self.up });
        // A key no stand-in fits still lets its value be asked through (`Entry::next_entry_seed`).
        self.node.done = (key.done && value.done) || value.avoid();
        answer
    }
    fn deserialize_struct<V: Visitor<'de>>(self, name: &'static str, fields: &'static [&'static str], visitor: V) -> Result<V::Value, Error> {
        if inside(self.up, name, fields) {
            self.node.is(Shape::Again(name));
            return Err(turned_down());
        }
        let here = Inside { name, names: fields.as_ptr(), up: self.up };
        walk_struct(self.node, fields, Some(&here), visitor)
    }
    fn deserialize_enum<V: Visitor<'de>>(self, name: &'static str, variants: &'static [&'static str], visitor: V) -> Result<V::Value, Error> {
        if inside(self.up, name, variants) {
            self.node.is(Shape::Again(name));
            return Err(turned_down());
        }
        if !matches!(self.node.shape, Shape::Enum(_)) {
            self.node.shape = Shape::Enum(variants.iter().map(|v| (*v, Node::default())).collect());
        }
        let Shape::Enum(held) = &mut self.node.shape else { unreachable!() };
        // The first variant not asked through yet; when all are, the first the type takes.
        let pick = held.iter().position(|(_, n)| !n.done).or_else(|| held.iter().position(|(_, n)| !n.bad));
        let Some(pick) = pick else {
            self.node.done = true;
            return Err(turned_down());
        };
        let here = Inside { name, names: variants.as_ptr(), up: self.up };
        let variant = held[pick].0;
        let answer = asked(&mut held[pick].1, |node| visitor.visit_enum(Variant { name: variant, node, up: Some(&here) }));
        self.node.done = held.iter().all(|(_, n)| n.done);
        answer
    }
    fn is_human_readable(&self) -> bool {
        true
    }
}

/// The kinds of value [`open_any`] hands, in its order: null, a text, a whole number, a boolean, a number, a list, a map.
const KINDS: u8 = 7;

fn not_its_type(e: &Error) -> bool {
    e.to_string().starts_with("invalid type")
}

/// A type that says it takes any value is handed one kind at each ask. One that takes null takes anything: it has
/// no type to name (a JSON value). Else every kind it does not turn down ("invalid type") is one of its kinds; a list
/// is asked for its item; a map is asked for its fields by the type's own word: handed the fields it named so far, it
/// names the next it does not read without (serde's "missing field"), and each named field is asked for its shape.
/// (Row hole-mcp-shapes: a cursor that is a turn's id or the value a read gave is listed as those two, not as any.)
fn open_any<'de, V: Visitor<'de>>(node: &mut Node, up: Option<&Inside<'_>>, visitor: V) -> Result<V::Value, Error> {
    if node.tried == 0 {
        let answer = visitor.visit_unit();
        if answer.as_ref().err().is_none_or(|e| !not_its_type(e)) {
            node.is(Shape::Any);
            return answer;
        }
        node.shape = Shape::Either(Vec::new());
        node.tried = 1;
        return answer;
    }
    let Shape::Either(kinds) = &mut node.shape else { return visitor.visit_unit() };
    let leaf = |shape: Shape| Node { shape, done: true, ..Node::default() };
    let (answer, taken) = match node.tried {
        1 => (visitor.visit_str("a"), Some(leaf(Shape::Text))),
        2 => (visitor.visit_u64(1), Some(leaf(Shape::Whole { signed: false }))),
        3 => (visitor.visit_bool(false), Some(leaf(Shape::Bool))),
        4 => (visitor.visit_f64(1.0), Some(leaf(Shape::Float))),
        5 => {
            let mut item = Node::default();
            let answer = visitor.visit_seq(Items { items: std::slice::from_mut(&mut item), at: 0, up });
            (answer, Some(Node { shape: Shape::List(Box::new(item)), done: true, ..Node::default() }))
        }
        6 => {
            // A map: asked again, ask by ask, until it names no new field and every field it named is asked.
            let fresh = !matches!(kinds.last(), Some(Node { shape: Shape::Named(_), done: false, .. }));
            if fresh {
                kinds.push(Node { shape: Shape::Named(Vec::new()), ..Node::default() });
            }
            let map = kinds.last_mut().expect("the map's node");
            let Shape::Named(fields) = &mut map.shape else { unreachable!() };
            let value_failed = std::cell::Cell::new(false);
            let answer = visitor.visit_map(Named { fields, at: 0, value_failed: &value_failed, up });
            if fresh && answer.as_ref().err().is_some_and(not_its_type) {
                kinds.pop();
                node.tried += 1;
                node.done = true;
                return answer;
            }
            let named = match &answer {
                Err(e) if !value_failed.get() => e.to_string().strip_prefix("missing field `").and_then(|rest| rest.strip_suffix('`')).map(str::to_string),
                _ => None,
            };
            match named {
                Some(name) if !fields.iter().any(|(own, _)| *own == name) => fields.push((name, Node::default())),
                _ if fields.iter().all(|(_, n)| n.done) => {
                    map.done = true;
                    node.tried += 1;
                    node.done = true;
                }
                _ => {}
            }
            return answer;
        }
        _ => {
            node.done = true;
            // Asked again once all is known: handed the first kind it takes, as any type is.
            return match kinds.first().map(|k| &k.shape) {
                Some(Shape::Text) => visitor.visit_str("a"),
                Some(Shape::Whole { .. }) => visitor.visit_u64(1),
                Some(Shape::Bool) => visitor.visit_bool(false),
                Some(Shape::Float) => visitor.visit_f64(1.0),
                _ => Err(turned_down()),
            };
        }
    };
    if answer.as_ref().err().is_none_or(|e| !not_its_type(e))
        && let Some(taken) = taken
    {
        kinds.push(taken);
    }
    node.tried += 1;
    if node.tried >= KINDS {
        node.done = true;
    }
    answer
}

/// The fields of a map a type names itself, each handed with a stand-in of its own shape.
struct Named<'a> {
    fields: &'a mut Vec<(String, Node)>,
    at: usize,
    value_failed: &'a std::cell::Cell<bool>,
    up: Option<&'a Inside<'a>>,
}

impl<'de> MapAccess<'de> for Named<'_> {
    type Error = Error;
    fn next_key_seed<K: DeserializeSeed<'de>>(&mut self, seed: K) -> Result<Option<K::Value>, Error> {
        match self.fields.get(self.at) {
            Some((name, _)) => seed.deserialize(name.as_str().into_deserializer()).map(Some),
            None => Ok(None),
        }
    }
    fn next_value_seed<S: DeserializeSeed<'de>>(&mut self, seed: S) -> Result<S::Value, Error> {
        let (_, node) = &mut self.fields[self.at];
        self.at += 1;
        let value = seed_at(node, self.up, seed);
        self.value_failed.set(self.value_failed.get() || value.is_err());
        value
    }
}

/// What a visitor says it expects.
fn said<'de, V: Visitor<'de>>(visitor: &V) -> String {
    struct Says<'a, 'de, V>(&'a V, std::marker::PhantomData<&'de ()>);
    impl<'de, V: Visitor<'de>> std::fmt::Display for Says<'_, 'de, V> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            self.0.expecting(f)
        }
    }
    Says(visitor, std::marker::PhantomData).to_string()
}

/// The JSON Schema of the form whose bytes are a `T`'s, as the door reads it from JSON text.
pub fn schema<T: DeserializeOwned>() -> Value {
    let mut root = Node::default();
    let mut known = 0;
    for _ in 0..ASKS {
        let _ = seed_at(&mut root, None, std::marker::PhantomData::<T>);
        let now = root.known();
        if root.done || now == known {
            break;
        }
        known = now;
    }
    written(&root)
}

/// A struct's schema: its fields, and the required ones: the fields the type named as needed, as far as its word
/// goes (`sure`); past that, every field that is not an `Option`.
fn object(node: &Node, fields: &[(&'static str, Node)]) -> Value {
    let properties: Map<String, Value> = fields.iter().map(|(name, node)| ((*name).to_string(), written(node))).collect();
    let needed = |(at, (name, field)): &(usize, &(&'static str, Node))| if *at < node.sure { node.need.contains(name) } else { !matches!(field.shape, Shape::Opt(_)) };
    let required: Vec<&str> = fields.iter().enumerate().filter(needed).map(|(_, (name, _))| *name).collect();
    json!({"type": "object", "properties": properties, "required": required})
}

fn written(node: &Node) -> Value {
    let mut schema = shaped(node);
    if let (Some(says), Some(fields)) = (&node.says, schema.as_object_mut()) {
        fields.insert("description".into(), json!(says));
    }
    schema
}

fn shaped(node: &Node) -> Value {
    match &node.shape {
        Shape::Unknown | Shape::Any => json!({}),
        Shape::Bool => json!({"type": "boolean"}),
        Shape::Whole { signed: true } => json!({"type": "integer"}),
        Shape::Whole { signed: false } => json!({"type": "integer", "minimum": 0}),
        Shape::Float => json!({"type": "number"}),
        Shape::Text => json!({"type": "string"}),
        Shape::Nothing => json!({"type": "null"}),
        Shape::Opt(inner) => json!({"anyOf": [written(inner), {"type": "null"}]}),
        Shape::List(item) => json!({"type": "array", "items": written(item)}),
        Shape::Tuple(items) => {
            let each: Vec<Value> = items.iter().map(written).collect();
            match each.first() {
                Some(first) if each.iter().all(|item| item == first) => json!({"type": "array", "items": first, "minItems": each.len(), "maxItems": each.len()}),
                _ => json!({"type": "array", "prefixItems": each, "minItems": each.len(), "maxItems": each.len()}),
            }
        }
        Shape::Map(_, value) => json!({"type": "object", "additionalProperties": written(value)}),
        Shape::Struct(fields) => object(node, fields),
        Shape::Enum(variants) if variants.iter().all(|(_, n)| n.bare) => json!({"type": "string", "enum": variants.iter().map(|(name, _)| *name).collect::<Vec<_>>()}),
        Shape::Enum(variants) => {
            let one_of: Vec<Value> = variants
                .iter()
                .map(|(name, node)| if node.bare { json!({"type": "string", "enum": [name]}) } else { json!({"type": "object", "properties": {*name: written(node)}, "required": [name]}) })
                .collect();
            json!({"oneOf": one_of})
        }
        Shape::Again(name) => json!({"description": format!("a {name}, as the one it stands inside")}),
        Shape::Either(kinds) => match kinds.as_slice() {
            [] => json!({}),
            [one] => written(one),
            _ => json!({"anyOf": kinds.iter().map(written).collect::<Vec<_>>()}),
        },
        Shape::Named(fields) => {
            let properties: Map<String, Value> = fields.iter().map(|(name, node)| (name.clone(), written(node))).collect();
            json!({"type": "object", "properties": properties, "required": fields.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>()})
        }
    }
}

#[cfg(test)]
mod tests {
    // The forms of these tests are read for their shape alone.
    #![allow(dead_code)]
    use super::*;
    use serde::{Deserialize, Serialize};
    use std::collections::BTreeMap;

    /// A text the type checks: the stand-in is turned down, and the fields after it are still read.
    #[derive(Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
    struct Checked(String);
    impl<'de> Deserialize<'de> for Checked {
        fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Checked, D::Error> {
            let text = String::deserialize(d)?;
            if text.len() == 64 { Ok(Checked(text)) } else { Err(de::Error::custom("not 64 letters")) }
        }
    }

    #[derive(Debug, Serialize, Deserialize)]
    enum Kind {
        Plain,
        Named(Checked),
        Pair(u8, bool),
        Shaped { depth: i32, inner: Option<Box<Tree>> },
    }

    #[derive(Debug, Serialize, Deserialize)]
    struct Tree {
        kind: Kind,
        children: Vec<Tree>,
    }

    #[derive(Debug, Serialize, Deserialize)]
    enum Level {
        Low,
        High,
    }

    #[derive(Debug, Serialize, Deserialize)]
    struct Args {
        id: Checked,
        title: String,
        count: Option<u32>,
        tags: Vec<String>,
        level: Level,
        key: [u8; 4],
        by_name: BTreeMap<String, f64>,
        tree: Tree,
        #[serde(default)]
        kept: bool,
        last: bool,
    }

    /// A needed field no stand-in fits comes first: the type's word ends there, and the rest is read by its shape.
    #[derive(Debug, Serialize, Deserialize)]
    struct Blind {
        id: Checked,
        #[serde(default)]
        kept: bool,
        note: Option<String>,
    }

    #[test]
    fn a_struct_is_its_fields_with_their_types_and_the_required_ones() {
        let s = schema::<Args>();
        assert_eq!(s["type"], "object");
        let names: Vec<&str> = s["properties"].as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(names.len(), 10, "every field is there, the ones after a checked text too: {names:?}");
        assert_eq!(s["required"], json!(["id", "title", "tags", "level", "key", "by_name", "tree", "kept", "last"]), "an Option is not required; past a needed field no stand-in fits, a default is not seen");
        assert_eq!(schema::<Blind>()["required"], json!(["id", "kept"]));
        assert_eq!(schema::<Level>(), json!({"type": "string", "enum": ["Low", "High"]}));
        assert_eq!(s["properties"]["id"], json!({"type": "string"}));
        assert_eq!(s["properties"]["count"], json!({"anyOf": [{"type": "integer", "minimum": 0}, {"type": "null"}]}));
        assert_eq!(s["properties"]["tags"], json!({"type": "array", "items": {"type": "string"}}));
        assert_eq!(s["properties"]["level"], json!({"type": "string", "enum": ["Low", "High"]}));
        assert_eq!(s["properties"]["key"], json!({"type": "array", "items": {"type": "integer", "minimum": 0}, "minItems": 4, "maxItems": 4}));
        assert_eq!(s["properties"]["by_name"], json!({"type": "object", "additionalProperties": {"type": "number"}}));
        assert_eq!(s["properties"]["last"], json!({"type": "boolean"}));
    }

    #[test]
    fn an_enum_is_one_of_its_variants_and_a_type_inside_itself_is_named() {
        let s = schema::<Args>();
        let kind = &s["properties"]["tree"]["properties"]["kind"]["oneOf"];
        assert_eq!(kind[0], json!({"type": "string", "enum": ["Plain"]}));
        assert_eq!(kind[1], json!({"type": "object", "properties": {"Named": {"type": "string"}}, "required": ["Named"]}));
        assert_eq!(kind[2]["properties"]["Pair"]["prefixItems"], json!([{"type": "integer", "minimum": 0}, {"type": "boolean"}]));
        let shaped = &kind[3]["properties"]["Shaped"];
        assert_eq!(shaped["required"], json!(["depth"]));
        assert!(shaped["properties"]["inner"]["anyOf"][0]["description"].as_str().unwrap().contains("Tree"), "{shaped}");
        assert!(s["properties"]["tree"]["properties"]["children"]["items"]["description"].as_str().unwrap().contains("Tree"));
    }

    /// What the schema says is what the type reads: a value written to it is taken.
    #[test]
    fn a_value_written_to_the_schema_is_read_by_the_type() {
        let value = json!({"id": "a".repeat(64), "title": "t", "tags": [], "level": "High", "key": [1, 2, 3, 4], "by_name": {"x": 1.5},
            "tree": {"kind": {"Shaped": {"depth": -1}}, "children": [{"kind": "Plain", "children": []}]}, "last": true});
        let read: Args = serde_json::from_value(value).expect("the type reads it");
        assert_eq!((read.count, read.kept), (None, false));
        #[derive(Debug, Serialize, Deserialize)]
        struct Find {
            words: String,
            #[serde(default)]
            count: u32,
            kind: Option<Level>,
            #[serde(default = "Vec::new")]
            tags: Vec<String>,
            exact: bool,
        }
        assert_eq!(schema::<Find>()["required"], json!(["words", "exact"]), "a field with a default is not required: the type's own word");
        serde_json::from_value::<Find>(json!({"words": "w", "exact": true})).expect("the required fields alone are read");
        assert_eq!(schema::<()>(), json!({"type": "null"}));
        // A type that reads its text or its bytes, whichever it is handed, is a text in JSON, with its own words.
        #[derive(Debug)]
        struct Hex([u8; 2]);
        impl<'de> Deserialize<'de> for Hex {
            fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Hex, D::Error> {
                struct V;
                impl<'de> Visitor<'de> for V {
                    type Value = Hex;
                    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        f.write_str("two bytes, or their hex text of 4 characters")
                    }
                    fn visit_str<E: de::Error>(self, text: &str) -> Result<Hex, E> {
                        if text.len() == 4 { Ok(Hex([0, 0])) } else { Err(E::invalid_value(de::Unexpected::Str(text), &self)) }
                    }
                    fn visit_bytes<E: de::Error>(self, _bytes: &[u8]) -> Result<Hex, E> {
                        Ok(Hex([0, 0]))
                    }
                }
                d.deserialize_any(V)
            }
        }
        #[derive(Debug, Deserialize)]
        struct Named {
            id: Hex,
            count: u8,
        }
        assert_eq!(schema::<Hex>(), json!({"type": "string", "description": "two bytes, or their hex text of 4 characters"}));
        assert_eq!(schema::<Named>()["properties"]["count"], json!({"type": "integer", "minimum": 0}));
        assert_eq!(schema::<serde_json::Value>(), json!({"description": "any valid JSON value"}));
        assert_eq!(schema::<Vec<u8>>(), json!({"type": "array", "items": {"type": "integer", "minimum": 0}}));
    }

    /// A map whose key no stand-in fits (an id the type checks) still says the type of its values (row
    /// hole-tool-fields: `grant.give`'s `line_maxima` was `{}`).
    #[test]
    fn a_map_whose_key_is_checked_names_its_values() {
        #[derive(Debug, Deserialize)]
        struct Limits {
            by_line: BTreeMap<Checked, u64>,
            named: BTreeMap<Checked, Level>,
            last: bool,
        }
        let s = schema::<Limits>();
        assert_eq!(s["properties"]["by_line"], json!({"type": "object", "additionalProperties": {"type": "integer", "minimum": 0}}));
        assert_eq!(s["properties"]["named"]["additionalProperties"], json!({"type": "string", "enum": ["Low", "High"]}));
        assert_eq!(s["required"], json!(["by_line", "named", "last"]));
    }
}
