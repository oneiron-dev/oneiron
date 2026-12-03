// COPIED FROM crates/oneiron/src/calendar/ics/parse.rs @ fc850abbb26
//! ICS feed parse half (CAL-02, ONE-1784): RFC 5545 bytes into calendar-owned rows.

mod properties;
pub use properties::ParsedCalendarProperties;

use crate::calendar_error::CalendarError;
use crate::claim_values::CalendarBusyTransparency;

/// One parsed VEVENT, in calendar-owned types only.
///
/// `summary`, `description`, and `cancelled` extend the keystone skeleton:
/// the runner needs the summary to name the minted EVENT, the description to
/// build the CAL-09 safeguard's inbound body, and
/// the cancelled flag to write `calendar.status` with basis
/// `imported_cancel` and the pre-start cancellation outcome. The three fields
/// are a deliberate CAL-02 amendment to that skeleton, not an accidental
/// widening of the parsed surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedVEvent {
    /// Original calendar semantics, before UTC conversion.
    pub properties: ParsedCalendarProperties,
    /// VEVENT `UID` — the cross-calendar identity the passport index keys on.
    pub uid: String,
    /// VEVENT `SEQUENCE`, defaulting to 0 when absent.
    pub sequence: u32,
    /// The core's content hash (`file_hash`, BLAKE3) over the canonical VEVENT representation (see module docs);
    /// the old code took SHA-256: one hashing mechanism, the core's.
    pub content_hash: [u8; 32],
    /// `DTSTART` as UTC seconds, when the feed expressed a convertible time.
    pub starts_at_utc: Option<u64>,
    /// `DTEND` as UTC seconds, when the feed expressed a convertible time.
    pub ends_at_utc: Option<u64>,
    /// Busy transparency normalized from `TRANSP` at parse time.
    pub busy_transparency: CalendarBusyTransparency,
    /// Deterministic re-rendering of the VEVENT's own properties in source
    /// order (nested components such as `VALARM` excluded). Provenance only —
    /// the authoritative raw bytes live in the feed's blob archive.
    pub raw_component: Vec<u8>,
    /// `SUMMARY`, decoded once by the parser, when present.
    pub summary: Option<String>,
    /// `DESCRIPTION`, decoded once by the parser, when present.
    pub description: Option<String>,
    /// An explicit cancellation as sent by the feed: the VEVENT's own
    /// `STATUS:CANCELLED`, or `METHOD:CANCEL` on the VCALENDAR carrying it.
    pub cancelled: bool,
}

/// A completely parsed feed: every VEVENT in document order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedIcsFeed {
    /// All VEVENTs, in the order the feed carried them.
    pub events: Vec<ParsedVEvent>,
}

/// Parses one complete `.ics` feed body.
///
/// Strict by design: the input must be UTF-8, wrapped in `BEGIN:VCALENDAR` …
/// `END:VCALENDAR`, and fully parseable once RFC 5545 line folding is undone.
/// Every VEVENT must carry a non-empty `UID`, and any present `SEQUENCE`,
/// `DTSTART`, or `DTEND` must be well-formed — a feed the adapter cannot read
/// completely fails as one typed error rather than diffing as a partial
/// feed, so a parse failure can never be read as event removal. Component
/// names match case-insensitively, so every VEVENT the feed carries, under any
/// spelling, is in the present set the absence sweep reads.
///
/// # Errors
///
/// [`CalendarError::IcsParse`] on any structural or field-level failure, and
/// the CAL-01 border errors ([`CalendarError::UnknownTimeZone`],
/// [`CalendarError::InvalidWallTime`], [`CalendarError::NonexistentWallTime`])
/// for `TZID`-parametrized times.
pub fn parse_ics_feed(input: &[u8]) -> Result<ParsedIcsFeed, CalendarError> {
    let mut feed = parse_ics_feed_in_text_order(input)?;
    feed.events.sort_by_key(|event| event.properties.recurrence_id_utc.is_some());
    Ok(feed)
}

