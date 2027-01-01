//! One disclosure policy governs initial binding and each subsequent delivery.
//! A named input can add a reader, but only proved membership can establish Owner presence.

use super::{
    Audience, PURPOSE_EFFECT, active_pack_row, covering_room_rows, covering_thread_rows,
    destination_holder, destination_roster_for_read, disclosure_profile_in_force,
    grant_chain_not_paused, max_hops_in_force, parent_chain_of, pause_after, readers_of, refuse,
    role_table_in_force, words,
};
use crate::types::ReadState;
use crate::view::Reader;
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_decls::grant::{Holder, HolderKind};
use core_decls::setting::Value;
use core_grant::{Reach, is_owner};
use core_pack_api::Audience as Named;
use core_people::PersonId;
use core_rows::scope::{Moment, Place, Window, level};
use core_rows::store::View;
use core_scope::audience::{
    AudienceBound, AudienceEpoch, ProjectedAudience, Shown, judge_audience,
};
use core_scope::disclosure::{
    Clamp, DisclosureProfile, DisclosureSurface, DisclosureVerdict, PresentReader, ReaderClass,
    Tier, effective_tier,
};
use core_scope::reader::{Source, Sources};
use core_scope::room::RoomRoster;
use core_scope::thread::PrivateThread;
use core_scope::{Member, ParentChain, Roster, ScopeValue, Sight};
use std::collections::{BTreeMap, BTreeSet};

/// A missing reader is still present and admits nothing.
struct Recipient<'a> {
    id: Id,
    reader: Option<&'a Reader>,
    owner: bool,
}

struct DisclosureRows {
    worlds: BTreeSet<Id>,
    checks: Vec<(Place, Moment, u8)>,
    tier: Tier,
}

impl DisclosureRows {
    fn new(shown: &[Shown], tier: Tier) -> Self {
        Self {
            worlds: shown.iter().map(|s| s.place.world).collect(),
            checks: shown
                .iter()
                .map(|s| (s.place, s.written, s.level))
                .collect(),
            tier,
        }
    }

    fn tiered_checks(&self) -> Vec<(Tier, Place, Moment, u8)> {
        self.checks
            .iter()
            .map(|&(place, written, level)| {
                (effective_tier(self.tier, level), place, written, level)
            })
            .collect()
    }

    fn clamp(
        &self,
        view: Option<&dyn View>,
        destination: Id,
        at: Moment,
        profile: DisclosureProfile,
        recipients: &[Recipient<'_>],
    ) -> Clamp {
        let worlds_scope = ScopeValue {
            reader: destination,
            at,
            sights: self
                .worlds
                .iter()
                .map(|w| Sight {
                    place: Place::whole_world(*w),
                    window: Window::ALWAYS,
                    floor: level::SEALED,
                })
                .collect(),
        };
        let owner_tier_b =
            profile == DisclosureProfile::OwnerPresentTierB && recipients.iter().any(|r| r.owner);
        let tier_a: Vec<_> = if owner_tier_b {
            self.checks
                .iter()
                .copied()
                .filter(|&(_, _, level)| effective_tier(self.tier, level) == Tier::A)
                .collect()
        } else {
            Vec::new()
        };
        let present: Vec<_> = recipients
            .iter()
            .map(|r| {
                let checks = if owner_tier_b && !r.owner {
                    &tier_a
                } else {
                    &self.checks
                };
                PresentReader {
                    scope: r
                        .reader
                        .map(|reader| {
                            reader.scope_for_shown_checks(view, &self.worlds, checks, true)
                        })
                        .unwrap_or_else(|| ScopeValue::nothing(r.id, at)),
                    class: ReaderClass::Present,
                    is_owner: r.owner,
                }
            })
            .collect();
        Clamp::for_present_readers(&worlds_scope, &present, profile)
    }
}

fn named_readers(destination: &Roster, contacts: &[Id], now: Moment) -> Vec<Named> {
    destination
        .members
        .iter()
        .filter(|m| m.window.contains(now))
        .map(|m| Named::Person(m.who))
        .chain(contacts.iter().copied().map(Named::Contact))
        .collect()
}

impl Audience {
    /// Who the readers are made for, as ids: the destination's members inside their window at `now`, then the contacts.
    pub fn named(&self, now: Moment) -> Vec<Named> {
        named_readers(&self.destination, &self.contacts, now)
    }

    pub(super) fn active_reader_ids(&self, at: Moment) -> BTreeSet<Id> {
        self.destination
            .members
            .iter()
            .filter(|m| m.window.contains(at))
            .map(|m| m.who)
            .chain(self.contacts.iter().copied())
            .collect()
    }

