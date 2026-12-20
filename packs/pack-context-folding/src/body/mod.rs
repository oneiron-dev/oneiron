//! The compiled body: one entry per verb. Every row it reads is read through the view the Gate narrowed and cut to
//! the call's place; every row it writes is in the answer's batch.

mod idle;
pub(crate) mod ledger_rows;
mod owed_fold;
mod packet;
mod section;
pub(crate) mod window;

use crate::{declaration, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{
    ClaimBody, EdgeBody, EntityBody, RecordBody, TABLE_CLAIM, TABLE_EDGE, TABLE_ENTITY,
    TABLE_RECORD, WriteContext, Writer, WriterClass,
};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{KindDecl, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
    read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The pack's body.
pub struct FoldBody(Declaration);

impl FoldBody {
    pub fn new() -> FoldBody {
        FoldBody(declaration())
    }
}

impl Default for FoldBody {
    fn default() -> FoldBody {
        FoldBody::new()
    }
}

/// One call: the declaration, the context, the view and the core's calls.
pub(crate) struct Call<'a> {
    pub decl: &'a Declaration,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
}

impl Call<'_> {
    pub fn kind(&self, name: &Name) -> &KindDecl {
        self.decl
            .kinds
            .iter()
            .find(|kind| &kind.name == name)
            .expect("a kind this pack declares")
    }

    /// The writer the Gate proved for this act; an agent's when the core names none.
    pub fn writer(&self) -> WriteContext {
        let writer = self.core.memory().writer().unwrap_or(Writer {
            id: self.cx.actor.id,
            class: WriterClass::Agent,
        });
        WriteContext {
            writer,
            at: self.cx.at,
        }
    }
}

/// The band a fold's text carries (the owner's rule of 6 Dec 2026: a fold's text is derived text): the HIGHEST band
/// among the rows its words come from. Memory's records, entities, claims and edges carry their level; a row this act
/// is not shown, or whose band it cannot read (a row of no table of those four), counts as `level::UNSTAMPED`, the
/// core's floor. A SEALED row is folded by no one: `fold.span_sealed`, never a text stamped SEALED-derived.
pub(crate) fn band_of_rows<'a>(
    call: &Call<'_>,
    rows: impl IntoIterator<Item = &'a RowKey>,
) -> Result<u8, Refusal> {
    let band_of = |key: &RowKey| {
        let row = call.view.get(key)?;
        match &key.table {
            table if table == &TABLE_RECORD => row
                .read_in_form::<RecordBody>()
                .ok()
                .or_else(|| row.read::<RecordBody>())
                .map(|body| body.level),
            table if table == &TABLE_ENTITY => row
                .read_in_form::<EntityBody>()
                .ok()
                .or_else(|| row.read::<EntityBody>())
                .map(|body| body.level),
            table if table == &TABLE_CLAIM => row
                .read_in_form::<ClaimBody>()
                .ok()
                .or_else(|| row.read::<ClaimBody>())
                .map(|body| body.level),
            table if table == &TABLE_EDGE => row
                .read_in_form::<EdgeBody>()
                .ok()
                .or_else(|| row.read::<EdgeBody>())
                .map(|body| body.level),
            _ => None,
        }
    };
    let band = rows
        .into_iter()
        .map(|key| band_of(key).unwrap_or(level::UNSTAMPED))
        .max()
        .unwrap_or(level::UNSTAMPED);
    if band == level::SEALED {
        return Err(Refusal::new(
            words::SPAN_SEALED,
            "a row these words come from is sealed: a sealed row is sealed from everyone else, and nothing is written from it",
        ));
    }
    Ok(band)
}

pub(crate) fn unreadable(what: &str) -> Refusal {
    Refusal::new(
        words::INPUT_UNREADABLE,
        format!("{what} does not read as its form"),
    )
}

fn args<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| unreadable(what))
}

pub(crate) fn output<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data encodes")
}

/// The verbs that write a run's rows, or a row for a run, by a run id the caller hands in: the idle note (it marks the
/// run's wait returned and disarms its check, or moves its deadline) and the packet (stored for the run it names) too.
const RUN_WRITES: [&str; 7] = [
    "fold.mark",
    "fold.unmark",
    "fold.stub.put",
    "fold.unfold",
    "fold.compact",
    "fold.idle.note",
    "fold.packet.put",
];

/// A write over a run's rows is taken only from a caller proved to hold that run. The core proves no binding of a
/// caller to a run and no list of a run's turns yet (G82, a power bound to one's own runs; talk and loop.steps read
/// no log): the pack's own act writes its own rows, and the Gate's Owner-access decision (`owner_access()`, covering
/// the Owner's direct act and any active opening of the verb's `owner_open` key) covers any visible run in reach.
/// Every other caller, a member with the verb at a shared place too, is refused and nothing is written (fail closed).
fn run_is_the_callers(call: &Call<'_>) -> Result<(), Refusal> {
    if call.cx.is_own_act_of(&crate::PACK) || call.core.owner_access().is_open() {
        return Ok(());
    }
    Err(Refusal::new(
        words::NOT_YOUR_RUN,
        "no binding of this caller to the run it names is proved (G82): writing a run's fold rows requires Owner access or the pack's own act",
    ))
}

impl CompiledBody for FoldBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self
            .0
            .verbs
            .iter()
            .find(|verb| &verb.name == name)
            .ok_or_else(|| {
                Refusal::new(
                    words::NO_SUCH_ENTRY,
                    format!("context folding has no verb {name}"),
                )
            })?;
        let call = Call {
            decl: &self.0,
            cx,
            view,
            core,
        };
        if name == &verbs::IDLE_REBUILD {
            return idle::rebuild(&call);
        }
        if name == &verbs::IDLE_CHECK {
            return idle::check(&call, input);
        }
        if name == &verbs::WRITE {
            return owed_fold::write(&call, input);
        }
        let bytes = read_input(verb, &cx.place, input)?.args;
        if RUN_WRITES.contains(&name.as_str()) {
            run_is_the_callers(&call)?;
        }
        match name.as_str() {
            "fold.window" => window::window(&call, args(&bytes, "the window's arguments")?),
            "fold.mark" => ledger_rows::mark(&call, args(&bytes, "the mark's arguments")?),
            "fold.unmark" => ledger_rows::unmark(&call, args(&bytes, "the unmark's arguments")?),
            "fold.stub.put" => ledger_rows::stub_put(&call, args(&bytes, "the stub's arguments")?),
            "fold.unfold" => ledger_rows::unfold(&call, args(&bytes, "the unfold's arguments")?),
            "fold.list" => ledger_rows::list(&call, args(&bytes, "the list's arguments")?),
            "fold.packet.put" => packet::packet_put(&call, args(&bytes, "the packet's arguments")?),
            "fold.idle.note" => idle::note(&call, args(&bytes, "the idle note's arguments")?),
            "fold.compact" => owed_fold::compact(&call, args(&bytes, "the ask's arguments")?),
            "fold.land" => owed_fold::land_fold(&call, args(&bytes, "the landing's order")?),
            "fold.describe" => {
                ledger_rows::describe(&call, args(&bytes, "the description's arguments")?)
            }
            "fold.section.fill" => section::fill(&call, args(&bytes, "the section's request")?),
            _ => Err(Refusal::new(
                words::NO_SUCH_ENTRY,
                format!("{name} is declared and not built in this version"),
            )),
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
}
