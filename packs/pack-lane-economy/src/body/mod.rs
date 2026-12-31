//! The compiled body: the lane and its policy, the period and its mint, the seats, the proposal, the reads, the
//! port and the hook here; the arm, its verdicts, its review and the overdue job in `arms`.
//!
//! Every row lies at the lane's place and is keyed under the lane's id, and every verb acts at the call's place: a
//! family, an arm and a period named in the input are looked for among the rows of THIS lane only.
// CHOICE[lane-family-place]: the design acts on an arm "at the family" (a child project of the lane); a place does not nest projects, so every verb acts at the lane's project and a family is an id.

mod arms;

use crate::division::{self, ScoredRung, SeatTerms, SettledClaim};
use crate::forms::{
    ArmRow, ClaimRow, FamilyRef, LaneSeen, NoticeRow, PeriodRow, PeriodSeen, ProposalRow,
    ProposeArgs, Proposed, Runs, SeatArgs, SeatOutcome, SeatRow, ShareUsed,
};
use crate::policy::{LanePolicy, PeriodClock, RuleRef, ShareRule, Track};
use crate::room::PeriodRoom;
use crate::{
    arm::RungEnd, arm::RungState, declaration, gpu, hooks, jobs, keys, kinds, ports, purposes,
    verbs, words,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    Phase, Pin, read_input,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The most families one proposal names: the division's own ceiling of seats.
const PROPOSAL_CEILING: usize = division::SEATS_CEILING;

/// The body of the lane economy.
pub struct LaneBody {
    declaration: Declaration,
}

/// A lane as an act reads it: its id (of the call's place) and its policy (the keys in force there).
pub(crate) struct Lane {
    pub id: Id,
    pub policy: LanePolicy,
    /// The lane's project in Memory: the source of every row written about the lane.
    pub source: RowKey,
}

/// The period an act stands in: its index, its row, and the write that makes it when this act is its first.
pub(crate) struct PeriodNow {
    pub index: u32,
    pub row: PeriodRow,
    pub mint: Batch,
    pub minted: bool,
}

impl LaneBody {
    pub fn new() -> LaneBody {
        LaneBody {
            declaration: declaration(),
        }
    }

    /// The verb's own form: the frame read as the verb's declaration says, then its `args`.
    fn args<T: DeserializeOwned>(
        &self,
        verb: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<T, Refusal> {
        let decl = self
            .declaration
            .verbs
            .iter()
            .find(|v| &v.name == verb)
            .ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args)
            .map_err(|_| unreadable(&format!("the arguments of {verb}")))
    }

    /// The value of a key in force at the act's place, or the key's default.
    fn value(&self, cx: &ActContext, key: &Name) -> Value {
        let decl = self
            .declaration
            .keys
            .iter()
            .find(|k| &k.name == key)
            .expect("a key this pack declares");
        cx.settings
            .get(key)
            .cloned()
            .unwrap_or_else(|| decl.default.clone())
    }

    /// A key's whole number, zero or more; any other value is refused with the key's name.
    pub(crate) fn number(&self, cx: &ActContext, key: &Name) -> Result<u64, Refusal> {
        self.value(cx, key)
            .as_int()
            .and_then(|n| u64::try_from(n).ok())
            .ok_or_else(|| policy_refused(key.as_str()))
    }

    fn number32(&self, cx: &ActContext, key: &Name) -> Result<u32, Refusal> {
        u32::try_from(self.number(cx, key)?).map_err(|_| policy_refused(key.as_str()))
    }

    /// A row of the pack's own table written through Memory with its lineage. `sources` are EVERY row whose content
    /// it holds (a put again replaces the sources a row had): an erase of any of them takes the row with the pack's
    /// body switched off. Memory expects the row as the act's view gives it.
    pub(crate) fn put<T: Serialize>(
        &self,
        core: &dyn CoreCalls,
        view: &dyn View,
        cx: &ActContext,
        key: RowKey,
        kind: &Name,
        row: &T,
        sources: &[RowKey],
    ) -> Result<Batch, Refusal> {
        let decl = self
            .declaration
            .kinds
            .iter()
            .find(|k| &k.name == kind)
            .expect("a kind this pack declares");
        let writer = core.memory().writer().unwrap_or(Writer {
            id: cx.actor.id,
            class: WriterClass::Agent,
        });
        let (memory, write) = (core.memory(), WriteContext { writer, at: cx.at });
        // A source that is a row of the pack's own table (an arm's seat) stands: Memory takes it in a batch of its own.
        if sources.iter().all(|source| source.table == TABLE_ENTITY) {
            memory.put_table_row(view, decl, &write, draft(key, kind, cx, row), sources)
        } else {
            memory.put_table_row_in_batch(
                view,
                decl,
                &write,
                draft(key, kind, cx, row),
                sources,
                &Batch::new(),
            )
        }
    }

    /// What a period of the act's project allows and how long one lasts, both in seconds, as the Owner set them. `None`:
    /// one of the two is not set (0), or the place lies in no project.
    fn allowance(&self, cx: &ActContext) -> Result<Option<(u64, u64)>, Refusal> {
        let (allowance_secs, period_secs) = (
            self.number(cx, &keys::ALLOWANCE)?,
            self.number(cx, &keys::PERIOD)?,
        );
        let set = allowance_secs != 0 && period_secs != 0 && lane_source(cx).is_some();
        Ok(set.then_some((allowance_secs, period_secs)))
    }

    /// The lane at the act's place: the keys in force there as one policy. No lane where `lane.allowance` or
    /// `lane.period` is not set (0).
    pub(crate) fn lane(&self, cx: &ActContext) -> Result<Lane, Refusal> {
        let set = self.allowance(cx)?;
        // A lane is a project: its verbs are called at the project's own place, where its rows lie. A call at the
        // vault's level, or at a part of the project, would read and write another set of rows.
        let at_a_project = cx.place.facet == Axis::Whole && cx.place.relationship == Axis::Whole;
        let set = set.filter(|_| at_a_project).zip(lane_source(cx));
        let Some(((allowance_secs, period_secs), source)) = set else {
            return Err(Refusal::new(
                words::NO_LANE,
                "no lane at this place: a lane is a project where the Owner set lane.allowance and lane.period, and its verbs are called at that project",
            ));
        };
        let list = |key: &Name| {
            self.value(cx, key)
                .as_list()
                .map(<[Value]>::to_vec)
                .ok_or_else(|| policy_refused(key.as_str()))
        };
        // The offers a lane manages are named once each, none blank (the old line's check).
        let offers: Vec<String> = list(&keys::OFFERS)?
            .iter()
            .map(|offer| offer.as_text().unwrap_or("").to_string())
            .collect();
        if !crate::policy::offers_valid(&offers) {
            return Err(policy_refused(keys::OFFERS.as_str()));
        }
        // The ruling, fail closed vault-wide: a lane's list lies inside the vault's one list, which the hook judges by.
        // The key's strictest says every offer is managed: then every offer of the lane lies inside it.
        let vault_list = self.value(cx, &keys::MANAGED_OFFERS);
        let held = match managed_offers(&vault_list) {
            ManagedOffers::Every => None,
            ManagedOffers::Listed(held) => Some(held),
            ManagedOffers::NoList => Some(Vec::new()),
        };
        if let Some(outside) = held.and_then(|held| {
            offers
                .iter()
                .find(|offer| !held.contains(&offer.as_str()))
                .cloned()
        }) {
            return Err(Refusal::new(
                words::OFFER_MANAGED_BY_NO_LANE,
                format!(
                    "{} names the offer {outside}, which {} at the vault does not hold: no lane manages it; add it there, or take it out of {}",
                    keys::OFFERS,
                    keys::MANAGED_OFFERS,
                    keys::OFFERS
                ),
            ));
        }
        let rung_caps_secs = list(&keys::RUNGS)?
            .iter()
            .map(|cap| {
                cap.as_int()
                    .and_then(|n| u64::try_from(n).ok())
                    .ok_or_else(|| policy_refused(keys::RUNGS.as_str()))
            })
            .collect::<Result<Vec<u64>, Refusal>>()?;
        let rules = list(&keys::RULE)?
            .iter()
            .map(|rule| {
                rule_named(rule)
                    .map(RuleRef::current)
                    .ok_or_else(|| policy_refused(keys::RULE.as_str()))
            })
            .collect::<Result<Vec<RuleRef>, Refusal>>()?;
        let pinned_track = match self
            .value(cx, &keys::PINNED_TRACK)
            .as_name()
            .map(Name::as_str)
        {
            Some("demand") => Track::Demand,
            Some("interest") => Track::Interest,
            _ => return Err(policy_refused(keys::PINNED_TRACK.as_str())),
        };
        let policy = LanePolicy {
            period_secs,
            allowance_secs,
            rung_caps_secs,
            pinned_per_mille: self.number32(cx, &keys::PINNED)?,
            pinned_track,
            seat_cap: self.number32(cx, &keys::SEAT_CAP)?,
            pinned_seat_cap: self.number32(cx, &keys::PINNED_SEAT_CAP)?,
            floor_arms: self.number32(cx, &keys::FLOOR_ARMS)?,
            reserve_floors: self.number32(cx, &keys::RESERVE)?,
            new_idea_slots: self.number32(cx, &keys::NEW_IDEA_SLOTS)?,
            new_idea_periods: self.number32(cx, &keys::NEW_IDEA_PERIODS)?,
            rules,
            window_periods: self.number32(cx, &keys::WINDOW_PERIODS)?,
            posterior_slots: self.number32(cx, &keys::POSTERIOR_SLOTS)?,
            posterior_evidence: self.number32(cx, &keys::POSTERIOR_EVIDENCE)?,
            running_per_family: self.number32(cx, &keys::RUNNING_PER_FAMILY)?,
            review_secs: self.number(cx, &keys::REVIEW_SECONDS)?,
            forecast_required: self
                .value(cx, &keys::FORECAST_REQUIRED)
                .as_bool()
                .ok_or_else(|| policy_refused(keys::FORECAST_REQUIRED.as_str()))?,
            forecast_score_after: self.number32(cx, &keys::FORECAST_SCORE_AFTER)?,
            hold_ttl_secs: self.number(cx, &keys::HOLD_TTL)?,
            pinned_mode: Default::default(),
            invalid_cost: Default::default(),
        };
        Ok(Lane {
            id: lane_id(cx),
            policy,
            source,
        })
    }

    /// The period that holds `at`, as the rows give it: the newest minted period while it has not ended, else the
    /// division of the next one under the policy in force (made once, at the first write inside it: `mint` holds
    /// that write, and a read drops it). The same rows and the same moment give the same division; a write hands
    /// `core` in, a read hands `None`.
    pub(crate) fn period_at(
        &self,
        cx: &ActContext,
        view: &dyn View,
        lane: &Lane,
        at: Moment,
        core: Option<&dyn CoreCalls>,
    ) -> Result<PeriodNow, Refusal> {
        let newest = newest_period(view, cx, lane.id)?;
        if let Some((index, row)) = newest.clone().filter(|(_, row)| at < row.end) {
            return Ok(PeriodNow {
                index,
                row,
                mint: Batch::new(),
                minted: true,
            });
        }
        // One sequential schedule gives the bounds, the window, the count that ages a seat and the period a proposal
        // names: a change of `lane.period` skips no index, and the window ends where the period starts.
        let out_of_range = || policy_refused(keys::PERIOD.as_str());
        let first = match &newest {
            Some((newest, _)) => newest.checked_add(1).ok_or_else(out_of_range)?,
            None => 0,
        };
        let clock = clock_after(newest.as_ref().map(|(_, row)| row), lane.policy.period_secs);
        let counted = clock.index_at(at).map_err(|_| out_of_range())?;
        let index = first.checked_add(counted).ok_or_else(out_of_range)?;
        let (start, end) = clock.bounds(counted).ok_or_else(out_of_range)?;
        let seats: Vec<SeatTerms> = rows::<SeatRow>(view, cx, &kinds::SEAT, lane.id)?
            .into_iter()
            .map(|(_, _, seat)| seat.terms)
            .collect();
        lane.policy
            .check(
                Moment(0),
                division::seat_counts(&lane.policy, &seats, index),
            )
            .map_err(|refused| policy_refused(refused.key()))?;
        let window = clock
            .window_of(counted, lane.policy.window_periods)
            .ok_or_else(out_of_range)?;
        let (claims, rungs) = settled(view, cx, lane.id)?;
        let tallies = division::window_tallies(window, &claims, &rungs);
        let proposal = read_row::<ProposalRow>(view, cx, &proposal_key(lane.id, index))?
            .map(|(_, proposal)| proposal);
        let division = division::divide_period(
            lane.id,
            index,
            &lane.policy,
            &seats,
            &tallies,
            proposal.as_ref().map(|p| p.ceilings.as_slice()),
        )
        .map_err(|refused| {
            Refusal::new(
                words::DIVISION_REFUSED,
                format!("the period was not divided: {refused:?}"),
            )
        })?;
        // The digest names the whole economic snapshot (old `gpu_line/mint.rs`): the bounds, the tallies' cutoff (the
        // window they were read in) and the division; never the seed.
        let digest = Id::of_record(purposes::PERIOD_DIGEST, &(start, end, window, &division))
            .map_err(|_| unreadable("the division's fields"))?;
        // A two-rule period draws its seed at the mint (a write: `core` is at hand); a preview shows none. The commit
        // is stored beside it, and this pack's reads withhold the seed until the period has ended.
        let cohort_seed = match core {
            Some(core) if lane.policy.rules.len() == 2 => Some(core.act_random()?),
            _ => None,
        };
        let row = PeriodRow {
            start,
            end,
            division,
            digest,
            cohort_seed_commit: cohort_seed.as_ref().map(crate::cohort::cohort_seed_commit),
            cohort_seed,
        };
        let key = period_key(lane.id, index);
        let mint = match core {
            Some(core) => self.put(
                core,
                view,
                cx,
                key,
                &kinds::PERIOD,
                &row,
                std::slice::from_ref(&lane.source),
            )?,
            None => Batch::new(),
        };
        Ok(PeriodNow {
            index,
            row,
            mint,
            minted: false,
        })
    }

    // ---- reads ----

    /// `lane.get`: the lane at the call's place. It mints nothing.
    fn get(&self, cx: &ActContext, view: &dyn View) -> Result<Answer, Refusal> {
        let lane = self.lane(cx)?;
        let period = rows::<PeriodRow>(view, cx, &kinds::PERIOD, lane.id)?
            .pop()
            .and_then(|(key, _, mut row)| {
                // The seed of a two-rule period is withheld until the period has ended.
                if cx.at < row.end {
                    row.cohort_seed = None;
                }
                Some(PeriodSeen {
                    index: index_of(&key)?,
                    row,
                    minted: true,
                })
            });
        let seen = LaneSeen {
            lane: lane.id,
            period,
            seats: rows::<SeatRow>(view, cx, &kinds::SEAT, lane.id)?
                .into_iter()
                .map(|(_, _, row)| row)
                .collect(),
            proposals: rows::<ProposalRow>(view, cx, &kinds::PROPOSAL, lane.id)?
                .into_iter()
                .map(|(_, _, row)| row)
                .collect(),
            notices: rows::<NoticeRow>(view, cx, &kinds::NOTICE, lane.id)?
                .into_iter()
                .map(|(_, _, row)| row)
                .collect(),
        };
        Ok(answer(&seen, Batch::new()))
    }

    /// `lane.preview`: the NEXT period as the rows and the keys would divide it now. It writes nothing.
    fn preview(&self, cx: &ActContext, view: &dyn View) -> Result<Answer, Refusal> {
        let lane = self.lane(cx)?;
        let now = self.period_at(cx, view, &lane, cx.at, None)?;
        // With the current period minted, the next one is the period that holds its end.
        let next = if now.minted {
            self.period_at(cx, view, &lane, now.row.end, None)?
        } else {
            now
        };
        Ok(answer(
            &PeriodSeen {
                index: next.index,
                row: next.row,
                minted: false,
            },
            Batch::new(),
        ))
    }

    /// The port `lane.share_used`: the part of its allowance that the lane of the project asked for has used in its running
    /// period. The period and what it allows stand in this pack's rows: a minted one keeps the allowance it was divided
    /// under. While none runs they are what the next mint would write. When work ran is the caller's to say. It writes
    /// nothing, and it divides nothing: a lane whose other keys are not set yet is told too.
    fn share_used(
        &self,
        cx: &ActContext,
        view: &dyn View,
        asked: Runs,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        // The place asked for may be a part of the project: the rows of its lane lie at the whole of it.
        let place = Place {
            facet: Axis::Whole,
            relationship: Axis::Whole,
            ..asked.at
        };
        let mut project = ActContext {
            place,
            ..cx.clone()
        };
        // The act may stand at a wider place, and its Settings are those in force there.
        for key in [keys::ALLOWANCE, keys::PERIOD] {
            let value = core.setting_at(&key, &asked.at)?;
            project.settings.insert(key, value);
        }
        let Some((next_secs, period_secs)) = self.allowance(&project)? else {
            return Ok(answer(&None::<ShareUsed>, Batch::new()));
        };
        let newest = newest_period(view, &project, lane_id(&project))?.map(|(_, row)| row);
        let (start, end, allowance_secs) = match newest {
            Some(row) if cx.at < row.end => {
                (row.start, row.end, row.division.policy.allowance_secs)
            }
            last => {
                let clock = clock_after(last.as_ref(), period_secs);
                let counted = clock.index_at(cx.at).ok();
                let (start, end) = counted
                    .and_then(|counted| clock.bounds(counted))
                    .ok_or_else(|| policy_refused(keys::PERIOD.as_str()))?;
                (start, end, next_secs)
            }
        };
        let used_ms = asked.runs.iter().fold(0_u64, |used, (from, until)| {
            let (from, until) = ((*from).max(start), (*until).min(end));
            used.saturating_add(until.0.saturating_sub(from.0))
        });
        let share = ShareUsed {
            used_ms,
            allowance_secs,
        };
        Ok(answer(&Some(share), Batch::new()))
    }

    // ---- the seats and the proposal ----

    /// `lane.family.seat`: the lead seats a family inside the seat keys; a seat past a lead's cap is the Owner's own
    /// act. A seat asked after its period began counts from the next mint; it takes a floor at once from its side's
    /// reserve while one is left, and a new idea takes a free slot of the new-idea pool or is refused.
    fn seat(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: SeatArgs,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let lane = self.lane(cx)?;
        if let Some(held) = arms::family_is_a_project(core, cx.place, args.family)? {
            return Ok(Answer::waiting_on(held));
        }
        let now = self.period_at(cx, view, &lane, cx.at, Some(core))?;
        // A lead's cap and a seat's floor are the policy in force: the minted period's. An edit applies from the next mint.
        let (period, next) = (
            &now.row.division,
            now.index
                .checked_add(1)
                .ok_or_else(|| policy_refused(keys::PERIOD.as_str()))?,
        );
        let seats = rows::<SeatRow>(view, cx, &kinds::SEAT, lane.id)?;
        let key = seat_key(lane.id, args.family);
        let stored = seats.iter().find(|(k, _, _)| k == &key);
        let seat = Id::of(
            purposes::SEAT,
            &[lane.id.as_bytes(), args.family.as_bytes()],
        );
        let others: Vec<SeatTerms> = seats
            .iter()
            .filter(|(k, _, _)| k != &key)
            .map(|(_, _, row)| row.terms.clone())
            .collect();
        // A new seat keeps the seats it replaces that took a late floor or slot in this period: the room counts them.
        let mut replaced: Vec<SeatTerms> = stored
            .map(|(_, _, row)| row.replaced.clone())
            .unwrap_or_default();
        let terms = match stored {
            // The seat's logical key is its family: the same ask answers the seat already made; another track is refused.
            Some((_, _, row)) if live(&row.terms, period.policy.new_idea_periods, now.index) => {
                if row.terms.asked_track() != args.track {
                    return Err(Refusal::new(
                        words::SEAT_STANDS,
                        "the family holds a seat on another track: unseat it first",
                    ));
                }
                return Ok(answer(
                    &SeatOutcome {
                        seat,
                        from_period: row.terms.first_funded_period(),
                    },
                    now.mint,
                ));
            }
            // An unseat of this period taken back: the seat's terms stand as they were.
            Some((_, _, row))
                if row.terms.lapsed_from_period == Some(next)
                    && row.terms.asked_track() == args.track =>
            {
                SeatTerms {
                    lapsed_from_period: None,
                    ..row.terms.clone()
                }
            }
            _ => {
                replaced.extend(stored.map(|(_, _, row)| row.terms.clone()));
                replaced.retain(|earlier| earlier.late_floor_in(now.index).is_some());
                let all: Vec<SeatTerms> =
                    seats.iter().flat_map(|(_, _, row)| row.in_room()).collect();
                let room = PeriodRoom::fold(period, &all, &[]);
                let floor = period.floor_secs();
                let late_floor = if args.track == Track::NewIdea {
                    if room.new_idea_slots_taken()
                        >= usize::try_from(period.policy.new_idea_slots).unwrap_or(usize::MAX)
                    {
                        return Err(Refusal::new(
                            words::NO_SEAT_FREE,
                            format!(
                                "every new-idea slot of this period is taken: {} gives {} a period",
                                keys::NEW_IDEA_SLOTS,
                                period.policy.new_idea_slots
                            ),
                        ));
                    }
                    Some((now.index, floor))
                } else if room.holds_floor(&args.family) {
                    // A seat that replaces one which held a floor this period gets no second floor in it: the family keeps
                    // that one, counted by the seat that took it (kept in `replaced`).
                    None
                } else if room.reserve_left(period.policy.side_of(args.track)) < floor {
                    None
                } else {
                    Some((now.index, floor))
                };
                let mut terms = SeatTerms {
                    seat,
                    family: args.family,
                    track: args.track,
                    graduated_from: None,
                    lapsed_from_period: None,
                    effective_from_period: next,
                    late_floor,
                    new_idea_lapse: None,
                };
                // A new idea's lapse is fixed now, by the minted period's policy.
                terms.new_idea_lapse = terms.lapses_from(period.policy.new_idea_periods);
                terms
            }
        };
        // The seats of a track a lead may fill: the pinned track's `lane.pinned_seat_cap`, demand's `lane.seat_cap`,
        // none on an interest track the lane does not pin, and no cap for new ideas, which the period's slots bound.
        let cap = match args.track {
            Track::NewIdea => None,
            track if track == period.policy.pinned_track => Some((
                period.policy.pinned_seat_cap,
                &keys::PINNED_SEAT_CAP,
                words::PINNED_SEAT_IS_OWNERS,
            )),
            Track::Demand => Some((period.policy.seat_cap, &keys::SEAT_CAP, words::NO_SEAT_FREE)),
            Track::Interest => Some((0, &keys::PINNED_TRACK, words::PINNED_SEAT_IS_OWNERS)),
        };
        let filled = others
            .iter()
            .filter(|other| other.lapsed_from_period.is_none() && other.track == args.track)
            .count();
        if let Some((cap, cap_key, word)) = cap
            && filled >= usize::try_from(cap).unwrap_or(usize::MAX)
            && !core.grant_basis().is_granted()
        {
            return Err(Refusal::new(
                word,
                format!(
                    "{filled} such seats stand and {cap_key} lets a lead fill {cap}: a holder of the act power of lane.family.seat (every Owner, or anyone an Owner gave it to) seats past it, or {cap_key} is changed"
                ),
            ));
        }
        // The seat is listed from the next mint: the policy in force now must fund it.
        let all: Vec<SeatTerms> = others.iter().cloned().chain([terms.clone()]).collect();
        lane.policy
            .check(
                Moment(0),
                division::seat_counts(&lane.policy, &all, terms.effective_from_period.max(next)),
            )
            .map_err(|refused| policy_refused(refused.key()))?;
        let from_period = terms.first_funded_period();
        let batch = now.mint.and(self.put(
            core,
            view,
            cx,
            key,
            &kinds::SEAT,
            &SeatRow {
                terms,
                seated_by: cx.actor.id,
                replaced,
            },
            &lane_sources(&lane),
        )?);
        Ok(answer(&SeatOutcome { seat, from_period }, batch))
    }

    /// `lane.family.unseat`: the seat is funded for the last time in the period that stands.
    fn unseat(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: FamilyRef,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let lane = self.lane(cx)?;
        let now = self.period_at(cx, view, &lane, cx.at, Some(core))?;
        let key = seat_key(lane.id, args.family);
        let (_, mut seat) = read_row::<SeatRow>(view, cx, &key)?.ok_or_else(|| {
            Refusal::new(words::NO_SUCH_SEAT, "the family holds no seat on this lane")
        })?;
        let next = now.index.saturating_add(1);
        if seat
            .terms
            .lapsed_from_period
            .is_none_or(|lapse| lapse > next)
        {
            seat.terms.lapsed_from_period = Some(next);
        }
        let out = SeatOutcome {
            seat: seat.terms.seat,
            from_period: seat.terms.lapsed_from_period.unwrap_or(next),
        };
        let batch = now.mint.and(self.put(
            core,
            view,
            cx,
            key,
            &kinds::SEAT,
            &seat,
            &lane_sources(&lane),
        )?);
        Ok(answer(&out, batch))
    }

    /// `lane.plan.propose`: the ceilings of the families for the next period (#10524). One standing proposal for
    /// each lane and period; a later one replaces it. The mint checks it, and else falls back to the rule's own.
    /// A family draws on the lane's own allowance: a share larger than that is refused here.
    fn propose(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: ProposeArgs,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let lane = self.lane(cx)?;
        if args.ceilings.len() > PROPOSAL_CEILING {
            return Err(unreadable(&format!(
                "a proposal of more than {PROPOSAL_CEILING} families"
            )));
        }
        let allowance = lane.policy.allowance_secs;
        let over = args.ceilings.iter().find(|(_, secs)| *secs > allowance);
        if let Some((family, secs)) = over {
            return Err(Refusal::new(
                words::NO_ROOM,
                format!(
                    "a share of {secs} seconds for family {} is larger than the lane's own \
                     allowance; the largest amount that fits is {allowance} seconds",
                    family.to_hex()
                ),
            ));
        }
        let now = self.period_at(cx, view, &lane, cx.at, Some(core))?;
        let period = now.index.saturating_add(1);
        let key = proposal_key(lane.id, period);
        let batch = now.mint.and(self.put(
            core,
            view,
            cx,
            key,
            &kinds::PROPOSAL,
            &ProposalRow {
                period,
                ceilings: args.ceilings,
                by: cx.actor.id,
            },
            std::slice::from_ref(&lane.source),
        )?);
        Ok(answer(&Proposed { period }, batch))
    }

    // ---- the hook ----

    /// Before `gpu.order.place` and `gpu.order.place_open` (the ruling: a managed machine takes no order that has no
    /// claim, and an order that cannot land on one is never stopped). `gpu` fits and chooses the machine AFTER this
    /// hook, among every offer of the vault, so what the order may land on is read from its BINDING words alone: the
    /// machines its limits require (a wish binds nothing and is not read). The managed offers are the vault's one list
    /// `lane.managed_offers`, read the same at every place (the key is set at the vault only), so an order placed at
    /// the vault, the root or a project with no lane is judged as one placed at a lane. An order with no claim goes on
    /// only when its limits name machines and none is a managed offer; every other order is skipped, naming the managed
    /// offers it could land on.
    // CHOICE[LANE-Q1]: reading A. An offer no lane names meets no rule of this pack. Under reading B this hook goes.
    // NAMES-GAP[gpu-jobs]: no read of the offers an order may land on, no placement that leaves out the offers another
    // pack manages, and the chosen machine is not told before the send: until one is published this FAILS CLOSED: an
    // order its limits do not bind away from every managed offer is skipped, also when no machine it could land on is
    // managed.
    fn managed_offer(
        &self,
        cx: &ActContext,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        if point.phase != Phase::Before
            || ![gpu::ORDER_PLACE, gpu::ORDER_PLACE_OPEN].contains(&point.verb)
        {
            return Err(no_such_entry(&point.verb));
        }
        let list = self.value(cx, &keys::MANAGED_OFFERS);
        let bound = || {
            // An order this hook cannot read while an offer is managed does not go on unread.
            let frame: ActInput = postcard::from_bytes(&point.args)
                .map_err(|_| unreadable("the frame of the order"))?;
            machines_order_is_bound_to(&frame.args).ok_or_else(|| unreadable("the order"))
        };
        Ok(vec![judge_unclaimed_order(&list, bound)?])
    }
}

impl Default for LaneBody {
    fn default() -> Self {
        Self::new()
    }
}

impl CompiledBody for LaneBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        _pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        use core_pack_api::PowerRequirement;
        if name != &verbs::SEAT {
            return Ok(PowerRequirement::ordinary());
        }
        let args: crate::forms::SeatArgs = self.args(name, cx, input)?;
        let lane = self.lane(cx)?;
        let now = self.period_at(cx, view, &lane, cx.at, None)?;
        let seats = rows::<SeatRow>(view, cx, &kinds::SEAT, lane.id)?;
        let mut bound: Vec<(RowKey, Id)> = seats
            .iter()
            .map(|(k, r, _)| (k.clone(), r.version()))
            .collect();
        let stored = seats
            .iter()
            .find(|(_, _, row)| row.terms.family == args.family);
        if let Some((_, _, row)) = stored
            && row.terms.lapsed_from_period.is_none()
        {
            if row.terms.asked_track() != args.track {
                return Err(Refusal::new(
                    words::SEAT_STANDS,
                    "the family holds a seat on another track: unseat it first",
                ));
            }
            return Ok(PowerRequirement::ordinary_bound(bound));
        }
        let others: Vec<&SeatTerms> = seats
            .iter()
            .filter(|(_, _, row)| row.terms.family != args.family)
            .map(|(_, _, row)| &row.terms)
            .collect();
        let period = &now.row.division;
        let cap = match args.track {
            Track::NewIdea => None,
            track if track == period.policy.pinned_track => Some(period.policy.pinned_seat_cap),
            Track::Demand => Some(period.policy.seat_cap),
            Track::Interest => Some(0),
        };
        let filled = others
            .iter()
            .filter(|other| other.lapsed_from_period.is_none() && other.track == args.track)
            .count();
        bound.sort_by(|a, b| a.0.cmp(&b.0));
        if let Some(cap) = cap
            && filled >= usize::try_from(cap).unwrap_or(usize::MAX)
        {
            return Ok(PowerRequirement::act_power_bound(bound));
        }
        Ok(PowerRequirement::ordinary_bound(bound))
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        match name {
            n if n == &verbs::GET => self
                .args::<crate::forms::Nothing>(n, cx, input)
                .and_then(|_| self.get(cx, view)),
            n if n == &verbs::PREVIEW => self
                .args::<crate::forms::Nothing>(n, cx, input)
                .and_then(|_| self.preview(cx, view)),
            n if n == &ports::SHARE_USED => {
                self.share_used(cx, view, self.args(n, cx, input)?, core)
            }
            n if n == &verbs::ARM_LIST => self.arm_list(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::FORECAST_SCORE => self
                .args::<crate::forms::Nothing>(n, cx, input)
                .and_then(|_| self.forecast_score(cx, view)),
            n if n == &verbs::SEAT => self.seat(cx, view, self.args(n, cx, input)?, core),
            n if n == &verbs::UNSEAT => self.unseat(cx, view, self.args(n, cx, input)?, core),
            n if n == &verbs::PROPOSE => self.propose(cx, view, self.args(n, cx, input)?, core),
            n if n == &verbs::ADMIT => self.admit(cx, view, self.args(n, cx, input)?, core),
            n if n == &verbs::FORECAST => self.forecast(cx, view, self.args(n, cx, input)?, core),
            n if n == &verbs::KILL => self.verdict(
                cx,
                view,
                self.args(n, cx, input)?,
                crate::arm::Decision::Kill,
                core,
            ),
            n if n == &verbs::HOLD => self.verdict(
                cx,
                view,
                self.args(n, cx, input)?,
                crate::arm::Decision::Hold,
                core,
            ),
            n if n == &verbs::PROMOTE => self.verdict(
                cx,
                view,
                self.args(n, cx, input)?,
                crate::arm::Decision::Promote,
                core,
            ),
            n if n == &verbs::INVALID => {
                let args: crate::forms::InvalidArgs = self.args(n, cx, input)?;
                self.verdict(
                    cx,
                    view,
                    args.verdict,
                    crate::arm::Decision::Invalid(args.reason),
                    core,
                )
            }
            n if n == &verbs::REVIEW_SETTLE => {
                self.review_settle(cx, view, self.args(n, cx, input)?, core)
            }
            n if n == &jobs::REVIEW_OVERDUE => self.review_overdue(cx, view, input, core),
            other => Err(no_such_entry(other)),
        }
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        _view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        if hook == &hooks::MANAGED_OFFER {
            self.managed_offer(cx, point)
        } else {
            Err(no_such_entry(hook))
        }
    }
}

