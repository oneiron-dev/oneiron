//! Campaigns, their one program with its steps, and ladders.
//!
//! Old code: `crates/oneiron/src/campaign/surface/campaign.rs` (create, read, update, launch, archive) and
//! `enrollment/program.rs` (the stored doors of a program). The rules kept, by the ported `step_rules`: a name is
//! not blank and holds no control character; a put names the version its caller read; an archived campaign is
//! closed for edits; a program's steps are checked whole before any is written, each against its channel (FIX
//! 2774: a step names a channel a sending pack carries, and only a mail step carries a subject); the words a step
//! sends are filed with the step before any send and read again at the send (FIX 11513).

use super::member;
use super::rows::{self, entity_key};
use super::{Call, done, refuse};
use crate::forms::{CampaignAnswer, CampaignFields, CampaignId, CampaignLife, CampaignPut, CampaignRef, CampaignState, CampaignStored, CampaignView, LadderAnswer, LadderPut, ProgramAnswer, ProgramPut, ProgramReview, ProgramStored, StepStored, StepView};
use crate::step_rules::{EMAIL_CHANNEL, Lifecycle, ProgramDraft, StepBounds, StepDraft, StepOutbound, StepRefusal, check_name, check_program_draft, copy_unchanged, next_version, program_edits_open, require_current_version};
use crate::declaration::leans;
use crate::{keys, kinds, purposes, verbs, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{EntityId, NewRecord, RecordId, record_key};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey};

/// The most bytes one step's words may have: a ceiling that keeps the process alive, no policy.
pub const STEP_WORDS_CEILING_BYTES: usize = 1_048_576;

fn step_invalid(refusal: StepRefusal) -> Refusal {
    let word = if refusal == StepRefusal::VersionNotCurrent { words::STALE_VERSION } else { words::STEP_INVALID };
    refuse(word, refusal.reason())
}

fn lifecycle(state: CampaignState) -> Lifecycle {
    match state {
        CampaignState::Draft => Lifecycle::Draft,
        CampaignState::Launched => Lifecycle::Active,
        CampaignState::Paused => Lifecycle::Paused,
        CampaignState::Archived => Lifecycle::Archived,
    }
}

fn life_key(campaign: Id) -> RowKey {
    RowKey::new(kinds::TABLE_CAMPAIGN_LIFE, [campaign.to_stored().as_slice(), b"/life"].concat())
}

/// The campaign at `id` that the act's view gives: its row, its name, and its fields with its life.
pub(crate) fn load(call: &Call, id: Id) -> Result<(Row, String, CampaignStored), Refusal> {
    let read = || {
        let (row, name, fields) = rows::entity::<CampaignFields>(call, &kinds::CAMPAIGN, id)?;
        let life: CampaignLife = call.view.get(&life_key(id))?.read_in_form().ok()?;
        Some((row, name, CampaignStored { origin: fields.origin, state: life.state, paused_from: life.paused_from, version: life.version, launcher: life.launcher, ladder: fields.ladder, guide: fields.guide, brief: fields.brief, postal_address: fields.postal_address, marking: fields.marking }))
    };
    read().ok_or_else(|| refuse(words::NO_SUCH_CAMPAIGN, "no campaign with that id is shown here"))
}

/// The draft of a campaign's life row at the campaign's place.
fn life_draft(campaign: Id, place: Place, stored: &CampaignStored) -> Result<Draft, Refusal> {
    let life = CampaignLife { state: stored.state, paused_from: stored.paused_from, version: stored.version, launcher: stored.launcher };
    Draft::in_form(life_key(campaign), kinds::CAMPAIGN_LIFE, place, &life).map_err(|_| refuse(words::INPUT_UNREADABLE, "a campaign's life does not write in its stored form"))
}

fn program_origin(campaign: Id) -> Vec<u8> {
    rows::origin(&[b"program", &campaign.to_stored()])
}

/// The one program of a campaign, where one was put and is shown.
pub(crate) fn program(call: &Call, campaign: Id) -> Option<ProgramStored> {
    rows::entity(call, &kinds::PROGRAM, rows::entity_id(&kinds::PROGRAM, &program_origin(campaign))).map(|(_, _, stored)| stored)
}

/// One step with its row and its words as they read now.
pub(crate) fn step(call: &Call, id: Id) -> Option<(Row, StepStored, String)> {
    let (row, _, stored) = rows::entity::<StepStored>(call, &kinds::STEP, id)?;
    let words = call.core.memory().read_document(call.view, EntityId(id))?;
    Some((row, stored, words))
}

