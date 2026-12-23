// PORTED FROM crates/oneiron/src/booking/companion_preset/preset.rs, companion_preset/proposal.rs lines 228 to 285 and companion_preset/tap.rs lines 80 to 134 @ fc850abbb26
//! The friend-hangout preset: a shortlist from the same solver, taps by the invited, and the group's answer as the
//! highest-ranked choice every invited participant tapped. No event, no invitation, no deposit.
//!
//! The proposal's rows, its tokens and the re-solve before a soft confirm are the spine's.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::civil_time::CivilWall;
use crate::event_type::EventType;
use crate::refusal::BookingRefusal;
use crate::solver::RankedSlot;

pub const COMPANION_PRESET_SCHEMA_VERSION: u8 = 1;
pub const MAX_PRESET_ID_BYTES: usize = 64;
/// How many choices one proposal offers when the preset names none: a shortlist, not a poll.
pub const DEFAULT_PROPOSAL_MAX_CHOICES: u16 = 5;
pub const FRIEND_HANGOUT_PRESET_ID: &str = "booking.companion.friend_hangout.v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalCarrier {
    MessageLink,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompanionConfirmationMode {
    SoftViaCompanion,
}

/// A preset's row: behaviour only, no id of an entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompanionPresetSeed {
    pub id: String,
    pub carrier: ProposalCarrier,
    pub confirmation: CompanionConfirmationMode,
    pub personal_hours: bool,
    pub generous_flex: bool,
    pub email_otp_enabled: bool,
    pub group_intersection: bool,
    #[serde(default = "default_proposal_max_choices")]
    pub max_choices: u16,
}

const fn default_proposal_max_choices() -> u16 {
    DEFAULT_PROPOSAL_MAX_CHOICES
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompanionPresetManifest {
    version: u8,
    preset: CompanionPresetSeed,
}

fn refused(detail: String) -> BookingRefusal {
    BookingRefusal::InvalidConfig(detail)
}

/// Reads a preset manifest and checks it against the event type it runs the solver on. A flag this preset cannot
/// honour is refused, never ignored: only the intersection of taps aggregates, there is no code step, a generous
/// flex pool needs flex windows, and a proposal needs one choice.
///
/// # Errors
/// `InvalidConfig` naming the rule.
pub fn read_companion_preset(json: &[u8], event_type: &EventType, max_lengths: usize) -> Result<CompanionPresetSeed, BookingRefusal> {
    let manifest: CompanionPresetManifest =
        serde_json::from_slice(json).map_err(|error| refused(format!("companion preset does not parse: {error}")))?;
    if manifest.version != COMPANION_PRESET_SCHEMA_VERSION {
        return Err(refused(format!(
            "companion preset version must be {COMPANION_PRESET_SCHEMA_VERSION}, got {}",
            manifest.version
        )));
    }
    let seed = manifest.preset;
    if seed.id.is_empty() || seed.id.len() > MAX_PRESET_ID_BYTES {
        return Err(refused(format!("companion preset id must be 1..={MAX_PRESET_ID_BYTES} bytes")));
    }
    if !seed.id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')) {
        return Err(refused("companion preset id must use only ASCII alnum, '.', '_', or '-'".to_owned()));
    }
    event_type.validate(max_lengths)?;
    if !seed.group_intersection {
        return Err(refused("companion presets aggregate taps as the authorized intersection only".to_owned()));
    }
    if seed.email_otp_enabled {
        return Err(refused("companion presets carry no email OTP step".to_owned()));
    }
    if seed.generous_flex && event_type.flex_windows.is_empty() {
        return Err(refused("companion preset declares generous flex but its configuration has no flex windows".to_owned()));
    }
    if seed.max_choices == 0 {
        return Err(refused("companion preset max_choices must offer at least one choice".to_owned()));
    }
    Ok(seed)
}

/// One choice of a proposal: its number, its exact slot and its label.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProposalChoice {
    pub id: u16,
    pub slot: RankedSlot,
    pub label: String,
}

/// The shortlist a proposal freezes: by rank, then start; at most `max_choices`; numbered from 0.
#[must_use]
pub fn curated_shortlist(slots: &[RankedSlot], visitor_tz: &str, max_choices: u16, zones: &dyn CivilWall) -> Vec<ProposalChoice> {
    let mut ordered = slots.to_vec();
    ordered.sort_by(|left, right| right.rank.total_cmp(&left.rank).then(left.start_utc.cmp(&right.start_utc)));
    ordered.truncate(usize::from(max_choices));
    ordered
        .into_iter()
        .zip(0_u16..)
        .map(|(slot, id)| ProposalChoice { id, label: choice_label(&slot, visitor_tz, zones), slot })
        .collect()
}