/// [`parse_ics_feed`] before its sort: the events in the order the text carries them, so that a caller can pair each
/// with its own lines of the text (not in the old code: the kept text of an event is this build's).
pub fn parse_ics_feed_in_text_order(input: &[u8]) -> Result<ParsedIcsFeed, CalendarError> {
    let text = std::str::from_utf8(input).map_err(|_| ics_parse("feed body is not valid UTF-8"))?;
    let unfolded = unfold_within_bounds(text)?;
    let trimmed = unfolded.trim();
    let starts = trimmed
        .get(..BEGIN_VCALENDAR.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(BEGIN_VCALENDAR));
    let ends = trimmed
        .get(trimmed.len().saturating_sub(END_VCALENDAR.len())..)
        .is_some_and(|tail| tail.eq_ignore_ascii_case(END_VCALENDAR));
    if !starts || !ends {
        return Err(ics_parse("feed body is not a complete VCALENDAR document"));
    }
    let roots = icalendar::parser::read_components(&unfolded)
        .map_err(|message| ics_parse(&format!("feed body did not parse: {message}")))?;

    let mut events = Vec::new();
    let mut seen_uids = std::collections::HashSet::new();
    for calendar in roots.iter().filter(|root| is_named(root, "VCALENDAR")) {
        let method_cancel = calendar.properties.iter().any(|prop| {
            prop.name.as_str().eq_ignore_ascii_case("METHOD")
                && prop.val.as_str().trim().eq_ignore_ascii_case("CANCEL")
        });
        let calendar_zone = calendar_timezone(calendar);
        for component in calendar
            .components
            .iter()
            .filter(|component| is_named(component, "VEVENT"))
        {
            let event = parse_vevent(component, method_cancel, calendar_zone)?;
            // A duplicated UID would attach two live passports for the same
            // (system, uid) — the one-live law fails closed at parse.
            if !seen_uids.insert((event.uid.clone(), event.properties.recurrence_id_utc)) {
                return Err(ics_parse("feed carries a duplicate VEVENT UID"));
            }
            events.push(event);
        }
    }
    Ok(ParsedIcsFeed { events })
}

/// The largest calendar text a parse takes: the outside chooses its size, so the pack bounds it (not in the old
/// code; the spine may make it a Setting's default).
pub const MAX_ICS_BYTES: usize = 32 * 1024 * 1024;

/// The deepest nesting of `BEGIN` blocks a parse takes (VCALENDAR, VEVENT, VALARM is three): the parser recurses
/// once for each level, so the outside would otherwise choose the depth of its stack (not in the old code).
pub const MAX_ICS_NESTING: usize = 8;

/// RFC 5545 unfolding, as the parser does it, after the size ceiling; then the nesting ceiling in one pass over
/// the unfolded lines. Every parse of outside calendar text in this module starts here.
pub(crate) fn unfold_within_bounds(text: &str) -> Result<String, CalendarError> {
    if text.len() > MAX_ICS_BYTES {
        return Err(ics_parse("calendar text is larger than the pack takes"));
    }
    let unfolded = icalendar::parser::unfold(text);
    let mut depth = 0_usize;
    for line in unfolded.lines() {
        let line = line.trim_start().as_bytes();
        if line.get(..6).is_some_and(|head| head.eq_ignore_ascii_case(b"BEGIN:")) {
            depth += 1;
            if depth > MAX_ICS_NESTING {
                return Err(ics_parse("calendar text nests deeper than the pack takes"));
            }
        } else if line.get(..4).is_some_and(|head| head.eq_ignore_ascii_case(b"END:")) {
            depth = depth.saturating_sub(1);
        }
    }
    Ok(unfolded)
}

const BEGIN_VCALENDAR: &str = "BEGIN:VCALENDAR";
const END_VCALENDAR: &str = "END:VCALENDAR";

/// The longest calendar zone name a VCALENDAR's `X-WR-TIMEZONE` gives.
const MAX_CALENDAR_ZONE_BYTES: usize = 64;