/// `crm.campaign.put`.
pub(crate) fn put(call: &Call, new: CampaignPut) -> Result<Answer, Refusal> {
    check_name(&new.name).map_err(step_invalid)?;
    for line in new.postal_address.iter().chain(&new.marking) {
        check_name(line).map_err(step_invalid)?;
    }
    let (place, stored) = match new.campaign {
        None => {
            require_current_version(0, new.seen_version).map_err(step_invalid)?;
            let origin = rows::origin(&[b"campaign", &call.cx.act.to_stored()]);
            (call.cx.place, CampaignStored { origin, state: CampaignState::Draft, paused_from: None, version: 1, launcher: None, ladder: new.ladder, guide: new.guide, brief: new.brief, postal_address: new.postal_address.clone(), marking: new.marking.clone() })
        }
        Some(id) => {
            let (row, _, before) = load(call, id)?;
            program_edits_open(lifecycle(before.state)).map_err(step_invalid)?;
            require_current_version(before.version, new.seen_version).map_err(step_invalid)?;
            (row.place, CampaignStored { version: next_version(before.version).map_err(step_invalid)?, ladder: new.ladder, guide: new.guide, brief: new.brief, postal_address: new.postal_address.clone(), marking: new.marking.clone(), ..before })
        }
    };
    if let Some(ladder) = stored.ladder {
        rows::ladder(call, ladder)?;
    }
    // The old "voice_guide_ref must name a NOTE": a guide is a note the act is shown.
    if stored.guide.is_some_and(|guide| call.core.memory().read_row(call.view, &record_key(RecordId(guide))).is_none_or(|row| row.kind != leans::NOTES_NOTE)) {
        return Err(refuse(words::STEP_INVALID, "a campaign's guide names a note that is shown here"));
    }
    // The entity with its own fields, and its life beside it, written FROM the entity this batch puts.
    let fields = CampaignFields { origin: stored.origin.clone(), ladder: stored.ladder, guide: stored.guide, brief: stored.brief, postal_address: stored.postal_address.clone(), marking: stored.marking.clone() };
    let (campaign, batch) = rows::put_entity(call, &kinds::CAMPAIGN, stored.origin.clone(), place, &new.name, &fields, None, Vec::new())?;
    let life = call.core.memory().put_table_row_in_batch(call.view, call.kind(&kinds::CAMPAIGN_LIFE), &call.writer(), life_draft(campaign, place, &stored)?, &[entity_key(campaign)], &batch)?;
    done(&CampaignAnswer { campaign, version: stored.version, state: stored.state }, batch.and(life))
}

/// `crm.campaign.pause`, `.resume`, `.archive`, `.launch`.
pub(crate) fn set_state(call: &Call, verb: &Name, named: CampaignRef) -> Result<Answer, Refusal> {
    let (row, _, before) = load(call, named.campaign)?;
    require_current_version(before.version, named.seen_version).map_err(step_invalid)?;
    program_edits_open(lifecycle(before.state)).map_err(step_invalid)?;
    let mut after = CampaignStored { version: next_version(before.version).map_err(step_invalid)?, ..before.clone() };
    if verb == &verbs::CAMPAIGN_PAUSE {
        if before.state != CampaignState::Paused {
            after.paused_from = Some(before.state);
        }
        after.state = CampaignState::Paused;
    } else if verb == &verbs::CAMPAIGN_RESUME {
        if before.state != CampaignState::Paused {
            return Err(refuse(words::NOT_LAUNCHED, "only a paused campaign is resumed"));
        }
        after.state = before.paused_from.unwrap_or(CampaignState::Draft);
        after.paused_from = None;
    } else if verb == &verbs::CAMPAIGN_ARCHIVE {
        after.state = CampaignState::Archived;
    } else {
        // The launch: from here its steps send. It names who launched.
        if before.state != CampaignState::Draft {
            return Err(refuse(words::NOT_LAUNCHED, "only a draft campaign is launched; a paused one is resumed"));
        }
        after.state = CampaignState::Launched;
        after.launcher = Some(call.cx.actor.id);
    }
    // Only the life row moves: the campaign's entity, which its program and its steps are written from, is not
    // written again by a change of state.
    let campaign = named.campaign;
    let batch = call.core.memory().put_table_row(call.view, call.kind(&kinds::CAMPAIGN_LIFE), &call.writer(), life_draft(campaign, row.place, &after)?, &[entity_key(campaign)])?;
    let answer = done(&CampaignAnswer { campaign, version: after.version, state: after.state }, Batch::new())?;
    // A launch, and a resume into the launched state, arm the first step of every member who is enrolled now.
    if after.state == CampaignState::Launched {
        return member::arm_first_steps(call, campaign, row.place, Answer { batch, ..answer });
    }
    Ok(Answer { batch, ..answer })
}

