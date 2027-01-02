//! `corpus-watch`: a folder fed to the Corpus from the command line, through the door of the vault that serves it.
//!
//! ```text
//! corpus-watch attach --profile memory-mirror|delta-ingest --place <json>   # prints the new source's id
//! corpus-watch tick   --profile .. --folder <dir> --source <id> --state <file> --place <json>   # one tick
//! corpus-watch run    (the same flags)                                            # a tick, the profile's poll, a tick
//! corpus-watch print-units (the same flags)                                       # the systemd unit that runs `run`
//! ```
//!
//! A source is attached once, by hand: a tick never attaches one, since a new source would take the whole folder in
//! again. Every delta is the real `import.folder.delta` of the vault behind the door ([`ProgramSink`]).

use super::{
    Profile, ProgramSink, Ticked, Watch, attach_args, beside, profile, replaced_units, run,
    systemd_unit, tick,
};
use core_rows::scope::Place;
use pack_source_import::forms::SourceStated;
use pack_source_import::verbs;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const USAGE: &str = "usage: corpus-watch attach --profile memory-mirror|delta-ingest --place <json> [--as <key folder>] [--door <socket>]
usage: corpus-watch tick --profile memory-mirror|delta-ingest --folder <dir> --source <id> --state <file> --place <json> [--off <file>] [--as <key folder>] [--door <socket>] [--dry-run] [--now-ms <n>]
usage: corpus-watch run|print-units (the flags of tick, without --now-ms)";

/// The flags that take a value, with the sub-verbs that take each.
const VALUED: &[(&str, &[&str])] = &[
    ("--profile", &["attach", "tick", "run", "print-units"]),
    ("--place", &["attach", "tick", "run", "print-units"]),
    ("--as", &["attach", "tick", "run", "print-units"]),
    ("--door", &["attach", "tick", "run", "print-units"]),
    ("--folder", &["tick", "run", "print-units"]),
    ("--source", &["tick", "run", "print-units"]),
    ("--state", &["tick", "run", "print-units"]),
    ("--off", &["tick", "run", "print-units"]),
    ("--now-ms", &["tick"]),
];

