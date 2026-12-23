//! The compiled body: one entry for every verb and job the declaration names.
//!
//! `catalogue.rs`: the rows of the catalogue, the read of offers and the two jobs. `attempt.rs`: one attempt at one
//! offer through the filler of the port. `walk.rs`: the kinds of call, which bind and then walk with the attempt
//! verbs, and the choice. `heal.rs`: the heal counts a caller's loop reports.

mod attempt;
mod catalogue;
mod catalogue_port;
mod heal;
mod walk;
mod window_codec;

use crate::forms::bounds;
use crate::{verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::body::MODEL_NAME_BYTES;
use core_pack_api::decls::setting::Value;
use core_pack_api::leave::WindowCodec;
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    InputRead, Pin, read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

/// The body of the model routing pack. It holds its own declaration and nothing else: no state of the process.
pub struct ModelBody {
    declaration: Declaration,
}

impl ModelBody {
    pub fn new() -> ModelBody {
        ModelBody {
            declaration: crate::declaration(),
        }
    }

    /// The value in force of one of the pack's keys for this act; the declared default when the act carries none.
    fn value(&self, cx: &ActContext, key: &Name) -> Value {
        cx.settings
            .get(key)
            .cloned()
            .or_else(|| {
                self.declaration
                    .keys
                    .iter()
                    .find(|decl| &decl.name == key)
                    .map(|decl| decl.default.clone())
            })
            .unwrap_or(Value::Absent)
    }

    /// A key that holds a count of seconds, days or attempts: never below zero.
    fn count(&self, cx: &ActContext, key: &Name) -> u64 {
        self.value(cx, key)
            .as_int()
            .map_or(0, |value| value.max(0) as u64)
    }

    fn text(&self, cx: &ActContext, key: &Name) -> String {
        self.value(cx, key)
            .as_text()
            .unwrap_or_default()
            .to_string()
    }

    /// A key that maps a name to a list of names (`model.roles`); entries of another shape are left out.
    fn lists(&self, cx: &ActContext, key: &Name) -> BTreeMap<String, Vec<String>> {
        let texts = |list: &Value| {
            list.as_list().map(|entries| {
                entries
                    .iter()
                    .filter_map(text_of)
                    .take(bounds::LIST_ENTRIES)
                    .collect::<Vec<_>>()
            })
        };
        self.value(cx, key)
            .as_map()
            .map(|map| {
                map.iter()
                    .filter_map(|(name, list)| Some((name.clone(), texts(list)?)))
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// A list's entry as a name: a text, or a map with the entry `model` (an agent's list holds a model and its
/// description).
fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::Text(text) => Some(text.clone()),
        Value::Name(name) => Some(name.as_str().to_string()),
        Value::Map(map) => map
            .get("model")
            .and_then(|model| model.as_text())
            .map(str::to_string),
        _ => None,
    }
}

impl Default for ModelBody {
    fn default() -> ModelBody {
        ModelBody::new()
    }
}

fn unreadable(what: &str) -> Refusal {
    Refusal::new(
        words::UNREADABLE,
        format!("{what} does not read as its form"),
    )
}

/// Exactly the bytes of the form: bytes that go on after it are refused, like bytes that end before it.
fn exactly<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, postcard::Error> {
    let (value, rest) = postcard::take_from_bytes(bytes)?;
    if rest.is_empty() {
        Ok(value)
    } else {
        Err(postcard::Error::SerdeDeCustom)
    }
}

fn read<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    exactly(bytes).map_err(|_| unreadable(what))
}

/// Reads a form whose LAST field is a flag or an optional value that is left out of the bytes when it is not set:
/// exactly the form with the field, or exactly the form from before it (bytes that end where the field would stand
/// read as not set). No other fault is read round, and no byte may follow.
fn read_with_last_flag<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    match exactly(bytes) {
        Err(postcard::Error::DeserializeUnexpectedEnd) => exactly(&[bytes, &[0]].concat()),
        read => read,
    }
    .map_err(|_| unreadable(what))
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

/// The answer of a served call, which names the model that made its words (need N4; the Gate writes it on this act's
/// receipt and on every later act's of the same try): the model the binding ASKED, by its id in the catalogue,
/// scanned when its row was put. The model the provider SAID answered (old `models/served.rs`) is outside input that
/// arrives after the request left: it stays in the call's answer (`ServedBy::model_answered`, cut by the attempt)
/// and never stands on a receipt, where a name the Gate's secret scan refuses would refuse the act that sent and
/// lose its answer (the need MR-SAID-DROP). An id a receipt cannot carry (blank, or over `MODEL_NAME_BYTES`) names
/// nothing, so it never costs the answer.
pub(crate) fn served_by(answer: Answer, model: &str) -> Answer {
    if model.trim().is_empty() || model.len() > MODEL_NAME_BYTES {
        return answer;
    }
    answer.served_by(model, None)
}

/// Refuses a name that is empty or over the bound.
fn bounded_name(name: &str, what: &str) -> Result<(), Refusal> {
    if name.is_empty() || name.len() > bounds::NAME_BYTES {
        return Err(Refusal::new(
            words::OVER_BOUND,
            format!(
                "{what} is empty or longer than {} bytes",
                bounds::NAME_BYTES
            ),
        ));
    }
    Ok(())
}

/// What an entry is handed.
struct Act<'a> {
    body: &'a ModelBody,
    name: &'a Name,
    cx: &'a ActContext,
    view: &'a dyn View,
    input: InputRead,
    /// Whether the call of this verb NAMED the fill turn of its place (`ActInput::binds`): a caller that is held
    /// first does, so that the one yes carries the fills below it. A walk hands the name on to its rungs.
    names_turn: bool,
    core: &'a dyn CoreCalls,
}

impl CompiledBody for ModelBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let no_such_verb = || {
            Refusal::new(
                words::NO_SUCH_VERB,
                format!("the model pack has no verb {name}"),
            )
        };
        let verb = self
            .declaration
            .verbs
            .iter()
            .find(|verb| &verb.name == name)
            .ok_or_else(no_such_verb)?;
        let names_turn = postcard::from_bytes::<ActInput>(input)
            .is_ok_and(|frame| frame.binds.contains(&catalogue::fill_turn_key(&cx.place)));
        let act = Act {
            body: self,
            name,
            cx,
            view,
            input: read_input(verb, &cx.place, input)?,
            names_turn,
            core,
        };
        if let Some((_, kind)) = verbs::CALLS.iter().find(|(call, _)| call == name) {
            return walk::call(&act, *kind);
        }
        if verbs::ATTEMPTS.contains(name) {
            return attempt::attempt(&act);
        }
        match name {
            n if n == &verbs::OFFERS || n == &verbs::BIND => catalogue::offers(&act),
            n if n == &verbs::CHOOSE => walk::choose(&act),
            n if n == &verbs::COOLDOWN_CLEAR => catalogue::cooldown_clear(&act),
            n if n == &verbs::HERE_REPORT => catalogue::here_report(&act),
            n if n == &verbs::HEAL_REPORT => heal::report(&act),
            n if n == &verbs::HEAL_COUNT => heal::count(&act),
            n if n == &verbs::CATALOGUE_FOR_LEAD => catalogue_port::for_lead(&act),
            _ => catalogue::put_or_remove(&act),
        }
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }

    fn window_codec(&self) -> Option<&dyn WindowCodec> {
        Some(&window_codec::CODEC)
    }
}

