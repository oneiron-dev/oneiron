//! Write a single per-user launchd job as an XML property list.

use anyhow::{Result, ensure};
use std::collections::BTreeMap;
use std::fmt::Write;

// The resource keys accepted by launchd.plist(5), for either bound.
const RESOURCES: &[&str] = &[
    "Core",
    "CPU",
    "Data",
    "FileSize",
    "MemoryLock",
    "NumberOfFiles",
    "NumberOfProcesses",
    "ResidentSetSize",
    "Stack",
];

#[derive(Default)]
pub(super) struct Limits<'a>(BTreeMap<&'a str, u64>);

impl<'a> Limits<'a> {
    pub(super) fn insert(&mut self, name: &'a str, value: u64) -> Result<()> {
        ensure!(
            RESOURCES.contains(&name),
            "unknown launchd resource: {name}"
        );
        ensure!(!self.0.contains_key(name), "repeated resource: {name}");
        self.0.insert(name, value);
        Ok(())
    }
}

pub(super) fn render(
    label: &str,
    program_arguments: &[&str],
    owner: &str,
    seats: &str,
    run_at_load: bool,
    soft: Option<&Limits<'_>>,
    hard: Option<&Limits<'_>>,
) -> Result<String> {
    let label = xml(label)?;
    let owner_socket = socket(&xml(owner)?);
    let seats_socket = socket(&xml(seats)?);
    let mut plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN"
    "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key><string>{label}</string>
    <key>ProgramArguments</key>
    <array>
"#
    );
    for argument in program_arguments {
        writeln!(plist, "        <string>{}</string>", xml(argument)?)?;
    }
    write!(
        plist,
        r#"    </array>
    <key>Sockets</key>
    <dict>
        <key>OwnerDoor</key>{owner_socket}
        <key>SeatsDoor</key>{seats_socket}
    </dict>
    <key>RunAtLoad</key><{run_at_load}/>
    <key>LimitLoadToSessionType</key><string>Aqua</string>
"#
    )?;
    write_limits(&mut plist, "SoftResourceLimits", soft)?;
    write_limits(&mut plist, "HardResourceLimits", hard)?;
    plist.push_str("</dict>\n</plist>\n");
    Ok(plist)
}

fn write_limits(plist: &mut String, key: &str, limits: Option<&Limits<'_>>) -> Result<()> {
    let Some(limits) = limits else {
        return Ok(());
    };
    writeln!(plist, "    <key>{key}</key>\n    <dict>")?;
    for (name, value) in &limits.0 {
        writeln!(plist, "        <key>{name}</key><integer>{value}</integer>")?;
    }
    plist.push_str("    </dict>\n");
    Ok(())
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