/// The part of the input of `gpu.order.place` this pack reads: the machines an order's limits bind it to. The
/// fields before them are read past in their published order; nothing after them is read.
// NAMES[gpu-jobs]: `PlaceArgs { workload, request, cutoff_ms, limits, .. }` of the published names (fifteenth issue); `tests` compares the bytes with that pack's own form.
#[derive(Deserialize)]
struct OrderLimitsRead {
    _workload: Id,
    _request: Option<OrderRequest>,
    _cutoff_ms: Option<u64>,
    limits: OrderLimits,
}

#[derive(Deserialize)]
struct OrderRequest {
    _threads: u32,
    _memory_mib: u64,
    _disk_mib: u64,
    _devices: Vec<(Name, u32, u64, Vec<String>, u32)>,
    _tools: Vec<(String, String)>,
    _whole_machine: bool,
}

#[derive(Deserialize)]
struct OrderLimits {
    machines: Vec<Id>,
}

/// The machines an order's limits bind it to (empty: any machine). `None`: the bytes are not the input of
/// `gpu.order.place` (a caller's key may follow it; it is not read).
pub(crate) fn machines_order_is_bound_to(args: &[u8]) -> Option<Vec<Id>> {
    let (order, _) = postcard::take_from_bytes::<OrderLimitsRead>(args).ok()?;
    Some(order.limits.machines)
}

