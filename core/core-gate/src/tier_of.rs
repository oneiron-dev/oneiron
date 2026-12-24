//! Objective 52, the first half (`who-names-the-tier-of-a-thing`): the core's asker of its port `store.tier_of`, and
//! the last use of a thing as the core holds it.
//!
//! [`ask`]: the Store hands a page of its things ([`Asked`]). The core finds the ONE entry of the tables in force that
//! fills the port's operation, asks it as that pack's own act under its own Grant ([`Origin::Asked`]), and tells a
//! [`Mover`] the pairs it was told, for the things it asked about and for no other. It knows no pack and no tier's
//! name: it reads the tables for the line, never a name. Nobody fills the port, or two packs do: nobody is asked and
//! nothing moves. A page that does not fit, a refusal, a held act and an answer that does not read move nothing. A
//! thing told no pair, told the pairs it is kept at, or told memory alone when its header does not say "made from
//! rows", is not told on: every other thing keeps a copy in the folder. The move itself is the second half: here the
//! mover is a stand-in that records what it is told.
//!
//! [`LastUse`]: when each thing was last used, held in memory and handed out to be written in batches. A pass over the
//! whole vault, the mover and a check are no use.

use crate::Gate;
use crate::types::{CallAnswer, CallId, CallReq, Origin, Times};
use crate::words;
use core_base::register::Refusal;
use core_pack_api::tier_of::{Asked, PAGE, PAGE_MOST, PORT, Pair, Spot, Thing, Told};
use core_pack_api::{ActInput, PortCall};
use core_rows::scope::Moment;
use core_rows::store::RowKey;
use std::collections::{BTreeMap, BTreeSet};

/// Who is told what the port answered: once for each thing that is to be kept at other pairs.
pub trait Mover {
    /// `thing` is to be kept at `pairs`, one copy for each pair.
    fn told(&mut self, thing: &RowKey, pairs: &[Pair]);
}

/// Asks `store.tier_of` of the page `asked` and tells `mover` what it was told: how many things it told on. `Ok(0)`
/// when no pack in force fills the port, or more than one does (nobody is asked); a refusal when the page does not
/// fit, the filler's act was refused or held, or its answer does not read (the mover is told nothing).
pub(crate) fn ask(
    gate: &mut Gate,
    asked: &Asked,
    mover: &mut dyn Mover,
    times: Times,
) -> Result<usize, Refusal> {
    let line = PortCall::new(PORT, PAGE);
    let fillers: Vec<_> = gate
        .tables
        .verbs
        .iter()
        .filter(|verb| verb.what.decl.fills.as_ref() == Some(&line))
        .map(|verb| (verb.owner.clone(), verb.name.clone()))
        .collect();
    let [(pack, entry)] = fillers.as_slice() else {
        return Ok(0);
    };
    if !asked.fits() {
        return Err(Refusal::new(
            words::INPUT_UNREADABLE,
            format!(
                "a page of {} things asks {PORT} of nobody: a page holds at most {PAGE_MOST} and names each thing once",
                asked.things.len()
            ),
        ));
    }
    let request = postcard::to_allocvec(asked).expect("a page is plain data");
    let req = CallReq {
        call: CallId::of(&[
            PORT.as_str().as_bytes(),
            &request,
            &times.recording.0.to_le_bytes(),
        ]),
        verb: entry.clone(),
        input: ActInput {
            args: request,
            ..ActInput::default()
        }
        .encode(),
        presented: core_people::Presented::OneMachine,
        for_whom: None,
        place: core_vault::log::log_place(),
    };
    let origin = Origin::Asked {
        pack: pack.clone(),
        line,
    };
    let output = match crate::call::run(gate, req, origin, times) {
        CallAnswer::Done { output, .. } => output,
        CallAnswer::Refused { refusal, .. } => return Err(refusal),
        CallAnswer::Held { .. } => {
            return Err(Refusal::new(
                words::NOT_AVAILABLE_HERE,
                format!("the ask of {PORT} was held: nothing moves"),
            ));
        }
    };
    let told: Told = postcard::from_bytes(&output).map_err(|_| {
        Refusal::new(
            words::INPUT_UNREADABLE,
            format!("the answer of {PORT} does not read as its form: nothing moves"),
        )
    })?;
    Ok(tell(asked, &told, mover))
}

/// Tells `mover` what `told` says of the things of `asked`, each once: a thing the page does not hold, one told no
/// pair, the pairs it is kept at, or memory alone (unless it is made from rows) is passed over.
fn tell(asked: &Asked, told: &Told, mover: &mut dyn Mover) -> usize {
    let things: BTreeMap<&RowKey, &Thing> = asked
        .things
        .iter()
        .map(|thing| (&thing.key, thing))
        .collect();
    let mut done = BTreeSet::new();
    let mut count = 0;
    for answer in &told.things {
        let Some(thing) = things.get(&answer.key) else {
            continue;
        };
        if answer.pairs.is_empty() || !done.insert(&answer.key) {
            continue;
        }
        let same = |a: &[Pair], b: &[Pair]| {
            a.iter().collect::<BTreeSet<_>>() == b.iter().collect::<BTreeSet<_>>()
        };
        let in_the_folder = answer.pairs.iter().any(|pair| pair.spot == Spot::Folder);
        if same(&answer.pairs, &thing.kept) || !(in_the_folder || thing.made_from_rows) {
            continue;
        }
        mover.told(&answer.key, &answer.pairs);
        count += 1;
    }
    count
}

/// What one use of a thing was: an act's, or one of the three that are no use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// A read or a write of an act: a use.
    Act,
    /// A pass over the whole vault (the walk that opens the seal of every page): no use.
    Walk,
    /// The mover's own read or copy: no use.
    Mover,
    /// A check (of a copy, of a seal, of the store): no use.
    Check,
}

/// When each thing was last used: held in memory, and handed out to be written in batches of a size, never one by
/// one. A pass over the whole vault, the mover and a check change nothing of it.
#[derive(Clone, Debug)]
pub struct LastUse {
    batch: usize,
    held: BTreeMap<RowKey, Moment>,
}

impl LastUse {
    /// Nothing held; a batch is written once `batch` things wait (one at the least).
    pub fn new(batch: usize) -> LastUse {
        LastUse {
            batch: batch.max(1),
            held: BTreeMap::new(),
        }
    }

    /// One use of `thing` at `at`. When it makes `batch` things wait, all of them are handed out, each with its last
    /// use, to be written in one batch, and memory keeps none of them; else nothing is.
    pub fn used(&mut self, thing: &RowKey, by: Use, at: Moment) -> Option<Vec<(RowKey, Moment)>> {
        if by != Use::Act {
            return None;
        }
        let last = self.held.entry(thing.clone()).or_insert(at);
        *last = (*last).max(at);
        (self.held.len() >= self.batch).then(|| self.take())
    }

    /// The last use of `thing` that waits to be written, if one does.
    pub fn waiting(&self, thing: &RowKey) -> Option<Moment> {
        self.held.get(thing).copied()
    }

    /// Every use that waits, handed out to be written now (as the vault closes), and none kept.
    pub fn take(&mut self) -> Vec<(RowKey, Moment)> {
        std::mem::take(&mut self.held).into_iter().collect()
    }
}