/// The zone a VCALENDAR names its own (`X-WR-TIMEZONE`, under any
/// spelling), which places its all-day days (fix list row 17868), when it
/// is a plain zone name ([`plain_zone_name`]). So the name can head a
/// rendered resource again as it is. `None` when it names none, or
/// anything else.
pub(super) fn calendar_timezone<'c>(
    calendar: &'c icalendar::parser::Component<'_>,
) -> Option<&'c str> {
    calendar
        .properties
        .iter()
        .find(|prop| prop.name.as_str().eq_ignore_ascii_case("X-WR-TIMEZONE"))
        .and_then(|prop| plain_zone_name(prop.val.as_str()))
}

/// The parameter that marks an `X-WR-TIMEZONE` as a CalDAV collection's
/// zone the engine wrote into a resource that names none (fix list row
/// 19192), never a zone the resource names its own.
const COLLECTION_ZONE_PARAM: &str = "X-ONEIRON-ZONE-SOURCE";

/// That parameter's one value.
const COLLECTION_ZONE_PARAM_VALUE: &str = "COLLECTION";

/// Whether the first `X-WR-TIMEZONE` of `calendar`, the one
/// [`calendar_timezone`] reads, is a collection's zone the engine wrote in
/// ([`push_collection_zone_line`]) rather than one the resource names.
pub(super) fn zone_from_collection(calendar: &icalendar::parser::Component<'_>) -> bool {
    calendar
        .properties
        .iter()
        .find(|prop| prop.name.as_str().eq_ignore_ascii_case("X-WR-TIMEZONE"))
        .is_some_and(|prop| {
            prop.params.iter().any(|param| {
                param
                    .key
                    .as_str()
                    .eq_ignore_ascii_case(COLLECTION_ZONE_PARAM)
                    && param.val.as_ref().is_some_and(|value| {
                        value
                            .as_str()
                            .eq_ignore_ascii_case(COLLECTION_ZONE_PARAM_VALUE)
                    })
            })
        })
}

/// Appends the content line that writes a CalDAV collection's `zone` into a
/// VCALENDAR (fix list row 19192), ended by `line_end`: an `X-WR-TIMEZONE`
/// that every parse reads like any other, marked so that a later write or
/// pull tells it from a zone the resource names its own and gives the
/// resource the collection's zone as it is then.
pub fn push_collection_zone_line(out: &mut String, zone: &str, line_end: &str) {
    out.push_str("X-WR-TIMEZONE;");
    out.push_str(COLLECTION_ZONE_PARAM);
    out.push('=');
    out.push_str(COLLECTION_ZONE_PARAM_VALUE);
    out.push(':');
    out.push_str(zone);
    out.push_str(line_end);
}

/// `zone`, trimmed, when it is a plain zone name: ASCII letters, digits,
/// spaces and `/_+-.`, at most 64 bytes. The one rule every calendar zone
/// name crosses, whether a VCALENDAR or a CalDAV collection gives it (fix
/// list rows 17868 and 19192). `None` for anything else.
pub fn plain_zone_name(zone: &str) -> Option<&str> {
    let zone = zone.trim();
    (!zone.is_empty()
        && zone.len() <= MAX_CALENDAR_ZONE_BYTES
        && zone
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"/_+-. ".contains(&byte)))
    .then_some(zone)
}

/// The zone the VCALENDAR in `input` that carries the VEVENT `uid` names
/// its own (`X-WR-TIMEZONE`), the zone [`parse_ics_feed`] gives that
/// calendar's all-day events (fix list row 17868); `None` when that
/// calendar names none, no calendar carries `uid`, or `input` does not
/// parse. A feed of several calendars gives each event its own calendar's.
/// A collection's zone the engine wrote in is not the calendar's own (fix
/// list row 19192): `None` for it, so a write takes the collection's zone as
/// it is now.
pub fn ics_calendar_timezone(input: &[u8], uid: &str) -> Option<String> {
    let text = std::str::from_utf8(input).ok()?;
    let unfolded = unfold_within_bounds(text).ok()?;
    let roots = icalendar::parser::read_components(&unfolded).ok()?;
    roots
        .iter()
        .filter(|root| is_named(root, "VCALENDAR"))
        .find(|calendar| carries_uid(calendar, uid))
        .filter(|calendar| !zone_from_collection(calendar))
        .and_then(calendar_timezone)
        .map(str::to_owned)
}