/// The vault's `lane.managed_offers` as read: the key's strictest, a list holding the one entry
/// `words::MANAGED_OFFERS_NOT_READ` as a name, says EVERY offer is managed. The core gives a key its strictest where
/// it cannot read the vault's slot (SG-2) and where two heads at the vault meet with no value below both, so neither
/// reads as "no offer managed".
pub(crate) enum ManagedOffers<'a> {
    Every,
    Listed(Vec<&'a str>),
    NoList,
}

pub(crate) fn managed_offers(value: &Value) -> ManagedOffers<'_> {
    let Some(entries) = value.as_list() else {
        return ManagedOffers::NoList;
    };
    if entries
        .iter()
        .any(|entry| entry.as_name() == Some(&words::MANAGED_OFFERS_NOT_READ))
    {
        return ManagedOffers::Every;
    }
    ManagedOffers::Listed(
        entries
            .iter()
            .map(|offer| offer.as_text().unwrap_or(""))
            .collect(),
    )
}

/// The hook's judgement of an order with no claim, given the vault's `lane.managed_offers` and the machines the
/// order's limits bind (read only when an offer is managed). It goes on only when no offer is managed, or when its
/// limits name machines and none is a managed offer; every other order is skipped, naming why.
pub(crate) fn judge_unclaimed_order(
    list: &Value,
    bound: impl FnOnce() -> Result<Vec<Id>, Refusal>,
) -> Result<HookOutcome, Refusal> {
    let managed = match managed_offers(list) {
        // A list that is no list of offers does not let an order through unread.
        ManagedOffers::NoList => {
            return Ok(HookOutcome::Skip {
                reason: format!(
                    "{}: {} at the vault is no list of offers",
                    words::OFFER_MANAGED,
                    keys::MANAGED_OFFERS
                ),
            });
        }
        ManagedOffers::Every => {
            return Ok(HookOutcome::Skip {
                reason: format!(
                    "{}: {} at the vault could not be read, or two heads of it meet there: every offer stands as managed until the Owner sets the list at the vault again",
                    words::MANAGED_OFFERS_NOT_READ,
                    keys::MANAGED_OFFERS
                ),
            });
        }
        ManagedOffers::Listed(managed) => managed,
    };
    if managed.is_empty() {
        return Ok(HookOutcome::Continue);
    }
    let bound = bound()?;
    // NEED LANE-N1: a hook is not told the outer act of a nested call, so an order placed by a claim of this lane
    // cannot be told from any other; no claim is built (need G57), so every order is one with no claim.
    let could_land_on: Vec<&str> = if bound.is_empty() {
        managed
    } else {
        let bound: Vec<String> = bound.iter().map(offer_of_machine).collect();
        managed
            .into_iter()
            .filter(|offer| bound.iter().any(|b| b == offer))
            .collect()
    };
    if could_land_on.is_empty() {
        return Ok(HookOutcome::Continue);
    }
    Ok(HookOutcome::Skip {
        reason: format!(
            "{}: the order could land on the managed offer(s) {}",
            words::OFFER_MANAGED,
            could_land_on.join(", ")
        ),
    })
}

