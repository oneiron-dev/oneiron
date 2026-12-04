// PORTED FROM crates/oneiron-server/src/voice_host/call_wording.rs @ fc850abbb26
//! The words a call with other people writes into its thread, and the line
//! the agent opens it with, all in this one place. These are the shipped
//! words of the declaration's files (the divider and the opening). A room
//! call with other people writes its own line after its start row: written,
//! not spoken, and only in a call with other people. Whether the line and
//! the opening are said at all is `voice.transcripts.announce`.

/// The row a call's thread shows where the call starts.
pub const CALL_STARTED: &str = "call with {name or number} · {time}";
/// The row it shows where the call ends.
pub const CALL_ENDED: &str = "call ended · {length}";
/// The divider's `{name or number}` when the caller's number is withheld.
pub const WITHHELD_NUMBER: &str = "a withheld number";
/// What another speaker's words are labelled with while no speaker match
/// names them.
pub const ANOTHER_SPEAKER: &str = "Another speaker";
/// The line a room call with other people writes after its start row.
pub const ROOM_ANNOUNCEMENT: &str = "This call is transcribed, like the rest of this room.";
/// The divider's `{name or number}` when a room call names no other member.
pub const ROOM_WITHOUT_NAMES: &str = "the room";
/// How many other members a room call's start row names before it counts
/// the rest.
pub const MAX_DIVIDER_NAMES: usize = 3;
/// What the agent says first on a call it answered.
pub const ANSWERED_ANNOUNCEMENT: &str = "Hello, this is {agent}, {owner}'s assistant. This call is transcribed.";
/// The same line when the vault names no owner.
pub const ANSWERED_ANNOUNCEMENT_UNNAMED_OWNER: &str = "Hello, this is {agent}, an assistant. This call is transcribed.";

/// The row where a call with `caller` (its normalised number; `None` when
/// withheld) starts at `started_at` (Unix seconds).
#[must_use]
pub fn call_started(caller: Option<&str>, started_at: u64) -> String {
    CALL_STARTED
        .replace("{name or number}", caller.unwrap_or(WITHHELD_NUMBER))
        .replace("{time}", &clock_minutes(started_at))
}

/// The row where a call that lasted `seconds` ends.
#[must_use]
pub fn call_ended(seconds: u64) -> String {
    CALL_ENDED.replace("{length}", &call_length(seconds))
}

/// What `agent` (its display name) says first on a call it answered for
/// `owner` (the owner's display name; `None` when the vault names none).
#[must_use]
pub fn answered_announcement(agent: &str, owner: Option<&str>) -> String {
    match owner {
        Some(owner) => ANSWERED_ANNOUNCEMENT.replace("{agent}", agent).replace("{owner}", owner),
        None => ANSWERED_ANNOUNCEMENT_UNNAMED_OWNER.replace("{agent}", agent),
    }
}

/// What the `ordinal`th unplaced speaker's words are labelled with, by
/// first-heard order in the call: "Another speaker", then "Another speaker
/// 2", and so on. Zero names the first, as one does.
#[must_use]
pub fn another_speaker(ordinal: usize) -> String {
    if ordinal <= 1 { ANOTHER_SPEAKER.to_owned() } else { format!("{ANOTHER_SPEAKER} {ordinal}") }
}

/// The row where a room call with `names` starts at `started_at` (Unix
/// seconds): the room's other members by name, at most three, then how many
/// more, or the room when none read.
#[must_use]
pub fn room_call_started(names: &[String], started_at: u64) -> String {
    let who = match names {
        [] => ROOM_WITHOUT_NAMES.to_owned(),
        [one] => one.clone(),
        [one, two] => format!("{one} and {two}"),
        [one, two, three] => format!("{one}, {two} and {three}"),
        _ => {
            let head = names[..MAX_DIVIDER_NAMES].join(", ");
            let more = names.len() - MAX_DIVIDER_NAMES;
            format!("{head} and {more} more")
        }
    };
    CALL_STARTED.replace("{name or number}", &who).replace("{time}", &clock_minutes(started_at))
}

/// `2026-11-16 00:31 UTC`: the call's start to the minute. Each row also
/// carries its own time, which a reader shows in the owner's zone.
fn clock_minutes(unix_seconds: u64) -> String {
    let days = unix_seconds / 86_400;
    let (year, month, day) = civil_from_days(days);
    let (hour, minute) = (unix_seconds / 3_600 % 24, unix_seconds / 60 % 60);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

/// The proleptic Gregorian date of `days` since 1970-01-01 (the old
/// `owner/stamp.rs` reading of a Unix time, by days).
fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

/// `4:07` under an hour, `1:02:07` from an hour.
fn call_length(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3_600, seconds / 60 % 60, seconds % 60);
    if hours == 0 { format!("{minutes}:{seconds:02}") } else { format!("{hours}:{minutes:02}:{seconds:02}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2026-11-16T00:31:00Z
    const AT: u64 = 1_794_789_060;

    #[test]
    fn the_divider_rows_fill_their_slots() {
        assert_eq!(call_started(Some("+15550100"), AT), "call with +15550100 · 2026-11-16 00:31 UTC");
        assert_eq!(call_started(None, AT), "call with a withheld number · 2026-11-16 00:31 UTC");
        assert_eq!(call_started(None, 0), "call with a withheld number · 1970-01-01 00:00 UTC");
        assert_eq!(call_started(None, 951_825_600), "call with a withheld number · 2000-02-29 12:00 UTC");
        assert_eq!(call_ended(247), "call ended · 4:07");
        assert_eq!(call_ended(3_727), "call ended · 1:02:07");
    }

    #[test]
    fn the_opening_names_the_agent_and_its_owner() {
        assert_eq!(
            answered_announcement("Agent One", Some("Owner Example")),
            "Hello, this is Agent One, Owner Example's assistant. This call is transcribed."
        );
        assert_eq!(answered_announcement("Agent One", None), "Hello, this is Agent One, an assistant. This call is transcribed.");
    }

    #[test]
    fn unplaced_speakers_number_by_first_heard() {
        assert_eq!(another_speaker(0), "Another speaker");
        assert_eq!(another_speaker(1), "Another speaker");
        assert_eq!(another_speaker(2), "Another speaker 2");
    }

    #[test]
    fn the_room_divider_names_at_most_three_other_members() {
        let names = |list: &[&str]| list.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
        assert_eq!(room_call_started(&[], AT), "call with the room · 2026-11-16 00:31 UTC");
        assert_eq!(room_call_started(&names(&["A"]), AT), "call with A · 2026-11-16 00:31 UTC");
        assert_eq!(room_call_started(&names(&["A", "B"]), AT), "call with A and B · 2026-11-16 00:31 UTC");
        assert_eq!(room_call_started(&names(&["A", "B", "C"]), AT), "call with A, B and C · 2026-11-16 00:31 UTC");
        assert_eq!(
            room_call_started(&names(&["A", "B", "C", "D"]), AT),
            "call with A, B, C and 1 more · 2026-11-16 00:31 UTC"
        );
        assert_eq!(ROOM_ANNOUNCEMENT, "This call is transcribed, like the rest of this room.");
    }
}
