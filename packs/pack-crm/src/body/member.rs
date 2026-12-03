//! Memberships: what a person outside is to one campaign, as claims on that person.
//!
//! Old code: `crates/oneiron/src/campaign/claims/store.rs` (the live heads of a membership),
//! `enrollment/reconcile.rs` (the fold and the intake rule, ported in `member_fold`), `enrollment/manual.rs`,
//! `send_hygiene.rs` lines 1 to 309 (suppression) and `surface/membership.rs` (the reads). The rules kept:
//! - a campaign keeps no list of people (CRM-I1): its members are the claims of kind `crm.member` that name it;
//! - one effective membership for each person and campaign: the heads the reader is shown are folded, and the
//!   most restrictive state wins in the old code's order, suppressed over paused over enrolled over exited
//!   (CRM-I3; FIX 9663, 9664, 10221). A write converges: it withdraws every head it folded and states one;
//! - an intake by hand enrols a person who is not a member and changes nothing of a paused, exited or suppressed
//!   membership but its channels (`reconcile_intake`); a suppression holds against every later intake (CRM-I4);
//! - a stop is written for every campaign the person is a member of.
//! A head that waits for a person's approval (what the pack's own job stated) is read and not built on.

use super::rows::{self, Head};
use super::{Call, campaign, done, refuse, send};
use crate::fit_fold::{FitValue, FitVerdict, resolve_fit};
use crate::forms::{CadenceStored, CampaignId, CampaignState, ChannelArg, Dossier, EnrollArgs, FitStored, LastContact, MemberAnswer, MemberPause, MemberRef, MemberSeen, MemberStateSeen, MemberStored, MembersArgs, PersonRef, Pipeline, StageCount, StageStored, Suppressed};
use crate::member_fold::{EffectiveMember, IntakeSource, MemberChannel, MemberDerivation, MemberHead, MemberState, MemberValue, Reconciled, fold_member_heads, reconcile_intake};
use crate::{keys, kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{ClaimId, EntityId};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, RowKey};
use std::collections::BTreeMap;

/// The most rows one page of `crm.members` gives, whatever the Setting says: a ceiling, no policy.
pub const MEMBERS_PAGE_CEILING: usize = 4_096;

pub(crate) fn seen(state: MemberState) -> MemberStateSeen {
    match state {
        MemberState::Enrolled => MemberStateSeen::Enrolled,
        MemberState::Paused { until, new_trigger } => MemberStateSeen::Paused { until, new_trigger: new_trigger == Some(true) },
        MemberState::Exited => MemberStateSeen::Exited,
        MemberState::Suppressed => MemberStateSeen::Suppressed,
    }
}

pub(crate) fn state_of(seen: MemberStateSeen) -> MemberState {
    match seen {
        MemberStateSeen::Enrolled => MemberState::Enrolled,
        MemberStateSeen::Paused { until, new_trigger } => MemberState::Paused { until, new_trigger: new_trigger.then_some(true) },
        MemberStateSeen::Exited => MemberState::Exited,
        MemberStateSeen::Suppressed => MemberState::Suppressed,
    }
}

pub(crate) fn value_of(stored: &MemberStored) -> MemberValue {
    let channels = stored.channels.iter().map(|row| MemberChannel { channel: row.channel.clone(), basis_evidence: row.basis_evidence, sender_ref: row.sender }).collect();
    MemberValue { campaign: stored.campaign, state: state_of(stored.state), channels, derivation: stored.derivation.map(|(source_query, epoch)| MemberDerivation { source_query, epoch }) }
}

pub(crate) fn stored(value: &MemberValue, enrollment: Id, since: u64) -> MemberStored {
    let channels = value.channels.iter().map(|row| ChannelArg { channel: row.channel.clone(), basis_evidence: row.basis_evidence, sender: row.sender_ref }).collect();
    MemberStored { campaign: value.campaign, enrollment, state: seen(value.state), channels, derivation: value.derivation.as_ref().map(|d| (d.source_query, d.epoch)), since }
}

/// One person's membership of one campaign as the act reads it: the heads it folded and what they fold to.
pub(crate) struct Member {
    pub heads: Vec<Head<MemberStored>>,
    pub effective: EffectiveMember<Place>,
    /// The entry into the campaign the winning head belongs to.
    pub enrollment: Id,
}