/// An offer as `lane.offers` names it: its machine's full id as text (`Id::to_hex`, 66 characters): `gpu.offer` is
/// keyed by the machine's id.
pub fn offer_of_machine(id: &Id) -> String {
    id.to_hex()
}

/// Whether a seat is live in period `index`: no write ended it and, a new idea, it has not lapsed.
pub(crate) fn live(terms: &SeatTerms, new_idea_periods: u32, index: u32) -> bool {
    terms.lapsed_from_period.is_none()
        && terms
            .lapses_from(new_idea_periods)
            .is_none_or(|lapse| lapse > index)
}

fn rule_named(value: &Value) -> Option<ShareRule> {
    ShareRule::of_name(value.as_name().map(Name::as_str).or(value.as_text())?)
}

/// The id of the lane at the act's place.
fn lane_id(cx: &ActContext) -> Id {
    Id::of(
        purposes::LANE,
        &[&postcard::to_allocvec(&cx.place).expect("a place encodes")],
    )
}

/// A project's row in Memory (a project is an Entity of Memory's): what a lane or a family wrote names it as a source.
pub(crate) fn project_source(project: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, project)
}

/// The project at the act's place, as a source; `None` at no project.
pub(crate) fn lane_source(cx: &ActContext) -> Option<RowKey> {
    match cx.place.project {
        Axis::One(project) => Some(project_source(project)),
        _ => None,
    }
}

