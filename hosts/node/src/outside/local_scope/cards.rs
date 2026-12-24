//! What the units of this node run on: its cards, the version of their driver, the kernel, and the tools a request may
//! name. All of it is read from the machine and nothing of it from a caller, and what does not read is told as not
//! read, never guessed.
//!
//! The cards are those the tool of their driver lists. It is asked for its whole report: of its answers that is the one
//! which also says a card's own node below `/dev`, by the card's minor number. The nodes a card needs beside its own are
//! the unit's to know (`host_job_unit`, README.md).

use crate::outside::job_journal::Resource;
use crate::outside::peaks::{CARD_TOOL, answer_within, card_tool_wait_from_value};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_gate::types::ReadState;
use core_machine::{CARD_TOOL_WAIT_DEFAULT_MS, KEY_CARD_TOOL_WAIT_MS};
use core_rows::scope::Moment;
use core_setting::ReadAt;
use pack_gpu_jobs::forms::{
    DeviceClaim, DeviceFacts, GivenCard, MachineText, Request, Sharing, Tool,
};
use std::fmt;
use std::process::Command;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// The kind of device a card is offered as.
const CARD: Name = Name::new("gpu");

/// The tools a request may name here: programs that a unit finds on its path, each asked for its own version. No other
/// is offered, so an order that names one waits with `gpu.no_tool`: this host starts no program outside a unit because
/// a request named it.
const TOOLS: [&str; 1] = ["python3"];
/// The path the service manager gives a unit, which names none of its own.
const UNIT_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// How long one reading of the cards and the tools is offered. A launch reads them anew: an offer that is too old costs
/// an attempt that never starts, and no unit gets a card that is gone.
const OFFERED_MS: u64 = 60_000;

/// The most letters of one reading.
const READING_MAX: usize = 128;

/// One card of this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Card {
    pub id: String,
    name: MachineText,
    driver: MachineText,
    memory_mib: u64,
    /// Its own node below `/dev`.
    pub node: String,
}

impl Card {
    /// The card as the machine offers it, `held` by the attempt that has it until this moment. A claim may ask for the
    /// card itself: its id and its name are among its features, each as one word.
    pub fn offered(&self, held: Option<&(Id, Moment)>) -> DeviceFacts {
        let name = match &self.name {
            MachineText::Read(name) => Some(word(name)),
            MachineText::NotRead => None,
        };
        DeviceFacts {
            id: self.id.clone(),
            kind: CARD,
            memory_mib: self.memory_mib,
            features: [word(&self.id)].into_iter().chain(name).collect(),
            held_by: held.map(|(key, _)| *key),
            busy_until: held.map(|(_, until)| *until),
        }
    }

    /// The card as a job of `request` has it: alone, unless the job shares it and states what it takes of its memory.
    pub fn booked(&self, request: &Request) -> Resource {
        let name = self.id.clone();
        let shares = |claim: &&DeviceClaim| {
            claim.count > 0 && claim.sharing == Sharing::Shared && claim.memory_mib > 0
        };
        match request.devices.iter().find(shares) {
            Some(claim) if !request.whole_machine => Resource::SharedDevice {
                name,
                memory_mib: claim.memory_mib,
                of_mib: self.memory_mib,
            },
            _ => Resource::WholeDevice(name),
        }
    }

    pub fn given(&self) -> GivenCard {
        GivenCard {
            id: self.id.clone(),
            name: self.name.clone(),
            driver: self.driver.clone(),
        }
    }
}

/// Whether a request may name this tool here.
pub(super) fn is_tool(name: &str) -> bool {
    TOOLS.contains(&name)
}

/// How this node starts the programs of its machine, and what they said last.
#[derive(Clone)]
pub(super) struct Programs {
    start: Arc<dyn Fn(&str) -> Command + Send + Sync>,
    said: Arc<Mutex<Said>>,
}

struct Said {
    /// How long a program has to answer; `None`: as long as it takes.
    wait: Option<Duration>,
    /// The cards and the tools, and when they were read.
    offer: Option<(Moment, Vec<Card>, Vec<Tool>)>,
}

impl fmt::Debug for Programs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Programs").finish_non_exhaustive()
    }
}

impl Programs {
    /// The programs of a machine, each started by its name with `start`.
    pub fn started_by(start: impl Fn(&str) -> Command + Send + Sync + 'static) -> Self {
        Self {
            start: Arc::new(start),
            said: Arc::new(Mutex::new(Said {
                wait: Some(Duration::from_millis(CARD_TOOL_WAIT_DEFAULT_MS as u64)),
                offer: None,
            })),
        }
    }

    fn said(&self) -> MutexGuard<'_, Said> {
        self.said.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes the wait for an answer that is in force on `machine`, the one its sampler of the cards goes by.
    pub fn hear_wait(&self, read: &ReadState, machine: Id) {
        let at = ReadAt {
            machine: Some(machine),
            ..ReadAt::vault()
        };
        let keys = &read.tables.keys;
        if let Ok(set) =
            core_setting::value_in_force(&read.snapshot, keys, &KEY_CARD_TOOL_WAIT_MS, &at)
        {
            self.said().wait = card_tool_wait_from_value(&set.value);
        }
    }