    pub(super) fn bind_rows_with_profile(
        &self,
        shown: &[Shown],
        at: Moment,
        profile: DisclosureProfile,
    ) -> Result<AudienceBound, Refusal> {
        let rows = DisclosureRows::new(shown, Tier::B);
        let recipients: Vec<_> = self
            .active_reader_ids(at)
            .into_iter()
            .map(|id| {
                let reader = self.readers.iter().find(|r| r.id() == id);
                let owner = self.proved_members.contains(&id)
                    && matches!(reader, Some(Reader::Everything { .. }));
                Recipient { id, reader, owner }
            })
            .collect();
        let clamp = rows.clamp(None, self.destination.of, at, profile, &recipients);
        let bound = match profile {
            DisclosureProfile::MeetAllReaders => {
                let values: Vec<_> = self
                    .readers
                    .iter()
                    .map(|r| r.scope_for_shown_checks(None, &rows.worlds, &rows.checks, true))
                    .collect();
                judge_audience(shown, &self.destination, &self.contacts, &values, at)
                    .map_err(Refusal::from)?
            }
            DisclosureProfile::OwnerPresentTierB => {
                let row_ids: BTreeSet<_> = shown.iter().map(|r| r.row).collect();
                AudienceBound {
                    destination: self.destination.of,
                    at,
                    readers: recipients.iter().map(|r| r.id).collect(),
                    rows: row_ids.into_iter().collect(),
                }
            }
        };
        if !shown.is_empty()
            && !clamp
                .admits_derived(DisclosureSurface::DerivedResult, &rows.tiered_checks())
                .admitted
        {
            return Err(Refusal::new(
                core_scope::words::AUDIENCE_WIDER,
                format!(
                    "audience {} refused by central disclosure clamp under {}",
                    self.destination.of,
                    profile.as_str()
                ),
            ));
        }
        Ok(bound)
    }

    /// After the body: the route check (every row and source may travel), then Scope's audience
    /// rule and central disclosure clamp under `profile` over what the view served (R5, A18).
    pub fn bind_with_profile(
        &self,
        shown: &[Shown],
        at: Moment,
        profile: DisclosureProfile,
    ) -> Result<AudienceBound, Refusal> {
        if let Some(route) = &self.route {
            route.check_all(shown)?;
        }
        self.bind_rows_with_profile(shown, at, profile)
    }

    /// [`Self::bind_with_profile`] reading live `scope.disclosure_profile` from `read`.
    pub fn bind_with_read(
        &self,
        read: &ReadState,
        shown: &[Shown],
        at: Moment,
    ) -> Result<AudienceBound, Refusal> {
        self.bind_with_profile(shown, at, disclosure_profile_in_force(read))
    }

    /// After the body: the route check (every row and source may travel), then Scope's audience
    /// rule and central disclosure clamp under the governed seed default (`MeetAllReaders`) over
    /// what the view served (R5, A18).
    pub fn bind(&self, shown: &[Shown], at: Moment) -> Result<AudienceBound, Refusal> {
        self.bind_with_profile(shown, at, DisclosureProfile::MeetAllReaders)
    }

    /// [`Self::bind_with_profile`] over what the view proved of its sources (`NarrowedView::sources`).
    pub fn bind_sources_with_profile(
        &self,
        sources: &Sources,
        at: Moment,
        profile: DisclosureProfile,
    ) -> Result<AudienceBound, Refusal> {
        match sources {
            Sources::Proved(sources) => {
                let shown: Vec<Shown> = sources.iter().map(|source| source.shown).collect();
                self.bind_with_profile(&shown, at, profile)
            }
            Sources::Unproved => Err(Refusal::new(
                words::SOURCE_UNPROVED,
                "a row that was served, or a source of its words, cannot be found; it is shown to nobody",
            )),
        }
    }

    /// [`Self::bind_sources_with_profile`] reading live `scope.disclosure_profile` from `read`.
    pub fn bind_sources_with_read(
        &self,
        read: &ReadState,
        sources: &Sources,
        at: Moment,
    ) -> Result<AudienceBound, Refusal> {
        self.bind_sources_with_profile(sources, at, disclosure_profile_in_force(read))
    }