/// What the lane's rows are written from: the lane's project. Its erase takes every row of the lane with the pack's
/// body switched off; an arm's reviews and notices go with the arm's own erase by their keys.
// NEED LANE-N2 (narrowed to this): a row at the lane's place cannot name its FAMILY as a source: the family's
// project entity is not shown to an act at the lane's place (`memory.source_not_shown`). The seat goes with the
// family's erase by its key (`seat_key`); the family's arms, forecasts, verdicts and reviews do not yet.
pub(crate) fn lane_sources(lane: &Lane) -> [RowKey; 1] {
    [lane.source.clone()]
}

/// What an arm's row is written from: the lane's project and its family's seat on the lane. A put again replaces a
/// row's sources, so every write of the arm names both: the family's erase takes the seat by its key, and the seat's
/// erase takes the arm by its lineage, and with it the arm's reviews, notices and claims by their keys.
pub(crate) fn arm_sources(lane: &Lane, family: Id) -> [RowKey; 2] {
    [lane.source.clone(), seat_key(lane.id, family)]
}

/// A key of the pack's own tables under its lane: `<lane>/<part>`.
fn under(kind: &Name, lane: Id, part: &[u8]) -> RowKey {
    RowKey::new(
        kind.clone(),
        [lane.to_stored().as_slice(), b"/", part].concat(),
    )
}