/// Runs one sub-verb: 0 when it did what it was asked, 1 when the vault or this machine refused it, 2 when the words do
/// not read (then nothing was done).
#[must_use]
pub fn command(words: &[&str]) -> ExitCode {
    let asked = match Asked::read(words) {
        Ok(asked) => asked,
        Err(why) => {
            eprintln!("corpus-watch: {why}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match asked.done() {
        Ok(code) => code,
        Err(why) => {
            eprintln!("corpus-watch: {why}");
            ExitCode::from(1)
        }
    }
}

enum Verb {
    Attach,
    Tick { now_ms: Option<i64> },
    Run,
    PrintUnits,
}

/// The words, read whole before anything is done.
struct Asked {
    verb: Verb,
    profile: Profile,
    /// `None` for `attach`, which names no folder.
    watch: Option<Watch>,
    sink: ProgramSink,
    place_as_given: String,
}

impl Asked {
    fn read(words: &[&str]) -> Result<Asked, String> {
        let (&name, rest) = words.split_first().ok_or("a sub-verb is missing")?;
        if !["attach", "tick", "run", "print-units"].contains(&name) {
            return Err(format!("no such sub-verb: {name}"));
        }
        let (mut given, mut dry_run) = (BTreeMap::new(), false);
        let mut rest = rest.iter();
        while let Some(&flag) = rest.next() {
            if flag == "--dry-run" && matches!(name, "tick" | "run") && !dry_run {
                dry_run = true;
                continue;
            }
            if !VALUED
                .iter()
                .any(|(valued, of)| *valued == flag && of.contains(&name))
            {
                return Err(format!("{name} takes no {flag}"));
            }
            // A flag is never the value of another: `--state --dry-run` leaves the state out, and tells the vault nothing.
            let &value = rest
                .next()
                .filter(|value| !value.starts_with("--"))
                .ok_or_else(|| format!("{flag} takes a value"))?;
            if given.insert(flag, value).is_some() {
                return Err(format!("{flag} is given twice"));
            }
        }
        let needed = |flag: &str| {
            given
                .get(flag)
                .copied()
                .ok_or_else(|| format!("{name} needs {flag}"))
        };
        let path = |flag: &str| -> Result<PathBuf, String> {
            std::path::absolute(needed(flag)?).map_err(|e| format!("{flag}: {e}"))
        };
        let asked = needed("--profile")?;
        let profile = profile(asked).ok_or_else(|| format!("no such profile: {asked}"))?;
        let place_as_given = needed("--place")?.to_owned();
        let place: Place = serde_json::from_str(&place_as_given)
            .map_err(|e| format!("the place does not read: {e}"))?;
        let door = match given.get("--door") {
            Some(_) => path("--door")?,
            None => crate::door::found_door().ok_or("no door: --door <socket>, or ONEIRON_DOOR")?,
        };
        let sink = ProgramSink {
            program: std::env::current_exe()
                .map_err(|e| format!("this program's own file: {e}"))?,
            door: std::path::absolute(door).map_err(|e| e.to_string())?,
            as_key: given
                .contains_key("--as")
                .then(|| path("--as"))
                .transpose()?,
            place,
        };
        let watch = if name == "attach" {
            None
        } else {
            let state = path("--state")?;
            let hex = needed("--source")?;
            Some(Watch {
                profile: profile.clone(),
                root: path("--folder")?,
                source: serde_json::from_value(hex.into())
                    .map_err(|_| format!("no id of a source: {hex}"))?,
                off_file: if given.contains_key("--off") {
                    path("--off")?
                } else {
                    beside(&state, "off")
                },
                state,
                dry_run,
            })
        };
        let verb = match name {
            "attach" => Verb::Attach,
            "run" => Verb::Run,
            "print-units" => Verb::PrintUnits,
            _ => Verb::Tick {
                now_ms: match given.get("--now-ms") {
                    Some(text) => Some(
                        text.parse::<u64>()
                            .ok()
                            .and_then(|ms| i64::try_from(ms).ok())
                            .ok_or("--now-ms takes a number of milliseconds")?,
                    ),
                    None => None,
                },
            },
        };
        Ok(Asked {
            verb,
            profile,
            watch,
            sink,
            place_as_given,
        })
    }

    fn done(mut self) -> Result<ExitCode, String> {
        let Some(watch) = &self.watch else {
            let args =
                serde_json::to_vec(&attach_args(&self.profile)).map_err(|e| e.to_string())?;
            let output = self.sink.call(verbs::SOURCE_ATTACH.as_str(), args)?;
            let stated: SourceStated = serde_json::from_value(output).map_err(|e| e.to_string())?;
            println!("{}", stated.source.to_hex());
            return Ok(ExitCode::SUCCESS);
        };
        if matches!(self.verb, Verb::PrintUnits) {
            print!(
                "{}",
                systemd_unit(watch, &self.runs(watch)?, replaced_units(&self.profile))?
            );
            return Ok(ExitCode::SUCCESS);
        }
        // A folder that is not there is not a folder whose pages all left: the scan says so too, and this says why.
        if !watch.root.is_dir() {
            return Err(format!("no such folder: {}", watch.root.display()));
        }
        let refused = AtomicBool::new(false);
        let each = |ticked: &Ticked| {
            println!(
                "{}",
                serde_json::to_string(ticked).expect("numbers, flags and a word")
            );
            refused.fetch_or(ticked.refused.is_some(), Ordering::Relaxed);
        };
        match self.verb {
            Verb::Tick { now_ms } => {
                let now = now_ms.unwrap_or_else(|| {
                    let since = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default();
                    i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
                });
                each(&tick(watch, &mut self.sink, now).map_err(|e| e.to_string())?);
            }
            // A refusal ends the loop with exit 1, for whoever keeps the process to see and start again (the unit does,
            // after 15 s). Only a tick that says something new is printed: the folder is looked at every few seconds.
            _ => {
                let mut last = None;
                run(watch, &mut self.sink, &refused, &mut |ticked| {
                    if ticked.deltas > 0 || last.as_ref() != Some(ticked) {
                        each(ticked);
                        last = Some(ticked.clone());
                    }
                })
                .map_err(|e| e.to_string())?;
            }
        }
        Ok(ExitCode::from(u8::from(refused.load(Ordering::Relaxed))))
    }

    /// The command line of `run` for this watch, every path whole and the door named: a unit has no folder and no
    /// `ONEIRON_DOOR` of the shell that printed it.
    fn runs(&self, watch: &Watch) -> Result<Vec<String>, String> {
        let text = |path: &Path| {
            path.to_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("not text: {}", path.display()))
        };
        let mut exec = vec![text(&self.sink.program)?];
        exec.extend(
            [
                "corpus-watch",
                "run",
                "--profile",
                self.profile.name,
                "--source",
            ]
            .map(str::to_owned),
        );
        exec.push(watch.source.to_hex());
        for (flag, path) in [
            ("--folder", Some(&watch.root)),
            ("--state", Some(&watch.state)),
            ("--off", Some(&watch.off_file)),
            ("--door", Some(&self.sink.door)),
            ("--as", self.sink.as_key.as_ref()),
        ] {
            if let Some(path) = path {
                exec.extend([flag.to_owned(), text(path)?]);
            }
        }
        exec.extend(["--place".to_owned(), self.place_as_given.clone()]);
        Ok(exec)
    }
}

#[cfg(test)]
mod cli_tests {
    use super::*;

    fn read(words: &str) -> Result<Asked, String> {
        let place = serde_json::to_string(&Place::whole_world(core_base::Id::of(
            core_base::fingerprint::Purpose::new("corpus_watch.cli"),
            &[b"world"],
        )))
        .unwrap();
        let words: Vec<&str> = words
            .split_whitespace()
            .map(|word| {
                if word == "PLACE" {
                    place.as_str()
                } else {
                    word
                }
            })
            .collect();
        Asked::read(&words)
    }

    #[test]
    fn words_that_do_not_read_do_nothing() {
        let id = "ab".repeat(32);
        let whole = format!(
            "--profile memory-mirror --folder f --source 01{id} --state s/state.json --place PLACE --door d"
        );
        for bad in [
            "".to_owned(),
            "feed".to_owned(),
            format!("attach {whole}"),
            format!("run {whole} --now-ms 5"),
            format!("tick {whole} --now-ms -5"),
            format!("tick {whole} --door e"),
            format!("tick {whole} --off"),
            format!("tick {whole} --off --dry-run"),
            format!("run {whole} --as --dry-run"),
            format!(
                "tick {}",
                whole.replace("--state s/state.json", "--state --dry-run")
            ),
            format!("tick {}", whole.replace("memory-mirror", "other")),
            format!("tick {}", whole.replace("--source 01", "--source zz")),
            format!("tick {}", whole.replace("--folder f", "")),
            format!("print-units {whole} --dry-run"),
        ] {
            assert!(read(&bad).is_err(), "{bad}");
        }
        let asked = read(&format!("tick {whole} --dry-run --now-ms 5"))
            .unwrap_or_else(|why| panic!("{why}"));
        let watch = asked.watch.as_ref().unwrap();
        assert!(
            watch.dry_run
                && watch.root.is_absolute()
                && matches!(asked.verb, Verb::Tick { now_ms: Some(5) })
        );
        assert!(watch.off_file.ends_with("s/state.json.off"));
    }

    #[test]
    fn a_printed_unit_runs_the_same_watch_from_anywhere() {
        let id = "ab".repeat(32);
        let asked = read(&format!(
            "print-units --profile delta-ingest --folder f --source 01{id} --state s --place PLACE --door d"
        ))
        .unwrap_or_else(|why| panic!("{why}"));
        let exec = asked.runs(asked.watch.as_ref().unwrap()).unwrap();
        let words: Vec<&str> = exec[2..].iter().map(String::as_str).collect();
        let again = Asked::read(&words).unwrap_or_else(|why| panic!("{why}"));
        assert!(matches!(again.verb, Verb::Run));
        let (one, two) = (asked.watch.unwrap(), again.watch.unwrap());
        assert_eq!(
            (one.root, one.state, one.off_file, one.source),
            (two.root, two.state, two.off_file, two.source)
        );
        assert_eq!(
            (asked.sink.door, asked.sink.place),
            (again.sink.door, again.sink.place)
        );
    }
}