impl Member {
    pub fn state(&self) -> MemberState {
        self.effective.value.state
    }
    /// The oldest head (the first in the order of the claims' ids): the head a send names, and the one whose
    /// place a replacement keeps.
    pub fn head(&self) -> &Head<MemberStored> {
        &self.heads[0]
    }
}

fn folded(heads: Vec<Head<MemberStored>>) -> Result<Option<Member>, Refusal> {
    let for_fold = heads.iter().map(|head| MemberHead { key: head.id.0, value: value_of(&head.value), isolation: head.place, since: head.value.since }).collect();
    let Some(effective) = fold_member_heads(for_fold).map_err(|why| refuse(words::INPUT_UNREADABLE, why))? else { return Ok(None) };
    let winner = heads.iter().filter(|head| state_of(head.value.state).fold_rank() == effective.value.state.fold_rank()).min_by_key(|head| head.id.0).expect("the fold's state is one head's");
    let enrollment = winner.value.enrollment;
    Ok(Some(Member { heads, effective, enrollment }))
}

/// The membership of `person` in `campaign`: the approved heads the act's view gives, folded.
pub(crate) fn of(call: &Call, person: EntityId, campaign: Id) -> Result<Option<Member>, Refusal> {
    folded(rows::claims::<MemberStored>(call, &kinds::MEMBER, person).into_iter().filter(|head| head.approved && head.value.campaign == campaign).collect())
}

/// True where a stop stands for `person` in any campaign the act is shown: a stop holds for every later send and
/// forbids every later enrolment (CRM-I4), whichever campaign it was written in.
pub(crate) fn stopped(call: &Call, person: EntityId) -> bool {
    rows::claims::<MemberStored>(call, &kinds::MEMBER, person).iter().any(|head| head.approved && head.value.state == MemberStateSeen::Suppressed)
}

/// Writes one head in the place of those folded: one is stated, and every head read is withdrawn where the new
/// one is believed at once. A head that waits for a person (what the pack's own job states) takes nothing away:
/// the heads before stand until a person accepts it (`crm.proposal.accept`).
pub(crate) fn write(call: &Call, person: EntityId, level: u8, place: Place, before: Option<&Member>, stored: &MemberStored, tag: &[u8]) -> Result<(ClaimId, RowKey, Batch), Refusal> {
    write_told(call, person, level, place, before, stored, tag).map(|(id, key, batch, _)| (id, key, batch))
}

/// [`write`], and whether the new head is believed at once (false: it waits for a person, and nothing is built on it).
pub(crate) fn write_told(call: &Call, person: EntityId, level: u8, place: Place, before: Option<&Member>, stored: &MemberStored, tag: &[u8]) -> Result<(ClaimId, RowKey, Batch, bool), Refusal> {
    let origin = rows::origin(&[b"member", &stored.campaign.to_stored(), &person.0.to_stored(), tag]);
    // A replacement never moves who may read the membership it replaces (the old `keep_isolation_stamps`): it is
    // written at the place of the oldest head it folds. An act judged at a narrower place cannot write there, and
    // is refused by the Gate rather than moving the membership into its own place.
    let place = before.map_or(place, |member| member.head().place);
    let (id, stated, landed) = rows::state(call, &kinds::MEMBER, person, place, level, stored, Vec::new(), origin)?;
    let withdrawn = match before {
        Some(member) if landed => rows::withdraw(call, &member.heads)?,
        _ => Batch::new(),
    };
    Ok((id, core_pack_api::rows::memory::claim_key(person, id), withdrawn.and(stated), landed))
}

/// The heads an accepted membership head takes the place of: every other approved head of its campaign. `None`
/// where one of them is a stop: an accept lifts no suppression.
pub(crate) fn replaced_by(call: &Call, person: EntityId, accepted: ClaimId) -> Option<Vec<Head<MemberStored>>> {
    let all = rows::claims::<MemberStored>(call, &kinds::MEMBER, person);
    let campaign = all.iter().find(|head| head.id == accepted)?.value.campaign;
    let others: Vec<Head<MemberStored>> = all.into_iter().filter(|head| head.approved && head.id != accepted && head.value.campaign == campaign).collect();
    (!others.iter().any(|head| head.value.state == MemberStateSeen::Suppressed)).then_some(others)
}

fn answered(head: ClaimId, state: MemberState, armed: u32, batch: Batch, word: Name) -> Result<Answer, Refusal> {
    Ok(done(&MemberAnswer { head, state: seen(state), armed }, batch)?.ending_in(word))
}

