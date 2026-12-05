//! The verb a click goes under: the one place that maps what the ported rule reads from a control
//! (`effect_class`) to the press verb of that class. Values in, values out.
//!
//! The rule (the brief's CHOICE[press-verbs] and CHOICE[signed-in-asks]):
//! - a control whose name gives a class is clicked under the press verb of THAT class, never under a weaker one;
//! - a listed site action may raise a control's class, and it classes a control whose name gives none; it never
//!   lowers the class a name gives; of the listings of one control the strictest stands, and only an Owner's own
//!   later listing lowers it;
//! - a control that cannot be classed (a blank name) and is no listed site action, on an origin the box is signed
//!   in to, is of the strictest class (money may stand behind it), unless the Owner set
//!   `browser.signed_in.unlisted_effect` to `act`;
//! - every other control is of no class: `browser.act` clicks it.

use crate::effect_class::{ControlTextTooLong, EFFECT_ACCOUNT, EFFECT_DESTRUCTIVE, EFFECT_PAY, EFFECT_PUBLISH, EFFECT_SEND, effect_class_on, receipt_class};
use crate::verbs;
use core_pack_api::base::register::Name;

/// The classes, the strictest first: money leaving, data with no copy, an account, a publication, a send.
pub const STRICTEST_FIRST: [&str; 5] = [EFFECT_PAY, EFFECT_DESTRUCTIVE, EFFECT_ACCOUNT, EFFECT_PUBLISH, EFFECT_SEND];

/// The press verb of a class. A class this crate does not know is the strictest.
pub fn press_verb_of(class: &str) -> Name {
    match class {
        EFFECT_SEND => verbs::PRESS_SEND,
        EFFECT_PUBLISH => verbs::PRESS_PUBLISH,
        EFFECT_ACCOUNT => verbs::PRESS_ACCOUNT,
        EFFECT_DESTRUCTIVE => verbs::PRESS_DESTRUCTIVE,
        // A control that cannot be classed (`browser.unknown`) is the strictest too: the pay press, which no role
        // preset holds.
        _ => verbs::PRESS_PAY,
    }
}

/// The class of a press verb; `None` for a verb that is no press.
pub fn class_of_press_verb(verb: &Name) -> Option<&'static str> {
    [(verbs::PRESS_SEND, EFFECT_SEND), (verbs::PRESS_PUBLISH, EFFECT_PUBLISH), (verbs::PRESS_ACCOUNT, EFFECT_ACCOUNT), (verbs::PRESS_DESTRUCTIVE, EFFECT_DESTRUCTIVE), (verbs::PRESS_PAY, EFFECT_PAY)]
        .into_iter()
        .find_map(|(name, class)| (&name == verb).then_some(class))
}

fn rank(class: &str) -> usize {
    STRICTEST_FIRST.iter().position(|c| *c == class).unwrap_or(0)
}

/// How strict a listed class is: 0 for a listing "of no class" (the empty word), more for a stricter class. A word
/// this crate does not know is the strictest.
pub fn strictness(class: &str) -> usize {
    if class.is_empty() { 0 } else { STRICTEST_FIRST.len() - rank(class) }
}

/// The class a listed site action gives, as one of the crate's constants: a word this crate does not know is the
/// strictest.
pub fn listed_class(word: &str) -> &'static str {
    STRICTEST_FIRST.iter().copied().find(|c| *c == word).unwrap_or(EFFECT_PAY)
}

/// What the page and the vault say about one control.
#[derive(Clone, Copy, Debug)]
pub struct Control<'a> {
    pub name: &'a str,
    /// The address of the page it is on.
    pub address: Option<&'a str>,
    /// The listed site action for this origin and control: `None` not listed; `Some(None)` listed as of no class.
    pub listed: Option<Option<&'a str>>,
    /// The box is signed in to the page's origin.
    pub signed_in: bool,
    /// `browser.signed_in.unlisted_effect` is `ask`.
    pub unlisted_asks: bool,
}

/// The class a click of the control is of: `None` is no class (`browser.act`), else one of the five classes or
/// `EFFECT_UNKNOWN`.
pub fn class_of_click(control: &Control<'_>) -> Result<Option<&'static str>, ControlTextTooLong> {
    let named = effect_class_on(control.name, control.address)?;
    let listed = control.listed.map(|class| class.map(listed_class));
    Ok(match (named, listed) {
        // The name's class stands; a listing may raise it.
        (Some(named), Some(Some(listed))) => Some(if rank(listed) < rank(named) { listed } else { named }),
        (Some(named), _) => Some(named),
        (None, Some(listed)) => listed,
        (None, None) => receipt_class(None, Some(control.name)).filter(|_| control.signed_in && control.unlisted_asks),
    })
}

/// The verb a click of the control goes under: `None` is `browser.act`.
pub fn verb_of_click(control: &Control<'_>) -> Result<Option<Name>, ControlTextTooLong> {
    Ok(class_of_click(control)?.map(press_verb_of))
}