fn period_key(lane: Id, index: u32) -> RowKey {
    under(&kinds::PERIOD, lane, &index.to_be_bytes())
}

/// The period's index a period row's key ends in.
fn index_of(key: &RowKey) -> Option<u32> {
    Some(u32::from_be_bytes(key.key.last_chunk::<4>().copied()?))
}

/// The newest period the lane minted, with its index.
fn newest_period(
    view: &dyn View,
    cx: &ActContext,
    lane: Id,
) -> Result<Option<(u32, PeriodRow)>, Refusal> {
    let minted = rows::<PeriodRow>(view, cx, &kinds::PERIOD, lane)?.pop();
    Ok(minted.and_then(|(key, _, row)| Some((index_of(&key)?, row))))
}

/// The clock of the periods after `newest`, the last one the lane minted: they follow it at the length in force, from its
/// end, so a change of `lane.period` shortens no period. With none minted they are counted from the epoch of the
/// recording clock (no machine's first write sets the count).
fn clock_after(newest: Option<&PeriodRow>, period_secs: u64) -> PeriodClock {
    PeriodClock {
        anchor: newest.map_or(Moment(0), |row| row.end),
        period_secs,
    }
}

fn proposal_key(lane: Id, period: u32) -> RowKey {
    under(&kinds::PROPOSAL, lane, &period.to_be_bytes())
}