fn receipt_word(state: MemberState) -> Name {
    match state {
        MemberState::Enrolled => words::ENROLLED,
        MemberState::Paused { .. } => words::PAUSED,
        MemberState::Exited => words::EXITED,
        MemberState::Suppressed => words::SUPPRESSED,
    }
}

/// `crm.member.enroll`: an intake by hand.
pub(crate) fn enroll(call: &Call, named: EnrollArgs) -> Result<Answer, Refusal> {
    let (campaign_row, _, campaign) = campaign::load(call, named.campaign)?;
    // The old `manual_enrollment_candidate`: only an active campaign enrols; a membership is about a person; an
    // enrolment names its channels, each once; a stop forbids it.
    if campaign.state != CampaignState::Launched {
        return Err(refuse(words::NOT_LAUNCHED, "a campaign that is not launched (a draft, paused or archived) enrols nobody"));
    }
    let (_, person) = rows::person(call, named.person)?;
    let mut held = std::collections::BTreeSet::new();
    if named.channels.is_empty() || named.channels.len() > crate::member_fold::HEADS_CEILING || !named.channels.iter().all(|row| !row.channel.trim().is_empty() && held.insert(crate::member_fold::normalize_token(&row.channel))) {
        return Err(refuse(words::NO_EVIDENCE, "an enrolment names at least one channel with its basis, each channel once"));
    }
    if stopped(call, named.person) {
        return Err(refuse(words::MEMBER_NOT_DUE, "a stop stands for this person: it forbids an enrolment"));
    }
    let before = of(call, named.person, named.campaign)?;
    let incoming = MemberStored { campaign: named.campaign, enrollment: call.cx.act, state: MemberStateSeen::Enrolled, channels: named.channels, derivation: None, since: call.now_secs() };
    let reconciled = reconcile_intake(before.as_ref().map(|member| &member.effective), &value_of(&incoming), IntakeSource::Manual, call.now_secs());
    let enrollment = before.as_ref().map_or(incoming.enrollment, |member| member.enrollment);
    let stored = stored(&reconciled.value, enrollment, reconciled.kept_since.unwrap_or(incoming.since));
    let (head, _, batch, landed) = write_told(call, named.person, person.level, call.cx.place, before.as_ref(), &stored, &call.cx.act.to_stored())?;
    let answer = answered(head, reconciled.value.state, 0, batch, receipt_word(reconciled.value.state))?;
    // A new member of a launched campaign is due its first step, once the membership is believed.
    if landed && before.is_none() && reconciled.outcome == Reconciled::Applied && campaign.state == CampaignState::Launched {
        let (answer, armed) = send::arm_first(call, answer, campaign_row.place, named.campaign, named.person, enrollment)?;
        return Ok(Answer { output: postcard::to_allocvec(&MemberAnswer { head, state: seen(reconciled.value.state), armed }).expect("plain data"), ..answer });
    }
    Ok(answer)
}

/// Sets a state on a membership that stands: one head in the place of those folded. `None` where the membership
/// is suppressed: no act of this pack lifts a stop. A pause with a date is woken at that date.
pub(crate) fn change(call: &Call, person: EntityId, campaign: Id, state: MemberState) -> Result<Option<(ClaimId, RowKey, Batch)>, Refusal> {
    let (_, shown) = rows::person(call, person)?;
    let before = of(call, person, campaign)?.ok_or_else(|| refuse(words::NO_SUCH_ROW, "that person is no member of that campaign here"))?;
    if before.state() == MemberState::Suppressed {
        return Ok(None);
    }
    let stored = MemberStored { state: seen(state), since: call.now_secs(), ..stored(&before.effective.value, before.enrollment, 0) };
    write(call, person, shown.level, before.head().place, Some(&before), &stored, &call.cx.act.to_stored()).map(Some)
}

/// The answer of a write that set `state`, with the wake of a dated pause armed for the new head.
pub(crate) fn woken(answer: Answer, state: MemberState, head: RowKey) -> Answer {
    match state {
        MemberState::Paused { until: Some(until), .. } => answer.arming(crate::verbs::MEMBER_WAKE, head, core_pack_api::rows::scope::Moment(until.saturating_mul(1000))),
        _ => answer,
    }
}