/// `2026-10-30 14:00-14:30 Asia/Tokyo`, or with both dates when it crosses midnight. A zone the tables do not know
/// labels the slot in UTC: no proposal is refused for its label.
#[must_use]
pub fn choice_label(slot: &RankedSlot, visitor_tz: &str, zones: &dyn CivilWall) -> String {
    let walls = |zone: &str| Some((zones.civil(slot.start_utc, zone).ok()?, zones.civil(slot.end_utc, zone).ok()?));
    let Some((zone, (start, end))) =
        walls(visitor_tz).map(|walls| (visitor_tz, walls)).or_else(|| walls("UTC").map(|walls| ("UTC", walls)))
    else {
        return format!("{}-{} UTC", slot.start_utc, slot.end_utc);
    };
    let day = format!("{:04}-{:02}-{:02}", start.year, start.month, start.day);
    let end_day = format!("{:04}-{:02}-{:02}", end.year, end.month, end.day);
    if day == end_day {
        format!("{day} {:02}:{:02}-{:02}:{:02} {zone}", start.hour, start.minute, end.hour, end.minute)
    } else {
        format!("{day} {:02}:{:02}-{end_day} {:02}:{:02} {zone}", start.hour, start.minute, end.hour, end.minute)
    }
}

/// The choices every invited participant tapped, highest rank first, then by number. Taps of anyone not invited
/// count for nothing; with no invited tap there is no answer. `invited` and the tap keys are the participants'
/// token digests.
#[must_use]
pub fn agreed_choices<K: Ord>(
    choices: &[ProposalChoice],
    invited: &BTreeSet<K>,
    taps_by_participant: &BTreeMap<K, BTreeSet<u16>>,
) -> Vec<ProposalChoice> {
    let mut authorized = taps_by_participant.iter().filter(|(participant, _)| invited.contains(*participant)).map(|(_, taps)| taps);
    let Some(first) = authorized.next() else {
        return Vec::new();
    };
    let common = authorized.fold(first.clone(), |common, taps| common.intersection(taps).copied().collect());
    let mut chosen: Vec<ProposalChoice> = choices.iter().filter(|choice| common.contains(&choice.id)).cloned().collect();
    chosen.sort_by(|left, right| right.slot.rank.total_cmp(&left.slot.rank).then(left.id.cmp(&right.id)));
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::civil_time::test_zones::TestZones;
    use crate::event_type::tests::{event_type, every_day, host};

    fn slot(start_utc: u64, rank: f32) -> RankedSlot {
        RankedSlot { start_utc, end_utc: start_utc + 1_800, rank }
    }

    fn manifest(body: &str) -> Vec<u8> {
        format!(r#"{{"version":1,"preset":{{"id":"booking.companion.friend_hangout.v1","carrier":"message_link","confirmation":"soft_via_companion","personal_hours":true,{body}}}}}"#).into_bytes()
    }

    #[test]
    fn a_preset_flag_it_cannot_honour_is_refused_not_ignored() {
        let row = event_type(vec![host("host-a", "UTC", every_day(540, 660))]);
        let good = manifest(r#""generous_flex":false,"email_otp_enabled":false,"group_intersection":true"#);
        assert_eq!(
            read_companion_preset(&good, &row, usize::MAX)
                .unwrap()
                .max_choices,
            DEFAULT_PROPOSAL_MAX_CHOICES
        );
        for (body, expected) in [
            (r#""generous_flex":false,"email_otp_enabled":false,"group_intersection":false"#, "intersection"),
            (r#""generous_flex":false,"email_otp_enabled":true,"group_intersection":true"#, "OTP"),
            (r#""generous_flex":true,"email_otp_enabled":false,"group_intersection":true"#, "flex"),
            (r#""generous_flex":false,"email_otp_enabled":false,"group_intersection":true,"max_choices":0"#, "max_choices"),
            (r#""generous_flex":false,"email_otp_enabled":false,"group_intersection":true,"extra":1"#, "parse"),
        ] {
            let refusal = read_companion_preset(&manifest(body), &row, usize::MAX)
                .unwrap_err()
                .to_string();
            assert!(refusal.contains(expected), "{refusal} for {expected}");
        }
    }

    #[test]
    fn the_shortlist_is_by_rank_then_start_and_labels_cross_midnight() {
        let choices = curated_shortlist(&[slot(3_600, 0.5), slot(0, 1.0), slot(1_800, 0.5)], "UTC", 2, &TestZones);
        assert_eq!(choices.iter().map(|choice| (choice.id, choice.slot.start_utc)).collect::<Vec<_>>(), vec![(0, 0), (1, 1_800)]);
        assert_eq!(choices[0].label, "1970-01-01 00:00-00:30 UTC");
        let late = RankedSlot { start_utc: 86_400 - 900, end_utc: 86_400 + 900, rank: 0.5 };
        assert_eq!(choice_label(&late, "Nowhere/Else", &TestZones), "1970-01-01 23:45-1970-01-02 00:15 UTC");
    }

    #[test]
    fn the_answer_is_what_every_invited_participant_tapped_and_strangers_count_for_nothing() {
        let choices = curated_shortlist(&[slot(0, 0.5), slot(1_800, 1.0), slot(3_600, 0.5)], "UTC", 3, &TestZones);
        let invited: BTreeSet<&str> = ["ana", "ben"].into_iter().collect();
        let mut taps: BTreeMap<&str, BTreeSet<u16>> = BTreeMap::new();
        taps.insert("ana", [0, 1, 2].into_iter().collect());
        taps.insert("ben", [0, 2].into_iter().collect());
        taps.insert("stranger", BTreeSet::new());
        let agreed = agreed_choices(&choices, &invited, &taps);
        assert_eq!(agreed.iter().map(|choice| choice.slot.start_utc).collect::<Vec<_>>(), vec![1_800, 3_600]);
        assert!(agreed_choices(&choices, &BTreeSet::new(), &taps).is_empty());
    }
}