/// The value of every `name` property (under any spelling) of each VCALENDAR
/// in `input` that carries the VEVENT `uid`, in document order: a
/// calendar's own property, which no VEVENT hash reads. A resource may split
/// one UID's VEVENTs across several VCALENDARs, so every one that carries
/// `uid` gives its values. `None` when no calendar carries `uid` or `input`
/// does not parse.
pub fn ics_calendar_property_values(
    input: &[u8],
    uid: &str,
    name: &str,
) -> Option<Vec<String>> {
    let text = std::str::from_utf8(input).ok()?;
    let unfolded = unfold_within_bounds(text).ok()?;
    let roots = icalendar::parser::read_components(&unfolded).ok()?;
    let mut values: Option<Vec<String>> = None;
    for calendar in roots
        .iter()
        .filter(|root| is_named(root, "VCALENDAR") && carries_uid(root, uid))
    {
        values.get_or_insert_with(Vec::new).extend(
            calendar
                .properties
                .iter()
                .filter(|prop| prop.name.as_str().eq_ignore_ascii_case(name))
                .map(|prop| prop.val.as_str().to_owned()),
        );
    }
    values
}

/// Whether `calendar` carries a VEVENT whose UID is `uid`.
fn carries_uid(calendar: &icalendar::parser::Component<'_>, uid: &str) -> bool {
    calendar.components.iter().any(|component| {
        is_named(component, "VEVENT")
            && component
                .find_prop("UID")
                .is_some_and(|prop| prop.val.as_str() == uid)
    })
}

/// Whether `component` is named `name` under any ASCII spelling (RFC 5545
/// names are case-insensitive).
pub(super) fn is_named(component: &icalendar::parser::Component<'_>, name: &str) -> bool {
    component.name.as_str().eq_ignore_ascii_case(name)
}

/// What one invitation's ICS actually says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InviteIcsIdentity {
    /// The VCALENDAR `METHOD`, as written.
    pub method: String,
    /// The single VEVENT's UID, decoded once by the parser.
    pub uid: String,
    /// The single VEVENT's SEQUENCE (absent reads as 0).
    pub sequence: u32,
    /// The ORGANIZER address without its `mailto:` scheme.
    pub organizer: String,
}

/// Extracts one invitation's actual identity using the existing ICS parser.
///
/// An invite is read strictly, in the shape the emitter writes: exactly one
/// VCALENDAR carrying exactly one VEVENT and nothing else, upper-case names
/// throughout, and one METHOD, UID, ORGANIZER and at most one SEQUENCE. The
/// transport sends these bytes whole, so a second calendar, a second event
/// under any spelling, or a repeated identity property is refused rather
/// than shipped beside the event that was checked. Folded lines are unfolded
/// first, so the identity read is the one the delivered bytes denote.
pub fn invite_identity(input: &[u8]) -> Result<InviteIcsIdentity, CalendarError> {
    let text = std::str::from_utf8(input).map_err(|_| ics_parse("invite is not UTF-8"))?;
    let unfolded = unfold_within_bounds(text)?;
    let roots = icalendar::parser::read_calendar_simple(&unfolded)
        .map_err(|_| ics_parse("invite did not parse"))?;
    let [calendar] = roots.as_slice() else {
        return Err(ics_parse("invite must be exactly one VCALENDAR"));
    };
    if calendar.name.as_str() != "VCALENDAR" || !names_are_upper_case(calendar) {
        return Err(ics_parse("invite names must be upper-case iCalendar names"));
    }
    let [event] = calendar.components.as_slice() else {
        return Err(ics_parse(
            "invite must carry exactly one VEVENT and nothing else",
        ));
    };
    if event.name.as_str() != "VEVENT" || nests_a_vevent(event) {
        return Err(ics_parse(
            "invite must carry exactly one VEVENT and nothing else",
        ));
    }
    let method = single_prop(&calendar.properties, "METHOD")?
        .ok_or_else(|| ics_parse("invite has no METHOD"))?
        .val
        .as_str()
        .trim()
        .to_owned();
    single_prop(&event.properties, "UID")?;
    single_prop(&event.properties, "SEQUENCE")?;
    let organizer = single_prop(&event.properties, "ORGANIZER")?
        .ok_or_else(|| ics_parse("invite has no organizer"))?
        .val
        .as_str()
        .trim();
    let organizer = organizer
        .strip_prefix("mailto:")
        .or_else(|| organizer.strip_prefix("MAILTO:"))
        .unwrap_or(organizer);
    if organizer.is_empty() {
        return Err(ics_parse("invite has an empty organizer"));
    }
    Ok(InviteIcsIdentity {
        method,
        uid: required_uid(event)?,
        sequence: vevent_sequence(event)?,
        organizer: organizer.to_owned(),
    })
}

