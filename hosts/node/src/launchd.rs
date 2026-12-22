//! Render a per-user launchd job. Only an explicit `--to` touches the filesystem.

mod job;

use crate::door;
use anyhow::{Context, Result, bail, ensure};
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

pub fn main(args: &[&str]) -> ExitCode {
    let job = match parse(args) {
        Ok(job) => job,
        Err(reason) => {
            eprintln!("{reason}");
            return ExitCode::from(2);
        }
    };
    match job.write() {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            eprintln!("{reason:#}");
            ExitCode::FAILURE
        }
    }
}

/// The login and demand job of a vault that is there. It is always the guarded `run --unit`: no
/// caller can ask here for the bare job, whose run makes a vault on an empty folder.
pub(crate) fn unit_job(
    label: &str,
    executable: &str,
    data: &str,
    keys: &str,
    seats: &str,
) -> Result<String> {
    let job = Job {
        label,
        executable,
        data,
        keys,
        seats,
        unit: true,
        run_at_load: true,
        soft: None,
        hard: None,
        to: None,
    };
    Ok(job.render()?.plist)
}

struct Job<'a> {
    label: &'a str,
    executable: &'a str,
    data: &'a str,
    keys: &'a str,
    seats: &'a str,
    unit: bool,
    run_at_load: bool,
    soft: Option<job::Limits<'a>>,
    hard: Option<job::Limits<'a>>,
    to: Option<&'a Path>,
}

fn add_limit<'a>(side: &mut Option<job::Limits<'a>>, entry: &'a str) -> Result<()> {
    let (name, value) = entry.split_once('=').context("expected resource=integer")?;
    let value = value
        .parse::<u64>()
        .context("expected a non-negative resource limit")?;
    side.get_or_insert_default().insert(name, value)
}

fn parse<'a>(args: &[&'a str]) -> Result<Job<'a>> {
    let mut words = args.iter().copied();
    ensure!(
        words.next() == Some("render"),
        "expected host init launchd render"
    );
    let (mut label, mut executable, mut data) = (None, None, None);
    let (mut keys, mut seats, mut to) = (None, None, None);
    let (mut soft, mut hard) = (None, None);
    let mut unit = false;
    let mut run_at_load = true;
    while let Some(option) = words.next() {
        let mut value = || {
            words
                .next()
                .filter(|word| !word.starts_with("--"))
                .with_context(|| format!("missing value for {option}"))
        };
        let slot = match option {
            "--label" => &mut label,
            "--executable" => &mut executable,
            "--data" => &mut data,
            "--keys" => &mut keys,
            "--seats" => &mut seats,
            "--to" => &mut to,
            "--soft" => {
                add_limit(&mut soft, value()?)?;
                continue;
            }
            "--hard" => {
                add_limit(&mut hard, value()?)?;
                continue;
            }
            "--unit" if !unit => {
                unit = true;
                continue;
            }
            "--no-run-at-load" if run_at_load => {
                run_at_load = false;
                continue;
            }
            _ => bail!("unknown or repeated option: {option}"),
        };
        ensure!(slot.is_none(), "repeated option: {option}");
        *slot = Some(value()?);
    }
    Ok(Job {
        label: label.context("missing --label")?,
        executable: executable.context("missing --executable")?,
        data: data.context("missing --data")?,
        keys: keys.context("missing --keys")?,
        seats: seats.context("missing --seats")?,
        unit,
        run_at_load,
        soft,
        hard,
        to: to.map(Path::new),
    })
}

// Compare paths lexically: they may not exist on the rendering machine. Keep the
// caller's spelling for the job, including the keys path passed to door_in.
fn local_path(path: &Path) -> Result<PathBuf> {
    ensure!(
        path.is_absolute(),
        "expected an absolute path: {}",
        path.display()
    );
    let mut clean = PathBuf::new();
    for part in path.components() {
        if part == Component::ParentDir {
            clean.pop();
        } else {
            clean.push(part);
        }
    }
    for prefix in ["/Library/LaunchDaemons", "/System/Library"] {
        ensure!(
            !path.starts_with(prefix) && !clean.starts_with(prefix),
            "system-wide path under {prefix} is not allowed"
        );
    }
    Ok(clean)
}

/// A checked job: its text, and the paths it names, which its own file must not replace.
struct Rendered {
    plist: String,
    paths: [PathBuf; 5],
}

impl Job<'_> {
    fn render(&self) -> Result<Rendered> {
        ensure!(
            self.label.starts_with("dev.oneiron.engine.")
                && !self.label.contains(char::is_whitespace)
                && !self.label.contains('/'),
            "expected a dev.oneiron.engine. label without whitespace or /"
        );
        let owner = door::door_in(Path::new(self.keys));
        let executable = local_path(Path::new(self.executable))?;
        let data = local_path(Path::new(self.data))?;
        let keys = local_path(Path::new(self.keys))?;
        let seats = local_path(Path::new(self.seats))?;
        let door = local_path(&owner)?;
        ensure!(door != seats, "owner and seats paths must differ");

        let mut arguments = vec![self.executable, "run"];
        if self.unit {
            arguments.push("--unit");
        }
        arguments.extend([self.data, self.keys, "--seats", self.seats]);
        let plist = job::render(
            self.label,
            &arguments,
            owner.to_str().context("invalid owner path")?,
            self.seats,
            self.run_at_load,
            self.soft.as_ref(),
            self.hard.as_ref(),
        )?;
        Ok(Rendered {
            plist,
            paths: [executable, data, keys, seats, door],
        })
    }

    fn write(&self) -> Result<()> {
        let Rendered { plist, paths } = self.render()?;
        let Some(to) = self.to else {
            return io::stdout()
                .lock()
                .write_all(plist.as_bytes())
                .context("cannot write plist");
        };
        let target = local_path(&std::path::absolute(to)?)?;
        ensure!(!paths.contains(&target), "--to must not replace a job path");
        if let Ok(meta) = to.symlink_metadata() {
            ensure!(
                meta.is_file(),
                "--to must name a file, not a directory or link"
            );
        }
        let parent = to.parent().context("--to needs a file name")?;
        fs::create_dir_all(parent).context("cannot create --to parent folders")?;
        fs::write(to, plist).with_context(|| format!("cannot write {}", to.display()))
    }
}
