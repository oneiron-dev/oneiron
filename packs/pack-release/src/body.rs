//! The compiled body. It reads a verb's form and hands it to the module that holds the verb's rules. It judges no
//! permission. The one thing it adds is the publisher's exact-grant check, which only the Gate can make.

use crate::admission::{Pair, prepare};
use crate::filing::{Filing, file};
use crate::inspection::{Lookup, read};
use crate::{declaration, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
    read_input,
};
use serde::de::DeserializeOwned;

pub struct ReleaseBody {
    declaration: Declaration,
}

impl ReleaseBody {
    pub(crate) fn new() -> Self {
        Self {
            declaration: declaration(),
        }
    }
}

fn invalid(why: &'static str) -> Refusal {
    Refusal::new(words::INVALID, why)
}

/// The whole of `args` as one `T`. Postcard alone would leave bytes after the form unread and unsaid.
fn whole<T: DeserializeOwned>(args: &[u8]) -> Result<T, Refusal> {
    match postcard::take_from_bytes(args) {
        Ok((form, [])) => Ok(form),
        _ => Err(invalid(
            "The input is not this verb's form; send every field and nothing more.",
        )),
    }
}

/// The decision, worked out again on the rows as they stand at every entry, so also after a yes. The Gate then
/// holds the write to exactly the Grants the checked manifest names, in order: at this entry, at an earlier hold
/// and at the write. No Grants named means none, not any.
fn publish(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    pair: Pair,
) -> Result<Answer, Refusal> {
    let proposal = prepare(cx, view, pair)?;
    core.expect_grants(&proposal.under)?;
    Ok(proposal.answer)
}

impl CompiledBody for ReleaseBody {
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
        let undeclared = || invalid("This is no verb of the pack release.");
        let verb = self
            .declaration
            .verbs
            .iter()
            .find(|verb| verb.name == *name)
            .ok_or_else(undeclared)?;
        let args = read_input(verb, &cx.place, input)?.args;
        if *name == verbs::FILE {
            file(cx, view, core, whole::<Filing>(&args)?)
        } else if *name == verbs::READ {
            read(cx, view, whole::<Lookup>(&args)?)
        } else if *name == verbs::PUBLISH {
            publish(cx, view, core, whole::<Pair>(&args)?)
        } else {
            Err(undeclared())
        }
    }

    /// The declaration names no hook, so the Gate has none to run.
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