/// Whether a VEVENT sits anywhere below `component`.
fn nests_a_vevent(component: &icalendar::parser::Component<'_>) -> bool {
    component
        .components
        .iter()
        .any(|child| child.name.as_str() == "VEVENT" || nests_a_vevent(child))
}

/// The one property named `name`, or none; a repeat is refused.
fn single_prop<'c, 'a>(
    properties: &'c [icalendar::parser::Property<'a>],
    name: &str,
) -> Result<Option<&'c icalendar::parser::Property<'a>>, CalendarError> {
    let mut matching = properties.iter().filter(|prop| prop.name.as_str() == name);
    let first = matching.next();
    if matching.next().is_some() {
        return Err(ics_parse("invite repeats an identity property"));
    }
    Ok(first)
}

/// Whether every component and property name below `component` is written
/// upper-case, as the emitter writes them, so exact-name reads see them all.
fn names_are_upper_case(component: &icalendar::parser::Component<'_>) -> bool {
    let upper = |name: &str| !name.bytes().any(|byte| byte.is_ascii_lowercase());
    upper(component.name.as_str())
        && component
            .properties
            .iter()
            .all(|prop| upper(prop.name.as_str()))
        && component.components.iter().all(names_are_upper_case)
}

/// Parses one VEVENT parser component into the calendar-owned row.
///
/// The pinned parser has already decoded every TEXT value once, so `UID`,
/// `SUMMARY`, and `DESCRIPTION` are read as it returns them; decoding again
/// would turn a literal backslash sequence into different content.
///
/// An all-day VEVENT that names no zone of its own takes `calendar_zone`,
/// the zone of the calendar carrying it (fix list row 17868): its dates
/// stay dates, and the zone, a `calendar.tz` claim, places its days. The
/// zone it takes is event content, so a calendar that changes zone changes
/// its all-day events.
fn parse_vevent(
    component: &icalendar::parser::Component<'_>,
    method_cancel: bool,
    calendar_zone: Option<&str>,
) -> Result<ParsedVEvent, CalendarError> {
    let uid = required_uid(component)?;
    let sequence = vevent_sequence(component)?;
    let starts_at_utc = optional_datetime_prop(component, "DTSTART")?;
    let ends_at_utc = optional_datetime_prop(component, "DTEND")?;
    let busy_transparency = CalendarBusyTransparency::from_ics_transp(
        component.find_prop("TRANSP").map(|prop| prop.val.as_str()),
    );
    let cancelled = method_cancel
        || component
            .find_prop("STATUS")
            .is_some_and(|prop| prop.val.as_str().trim().eq_ignore_ascii_case("CANCELLED"));
    let summary = component
        .find_prop("SUMMARY")
        .map(|prop| prop.val.as_str().to_owned());
    let description = component
        .find_prop("DESCRIPTION")
        .map(|prop| prop.val.as_str().to_owned());

    let mut properties = properties::parse(component)?;
    let inherited = calendar_zone.filter(|_| {
        properties.time_kind == Some(crate::claim_values::CalendarTimeKind::AllDay)
            && properties.timezone.is_none()
    });
    if let Some(zone) = inherited {
        properties.timezone = Some(zone.to_owned());
    }

    Ok(ParsedVEvent {
        properties,
        content_hash: canonical_vevent_hash(component, method_cancel, inherited),
        raw_component: render_raw_component(component),
        uid,
        sequence,
        starts_at_utc,
        ends_at_utc,
        busy_transparency,
        summary,
        description,
        cancelled,
    })
}