fn set(call: &Call, person: EntityId, campaign: Id, state: MemberState) -> Result<Answer, Refusal> {
    match change(call, person, campaign, state)? {
        Some((head, key, batch)) => Ok(woken(answered(head, state, 0, batch, receipt_word(state))?, state, key)),
        None => Err(refuse(words::MEMBER_NOT_DUE, "the membership is suppressed: a stop is not lifted")),
    }
}

/// `crm.member.pause`.
pub(crate) fn pause(call: &Call, named: MemberPause) -> Result<Answer, Refusal> {
    set(call, named.person, named.campaign, MemberState::Paused { until: named.until, new_trigger: named.new_trigger.then_some(true) })
}

/// `crm.member.exit`.
pub(crate) fn exit(call: &Call, named: MemberRef) -> Result<Answer, Refusal> {
    set(call, named.person, named.campaign, MemberState::Exited)
}

/// Suppresses every membership of `person` that the act's view gives: one head for each campaign, in the place
/// of those folded. Answers how many, and the batch.
pub(crate) fn suppress_all(call: &Call, person: EntityId) -> Result<(u32, Batch), Refusal> {
    let (_, shown) = rows::person(call, person)?;
    let mut by_campaign: BTreeMap<Id, Vec<Head<MemberStored>>> = BTreeMap::new();
    for head in rows::claims::<MemberStored>(call, &kinds::MEMBER, person).into_iter().filter(|head| head.approved) {
        by_campaign.entry(head.value.campaign).or_default().push(head);
    }
    let (mut count, mut batch) = (0, Batch::new());
    for (_, heads) in by_campaign {
        let Some(before) = folded(heads)? else { continue };
        if before.state() == MemberState::Suppressed {
            continue;
        }
        let stored = MemberStored { state: MemberStateSeen::Suppressed, since: call.now_secs(), ..stored(&before.effective.value, before.enrollment, 0) };
        let (_, _, written) = write(call, person, shown.level, call.cx.place, Some(&before), &stored, &call.cx.act.to_stored())?;
        batch = batch.and(written);
        count += 1;
    }
    Ok((count, batch))
}

/// `crm.member.suppress`: the stop, in every campaign of that person.
pub(crate) fn suppress(call: &Call, named: PersonRef) -> Result<Answer, Refusal> {
    let (memberships, batch) = suppress_all(call, named.person)?;
    Ok(done(&Suppressed { memberships }, batch)?.ending_in(words::SUPPRESSED))
}

/// Arms the first step for every member of `campaign` who is enrolled now (a launch).
pub(crate) fn arm_first_steps(call: &Call, campaign: Id, place: Place, mut answer: Answer) -> Result<Answer, Refusal> {
    for (person, member) in members_of(call, campaign)? {
        if member.state() == MemberState::Enrolled {
            answer = send::arm_first(call, answer, place, campaign, person, member.enrollment)?.0;
        }
    }
    Ok(answer)
}

/// Every member of `campaign` that the act's view gives, by person, folded.
fn members_of(call: &Call, campaign: Id) -> Result<Vec<(EntityId, Member)>, Refusal> {
    let mut by_person: BTreeMap<EntityId, Vec<Head<MemberStored>>> = BTreeMap::new();
    for head in rows::all_claims::<MemberStored>(call, &kinds::MEMBER).into_iter().filter(|head| head.approved && head.value.campaign == campaign) {
        by_person.entry(head.subject).or_default().push(head);
    }
    let mut members = Vec::new();
    for (person, heads) in by_person {
        if let Some(member) = folded(heads)? {
            members.push((person, member));
        }
    }
    Ok(members)
}

/// The stage of `person` in `campaign` that stands (an approved claim), where one does.
pub(crate) fn stage_of(call: &Call, person: EntityId, campaign: Id) -> Option<Head<StageStored>> {
    rows::claims::<StageStored>(call, &kinds::STAGE, person).into_iter().find(|head| head.approved && head.value.campaign == campaign)
}

fn member_seen(call: &Call, person: EntityId, member: &Member) -> MemberSeen {
    let value = &member.effective.value;
    MemberSeen { person, campaign: value.campaign, state: seen(value.state), since: member.effective.since, heads: member.heads.len() as u32, channels: value.channels.iter().map(|row| row.channel.clone()).collect(), by_query: value.derivation.as_ref().map(|d| d.source_query), stage: stage_of(call, person, value.campaign).map(|head| head.value.stage) }
}