#[cfg(test)]
mod tests {
    use super::{read, read_with_last_flag};
    use crate::forms::{Bound, CallKind, OfferRow, OffersShown, PaidBy};
    use core_pack_api::rows::scope::Moment;

    // A binding the Gate kept from before `Bound` named the provider of the role's first bound offer is the moment
    // and the offers, and nothing after them: it reads with no provider, so a walk that runs again on it refuses a
    // voice that names none. A binding with no known provider is written as those same bytes.
    #[test]
    fn a_binding_kept_from_before_it_named_the_first_bound_offers_provider_reads_with_no_provider()
    {
        let offers = OffersShown {
            role: "chat".into(),
            able: Vec::new(),
            unable: Vec::new(),
        };
        let old = postcard::to_allocvec(&(Moment(7), &offers)).unwrap();
        let bound = |first_provider: Option<&str>| Bound {
            at: Moment(7),
            offers: offers.clone(),
            first_provider: first_provider.map(str::to_string),
        };
        assert_eq!(
            read_with_last_flag::<Bound>(&old, "the binding").unwrap(),
            bound(None)
        );
        assert_eq!(
            postcard::to_allocvec(&bound(None)).unwrap(),
            old,
            "no provider known: the bytes of the old shape"
        );
        assert_eq!(
            read_with_last_flag::<Bound>(
                &postcard::to_allocvec(&bound(Some("a"))).unwrap(),
                "the binding"
            )
            .unwrap(),
            bound(Some("a"))
        );
    }

    // The offer a caller puts is exactly the form with the mark or exactly the form from before it: bytes that go
    // on after either are refused, and so are bytes that end earlier.
    #[test]
    fn a_form_whose_last_flag_is_left_out_reads_in_exactly_its_old_shape_or_its_new_one_and_a_byte_after_either_is_refused()
     {
        let offer = |outside_agent| OfferRow {
            name: "an-offer".into(),
            model: "family/a".into(),
            provider: "a".into(),
            wire_model: "a-model".into(),
            kinds: vec![CallKind::Generate],
            paid: PaidBy::Free,
            outside_agent,
            question_prefix: String::new(),
            document_prefix: String::new(),
            question_fields: Default::default(),
            document_fields: Default::default(),
        };
        let (marked, unmarked) = (
            postcard::to_allocvec(&offer(true)).unwrap(),
            postcard::to_allocvec(&offer(false)).unwrap(),
        );
        assert_eq!(
            marked.len(),
            unmarked.len() + 1,
            "the flag is left out of the bytes when it is not set"
        );
        assert_eq!(
            read_with_last_flag::<OfferRow>(&marked, "the row").unwrap(),
            offer(true)
        );
        assert_eq!(
            read_with_last_flag::<OfferRow>(&unmarked, "the row").unwrap(),
            offer(false)
        );
        assert_eq!(
            read_with_last_flag::<OfferRow>(&[unmarked.as_slice(), &[0]].concat(), "the row")
                .unwrap(),
            offer(false)
        );
        for after in [
            [marked.as_slice(), &[0][..]].concat(),
            [unmarked.as_slice(), &[0, 0][..]].concat(),
            [unmarked.as_slice(), &[7][..]].concat(),
        ] {
            assert!(
                read_with_last_flag::<OfferRow>(&after, "the row").is_err(),
                "a byte after the form, or a flag that is no flag: {after:?}"
            );
        }
        assert!(
            read_with_last_flag::<OfferRow>(&unmarked[..unmarked.len() - 1], "the row").is_err(),
            "bytes that end before the old shape does"
        );
        assert!(
            read::<OfferRow>(&[marked.as_slice(), &[0][..]].concat(), "the row").is_err()
                && read::<OfferRow>(&marked, "the row").is_ok(),
            "every form of the pack is read exactly"
        );
    }
}