/// A seat is keyed `<family>/<lane>`: its kind goes with the project kind (`declaration`), so the erase of the family's
/// project takes the seat by its key with the pack's body switched off (need LANE-N2 for a seat).
fn seat_key(lane: Id, family: Id) -> RowKey {
    RowKey::new(
        kinds::SEAT,
        [
            family.to_stored().as_slice(),
            b"/",
            lane.to_stored().as_slice(),
        ]
        .concat(),
    )
}

/// An arm's key is its stored id alone: its reviews, notices and claims are keyed `<arm>/<part>` and go with its erase.
pub(crate) fn arm_key(arm: Id) -> RowKey {
    RowKey::by_id(kinds::ARM, arm)
}

/// The rows of one kind of one lane, in key order: those the act's view gives AT THE CALL'S PLACE (a caller at the
/// vault's level reads no lane's rows through a lane of another place).
pub(crate) fn rows<T: Serialize + DeserializeOwned>(
    view: &dyn View,
    cx: &ActContext,
    kind: &Name,
    lane: Id,
) -> Result<Vec<(RowKey, Row, T)>, Refusal> {
    // A period and a proposal are keyed under their lane; a seat by its family, an arm and the rows under it by the
    // arm: for those the place tells the lane.
    let prefix = if [kinds::PERIOD, kinds::PROPOSAL].contains(kind) {
        [lane.to_stored().as_slice(), b"/"].concat()
    } else {
        Vec::new()
    };
    let found: Vec<(RowKey, Row, Option<T>)> = view
        .scan(kind, &prefix)
        .into_iter()
        .filter(|(_, row)| &row.kind == kind && row.place == cx.place)
        .map(|(key, row)| {
            let form = row.read_in_form::<T>().ok();
            (RowKey::new(kind.clone(), key), row, form)
        })
        .collect();
    // A row of the pack's own kind that does not read in its form is named, never left out in silence.
    let unread = found.iter().filter(|(_, _, form)| form.is_none()).count();
    if unread > 0 {
        return Err(row_unreadable(kind, unread));
    }
    Ok(found
        .into_iter()
        .filter_map(|(key, row, form)| Some((key, row, form?)))
        .collect())
}