/// `crm.campaign.read`.
pub(crate) fn read(call: &Call, named: CampaignId) -> Result<Answer, Refusal> {
    let (_, name, stored) = load(call, named.campaign)?;
    let program = program(call, named.campaign);
    let steps = program.iter().flat_map(|program| program.steps.iter()).filter_map(|id| {
        let (_, step, words) = step(call, *id)?;
        let reviewed = review_stands(&step, &stored);
        Some(StepView { step: *id, channel: step.channel, sender: step.sender, subject: step.subject, after_secs: step.after_secs, arm: step.arm, words, reviewed })
    });
    let steps: Vec<StepView> = steps.collect();
    let view = CampaignView { campaign: named.campaign, name, state: stored.state, version: stored.version, launcher: stored.launcher, ladder: stored.ladder, guide: stored.guide, brief: stored.brief, postal_address: stored.postal_address, marking: stored.marking, query: program.as_ref().and_then(|program| program.query), program_version: program.as_ref().map_or(0, |program| program.version), steps };
    done(&view, Batch::new())
}

/// `crm.program.put`: the one program of a campaign, whole.
pub(crate) fn program_put(call: &Call, new: ProgramPut) -> Result<Answer, Refusal> {
    let (campaign_row, _, campaign) = load(call, new.campaign)?;
    program_edits_open(lifecycle(campaign.state)).map_err(step_invalid)?;
    let before = program(call, new.campaign);
    require_current_version(before.as_ref().map_or(0, |program| program.version), new.seen_version).map_err(step_invalid)?;
    let most = |key| {
        call.cap(key).map_or(usize::MAX, |bytes| {
            usize::try_from(bytes).unwrap_or(usize::MAX)
        })
    };
    let bounds = StepBounds {
        channel_max_bytes: most(&keys::STEP_CHANNEL_MAX_BYTES),
        arm_max_bytes: most(&keys::STEP_ARM_MAX_BYTES),
        subject_max_bytes: most(&keys::STEP_SUBJECT_MAX_BYTES),
    };
    let steps = new.steps.iter().map(|step| StepDraft { step_ref: step.step_ref, channel: step.channel.clone(), sender_ref: step.sender, basis_evidence: step.basis_evidence, outbound: Some(StepOutbound { verb: crate::declaration::leans::MAIL_MESSAGE_SEND.as_str().to_owned(), subject: step.subject.clone() }), arm: step.arm.clone() }).collect();
    check_program_draft(&ProgramDraft { name: new.name.clone(), steps, audience_entry_step: None }, bounds).map_err(step_invalid)?;
    for step in &new.steps {
        // FIX 2774: a step is checked against what its channel carries when it is written. The one sending pack
        // this build calls is mail.
        // NAMES[channels]: a step of another channel goes by `channels.send` once this pack calls it.
        if step.channel != EMAIL_CHANNEL {
            return Err(refuse(words::STEP_INVALID, format!("no sending pack this build calls carries the channel {}", step.channel)));
        }
        if step.words.trim().is_empty() || step.words.len() > STEP_WORDS_CEILING_BYTES {
            return Err(refuse(words::STEP_INVALID, "a step's words are not empty and stay under STEP_WORDS_CEILING_BYTES (1,048,576 bytes)"));
        }
    }
    let campaign_key = entity_key(new.campaign);
    let (mut batch, mut ids) = (Batch::new(), Vec::new());
    for (n, step) in new.steps.iter().enumerate() {
        let origin = step_origin(new.campaign, step.step_ref);
        // A put never says that a copy is reviewed. A review stands on only while what leaves stands as it was
        // read: the same words under the same subject. Any edit of them clears it.
        let reviewed_with = self::step(call, rows::entity_id(&kinds::STEP, &origin)).filter(|(_, before, words)| before.reviewed && copy_unchanged(words, &before.subject, &step.words, &step.subject)).and_then(|(_, before, _)| before.reviewed_with);
        let stored = StepStored { campaign: new.campaign, step_ref: step.step_ref, channel: step.channel.clone(), sender: step.sender, basis_evidence: step.basis_evidence, subject: step.subject.clone(), after_secs: step.after_secs, arm: step.arm.clone(), reviewed: reviewed_with.is_some(), reviewed_with };
        let (id, put) = rows::put_entity(call, &kinds::STEP, origin, campaign_row.place, &format!("{} step {}", new.name, n + 1), &stored, Some(step.words.clone()), vec![campaign_key.clone()])?;
        batch = batch.and(put);
        ids.push(id);
    }
    let version = next_version(new.seen_version).map_err(step_invalid)?;
    let stored = ProgramStored { campaign: new.campaign, query: new.query, version, steps: ids.clone() };
    let (program, put) = rows::put_entity(call, &kinds::PROGRAM, program_origin(new.campaign), campaign_row.place, &new.name, &stored, None, vec![campaign_key])?;
    done(&ProgramAnswer { program, version, steps: ids }, batch.and(put))
}