/// Reads the VEVENT SEQUENCE; an absent one is 0.
fn vevent_sequence(component: &icalendar::parser::Component<'_>) -> Result<u32, CalendarError> {
    match component.find_prop("SEQUENCE") {
        None => Ok(0),
        Some(prop) => prop
            .val
            .as_str()
            .trim()
            .parse::<u32>()
            .map_err(|_| ics_parse("VEVENT SEQUENCE is not an unsigned integer")),
    }
}

/// Reads the required VEVENT UID as the parser decoded it, so a literal
/// backslash in the UID stays in the passport and invite identity.
fn required_uid(component: &icalendar::parser::Component<'_>) -> Result<String, CalendarError> {
    let prop = component
        .find_prop("UID")
        .ok_or_else(|| ics_parse("VEVENT is missing its UID"))?;
    let value = prop.val.as_str().to_owned();
    if value.is_empty() {
        return Err(ics_parse("VEVENT carries an empty UID"));
    }
    Ok(value)
}

/// Converts an optional date-time property to UTC seconds.
///
/// `None` in, `None` out. A floating wall time (no `Z` suffix, no `TZID`)
/// converts to `Ok(None)`: the adapter never guesses a zone, and the runner
/// distinguishes "no usable time" from "no property" only through the
/// property's presence, which the hash already covers.
fn optional_datetime_prop(
    component: &icalendar::parser::Component<'_>,
    name: &'static str,
) -> Result<Option<u64>, CalendarError> {
    let Some(prop) = component.find_prop(name) else {
        return Ok(None);
    };
    let fields = parse_datetime_fields(prop.val.as_str().trim())?;
    if fields.utc {
        return unix_seconds(&fields)
            .map(Some)
            .ok_or_else(|| ics_parse("VEVENT date-time is outside the supported UTC range"));
    }
    let tzid = prop.params.iter().find_map(|param| {
        if param.key.as_str().eq_ignore_ascii_case("TZID") {
            param
                .val
                .as_ref()
                .map(icalendar::parser::ParseString::as_str)
        } else {
            None
        }
    });
    let Some(tzid) = tzid else {
        // Floating time: no zone claim, no conversion.
        return Ok(None);
    };
    let wall = crate::tz::WallTime {
        y: fields.year,
        mo: fields.month,
        d: fields.day,
        h: fields.hour,
        mi: fields.minute,
        s: fields.second,
    };
    crate::tz::wall_to_utc(&wall, tzid.trim_matches('"')).map(Some)
}

/// The parsed scalar fields of one RFC 5545 date-time value.
struct DateTimeFields {
    year: i32,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
    /// The `Z` suffix: the value is already a UTC instant.
    utc: bool,
}