/// One row by its key, at the call's place; a row out of reach reads as one that is not there, and a row that does
/// not read in its form is refused by name.
pub(crate) fn read_row<T: Serialize + DeserializeOwned>(
    view: &dyn View,
    cx: &ActContext,
    key: &RowKey,
) -> Result<Option<(Row, T)>, Refusal> {
    let Some(row) = view
        .get(key)
        .filter(|row| row.kind == key.table && row.place == cx.place)
    else {
        return Ok(None);
    };
    let form = row
        .read_in_form::<T>()
        .map_err(|_| row_unreadable(&key.table, 1))?;
    Ok(Some((row, form)))
}

fn row_unreadable(kind: &Name, count: usize) -> Refusal {
    Refusal::new(
        words::ROW_UNREADABLE,
        format!(
            "{count} stored row(s) of {kind} at this lane do not read in their form: nothing is decided on the rows that do"
        ),
    )
}

/// What the lane's settled claims and scored rungs say (#10457: the cost is the charges of settled claims).
fn settled(
    view: &dyn View,
    cx: &ActContext,
    lane: Id,
) -> Result<(Vec<SettledClaim>, Vec<ScoredRung>), Refusal> {
    let arms = rows::<ArmRow>(view, cx, &kinds::ARM, lane)?;
    // The arms by their key, once: each claim looks its arm up.
    let by_key: std::collections::BTreeMap<&RowKey, &ArmRow> =
        arms.iter().map(|(key, _, row)| (key, row)).collect();
    let invalid = |arm: Id, rung: u8| {
        by_key.get(&arm_key(arm)).is_some_and(|row| {
            matches!(
                row.rungs
                    .get(usize::from(rung.saturating_sub(1)))
                    .map(|r| &r.state),
                Some(RungState::Closed(RungEnd::Invalid(_)))
            )
        })
    };
    let claims = rows::<ClaimRow>(view, cx, &kinds::CLAIM, lane)?
        .into_iter()
        .filter_map(|(_, _, claim)| {
            let (charged_secs, ended_at) = claim.charged?;
            Some(SettledClaim {
                family: claim.family,
                charged_secs,
                ended_at,
                rung_closed_invalid: invalid(claim.arm, claim.rung),
            })
        })
        .collect();
    let rungs = arms
        .iter()
        .flat_map(|(_, _, arm)| {
            arm.rungs.iter().filter_map(|rung| {
                rung.scored.map(|(won, at)| ScoredRung {
                    family: arm.family,
                    won,
                    at,
                })
            })
        })
        .collect();
    Ok((claims, rungs))
}

pub(crate) fn draft<T: Serialize>(key: RowKey, kind: &Name, cx: &ActContext, row: &T) -> Draft {
    Draft::in_form(key, kind.clone(), cx.place, row).expect("a row of the pack's own form encodes")
}

pub(crate) fn answer<T: Serialize>(output: &T, batch: Batch) -> Answer {
    Answer {
        output: postcard::to_allocvec(output)
            .expect("an output form encodes: every field is plain data"),
        batch,
        ..Answer::default()
    }
}

pub(crate) fn unreadable(what: &str) -> Refusal {
    Refusal::new(
        words::INPUT_UNREADABLE,
        format!("{what} do not read as the verb's form"),
    )
}

/// A key's value is outside its range: the refusal names the key that would let the act through.
pub(crate) fn policy_refused(key: &str) -> Refusal {
    Refusal::new(
        words::POLICY_REFUSED,
        format!("the value of {key} at this lane is outside its range: change {key}"),
    )
}

fn no_such_entry(name: impl std::fmt::Display) -> Refusal {
    Refusal::new(
        words::NO_SUCH_ENTRY,
        format!("the lane economy has no verb, job or hook {name}"),
    )
}
