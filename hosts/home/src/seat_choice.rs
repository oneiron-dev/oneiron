//! `oneiron [--as <folder>] train-seat <run>`: puts the run's result to work in the seat it was trained for
//! (`train.bind`), or with `--undo` takes it back (`train.unbind`). It prints the state of the run and its binding.
//!
//! By itself it follows a win: it names the result the run holds, and the pack refuses one that did not win. The caller
//! may choose another with `--checkpoint <id>`, and one that lost with `--against-the-score`. It is one and the same
//! bind, which any caller who holds its power may also ask of the vault directly.
//!
//! The change of the seat is signed by the caller. The host keeps the Owner's key and signs it inside the bind. Anyone
//! else keeps their own: their bind answers what there is to sign, this program makes that change by a call of the
//! caller's (`setting.seat_slot`), and the bind asked again finds the seat changed and settles from its route.

use crate::training::Caller;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{SeatSlotChange, SeatSlotDone, SeatSlotWrite, VERB_SEAT_SLOT};
use host_node::hook::PLACE_VAR;
use pack_model_training::forms::{BindArgs, Binding, RunRef, RunSeen, RunState, SeatOutcome};
use pack_model_training::{pure, verbs};
use serde::Serialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: oneiron [--as <folder>] train-seat <run> [--place <json>] \
                     [--undo | [--checkpoint <id>] [--against-the-score]]";

/// Runs `args` when they are this command's; `None` leaves them to the next one.
pub fn command(args: &[String]) -> Option<ExitCode> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let (key, rest) = match words.as_slice() {
        ["train-seat", rest @ ..] => (None, rest),
        ["--as", key, "train-seat", rest @ ..] => (Some(PathBuf::from(key)), rest),
        _ => return None,
    };
    let Some(asked) = Asked::read(rest) else {
        eprintln!("{USAGE}");
        return Some(ExitCode::from(2));
    };
    Some(match asked.done(key) {
        Ok(outcome) => {
            println!("{}", json!(outcome));
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("train-seat: {why}");
            ExitCode::from(1)
        }
    })
}

/// The words after `train-seat`.
#[derive(Default)]
struct Asked<'a> {
    run: &'a str,
    place: Option<&'a str>,
    checkpoint: Option<&'a str>,
    against_the_score: bool,
    undo: bool,
}

impl<'a> Asked<'a> {
    fn read(words: &[&'a str]) -> Option<Asked<'a>> {
        let (run, mut rest) = words.split_first()?;
        let mut asked = Asked {
            run,
            ..Asked::default()
        };
        while let [flag, after @ ..] = rest {
            rest = match (*flag, after) {
                ("--place", [place, after @ ..]) => {
                    asked.place = Some(place);
                    after
                }
                ("--checkpoint", [id, after @ ..]) => {
                    asked.checkpoint = Some(id);
                    after
                }
                ("--against-the-score", after) => {
                    asked.against_the_score = true;
                    after
                }
                ("--undo", after) => {
                    asked.undo = true;
                    after
                }
                _ => return None,
            };
        }
        let chosen = asked.checkpoint.is_some() || asked.against_the_score;
        (!(asked.undo && chosen)).then_some(asked)
    }

    fn done(self, key: Option<PathBuf>) -> Result<SeatOutcome, String> {
        let from_env = std::env::var(PLACE_VAR).ok();
        let place = self.place.or(from_env.as_deref()).ok_or_else(|| {
            format!("no place: give --place <json> or set {PLACE_VAR} (it is what `id` prints)")
        })?;
        let seat = Seat {
            caller: Caller::found(key)?,
            place: serde_json::from_str(place).map_err(|e| format!("the place: {e}"))?,
            run: id(self.run)?,
        };
        if self.undo {
            return seat.given_back();
        }
        let checkpoint = match self.checkpoint {
            Some(checkpoint) => id(checkpoint)?,
            None => seat.result()?,
        };
        seat.taken(&BindArgs {
            run: seat.run,
            checkpoint,
            against_the_score: self.against_the_score,
        })
    }
}

fn id(text: &str) -> Result<Id, String> {
    serde_json::from_value(json!(text)).map_err(|_| format!("{text:?} is no full id"))
}

/// The seat of one run, as this caller finds it at the run's place.
struct Seat {
    caller: Caller,
    place: Value,
    run: Id,
}

impl Seat {
    fn ask(&self, verb: &Name, args: &impl Serialize) -> Result<SeatOutcome, String> {
        self.caller.ask(verb, &self.place, args)
    }

    /// The digest of the result the run holds, for a caller who is shown the run.
    fn result(&self) -> Result<Id, String> {
        let run = RunRef { run: self.run };
        let seen: RunSeen = self.caller.ask(&verbs::READ, &self.place, &run)?;
        let none = "the run holds no result yet";
        seen.row.checkpoint.ok_or_else(|| none.to_string())
    }

    fn taken(&self, bind: &BindArgs) -> Result<SeatOutcome, String> {
        let asked = self.ask(&verbs::BIND, bind)?;
        if asked.state != RunState::Binding {
            return Ok(asked);
        }
        let to_the_result = SeatSlotChange::Replace(vec![pure::offer_of(bind.checkpoint)]);
        let signed = self.sign(&asked.binding, &asked.binding.revision, to_the_result);
        let settled = signed.and_then(|()| self.ask(&verbs::BIND, bind));
        let bound = settled.and_then(|outcome| match outcome.state {
            RunState::Bound => Ok(outcome),
            _ => Err("someone else changed the seat meanwhile: ask again".to_string()),
        });
        bound.map_err(|why| match self.given_back() {
            Ok(_) => why,
            Err(stuck) => format!("{why}; and the seat was not given back: {stuck}"),
        })
    }

    fn given_back(&self) -> Result<SeatOutcome, String> {
        let run = RunRef { run: self.run };
        let asked = self.ask(&verbs::UNBIND, &run)?;
        let Binding {
            previous,
            swapped,
            undone: None,
            ..
        } = &asked.binding
        else {
            return Ok(asked);
        };
        let seen = swapped.as_deref().unwrap_or_default();
        let back = SeatSlotChange::Restore(previous.clone());
        self.sign(&asked.binding, seen, back)?;
        self.ask(&verbs::UNBIND, &run)
    }

    /// The change that a bind or an unbind waits for, by a call this caller signs.
    fn sign(&self, binding: &Binding, seen: &[Id], change: SeatSlotChange) -> Result<(), String> {
        let write = SeatSlotWrite {
            place: binding.slot,
            role: binding.role.clone(),
            seen: seen.to_vec(),
            change,
        };
        let done = self.caller.ask(&VERB_SEAT_SLOT, &self.place, &write);
        done.map(|SeatSlotDone { .. }| ())
    }
}