/// Parses `YYYYMMDD`, `YYYYMMDDTHHMMSS`, and `YYYYMMDDTHHMMSSZ`.
fn parse_datetime_fields(value: &str) -> Result<DateTimeFields, CalendarError> {
    let (body, utc) = match value.strip_suffix('Z') {
        Some(body) => (body, true),
        None => (value, false),
    };
    let digits = body.as_bytes();
    let (date, time) = match digits.len() {
        8 => (digits, &b"000000"[..]),
        15 if digits[8] == b'T' => (&digits[..8], &digits[9..]),
        _ => return Err(ics_parse("VEVENT date-time property is malformed")),
    };
    let all_digits = date.iter().chain(time.iter()).all(u8::is_ascii_digit);
    if !all_digits {
        return Err(ics_parse("VEVENT date-time property is malformed"));
    }
    let number = |bytes: &[u8]| -> i64 {
        bytes
            .iter()
            .fold(0_i64, |acc, b| acc * 10 + i64::from(b - b'0'))
    };
    let fields = DateTimeFields {
        year: i32::try_from(number(&date[0..4]))
            .map_err(|_| ics_parse("VEVENT date-time year is out of range"))?,
        month: u8::try_from(number(&date[4..6]))
            .map_err(|_| ics_parse("VEVENT date-time month is out of range"))?,
        day: u8::try_from(number(&date[6..8]))
            .map_err(|_| ics_parse("VEVENT date-time day is out of range"))?,
        hour: u8::try_from(number(&time[0..2]))
            .map_err(|_| ics_parse("VEVENT date-time hour is out of range"))?,
        minute: u8::try_from(number(&time[2..4]))
            .map_err(|_| ics_parse("VEVENT date-time minute is out of range"))?,
        second: u8::try_from(number(&time[4..6]))
            .map_err(|_| ics_parse("VEVENT date-time second is out of range"))?,
        utc,
    };
    // Structural range check, mirroring the calendar.wall_time claim's
    // storage-level bounds: day-of-month is not validated against the month
    // here either; the civil-existence check happens at conversion.
    if !(1..=12).contains(&fields.month)
        || !(1..=31).contains(&fields.day)
        || fields.hour > 23
        || fields.minute > 59
        || fields.second > 60
    {
        return Err(ics_parse("VEVENT date-time field is out of range"));
    }
    Ok(fields)
}

/// Days-from-civil UTC conversion for `...Z` values, kept local so this module
/// adds no second datetime dependency at the border; pre-epoch instants are
/// excluded by the `u64` image.
fn unix_seconds(fields: &DateTimeFields) -> Option<u64> {
    if fields.hour > 23 || fields.minute > 59 || fields.second > 59 {
        return None;
    }
    let days = days_from_civil(fields.year, fields.month, fields.day)?;
    let seconds = days
        .checked_mul(86_400)?
        .checked_add(i64::from(fields.hour) * 3_600)?
        .checked_add(i64::from(fields.minute) * 60)?
        .checked_add(i64::from(fields.second))?;
    u64::try_from(seconds).ok()
}