/// `crm.members`: one page, in the order of the persons' ids.
pub(crate) fn members(call: &Call, asked: MembersArgs) -> Result<Answer, Refusal> {
    campaign::load(call, asked.campaign)?;
    let page = if asked.limit == 0 { call.count(&keys::MEMBERS_PAGE_SIZE) as usize } else { asked.limit as usize }.min(MEMBERS_PAGE_CEILING);
    let all = members_of(call, asked.campaign)?;
    let seen: Vec<MemberSeen> = all.iter().filter(|(person, _)| asked.after.is_none_or(|after| *person > after)).take(page).map(|(person, member)| member_seen(call, *person, member)).collect();
    done(&seen, Batch::new())
}

/// `crm.pipeline`: the ladder's stages in order with their members, and the members by state.
pub(crate) fn pipeline(call: &Call, asked: CampaignId) -> Result<Answer, Refusal> {
    let (_, _, campaign) = campaign::load(call, asked.campaign)?;
    let mut stages: Vec<StageCount> = match campaign.ladder {
        Some(ladder) => rows::ladder(call, ladder)?.stages.into_iter().map(|stage| StageCount { stage: stage.key.0, members: 0 }).collect(),
        None => Vec::new(),
    };
    let mut pipeline = Pipeline { stages: Vec::new(), no_stage: 0, enrolled: 0, paused: 0, exited: 0, suppressed: 0 };
    for (person, member) in members_of(call, asked.campaign)? {
        match member.state() {
            MemberState::Enrolled => pipeline.enrolled += 1,
            MemberState::Paused { .. } => pipeline.paused += 1,
            MemberState::Exited => pipeline.exited += 1,
            MemberState::Suppressed => pipeline.suppressed += 1,
        }
        match stage_of(call, person, asked.campaign).and_then(|head| stages.iter_mut().find(|count| count.stage == head.value.stage)) {
            Some(count) => count.members += 1,
            None => pipeline.no_stage += 1,
        }
    }
    pipeline.stages = stages;
    done(&pipeline, Batch::new())
}

/// `crm.dossier`: what the pack knows of one person, as the reader is shown it.
pub(crate) fn dossier(call: &Call, asked: PersonRef) -> Result<Answer, Refusal> {
    rows::person(call, asked.person)?;
    let mut by_campaign: BTreeMap<Id, Vec<Head<MemberStored>>> = BTreeMap::new();
    for head in rows::claims::<MemberStored>(call, &kinds::MEMBER, asked.person).into_iter().filter(|head| head.approved) {
        by_campaign.entry(head.value.campaign).or_default().push(head);
    }
    let mut memberships = Vec::new();
    for (_, heads) in by_campaign {
        if let Some(member) = folded(heads)? {
            memberships.push(member_seen(call, asked.person, &member));
        }
    }
    // A fit for one profile: not-fit wins over fit where two humans disagree (`resolve_fit`).
    let stated: Vec<FitValue> = rows::claims::<FitStored>(call, &kinds::FIT, asked.person).into_iter().filter(|head| head.approved).map(|head| FitValue { profile: head.value.profile, verdict: if head.value.fit { FitVerdict::Fit } else { FitVerdict::NotFit } }).collect();
    let mut profiles: Vec<Id> = stated.iter().map(|fit| fit.profile).collect();
    profiles.sort();
    profiles.dedup();
    let fits = profiles.into_iter().filter_map(|profile| Some((profile, resolve_fit(profile, &stated)? == FitVerdict::Fit))).collect();
    let cadence_every_secs = rows::claims::<CadenceStored>(call, &kinds::CADENCE, asked.person).into_iter().find(|head| head.approved).map(|head| head.value.every_secs);
    let last_contact = rows::claims::<LastContact>(call, &kinds::LAST_CONTACT, asked.person).into_iter().filter(|head| head.approved).map(|head| head.value).max_by_key(|contact| contact.at);
    // Overdue: the cadence the owner set for this person has passed since the last contact. No default for everyone.
    let overdue_secs = match (cadence_every_secs, &last_contact) {
        (Some(every), Some(contact)) => call.now_secs().checked_sub(contact.at.saturating_add(every)).filter(|late| *late > 0),
        _ => None,
    };
    done(&Dossier { memberships, fits, cadence_every_secs, last_contact, overdue_secs }, Batch::new())
}