    /// [`Self::bind`] over what the view proved of its sources (`NarrowedView::sources`). An answer with an unproved
    /// source is bound for nobody, before any band or place is compared: the Owner's scope does not admit it either.
    pub fn bind_sources(&self, sources: &Sources, at: Moment) -> Result<AudienceBound, Refusal> {
        self.bind_sources_with_profile(sources, at, DisclosureProfile::MeetAllReaders)
    }

    /// After a model call whose route carried a Gate-projected subset of what the view served:
    /// requires both `served` and `carried` to be proved, a route bound on this audience, and
    /// `carried` to be a nonempty exact subset of `served` (same id, place, written moment, band
    /// and address). [`core_scope::route::Route::check_all`] admits `carried`, while Scope's audience rule and the
    /// central disclosure clamp under `profile` judge every row in `served` (R5, A18).
    pub fn bind_model_with_profile(
        &self,
        served: &Sources,
        carried: &Sources,
        at: Moment,
        profile: DisclosureProfile,
    ) -> Result<AudienceBound, Refusal> {
        let (Sources::Proved(served), Sources::Proved(carried)) = (served, carried) else {
            return refuse(
                words::SOURCE_UNPROVED,
                "a served or carried source cannot be found; it is shown to nobody",
            );
        };
        let Some(route) = &self.route else {
            return refuse(
                crate::words::ROUTE_REFUSED,
                "a model call requires a bound route",
            );
        };
        if carried.is_empty() {
            return refuse(
                crate::words::ROUTE_REFUSED,
                "a model call must carry at least one proved served source",
            );
        }
        if !is_exact_source_subset(served, carried) {
            return refuse(
                words::SOURCE_UNPROVED,
                "a carried source does not match any proved served source",
            );
        }
        let carried_shown: Vec<Shown> = carried.iter().map(|source| source.shown).collect();
        route.check_all(&carried_shown)?;
        let served_shown: Vec<Shown> = served.iter().map(|source| source.shown).collect();
        self.bind_rows_with_profile(&served_shown, at, profile)
    }

    /// [`Self::bind_model_with_profile`] reading live `scope.disclosure_profile` from `read`.
    pub fn bind_model_with_read(
        &self,
        read: &ReadState,
        served: &Sources,
        carried: &Sources,
        at: Moment,
    ) -> Result<AudienceBound, Refusal> {
        self.bind_model_with_profile(served, carried, at, disclosure_profile_in_force(read))
    }

