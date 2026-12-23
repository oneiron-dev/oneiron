//! `recall.step`: one step of an agent's own loop. The handle is the caller's own data (the question it asked and
//! how many rows it was served); it gives no power: every step reads again through the act's view, so a row the
//! reader lost since is not served, and a forged handle reaches nothing a fresh ask would not.

use super::ask::{Skip, ask_with_rows_past_budget, cut_of_the_gate, status_gate, times_of};
use super::{Keys, refused};
use crate::forms::{AskArgs, Mark, Read, Reply, Served, Step, StepArgs, Why};
use crate::words;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{RowKey, View};
use std::collections::BTreeSet;
use core_pack_api::{ActContext, CoreCalls};
use serde::{Deserialize, Serialize};

/// Ceiling of the code on a handle's bytes (rule 5).
pub const HANDLE_BYTES_AT_MOST: usize = 1 << 21;

/// What a handle holds: the ask and the rows passed over for good: each row served so far, and each row longer than
/// the reader's whole budget on its own. A row the budget cut only because the rows ranked above it filled the budget
/// is not passed over: the next step offers it again, in its rank order.
#[derive(Serialize, Deserialize)]
struct Handle {
    ask: AskArgs,
    passed_over: BTreeSet<RowKey>,
}

pub fn step(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: &StepArgs) -> Result<Reply, Refusal> {
    let handle = || -> Result<Handle, Refusal> {
        let bytes = args.handle.as_deref().ok_or_else(|| refused(words::NO_SUCH_HANDLE, "this step needs the handle of the last step"))?;
        if bytes.len() > HANDLE_BYTES_AT_MOST {
            return Err(refused(words::NO_SUCH_HANDLE, format!("a handle passes the ceiling of {HANDLE_BYTES_AT_MOST} bytes")));
        }
        postcard::from_bytes(bytes).map_err(|_| refused(words::NO_SUCH_HANDLE, "the handle does not read: start again with a search"))
    };
    let (asked, skip) = match &args.step {
        Step::Stop => return Ok(Reply { mark: Mark::Stopped, ..Reply::default() }),
        Step::Search(asked) => (asked.clone(), BTreeSet::new()),
        Step::Continue => {
            let h = handle()?;
            (h.ask, h.passed_over)
        }
        Step::Widen => {
            let h = handle()?;
            // From the rows the ask was served under (`recall.rows.default` when it named none); 0 is no cut, and
            // twice no cut stays no cut.
            let rows = h.ask.rows.unwrap_or(Keys::read(&cx.settings).rows_default).saturating_mul(2);
            (AskArgs { rows: Some(rows), ..h.ask }, BTreeSet::new())
        }
        Step::Drill { row } => return drill(view, core, row, handle()?),
        Step::Expand { .. } => {
            let h = handle()?;
            let mut reply = Reply { mark: Mark::Degraded, why: vec![Why::ReadNotMade { read: Read::Ladder, need: "NEW".into() }], ..Reply::default() };
            reply.handle = Some(encode(&h)?);
            return Ok(reply);
        }
    };
    let mut passed_over = skip.clone();
    let (mut reply, longer_than_budget) = ask_with_rows_past_budget(cx, view, core, &asked, Some(Skip(skip)))?;
    // Passed over for good: a row served, and a row longer than the reader's whole budget (no step under it serves
    // that row, so no Continue offers it without end). A row the budget cut because the rows ranked above it filled
    // the budget fits it: the next step offers it again, and over the steps every such row is served once.
    passed_over.extend(reply.rows.iter().map(|row| row.key.clone()));
    passed_over.extend(longer_than_budget);
    reply.handle = Some(encode(&Handle { ask: asked, passed_over })?);
    Ok(reply)
}

/// The rows a row was written from, as the reader is shown them: each source the view gives, read through it. A
/// source claim the status gate keeps out is not served: it goes to `cut` with its reason, or, when its body does not
/// decode, is counted and named nowhere.
fn drill(view: &dyn View, core: &dyn CoreCalls, row: &core_pack_api::rows::store::RowKey, h: Handle) -> Result<Reply, Refusal> {
    let memory = core.memory();
    let sources = memory.sources_of(view, row).unwrap_or_default();
    let mut gated = std::collections::BTreeMap::new();
    let rows: Vec<Served> = sources
        .shown
        .iter()
        .filter_map(|key| {
            let source = memory.read_row(view, key)?;
            if let Some(gate) = status_gate(key, &source) {
                gated.insert(key.clone(), gate);
                return None;
            }
            let of = memory.sources_of(view, key).unwrap_or_default();
            let (occurred, learned) = times_of(key, &source);
            Some(Served {
                key: key.clone(),
                version: source.version(),
                kind: source.kind.clone(),
                place: source.place,
                sources: of.shown,
                sources_not_shown: of.not_shown as u32,
                score: 0.0,
                parts: Vec::new(),
                text: String::new(),
                occurred,
                learned,
            })
        })
        .collect();
    let reads = vec![crate::forms::ReadMade { read: Read::Sources, hits: rows.len() as u32 }];
    let cut = cut_of_the_gate(gated);
    Ok(Reply { effort: String::new(), rows, cut, reads, run: None, handle: Some(encode(&h)?), ..Reply::default() })
}

fn encode(h: &Handle) -> Result<Vec<u8>, Refusal> {
    postcard::to_allocvec(h).map_err(|e| refused(words::INPUT_REFUSED, format!("the handle does not encode: {e}")))
}