    fn answer(&self, program: Command) -> Option<String> {
        let wait = self.said().wait;
        answer_within(program, wait)
    }

    /// The machine's cards as they are now: none where the tool of their driver is not there or does not answer.
    pub fn cards(&self) -> Vec<Card> {
        let mut tool = (self.start)(CARD_TOOL);
        tool.args(["-q", "-x"]);
        self.answer(tool)
            .map_or_else(Vec::new, |told| listed(&told))
    }

    /// The version that one of [`TOOLS`] says it is: the last word of its first line.
    fn version(&self, tool: &str) -> MachineText {
        if !is_tool(tool) {
            return MachineText::NotRead;
        }
        let mut tool = (self.start)(tool);
        tool.arg("--version").env("PATH", UNIT_PATH);
        let told = self.answer(tool);
        let line = told.as_deref().and_then(|told| told.lines().next());
        reading(line.and_then(|line| line.split_whitespace().last()))
    }

    /// The cards and the tools this machine offers at `now`.
    pub fn offered(&self, now: Moment) -> (Vec<Card>, Vec<Tool>) {
        if let Some((at, cards, tools)) = &self.said().offer
            && now.0.saturating_sub(at.0) < OFFERED_MS
        {
            return (cards.clone(), tools.clone());
        }
        let tool = |name: &&str| match self.version(name) {
            MachineText::Read(version) => Some(Tool {
                name: name.to_string(),
                version,
            }),
            MachineText::NotRead => None,
        };
        let tools: Vec<_> = TOOLS.iter().filter_map(tool).collect();
        let cards = self.cards();
        self.said().offer = Some((now, cards.clone(), tools.clone()));
        (cards, tools)
    }

    /// The version each of `asked` has now; `None` when one of them does not have the version it was asked in.
    pub fn versions(&self, asked: &[Tool]) -> Option<Vec<(String, MachineText)>> {
        let read = |tool: &Tool| {
            let version = self.version(&tool.name);
            let any = tool.version.is_empty();
            (any || version == MachineText::Read(tool.version.clone()))
                .then(|| (tool.name.clone(), version))
        };
        asked.iter().map(read).collect()
    }
}

/// A text the machine told, or that it told none.
pub(super) fn reading(told: Option<&str>) -> MachineText {
    match told.unwrap_or_default().trim() {
        "" | "N/A" | "[N/A]" | "ERR!" | "Unknown Error" | "[Unknown Error]" => MachineText::NotRead,
        told => MachineText::Read(told.chars().take(READING_MAX).collect()),
    }
}

/// `text` as one word a claim may ask for: at most 64 of a-z, 0-9, `-`, `_` and `.`.
fn word(text: &str) -> String {
    let letter = |c: char| match c.to_ascii_lowercase() {
        c @ ('a'..='z' | '0'..='9' | '-' | '_' | '.') => c,
        _ => '-',
    };
    text.chars().take(64).map(letter).collect()
}

/// The cards of the tool's report. A card whose id, node or memory it does not tell is left out: a request could not be
/// judged by it, or no unit be given it.
fn listed(report: &str) -> Vec<Card> {
    let driver = reading(between(report, "driver_version"));
    let card = |card: &str| {
        let MachineText::Read(id) = reading(between(card, "uuid")) else {
            return None;
        };
        let minor: u32 = between(card, "minor_number")?.parse().ok()?;
        let memory = between(between(card, "fb_memory_usage")?, "total")?;
        Some(Card {
            id,
            name: reading(between(card, "product_name")),
            driver: driver.clone(),
            memory_mib: memory.strip_suffix("MiB")?.trim().parse().ok()?,
            node: format!("nvidia{minor}"),
        })
    };
    report.split("<gpu id=").skip(1).filter_map(card).collect()
}

/// What stands in the first `<tag>` of `report`.
fn between<'a>(report: &'a str, tag: &str) -> Option<&'a str> {
    let (_, rest) = report.split_once(&format!("<{tag}>"))?;
    let (inside, _) = rest.split_once(&format!("</{tag}>"))?;
    Some(inside.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Guards against a guess: what the tool does not tell is told as not read, and a card whose own node it does not tell
    /// is offered to nobody.
    #[test]
    fn what_the_card_tool_cannot_read_is_told_as_not_read() {
        let card = |id: &str, minor: &str| {
            format!(
                "<gpu id=\"{id}\"><product_name>N/A</product_name><uuid>{id}</uuid>
                <minor_number>{minor}</minor_number>
                <fb_memory_usage><total>24564 MiB</total></fb_memory_usage></gpu>"
            )
        };
        let report = [card("GPU-a", "0"), card("GPU-b", "N/A")].concat();
        let given: Vec<_> = listed(&report).iter().map(Card::given).collect();
        let not_read = GivenCard {
            id: "GPU-a".into(),
            name: MachineText::NotRead,
            driver: MachineText::NotRead,
        };
        assert_eq!(given, [not_read]);
    }
}
