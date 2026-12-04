//! A worked case as the text of a claim: the situation first, then the tempting move, the call, the owner's words,
//! why, and the rule as the last line (a rule stated first does not carry judgment to another model; a case does).
//! The owner's words are never in the stored text: each quote is a mark that says where the words sit in a turn of a
//! landed document, and a read puts the bytes in from that turn. So a quote cannot be reworded, and it goes when its
//! turn goes.

use crate::card::{hex, unhex};
use crate::forms::{CaseArgs, TurnRef};
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

const QUOTE_OPEN: &str = "<<quote:";
const QUOTE_CLOSE: &str = ">>";
/// What a quote reads as when its turn is gone or not shown to the reader.
pub const NOT_SHOWN: &str = "[the words are not shown]";

/// Where a quote's words sit: the turn, the span of bytes inside it, and when they were said.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuoteAt {
    pub said_in: TurnRef,
    pub start: u32,
    pub len: u32,
    pub said_at: Moment,
}

/// Why a case's own text is refused; `None`: it is taken.
pub fn refused(args: &CaseArgs) -> Option<&'static str> {
    let own = [&args.situation, &args.tempting, &args.call, &args.why, &args.rule];
    if [&args.situation, &args.call, &args.rule].iter().any(|part| part.trim().is_empty()) {
        Some("a case has a situation, a call and a rule")
    } else if own.iter().any(|part| part.contains(QUOTE_OPEN)) {
        Some("a case's own text holds no quote mark: the owner's words are given as quotes")
    } else if args.rule.trim().contains('\n') {
        Some("the rule is one line, the last of the case")
    } else {
        None
    }
}

/// The stored text of a case: one mark for each quote, no word of a quote.
pub fn text(args: &CaseArgs, quotes: &[QuoteAt]) -> String {
    let mut lines = vec![format!("SITUATION: {}", args.situation.trim()), format!("THE TEMPTING MOVE: {}", args.tempting.trim()), format!("THE CALL: {}", args.call.trim())];
    lines.extend(quotes.iter().map(|quote| format!("THE OWNER'S WORDS: {QUOTE_OPEN}{}{QUOTE_CLOSE}", hex(&postcard::to_allocvec(quote).expect("plain data encodes")))));
    lines.extend([format!("WHY: {}", args.why.trim()), format!("RULE: {}", args.rule.trim())]);
    lines.join("\n")
}

/// The quotes a stored text names, in its order.
pub fn quotes(stored: &str) -> Vec<QuoteAt> {
    let mut found = Vec::new();
    rendered(stored, &mut |quote| {
        found.push(quote.clone());
        None
    });
    found
}

/// A stored text as a reader gets it: each mark replaced by the moment and the words `words_of` reads for it, or by
/// [`NOT_SHOWN`]; and how many quotes were not shown.
pub fn rendered(stored: &str, words_of: &mut dyn FnMut(&QuoteAt) -> Option<String>) -> (String, u32) {
    let (mut out, mut gone, mut rest) = (String::new(), 0, stored);
    while let Some((before, after)) = rest.split_once(QUOTE_OPEN) {
        let Some((mark, after)) = after.split_once(QUOTE_CLOSE) else { break };
        let quote: Option<QuoteAt> = unhex(mark).and_then(|bytes| postcard::from_bytes(&bytes).ok());
        out.push_str(before);
        match quote.as_ref().and_then(|quote| Some((quote.said_at, words_of(quote)?))) {
            Some((said_at, words)) => out.push_str(&format!("[{}] \"{words}\"", said_at.0)),
            None => {
                gone += 1;
                out.push_str(NOT_SHOWN);
            }
        }
        rest = after;
    }
    out.push_str(rest);
    (out, gone)
}