    /// [`Self::bind_model_with_profile`] under the governed seed default (`MeetAllReaders`).
    pub fn bind_model(
        &self,
        served: &Sources,
        carried: &Sources,
        at: Moment,
    ) -> Result<AudienceBound, Refusal> {
        self.bind_model_with_profile(served, carried, at, DisclosureProfile::MeetAllReaders)
    }
}

fn is_exact_source_subset(served: &[Source], carried: &[Source]) -> bool {
    let mut by_row: BTreeMap<Id, Vec<&Source>> = BTreeMap::new();
    for source in served {
        by_row.entry(source.shown.row).or_default().push(source);
    }
    carried.iter().all(|source| {
        by_row
            .get(&source.shown.row)
            .is_some_and(|known| known.contains(&source))
    })
}

fn mix_subject_holder_epoch(
    read: &ReadState,
    subj: Id,
    holder: Holder,
    membership_bytes: &mut Vec<u8>,
    grant_bytes: &mut Vec<u8>,
) {
    let kind_tag = match holder.kind {
        HolderKind::Person => 0u8,
        HolderKind::Pack => 1u8,
        HolderKind::Machine => 2u8,
    };
    let subj_bytes = subj.to_stored();
    membership_bytes.extend_from_slice(&subj_bytes);
    membership_bytes.push(kind_tag);
    grant_bytes.extend_from_slice(&subj_bytes);
    grant_bytes.push(kind_tag);
    if holder.kind == HolderKind::Pack
        && let Some((store_row, cat)) = active_pack_row(read, &holder)
    {
        let state_tag = match cat.state {
            core_pack::catalogue::PackState::Absent => 0u8,
            core_pack::catalogue::PackState::Candidate => 1u8,
            core_pack::catalogue::PackState::RefusedCandidate => 2u8,
            core_pack::catalogue::PackState::Active => 3u8,
            core_pack::catalogue::PackState::Off => 4u8,
            core_pack::catalogue::PackState::Removed => 5u8,
        };
        let row_ver = store_row.version().to_stored();
        let pin = cat.pin_in_force();
        for out in [membership_bytes, grant_bytes] {
            out.push(state_tag);
            out.extend_from_slice(&row_ver);
            match &pin {
                Some(pin) => {
                    out.push(1u8);
                    out.extend_from_slice(&pin.version.major.to_le_bytes());
                    out.extend_from_slice(&pin.version.minor.to_le_bytes());
                    out.extend_from_slice(&pin.version.patch.to_le_bytes());
                    out.extend_from_slice(&pin.hash.0);
                }
                None => out.push(0u8),
            }
        }
    }
}

fn revision(domain: &[u8], bytes: &[u8]) -> u64 {
    let id = Id::of(PURPOSE_EFFECT, &[domain, bytes]);
    u64::from_le_bytes(
        id.to_stored()[1..9]
            .try_into()
            .expect("eight bytes after the id tag"),
    )
}

/// Computes a deterministic revocation epoch for `destination_place` covering live membership
/// rosters (rooms, threads, circle definitions), live Grant fold + pause state, and live
/// `scope.disclosure_profile`.
///
/// Any membership change (room/thread/circle add or remove), Grant revocation / narrowing / lapse /
/// pause, or `scope.disclosure_profile` change alters this epoch so stale projected audiences fail
/// closed with `scope.audience_revoked` before the next delivery or stream read.
pub fn audience_epoch(read: &ReadState, destination_place: &Place) -> AudienceEpoch {
    let roster = destination_roster_for_read(read, destination_place);
    epoch_for_roster(
        read,
        destination_place,
        &roster,
        disclosure_profile_in_force(read),
    )
}

fn epoch_for_roster(
    read: &ReadState,
    destination_place: &Place,
    roster: &Roster,
    live_profile: DisclosureProfile,
) -> AudienceEpoch {
    let mut membership_bytes = Vec::new();
    membership_bytes.extend_from_slice(&roster.of.to_stored());
    let mut member_ids: Vec<Id> = roster
        .members
        .iter()
        .filter(|m| m.window.contains(read.times.authority))
        .map(|m| m.who)
        .collect();
    member_ids.sort();
    member_ids.dedup();
    let mut subjects: BTreeSet<Id> = member_ids.iter().copied().collect();
    for id in &member_ids {
        membership_bytes.extend_from_slice(&id.to_stored());
    }
    let mut everyone: Vec<PersonId> = read.folded.people.everyone_in();
    everyone.sort();
    for person in &everyone {
        subjects.insert(person.0);
        membership_bytes.extend_from_slice(&person.0.to_stored());
    }
    let mut covering_rooms = covering_room_rows(&read.snapshot, destination_place);
    covering_rooms.sort_by(|(a, _), (b, _)| a.cmp(b));
    for (key, row) in covering_rooms {
        if let Ok(r) = RoomRoster::from_bytes(&row.body)
            && destination_place.is_inside(r.place())
        {
            membership_bytes.extend_from_slice(&key);
            membership_bytes.extend_from_slice(&row.version().to_stored());
            membership_bytes.extend_from_slice(&(r.log().len() as u64).to_le_bytes());
        }
    }
    let mut covering_threads = covering_thread_rows(&read.snapshot, destination_place);
    covering_threads.sort_by(|(a, _), (b, _)| a.cmp(b));
    for (key, row) in covering_threads {
        if let Ok(t) = PrivateThread::from_bytes(&row.body)
            && destination_place.is_inside(t.place())
        {
            membership_bytes.extend_from_slice(&key);
            membership_bytes.extend_from_slice(&row.version().to_stored());
            membership_bytes.extend_from_slice(&(t.log().len() as u64).to_le_bytes());
        }
    }
    let root_project = core_project::read::root_project(&read.snapshot);
    for (project, link) in core_project::read::links(&read.snapshot) {
        if destination_place.is_inside(&link.place)
            && let Some(roster) = core_project::roster(&read.snapshot, project)
        {
            let is_root = Some(project) == root_project;
            let filtered: Vec<&Member> = if is_root {
                roster
                    .members
                    .iter()
                    .filter(|m| {
                        let person = PersonId(m.who);
                        !is_owner(person, &read.folded.grant, &read.folded.people)
                            && read.folded.people.standing(&person)
                                != Some(core_people::Standing::Out)
                    })
                    .collect()
            } else {
                roster.members.iter().collect()
            };
            if is_root && filtered.is_empty() {
                continue;
            }
            membership_bytes.extend_from_slice(&project.0.to_stored());
            for m in filtered {
                membership_bytes.extend_from_slice(&m.who.to_stored());
                membership_bytes.push(u8::from(m.window.from.is_some()));
                if let Some(from) = m.window.from {
                    membership_bytes.extend_from_slice(&from.0.to_le_bytes());
                }
                membership_bytes.push(u8::from(m.window.until.is_some()));
                if let Some(until) = m.window.until {
                    membership_bytes.extend_from_slice(&until.0.to_le_bytes());
                }
            }
        }
    }
    for (k, row) in read.snapshot.scan(&core_scope::TABLE_CONTACT, b"") {
        membership_bytes.extend_from_slice(&k);
        membership_bytes.extend_from_slice(&row.version().to_stored());
    }
    let mut circle_ids: Vec<_> = read.folded.grant.circles().map(|c| c.id).collect();
    circle_ids.sort_by_key(|c| c.0);
    let mut grant_bytes = Vec::new();
    grant_bytes.extend_from_slice(live_profile.as_str().as_bytes());
    grant_bytes.push(0u8);
    let resolved_subjects: Vec<Holder> = subjects
        .iter()
        .map(|subj| {
            let holder = destination_holder(read, *subj);
            mix_subject_holder_epoch(read, *subj, holder, &mut membership_bytes, &mut grant_bytes);
            holder
        })
        .collect();
    for circle_id in &circle_ids {
        membership_bytes.extend_from_slice(&circle_id.0.to_stored());
        for &holder in &resolved_subjects {
            let eff = read
                .folded
                .grant
                .effective(holder, *circle_id, read.times.authority);
            membership_bytes.extend_from_slice(&eff.pins.membership.to_stored());
            membership_bytes.extend_from_slice(&eff.pins.circle.to_stored());
            grant_bytes.extend_from_slice(&eff.pins.subject.to_stored());
            grant_bytes.extend_from_slice(&eff.pins.limits.to_stored());
        }
    }
    let membership_rev = revision(b"p10.audience_epoch.membership", &membership_bytes);

    let dest_chain = parent_chain_of(read, destination_place)
        .unwrap_or_else(|_| ParentChain::alone(*destination_place));
    if let Ok(rt) = role_table_in_force(read, &dest_chain)
        && let Ok(rt_bytes) = postcard::to_allocvec(&rt)
    {
        grant_bytes.extend_from_slice(&rt_bytes);
    }
    grant_bytes.extend_from_slice(&(max_hops_in_force(read, &dest_chain) as u64).to_le_bytes());
    let mut grant_entries: Vec<(Id, u8, u8, u8, usize, usize)> =
        read.folded
            .grant
            .all()
            .map(|(g, state)| {
                let tag = match state {
                    core_grant::GrantState::None => 0u8,
                    core_grant::GrantState::Standing => 1u8,
                    core_grant::GrantState::Ended => 2u8,
                };
                let lapsed = u8::from(core_grant::lapse_due(
                    &read.folded.grant,
                    &g.id,
                    read.times.authority,
                ));
                let paused = if state == core_grant::GrantState::Standing {
                    let grant_chain = match g.reach {
                        Reach::At(place) => parent_chain_of(read, &place)
                            .unwrap_or_else(|_| ParentChain::alone(place)),
                        Reach::Vault => dest_chain.clone(),
                    };
                    u8::from(match pause_after(read, &grant_chain) {
                        Ok(val) => grant_chain_not_paused(read, g, &val).is_err(),
                        Err(_) => true,
                    })
                } else {
                    0u8
                };
                (
                    g.id.0,
                    tag,
                    lapsed,
                    paused,
                    g.powers.len(),
                    g.narrowings.len(),
                )
            })
            .collect();
    grant_entries.sort();
    grant_bytes.reserve(grant_entries.len() * 52);
    for (gid, tag, lapsed, paused, plen, nlen) in grant_entries {
        grant_bytes.extend_from_slice(&gid.to_stored());
        grant_bytes.push(tag);
        grant_bytes.push(lapsed);
        grant_bytes.push(paused);
        grant_bytes.extend_from_slice(&(plen as u64).to_le_bytes());
        grant_bytes.extend_from_slice(&(nlen as u64).to_le_bytes());
    }
    let grant_rev = revision(b"p10.audience_epoch.grant", &grant_bytes);

    AudienceEpoch {
        membership_rev,
        grant_rev,
    }
}

/// Projects an audience / stream subscription for `destination_place` bound to its live [`AudienceEpoch`].
pub fn project_audience(
    read: &ReadState,
    destination_place: &Place,
    contacts: &[Id],
    profile: DisclosureProfile,
) -> ProjectedAudience {
    let destination = destination_roster_for_read(read, destination_place);
    // The projected profile is a request. The epoch must cover the live profile.
    let epoch = epoch_for_roster(
        read,
        destination_place,
        &destination,
        disclosure_profile_in_force(read),
    );
    ProjectedAudience::project(&destination, contacts, read.times.authority, epoch, profile)
}

/// Revalidates `projected` against the current `ReadState` and judges row admission through the
/// unified central [`Clamp`] on `DisclosureSurface::StreamRevalidation`.
///
/// Checks destination, epoch (covering membership, Grants, Grant pause, and `scope.disclosure_profile`),
/// live profile, and live readers FIRST (`scope.audience_revoked` without leaking private circle
/// labels), then evaluates row admission respecting `live_profile`:
/// - Under `MeetAllReaders`: every row must be admitted by all present readers.
/// - Under `OwnerPresentTierB`: Tier B rows admitted by a present Owner succeed with
///   `presence_notice == true` even when non-Owner readers cannot read them, while Tier A rows and
///   Owner-absent Tier B rows are refused with `scope.audience_wider`.
#[allow(clippy::too_many_arguments)]
pub fn revalidate_projected_audience_with_clamp(
    read: &ReadState,
    projected: &ProjectedAudience,
    destination_place: &Place,
    contacts: &[Id],
    role_table: &Value,
    public: &[Place],
    shown: &[Shown],
    caller_clamp: Option<&Clamp>,
    tier: Tier,
) -> Result<(AudienceBound, DisclosureVerdict), Refusal> {
    let live_destination = destination_roster_for_read(read, destination_place);
    let live_profile = disclosure_profile_in_force(read);
    let live_epoch = epoch_for_roster(read, destination_place, &live_destination, live_profile);
    let named = named_readers(&live_destination, contacts, read.times.authority);
    let readers = readers_of(read, &named, role_table, public);
    let recipients: Vec<_> = named
        .iter()
        .zip(&readers)
        .map(|(subject, reader)| {
            let owner = match subject {
                Named::Person(who) => {
                    is_owner(PersonId(*who), &read.folded.grant, &read.folded.people)
                }
                Named::Contact(_) => false,
            };
            Recipient {
                id: reader.id(),
                reader: Some(reader),
                owner,
            }
        })
        .collect();
    let rows = DisclosureRows::new(shown, tier);
    let live_clamp = rows.clamp(
        Some(&read.snapshot),
        live_destination.of,
        read.times.authority,
        live_profile,
        &recipients,
    );
    let tiered_rows: Vec<(Tier, Shown)> = shown
        .iter()
        .copied()
        .map(|r| (effective_tier(tier, r.level), r))
        .collect();
    let (bound, mut verdict) = projected.validate_for_delivery_clamped(
        live_epoch,
        live_profile,
        &live_destination,
        contacts,
        &tiered_rows,
        &live_clamp,
        read.times.authority,
    )?;
    if let Some(clamp) = caller_clamp {
        if clamp.profile() != live_profile {
            return Err(Refusal::new(
                core_scope::words::AUDIENCE_REVOKED,
                format!(
                    "caller disclosure clamp for {} does not match live profile: revalidate",
                    projected.destination
                ),
            ));
        }
        if !shown.is_empty() {
            let caller_verdict =
                clamp.admits_derived(DisclosureSurface::StreamRevalidation, &rows.tiered_checks());
            if !caller_verdict.admitted {
                return Err(Refusal::new(
                    core_scope::words::AUDIENCE_WIDER,
                    format!(
                        "stream delivery for {} refused under {} caller disclosure clamp",
                        projected.destination,
                        live_profile.as_str()
                    ),
                ));
            }
            verdict.presence_notice |= caller_verdict.presence_notice;
        }
    }
    Ok((bound, verdict))
}

/// Revalidates `projected` against the current `ReadState` before delivery or stream read.
/// Immediately fails with `scope.audience_revoked` on any destination mismatch, membership change,
/// Grant revocation/pause, or `scope.disclosure_profile` change without leaking private labels.
pub fn revalidate_projected_audience(
    read: &ReadState,
    projected: &ProjectedAudience,
    destination_place: &Place,
    contacts: &[Id],
    role_table: &Value,
    public: &[Place],
    shown: &[Shown],
) -> Result<AudienceBound, Refusal> {
    revalidate_projected_audience_with_clamp(
        read,
        projected,
        destination_place,
        contacts,
        role_table,
        public,
        shown,
        None,
        Tier::B,
    )
    .map(|(bound, _)| bound)
}