/// The id of the campaign's own lines that leave with every step, round its words: its marking and its postal
/// address. A review names it, so a review of other lines is none.
fn lines_of(campaign: &CampaignStored) -> Id {
    Id::of(purposes::REVIEWED_LINES, &[&serde_json::to_vec(&(&campaign.marking, &campaign.postal_address)).expect("plain data")])
}

/// Whether a holder of `crm.program.review` reviewed this step's copy as it leaves now: its words
/// and subject (a put that changes them clears the mark) with the campaign's lines as they stand.
pub(crate) fn review_stands(step: &StepStored, campaign: &CampaignStored) -> bool {
    step.reviewed && step.reviewed_with == Some(lines_of(campaign))
}

fn step_origin(campaign: Id, step_ref: Id) -> Vec<u8> {
    rows::origin(&[b"step", &campaign.to_stored(), &step_ref.to_stored()])
}

/// `crm.program.review`: an act apart from the writing, judged by the caller's `crm.program.review`
/// power (human or agent alike), says that the copy of the named steps was read and may send. It
/// names the program's version the reviewer read: a put since refuses it. The kept rule of the
/// dropped held asks: a reviewed step sends exactly the copy that was approved.
pub(crate) fn program_review(call: &Call, named: ProgramReview) -> Result<Answer, Refusal> {
    let (_, _, campaign) = load(call, named.campaign)?;
    program_edits_open(lifecycle(campaign.state)).map_err(step_invalid)?;
    let program = program(call, named.campaign).ok_or_else(|| refuse(words::NO_SUCH_ROW, "the campaign has no program shown here"))?;
    require_current_version(program.version, named.seen_version).map_err(step_invalid)?;
    let mut batch = Batch::new();
    for id in &named.steps {
        let (row, label, stored) = rows::entity::<StepStored>(call, &kinds::STEP, *id).filter(|_| program.steps.contains(id)).ok_or_else(|| refuse(words::STEP_INVALID, "a reviewed step is a step of the campaign's program"))?;
        let words = call.core.memory().read_document(call.view, EntityId(*id)).ok_or_else(|| refuse(words::NO_SUCH_ROW, "the step's words are not shown here"))?;
        let reviewed = StepStored { reviewed: true, reviewed_with: Some(lines_of(&campaign)), ..stored };
        let (_, put) = rows::put_entity(call, &kinds::STEP, step_origin(named.campaign, reviewed.step_ref), row.place, &label, &reviewed, Some(words), vec![entity_key(named.campaign)])?;
        batch = batch.and(put);
    }
    done(&ProgramAnswer { program: rows::entity_id(&kinds::PROGRAM, &program_origin(named.campaign)), version: program.version, steps: named.steps }, batch)
}

/// `crm.ladder.put`: a ladder as a record; a changed ladder is a new record.
pub(crate) fn ladder_put(call: &Call, new: LadderPut) -> Result<Answer, Refusal> {
    crate::ladder::check_ladder(&new.ladder).map_err(|why| refuse(words::LADDER_INVALID, why))?;
    let text = new.ladder.stages.iter().map(|stage| stage.label.as_str()).collect::<Vec<_>>().join("\n");
    let fields = [(rows::LADDER_FIELD.to_owned(), serde_json::to_string(&new.ladder).expect("plain data"))].into_iter().collect();
    let record = NewRecord {
        place: call.cx.place,
        text,
        fields,
        source: call.source(),
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: rows::origin(&[b"ladder", &call.cx.act.to_stored()]),
        occurred: None,
    };
    let (RecordId(ladder), batch) = call.core.memory().put_record(call.view, call.kind(&kinds::LADDER), &call.writer(), record)?;
    done(&LadderAnswer { ladder }, batch)
}
