//! A lens from a hub: this pack fills `hubs.taker`, so a package a hub fetched becomes a proposed
//! version here.

use super::{LensBody, done};
use crate::forms::{Fetched, LensFile, Taken};
use crate::{kinds, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CoreCalls};

/// The state every taken lens lands in: the version stands, and no slot draws it until the slot is
/// moved to it.
const PROPOSED: Name = Name::new("proposed");

impl LensBody {
    /// `hubs.taker.take`: freezes the package's lens by the checks of `lens.propose`. The hub's own
    /// word on the package (its trust, its scan) is not read: whatever it says, the version lands
    /// proposed.
    pub(super) fn take_fetched(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        fetched: Fetched,
    ) -> Result<Answer, Refusal> {
        if fetched.kind != kinds::LENS {
            return Err(unreadable(format!(
                "the taker of lenses takes {}, not {}",
                kinds::LENS,
                fetched.kind
            )));
        }
        let file = lens_of(&fetched)?;
        // The words are the hub's: whoever takes the package did not state them.
        let (proposed, batch) = self.freeze(cx, view, core, file, Source::Imported)?;
        let taken = Taken {
            version: proposed.version,
            state: PROPOSED,
        };
        done(&taken, batch).map(|answer| answer.ending_in(words::PROPOSED))
    }
}

/// The package's one lens file. `hubs.take` hands the file a listing names in `bytes` and every
/// other file in `files`, so a main file that is JSON is the lens. Where the main file is a readme,
/// the lens is the one `.json` file beside it.
fn lens_of(fetched: &Fetched) -> Result<LensFile, Refusal> {
    if fetched.bytes.trim_ascii_start().starts_with(b"{") {
        return read(&fetched.bytes);
    }
    let is_json = |path: &str| path.to_ascii_lowercase().ends_with(".json");
    let mut beside = fetched.files.iter().filter(|file| is_json(&file.path));
    match (beside.next(), beside.next()) {
        (Some(lens), None) => read(&lens.content),
        (None, _) => Err(unreadable("the package holds no .json lens file")),
        _ => Err(unreadable(
            "the package holds more than one .json file and does not say which is the lens",
        )),
    }
}

/// A lens file from a hub's bytes. A refusal says where the fault is and repeats no word of the
/// package.
fn read(bytes: &[u8]) -> Result<LensFile, Refusal> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| unreadable("the package's lens file is not UTF-8 text"))?;
    serde_json::from_str(text).map_err(|why| {
        unreadable(format!(
            "the package's lens file does not read as a lens (line {}, column {})",
            why.line(),
            why.column()
        ))
    })
}

fn unreadable(why: impl Into<String>) -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, why)
}