/// Days since 1970-01-01 for one proleptic-Gregorian date (Howard Hinnant's
/// algorithm), or `None` for a day its month does not have.
fn days_from_civil(year: i32, month: u8, day: u8) -> Option<i64> {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let month_days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if day == 0 || day > month_days {
        return None;
    }
    let month = i64::from(month);
    let adjusted_year = i64::from(year) - i64::from(month <= 2);
    let era = adjusted_year.div_euclid(400);
    let year_of_era = adjusted_year - era * 400;
    let month_prime = (month + 9) % 12;
    let day_of_year = (153 * month_prime + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    Some(era * 146_097 + day_of_era - 719_468)
}

/// The proleptic-Gregorian `(year, month, day)` for days since 1970-01-01,
/// the inverse of [`days_from_civil`].
fn civil_from_days(days: i64) -> Option<(i32, u8, u8)> {
    let shifted = days.checked_add(719_468)?;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    Some((
        i32::try_from(year).ok()?,
        u8::try_from(month).ok()?,
        u8::try_from(day).ok()?,
    ))
}

/// The deterministic canonical VEVENT representation the content hash covers.
///
/// One line per own property except `DTSTAMP` (a per-export timestamp that
/// would make the unchanged-skip path unreachable), each line
/// `NAME;PARAM=VALUE;…:VALUE` with parameters sorted by key, the lines sorted
/// lexicographically and joined by CRLF. Nested components (VALARM) are
/// excluded: reminders are not event content. Two feeds that agree on every
/// content property therefore hash equal regardless of property order, and
/// any content drift under an unchanged SEQUENCE still hashes differently —
/// the same-sequence-drift update path. A `METHOD:CANCEL` on the carrying
/// VCALENDAR is event content too and adds its own line, so a cancellation
/// that leaves the VEVENT untouched still reads as an update. So is the zone
/// an all-day VEVENT takes from its calendar (fix list row 17868), on a line
/// no property can write (a name never starts with `=`).
fn canonical_vevent(
    component: &icalendar::parser::Component<'_>,
    method_cancel: bool,
    inherited_zone: Option<&str>,
) -> Vec<u8> {
    let mut lines: Vec<String> = component
        .properties
        .iter()
        .filter(|prop| prop.name.as_str() != "DTSTAMP")
        .map(|prop| {
            let mut params: Vec<String> = prop
                .params
                .iter()
                .map(|param| match &param.val {
                    Some(value) => format!("{}={}", param.key.as_str(), value.as_str()),
                    None => param.key.as_str().to_owned(),
                })
                .collect();
            params.sort();
            let mut line = prop.name.as_str().to_owned();
            for param in &params {
                line.push(';');
                line.push_str(param);
            }
            line.push(':');
            line.push_str(prop.val.as_str());
            line
        })
        .collect();
    if method_cancel {
        lines.push("METHOD:CANCEL".to_owned());
    }
    if let Some(zone) = inherited_zone {
        lines.push(format!("=X-WR-TIMEZONE:{zone}"));
    }
    lines.sort();
    lines.join("\r\n").into_bytes()
}

/// The core's content hash over [`canonical_vevent`] (the old code took SHA-256).
fn canonical_vevent_hash(
    component: &icalendar::parser::Component<'_>,
    method_cancel: bool,
    inherited_zone: Option<&str>,
) -> [u8; 32] {
    core_pack_api::base::fingerprint::FileHasher::new()
        .update(&canonical_vevent(component, method_cancel, inherited_zone))
        .finish()
}

/// Renders the VEVENT's own properties in source order for provenance.
fn render_raw_component(component: &icalendar::parser::Component<'_>) -> Vec<u8> {
    let mut out = String::from("BEGIN:VEVENT\r\n");
    for prop in &component.properties {
        out.push_str(&prop.to_string());
    }
    out.push_str("END:VEVENT\r\n");
    out.into_bytes()
}

fn ics_parse(reason: &str) -> CalendarError {
    CalendarError::IcsParse {
        reason: reason.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = "BEGIN:VCALENDAR\r\n\
        VERSION:2.0\r\n\
        PRODID:-//oneiron//test//EN\r\n\
        BEGIN:VEVENT\r\n\
        UID:uid-1@example.com\r\n\
        DTSTAMP:20260805T100000Z\r\n\
        DTSTART:20260806T140000Z\r\n\
        DTEND:20260806T150000Z\r\n\
        SEQUENCE:3\r\n\
        SUMMARY:Design review\\, take 2\r\n\
        TRANSP:TRANSPARENT\r\n\
        END:VEVENT\r\n\
        END:VCALENDAR\r\n";

    #[test]
    fn calendar_text_past_the_nesting_ceiling_is_refused() {
        let deep = format!(
            "BEGIN:VCALENDAR\r\n{}{}END:VCALENDAR\r\n",
            "BEGIN:X\r\n".repeat(MAX_ICS_NESTING),
            "END:X\r\n".repeat(MAX_ICS_NESTING)
        );
        assert!(matches!(parse_ics_feed(deep.as_bytes()), Err(CalendarError::IcsParse { .. })));
        assert!(parse_ics_feed(FEED.as_bytes()).is_ok(), "the ordinary feed nests three deep and parses");
    }

    #[test]
    fn calendar_text_past_the_size_ceiling_is_refused() {
        let large = format!("{FEED}{}", " ".repeat(MAX_ICS_BYTES));
        assert!(matches!(parse_ics_feed(large.as_bytes()), Err(CalendarError::IcsParse { .. })));
    }

    #[test]
    fn duplicate_uid_fails_closed() {
        let duplicated = FEED.replace(
            "END:VEVENT\r\n",
            "END:VEVENT\r\nBEGIN:VEVENT\r\nUID:uid-1@example.com\r\nDTSTART:20260807T140000Z\r\nEND:VEVENT\r\n",
        );
        assert!(matches!(
            parse_ics_feed(duplicated.as_bytes()),
            Err(CalendarError::IcsParse { .. })
        ));
    }
}
