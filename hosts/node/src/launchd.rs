//! Render a per-user launchd job. Only an explicit `--to` touches the filesystem.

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

struct Job<'a> {
    label: &'a str,
    executable: &'a str,
    data: &'a str,
    keys: &'a str,
    seats: &'a str,
    run_at_load: bool,
    to: Option<&'a Path>,
}

fn parse<'a>(args: &[&'a str]) -> Result<Job<'a>> {
    let mut words = args.iter().copied();
    ensure!(
        words.next() == Some("render"),
        "expected host init launchd render"
    );
    let (mut label, mut executable, mut data) = (None, None, None);
    let (mut keys, mut seats, mut to) = (None, None, None);
    let mut run_at_load = true;
    while let Some(option) = words.next() {
        let slot = match option {
            "--label" => &mut label,
            "--executable" => &mut executable,
            "--data" => &mut data,
            "--keys" => &mut keys,
            "--seats" => &mut seats,
            "--to" => &mut to,
            "--no-run-at-load" if run_at_load => {
                run_at_load = false;
                continue;
            }
            _ => bail!("unknown or repeated option: {option}"),
        };
        ensure!(slot.is_none(), "repeated option: {option}");
        let value = words.next().filter(|word| !word.starts_with("--"));
        *slot = Some(value.with_context(|| format!("missing value for {option}"))?);
    }
    Ok(Job {
        label: label.context("missing --label")?,
        executable: executable.context("missing --executable")?,
        data: data.context("missing --data")?,
        keys: keys.context("missing --keys")?,
        seats: seats.context("missing --seats")?,
        run_at_load,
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

impl Job<'_> {
    fn write(&self) -> Result<()> {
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

        let plist = self.render(owner.to_str().context("invalid owner path")?)?;
        let Some(to) = self.to else {
            return io::stdout()
                .lock()
                .write_all(plist.as_bytes())
                .context("cannot write plist");
        };
        let target = local_path(&std::path::absolute(to)?)?;
        ensure!(
            ![executable, data, keys, seats, door].contains(&target),
            "--to must not replace a job path"
        );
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

    fn render(&self, owner: &str) -> Result<String> {
        let label = xml(self.label)?;
        let executable = xml(self.executable)?;
        let data = xml(self.data)?;
        let keys = xml(self.keys)?;
        let seats = xml(self.seats)?;
        let owner_socket = socket(&xml(owner)?);
        let seats_socket = socket(&seats);
        let run_at_load = self.run_at_load;
        Ok(format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN"
    "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key><string>{label}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{executable}</string>
        <string>run</string>
        <string>{data}</string>
        <string>{keys}</string>
        <string>--seats</string>
        <string>{seats}</string>
    </array>
    <key>Sockets</key>
    <dict>
        <key>OwnerDoor</key>{owner_socket}
        <key>SeatsDoor</key>{seats_socket}
    </dict>
    <key>RunAtLoad</key><{run_at_load}/>
    <key>LimitLoadToSessionType</key><string>Aqua</string>
</dict>
</plist>
"#
        ))
    }
}

fn socket(path: &str) -> String {
    format!(
        "<dict>
            <key>SockFamily</key><string>Unix</string>
            <key>SockType</key><string>stream</string>
            <key>SockPathName</key><string>{path}</string>
            <key>SockPathMode</key><integer>384</integer>
        </dict>"
    )
}

fn xml(text: &str) -> Result<String> {
    ensure!(
        text.chars().all(|c| match c {
            '\t' | '\n' | '\r' => true,
            '\u{fffe}' | '\u{ffff}' => false,
            _ => c >= ' ',
        }),
        "NUL or other invalid XML 1.0 character"
    );
    Ok(text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
        .replace('\r', "&#13;"))
}
