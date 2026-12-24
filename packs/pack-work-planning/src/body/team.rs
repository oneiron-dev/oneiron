//! A team at work on one task: `plan.team.start`, `plan.team.vote`, `plan.team.submit`, `plan.team.record`,
//! `plan.team.get`. The team and each ballot are rows written from the task: its readers read them and its erase
//! takes them. The count and the pick are read from the rows, which meet as a set. A team of peers is its roster
//! alone: each peer takes its own task of the board under the team's task through the tasks pack, the team keeps
//! no ballot and no pick, and it reads as closed while its task reads as ended.

use super::plan::task_key;
use super::{Act, Nested, done, encode};
use crate::forms::{
    self, BallotPut, BallotRow, BallotSeen, BallotSort, RecordArgs, Recorded, RefereeTerms,
    SubmitArgs, TeamRef, TeamRow, TeamSeen, TeamStartArgs, TeamStarted, VoteArgs,
};
use crate::market::{
    MarketMode, MarketRefusal, Member, Shares, Submission, close_market, shares_of, spend_share,
};
use crate::team_observations::tally_choices;
use crate::team_shape::CoordinationPattern;
use crate::{ceilings, keys, kinds, leans_on, purposes, receipts, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{
    NewRecord, RecordBody, RecordId, Source, WriterClass, record_key,
};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Batch, RowKey};
use core_pack_api::{Answer, HeldAct};
use std::collections::BTreeMap;

/// A team as it was started, with who started it, when and where.
struct Team {
    row: TeamRow,
    place: Place,
    started_by: Id,
    started_at: Moment,
}

/// One ballot with who wrote it and when.
struct Ballot {
    row: BallotRow,
    by: Id,
    at: Moment,
}

/// The id of `lead`'s team on a task: one lead has one team on it, whatever its terms.
pub(super) fn team_id(task: Id, lead: Id) -> Id {
    Id::of(purposes::TEAM, &[&task.to_stored(), &lead.to_stored()])
}

fn team_key(task: Id, team: Id) -> RowKey {
    RowKey::new(
        kinds::TEAM,
        [
            task.to_stored().as_slice(),
            b"/",
            team.to_stored().as_slice(),
        ]
        .concat(),
    )
}

fn ballots_prefix(task: Id, team: Id) -> Vec<u8> {
    [
        task.to_stored().as_slice(),
        b"/",
        team.to_stored().as_slice(),
        b"/",
    ]
    .concat()
}

/// A ballot's id: the team, its sort, and what makes it one of its own (the member; for a verdict also the act).
fn ballot_id(team: Id, sort: BallotSort, own: &[&[u8]]) -> Id {
    let sort = encode(&sort);
    let mut parts: Vec<&[u8]> = vec![&sort];
    parts.extend_from_slice(own);
    let team = team.to_stored();
    parts.insert(0, &team);
    Id::of(purposes::BALLOT, &parts)
}

impl Act<'_> {
    fn load_team(&self, task: Id, team: Id) -> Result<Team, Refusal> {
        let none = || {
            Refusal::new(
                words::NO_SUCH_TEAM,
                "no team with that id on that task at this place",
            )
        };
        let found = self
            .view
            .get(&team_key(task, team))
            .filter(|row| row.kind == kinds::TEAM && row.place.is_inside(&self.cx.place))
            .ok_or_else(none)?;
        let row = found.read_in_form::<TeamRow>().map_err(|_| {
            Refusal::new(
                words::ROW_UNREADABLE,
                "the team's row does not read as its form",
            )
        })?;
        if row.task != task || row.team != team {
            return Err(none());
        }
        Ok(Team {
            row,
            place: found.place,
            started_by: found.stamp.who,
            started_at: found.stamp.when,
        })
    }

    fn ballots(&self, team: &Team) -> Vec<Ballot> {
        self.view
            .scan(
                &kinds::BALLOT,
                &ballots_prefix(team.row.task, team.row.team),
            )
            .into_iter()
            .filter_map(|(_, found)| {
                let row = found.read_in_form::<BallotRow>().ok()?;
                (found.kind == kinds::BALLOT
                    && row.team == team.row.team
                    && row.task == team.row.task)
                    .then_some(Ballot {
                        row,
                        by: found.stamp.who,
                        at: found.stamp.when,
                    })
            })
            .collect()
    }

    /// A submission's words and whether its record stands archived: the act's view gives no archived row, so one
    /// that is not there is asked of Memory's archived read. `None`: the reader is not shown the record.
    fn result_of(&self, record: Id) -> Option<(String, bool)> {
        let key = record_key(RecordId(record));
        let (row, archived) = match self.core.memory().read_row(self.view, &key) {
            Some(row) => (row, false),
            None => (self.core.memory().read_archived_row(self.view, &key)?, true),
        };
        (row.kind == kinds::SUBMISSION)
            .then(|| row.read::<RecordBody>())
            .flatten()
            .map(|body| (body.text, archived))
    }

    fn put_ballot(&self, team: &Team, own: &[u8], row: &BallotRow) -> Result<Batch, Refusal> {
        let key = RowKey::new(
            kinds::BALLOT,
            [ballots_prefix(team.row.task, team.row.team).as_slice(), own].concat(),
        );
        let draft = self.draft(key, &kinds::BALLOT, team.place, row)?;
        self.core.memory().put_table_row(
            self.view,
            self.kind(&kinds::BALLOT),
            &self.writer(),
            draft,
            &[task_key(team.row.task)],
        )
    }

    fn reference(&self, what: &str, text: &str) -> Result<(), Refusal> {
        self.fits(what, text.len(), &keys::REF_BYTES_MAX)
    }

    /// `plan.team.start`: the team and, for a market, its referee, fixed now. The setter is the proved caller and
    /// the time is the act's: the input names neither. A start on the same terms answers the team that stands.
    pub fn team_start(&self, args: TeamStartArgs) -> Result<Answer, Refusal> {
        let malformed = |why: String| Refusal::new(words::TEAM_MALFORMED, why);
        let pattern = CoordinationPattern::from_token(&args.pattern)
            .filter(|pattern| pattern.is_team())
            .ok_or_else(|| malformed(format!("{:?} is no shape of a team", args.pattern)))?;
        self.under(
            "the members of one team",
            args.members.len(),
            ceilings::MEMBERS,
        )?;
        let width = u32::try_from(args.members.len()).unwrap_or(u32::MAX);
        if !pattern.admits_width(width) {
            return Err(malformed(format!(
                "a team of the shape {} has at least {} members",
                pattern.as_str(),
                pattern.min_width()
            )));
        }
        let mut once = args.members.clone();
        once.sort();
        once.dedup();
        if once.len() != args.members.len() {
            return Err(malformed("a member is named twice".into()));
        }
        match (&args.referee, pattern == CoordinationPattern::Market) {
            (None, true) => {
                return Err(malformed("a market names its referee at the start".into()));
            }
            (Some(_), false) => return Err(malformed("only a market has a referee".into())),
            (Some(terms), true) => {
                self.reference("the referee's rule", &terms.rule)?;
                self.reference("the referee's digest", &terms.digest)?;
                // The old market's bound on a reference: not empty, and no NUL.
                if [&terms.rule, &terms.digest]
                    .iter()
                    .any(|text| text.trim().is_empty() || text.contains('\0'))
                {
                    return Err(malformed(
                        "a referee has a rule and the digest of its contract, each without NUL"
                            .into(),
                    ));
                }
            }
            (None, false) => {}
        }
        // No act names the run it belongs to (the core's need G76), so nothing proves that the caller IS the run it
        // names: a lead's run is never written on the caller's word.
        if args.lead_run.is_some() {
            return Err(Refusal::new(
                words::LEAD_RUN_NOT_PROVED,
                "the start names a lead's run, and no act proves the run it belongs to: start the team as its proved lead, with no run",
            ));
        }
        if let Some(held) = self.task_stands(args.task)? {
            return Ok(Answer::waiting_on(held));
        }
        // The team's rows are written at the place the act was judged at, from the task: its readers read them.
        let (task, place) = (task_key(args.task), self.cx.place);
        // They stand where the task stands, so that the team is found from the task's own project: a start called
        // from a place around the task's is refused.
        if self
            .core
            .memory()
            .read_row(self.view, &task)
            .is_none_or(|row| row.place != place)
        {
            return Err(Refusal::new(
                words::NOT_AT_THE_TASKS_PLACE,
                "the task stands at a place inside this one: start its team at the task's own place",
            ));
        }
        // The lead is the proved actor, who holds the lead's power here. One lead has one team on a task: the
        // team's id is made from the task and its lead, never from the terms handed in.
        let lead = self.me();
        let team = team_id(args.task, lead);
        let key = team_key(args.task, team);
        if let Some(stands) = self.view.get(&key) {
            let stands = stands.read_in_form::<TeamRow>().map_err(|_| {
                Refusal::new(
                    words::ROW_UNREADABLE,
                    "the team's row does not read as its form",
                )
            })?;
            // The same terms again answer the team that stands (its shares stay as they were cut); other terms are refused.
            return if (stands.pattern.as_str(), &stands.members, &stands.referee)
                == (pattern.as_str(), &args.members, &args.referee)
            {
                Ok(done(
                    &TeamStarted {
                        team,
                        already_stood: true,
                    },
                    Batch::new(),
                )?
                .ending_in(receipts::TEAM_STARTED))
            } else {
                Err(Refusal::new(
                    words::TEAM_TERMS_CHANGED,
                    "this lead's team on the task stands with other terms: one lead has one team on a task",
                ))
            };
        }
        // A market's shares are cut now, from the pool and the bounty share in force now, and kept in the team's row.
        let shares = match &args.referee {
            Some(terms) => shares_of(
                terms.pool,
                self.setting(&keys::MARKET_BOUNTY_SHARE),
                args.members.len(),
            )
            .ok_or_else(|| {
                malformed(format!(
                    "the key {} lies in 0..=999 per mille",
                    keys::MARKET_BOUNTY_SHARE
                ))
            })?,
            None => Shares { each: 0, bounty: 0 },
        };
        let row = TeamRow {
            task: args.task,
            team,
            pattern: pattern.as_str().to_owned(),
            lead,
            lead_run: None,
            members: args.members,
            referee: args.referee,
            share: shares.each,
            bounty: shares.bounty,
        };
        let batch = self.core.memory().put_table_row(
            self.view,
            self.kind(&kinds::TEAM),
            &self.writer(),
            self.draft(key, &kinds::TEAM, place, &row)?,
            &[task],
        )?;
        super::run_fact::team_started(self, &row);
        Ok(done(
            &TeamStarted {
                team,
                already_stood: false,
            },
            batch,
        )?
        .ending_in(receipts::TEAM_STARTED))
    }

    /// The team for a ballot: the caller is one of its members (or, for a vote, its lead) and no pick stands.
    fn open_team_of_a_member(
        &self,
        task: Id,
        team: Id,
        or_its_lead: bool,
    ) -> Result<Team, Refusal> {
        let team = self.load_team(task, team)?;
        if !team.row.members.contains(&self.me()) && !(or_its_lead && team.row.lead == self.me()) {
            return Err(Refusal::new(
                words::NOT_OF_THE_TEAM,
                "the caller is no member of the team",
            ));
        }
        let finished = if team.row.referee.is_some() {
            BallotSort::Settled
        } else {
            BallotSort::Pick
        };
        if self
            .ballots(&team)
            .iter()
            .any(|ballot| ballot.row.sort == finished)
        {
            return Err(Refusal::new(
                words::TEAM_FINISHED,
                "the team has its pick, or its market is closed",
            ));
        }
        Ok(team)
    }

    /// `plan.team.vote`: one vote for each member and for the lead, in a team of the shape vote; a new vote of the
    /// same voter stands in place of the one before. The voter is the proved caller, never a field of the input.
    pub fn team_vote(&self, args: VoteArgs) -> Result<Answer, Refusal> {
        let team = self.open_team_of_a_member(args.task, args.team, true)?;
        if team.row.pattern != CoordinationPattern::Vote.as_str() {
            return Err(Refusal::new(
                words::TEAM_MALFORMED,
                "a vote is taken in a team of the shape vote",
            ));
        }
        if !team.row.members.contains(&args.choice) {
            return Err(Refusal::new(
                words::NOT_OF_THE_TEAM,
                "the member voted for is no member of the team",
            ));
        }
        let me = self.me().to_stored();
        let ballot = ballot_id(team.row.team, BallotSort::Vote, &[&me]);
        let row = BallotRow {
            task: args.task,
            team: args.team,
            ballot,
            sort: BallotSort::Vote,
            member: args.choice,
            record: None,
            harness: String::new(),
            model: String::new(),
            bid: None,
            score: None,
            charged: None,
        };
        let batch = self.put_ballot(&team, &[b"vote/".as_slice(), &me].concat(), &row)?;
        Ok(done(&BallotPut { ballot }, batch)?.ending_in(receipts::VOTED))
    }

    /// `plan.team.submit`: the member's result. The words are a record written from the task; the ballot holds its
    /// id. In a market every submission stands as a candidate of its own, as the old market kept each one; in
    /// another team a later submission of the same member stands in place of the one before, whose record is kept.
    /// A team of peers takes none: each peer's result is the result of the task of the board it took.
    pub fn team_submit(&self, args: SubmitArgs) -> Result<Answer, Refusal> {
        let team = self.open_team_of_a_member(args.task, args.team, false)?;
        no_ballot_in_a_team_of_peers(&team, "submission")?;
        // The harness and the model behind a submission are read from the owner's pairing or the seat's own
        // receipt, never stated (the old engine's fix 10660). Neither is handed to a body yet (need PLAN-N4), so a
        // stated one is refused and none is stored: a member's word is no provenance.
        if !args.harness.is_empty() || !args.model.is_empty() {
            return Err(Refusal::new(
                words::PROVENANCE_NOT_PROVED,
                "a submission states no harness and no model: they are read from the seat's own rows, which nothing hands this pack yet",
            ));
        }
        if args.result.trim().is_empty() {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                "a submission has a result",
            ));
        }
        self.fits(
            "a submission's result",
            args.result.len(),
            &keys::BRIEF_BYTES_MAX,
        )?;
        let me = self.me().to_stored();
        let writer = self.writer();
        let source = match writer.writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Generated,
            _ => Source::ToolOutput,
        };
        let origin = Id::of(
            purposes::SUBMISSION,
            &[&team.row.team.to_stored(), &me, &self.cx.act.to_stored()],
        )
        .to_stored()
        .to_vec();
        let new = NewRecord {
            place: team.place,
            text: args.result,
            fields: BTreeMap::new(),
            source,
            level: level::PRIVATE,
            written_from: vec![task_key(team.row.task)],
            origin,
            occurred: None,
        };
        let (RecordId(record), batch) = self.core.memory().put_record(
            self.view,
            self.kind(&kinds::SUBMISSION),
            &writer,
            new,
        )?;
        let of_record = record.to_stored();
        // A market's candidate is named by its own ballot (the member and the record); elsewhere a member has one.
        let (own, key): (Vec<&[u8]>, Vec<u8>) = if team.row.referee.is_some() {
            (
                vec![&me, &of_record],
                [b"submission/".as_slice(), &me, b"/", &of_record].concat(),
            )
        } else {
            (vec![&me], [b"submission/".as_slice(), &me].concat())
        };
        let ballot = ballot_id(team.row.team, BallotSort::Submission, &own);
        let row = BallotRow {
            task: args.task,
            team: args.team,
            ballot,
            sort: BallotSort::Submission,
            member: self.me(),
            record: Some(record),
            harness: String::new(),
            model: String::new(),
            bid: args.bid,
            score: None,
            charged: None,
        };
        let mut batch = batch.and(self.put_ballot(&team, &key, &row)?);
        if team.row.referee.is_none() {
            // The member's submission before this one is set aside: archived, never deleted.
            let before = self
                .ballots(&team)
                .into_iter()
                .find(|ballot| {
                    ballot.row.sort == BallotSort::Submission && ballot.row.member == self.me()
                })
                .and_then(|ballot| ballot.row.record);
            if let Some(earlier) = before.filter(|earlier| *earlier != record) {
                if self
                    .core
                    .memory()
                    .read_row(self.view, &record_key(RecordId(earlier)))
                    .is_some()
                {
                    batch = batch.and(self.core.memory().archive(
                        self.view,
                        &writer,
                        &record_key(RecordId(earlier)),
                    )?);
                }
            }
        }
        Ok(done(&BallotPut { ballot }, batch)?.ending_in(receipts::SUBMITTED))
    }

    /// `plan.team.record`. A team that is no market: the lead's pick (named, or read from the count of the votes),
    /// written once; the other members' results are archived, not destroyed. A market: the referee's verdict on
    /// one candidate, read from what the referee's sealed run proved and charged to the member's share; from the
    /// lead or an Owner, naming a member, an override, which is logged beside the referee's result and moves no
    /// award; from the lead, naming nobody, THE CLOSE, which settles the award once. A team of peers has no pick:
    /// its lead closes the board's task in the tasks pack.

    /// Pure pre-judgement power selector for `plan.team.record`.
    pub(super) fn select_team_record_power(
        cx: &core_pack_api::ActContext,
        view: &dyn core_pack_api::rows::store::View,
        args: RecordArgs,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        use core_pack_api::PowerRequirement;
        let key = team_key(args.task, args.team);
        let row = view
            .get(&key)
            .filter(|r| r.kind == kinds::TEAM && r.place.is_inside(&cx.place))
            .ok_or_else(|| {
                Refusal::new(words::NO_SUCH_TEAM, "no team with that id at this place")
            })?;
        let team: TeamRow = row
            .read_in_form()
            .map_err(|_| Refusal::new(words::ROW_UNREADABLE, "the team row does not read"))?;
        let bound = vec![(key, row.version())];
        let Some(terms) = team.referee.as_ref() else {
            return Ok(PowerRequirement::ordinary_bound(bound));
        };
        let me = cx.actor.id;
        let Some(member) = args.pick else {
            if me != team.lead {
                return Err(Refusal::new(
                    words::NOT_OF_THE_TEAM,
                    "only the team's lead closes its market; a verdict or an override names one member",
                ));
            }
            return Ok(PowerRequirement::ordinary_bound(bound));
        };
        let prefix = ballots_prefix(args.task, args.team);
        let settled = view
            .scan(&kinds::BALLOT, &prefix)
            .into_iter()
            .filter(|(_, r)| r.kind == kinds::BALLOT && r.place.is_inside(&cx.place))
            .filter_map(|(_, r)| r.read_in_form::<BallotRow>().ok())
            .any(|b| b.sort == BallotSort::Settled);
        if settled {
            return Err(Refusal::new(words::TEAM_FINISHED, "the market is closed"));
        }
        if !team.members.contains(&member) {
            return Err(Refusal::new(
                words::NOT_OF_THE_TEAM,
                "a market's verdict or override names one member of the team",
            ));
        }
        if me == terms.referee || me == team.lead {
            return Ok(PowerRequirement::ordinary_bound(bound));
        }
        Ok(PowerRequirement::act_power_bound(bound))
    }

    pub fn team_record(&self, args: RecordArgs) -> Result<Answer, Refusal> {
        let team = self.load_team(args.task, args.team)?;
        let ballots = self.ballots(&team);
        match team.row.referee.clone() {
            Some(terms) => self.market_record(&team, &terms, &ballots, args),
            None => self.lead_record(&team, &ballots, args),
        }
    }

    fn lead_record(
        &self,
        team: &Team,
        ballots: &[Ballot],
        args: RecordArgs,
    ) -> Result<Answer, Refusal> {
        if team.row.lead != self.me() {
            return Err(Refusal::new(
                words::NOT_OF_THE_TEAM,
                "only the team's lead records its pick",
            ));
        }
        no_ballot_in_a_team_of_peers(team, "pick")?;
        let count = count_of(team, ballots);
        if let Some(stands) = ballots
            .iter()
            .find(|ballot| ballot.row.sort == BallotSort::Pick)
        {
            // The pick is written once: the same record again answers it; another pick is refused.
            return if args.pick.is_none_or(|pick| pick == stands.row.member) {
                Ok(done(
                    &Recorded {
                        team: team.row.team,
                        pick: Some(stands.row.member),
                        votes: votes_for(&count, stands.row.member),
                        archived: 0,
                        closed: true,
                    },
                    Batch::new(),
                )?
                .ending_in(receipts::FINISHED))
            } else {
                Err(Refusal::new(words::TEAM_FINISHED, "the team has its pick"))
            };
        }
        let pick = match args.pick {
            Some(pick) if team.row.members.contains(&pick) => pick,
            Some(_) => return Err(Refusal::new(words::NOT_OF_THE_TEAM, "the member picked is no member of the team")),
            // The most votes of a tally that is known; of members with the same count, the one whose id sorts first.
            None => count.as_ref().and_then(|count| count.iter().max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0))).map(|(member, _)| *member)).ok_or_else(|| Refusal::new(words::NOTHING_TO_PICK, "a member has not voted yet, so the tally is unknown, and the record names no pick"))?,
        };
        // The pick becomes the task's result through the tasks pack's own `tasks.finish`, whose holder rule judges
        // the lead (a lead who does not hold the task's try is refused there, and no pick is written). The result
        // NAMES the picked submission and copies none of its words: they stand once, in the submission's record,
        // and go with its erase. A member who handed in nothing leaves none to name.
        let handed_in = ballots
            .iter()
            .filter(|ballot| ballot.row.sort == BallotSort::Submission && ballot.row.member == pick)
            .find_map(|ballot| {
                ballot
                    .row
                    .record
                    .filter(|record| {
                        self.result_of(*record)
                            .is_some_and(|(_, archived)| !archived)
                    })
                    .map(|record| (ballot.row.ballot, record))
            });
        let result = handed_in.map(|(submission, _)| crate::result_of_a_pick(submission, pick));
        // A nested finish lands by itself, before this record's own rows: when those rows then do not land, or
        // when the task was finished in other words, the task is done and no pick stands. A pick never disagrees
        // with a result that stands: it is written only for the submission the task's result names.
        let has_its_result = match self.task_seen(team.row.task)? {
            Nested::Done(seen) if seen.state == forms::tasks::TaskState::Done => {
                if seen.result.map(|closed| closed.text) != result {
                    return Err(Refusal::new(
                        words::PICK_NOT_THE_TASKS_RESULT,
                        "the task is done and its result does not name this pick's submission: a pick is recorded only for the member the task's result names",
                    ));
                }
                true
            }
            Nested::Done(_) | Nested::DoneBefore => false,
            Nested::Held(held) => return Ok(Answer::waiting_on(held)),
        };
        // The record's own rows are drafted first: what Memory refuses of them is refused before the task is finished.
        let ballot = ballot_id(team.row.team, BallotSort::Pick, &[]);
        let row = BallotRow {
            task: team.row.task,
            team: team.row.team,
            ballot,
            sort: BallotSort::Pick,
            member: pick,
            record: None,
            harness: String::new(),
            model: String::new(),
            bid: None,
            score: None,
            charged: None,
        };
        let mut batch = self.put_ballot(team, b"pick", &row)?;
        let mut archived = 0u32;
        // Data with no copy: the other members' submissions are archived, never deleted, and still read. One that
        // is not shown any more (erased, or archived before) is left as it is.
        for loser in ballots
            .iter()
            .filter(|ballot| ballot.row.sort == BallotSort::Submission && ballot.row.member != pick)
        {
            if let Some(key) = loser
                .row
                .record
                .map(|record| record_key(RecordId(record)))
                .filter(|key| self.core.memory().read_row(self.view, key).is_some())
            {
                batch = batch.and(
                    self.core
                        .memory()
                        .archive(self.view, &self.writer(), &key)?,
                );
                archived += 1;
            }
        }
        if let (false, Some((_, record)), Some(result)) = (has_its_result, handed_in, result) {
            let finish = forms::tasks::FinishArgs {
                task: team.row.task,
                attempt: None,
                result,
                behind: None,
                judged: None,
            };
            if let Nested::Held(held) = self.nested::<_, forms::tasks::Moved>(
                &leans_on::TASKS_FINISH,
                &finish,
                vec![task_key(team.row.task), record_key(RecordId(record))],
            )? {
                return Ok(Answer::waiting_on(held));
            }
        }
        Ok(done(
            &Recorded {
                team: team.row.team,
                pick: Some(pick),
                votes: votes_for(&count, pick),
                archived,
                closed: true,
            },
            batch,
        )?
        .ending_in(receipts::FINISHED))
    }

    fn market_record(
        &self,
        team: &Team,
        terms: &RefereeTerms,
        ballots: &[Ballot],
        args: RecordArgs,
    ) -> Result<Answer, Refusal> {
        let me = self.me();
        let recorded = |pick: Option<Id>, closed: bool| Recorded {
            team: team.row.team,
            pick,
            votes: 0,
            archived: 0,
            closed,
        };
        let settled = ballots
            .iter()
            .find(|ballot| ballot.row.sort == BallotSort::Settled);
        let blank = BallotRow {
            task: team.row.task,
            team: team.row.team,
            ballot: team.row.team,
            sort: BallotSort::Override,
            member: team.row.lead,
            record: None,
            harness: String::new(),
            model: String::new(),
            bid: None,
            score: None,
            charged: None,
        };
        let Some(member) = args.pick else {
            // The close (the old market's): the lead's record that names nobody settles the award once, on the
            // best refereed candidate or on nobody. Sent again it answers the row that stands and writes nothing.
            if me != team.row.lead {
                return Err(Refusal::new(
                    words::NOT_OF_THE_TEAM,
                    "only the team's lead closes its market; a verdict or an override names one member",
                ));
            }
            if let Some(stands) = settled {
                return Ok(done(&recorded(winner_of(stands), true), Batch::new())?
                    .ending_in(receipts::FINISHED));
            }
            let award = award_of(terms, team, ballots, None);
            let row = BallotRow {
                ballot: ballot_id(team.row.team, BallotSort::Settled, &[]),
                sort: BallotSort::Settled,
                member: award.map_or(team.row.lead, |(member, _)| member),
                record: award.map(|(_, record)| record),
                ..blank
            };
            let batch = self.put_ballot(team, b"settled", &row)?;
            return Ok(
                done(&recorded(award.map(|(member, _)| member), true), batch)?
                    .ending_in(receipts::FINISHED),
            );
        };
        // A settled row stands: no verdict and no override after the close moves a winner already told.
        if settled.is_some() {
            return Err(Refusal::new(words::TEAM_FINISHED, "the market is closed"));
        }
        if !team.row.members.contains(&member) {
            return Err(Refusal::new(
                words::NOT_OF_THE_TEAM,
                "a market's verdict or override names one member of the team",
            ));
        }
        if me != terms.referee {
            // An override: the lead's or under Owner access. It is logged beside the referee's result; the award follows the referee.
            if me != team.row.lead && !self.core.grant_basis().is_granted() {
                return Err(Refusal::new(
                    words::NOT_OF_THE_TEAM,
                    "a market's score comes from its referee; an override is the lead's or requires override authority",
                ));
            }
            // One row for each override, keyed by its act: a later override of the same lead stands beside the
            // earlier one, and the log loses none.
            // One overrider's log has a ceiling: every vote and record reads the market's ballots.
            self.under(
                "the overrides one overrider logs on a market",
                ballots
                    .iter()
                    .filter(|ballot| ballot.row.sort == BallotSort::Override && ballot.by == me)
                    .count()
                    .saturating_add(1),
                ceilings::OVERRIDES,
            )?;
            let (by, act) = (me.to_stored(), self.cx.act.to_stored());
            let ballot = ballot_id(team.row.team, BallotSort::Override, &[&by, &act]);
            let batch = self.put_ballot(
                team,
                &[b"override/".as_slice(), &by, b"/", &act].concat(),
                &BallotRow {
                    ballot,
                    member,
                    ..blank
                },
            )?;
            return Ok(done(
                &recorded(
                    award_of(terms, team, ballots, None).map(|(member, _)| member),
                    false,
                ),
                batch,
            )?
            .ending_in(receipts::OVERRIDE_LOGGED));
        }
        // Only the referee fixed before the work scores a market: its own identity, and the digest pinned at the start.
        if args.digest.as_deref() != Some(terms.digest.as_str()) {
            return Err(Refusal::new(
                words::TEAM_MALFORMED,
                "the verdict's digest is not the one fixed at the team's start",
            ));
        }
        // A verdict names the exact candidate it scored: a late score never attaches to another submission of the member.
        let candidate = args.candidate.and_then(|named| {
            ballots.iter().find(|ballot| {
                ballot.row.sort == BallotSort::Submission
                    && ballot.row.ballot == named
                    && ballot.row.member == member
            })
        });
        let candidate = candidate.ok_or_else(|| Refusal::new(words::NOTHING_TO_PICK, "the verdict names no submission of that member: it names the exact candidate it scored"))?;
        let (Some(run), Some(record)) = (args.run, candidate.row.record) else {
            return Err(Refusal::new(
                words::VERDICT_NOT_PROVED,
                "a verdict names the referee's sealed run that scored the candidate",
            ));
        };
        let (score, charged) = self.proved_by_the_sealed_run(run, record)?;
        // The member's share is the one cut at the team's start; every verdict so far is charged to it.
        let spent = ballots
            .iter()
            .filter(|ballot| is_verdict(terms, ballot) && ballot.row.member == member)
            .fold(0u64, |sum, ballot| {
                sum.saturating_add(ballot.row.charged.unwrap_or(0))
            });
        let standing = Member {
            member: member.to_hex(),
            active: true,
            protected: false,
            share: team.row.share,
            earned: 0,
            spent,
        };
        match spend_share(false, Some(&standing), charged) {
            Ok(_) => {}
            Err(MarketRefusal::ShareSpent(short)) => {
                return Err(Refusal::new(
                    words::MARKET_SHARE_SPENT,
                    format!(
                        "the member's share has {} left and the verdict charges {}",
                        short.left, short.asked
                    ),
                ));
            }
            Err(_) => {
                return Err(Refusal::new(
                    words::NOT_OF_THE_TEAM,
                    "the member is not in the market",
                ));
            }
        }
        // One verdict for each candidate and sealed run: the same verdict sent again meets its own row.
        let (of, by_run) = (candidate.row.ballot.to_stored(), run.to_stored());
        let ballot = ballot_id(team.row.team, BallotSort::Pick, &[&of, &by_run]);
        let verdict = BallotRow {
            ballot,
            sort: BallotSort::Pick,
            member,
            record: Some(record),
            score: Some(score),
            charged: Some(charged),
            ..blank
        };
        let batch = self.put_ballot(
            team,
            &[b"pick/".as_slice(), &of, b"/", &by_run].concat(),
            &verdict,
        )?;
        // The leader after this verdict: provisional until the lead closes the market.
        let leader =
            award_of(terms, team, ballots, Some((record, score))).map(|(member, _)| member);
        Ok(done(&recorded(leader, false), batch)?.ending_in(receipts::VERDICT_RECORDED))
    }

    /// What the referee's sealed run proved of one candidate: its score (per mille) and the units its machine
    /// metered. NOTHING HANDS A BODY THAT PROOF TODAY: no act names the run it belongs to (the core's need G76), and
    /// the published read of a run (`dispatch.ended`) carries neither its result nor its metered units (need
    /// PLAN-N4). Until it does every verdict is refused: the caller's own score and charge are never taken.
    fn proved_by_the_sealed_run(&self, _run: Id, _candidate: Id) -> Result<(u32, u64), Refusal> {
        Err(Refusal::new(
            words::VERDICT_NOT_PROVED,
            "nothing hands this pack what the referee's sealed run proved (its score, its metered units): the verdict's own numbers are not taken",
        ))
    }

    /// Whether the team is closed. A team that is no team of peers is closed by its own rows (`by_its_rows`: the
    /// lead's pick, or a market's close). A team of peers has neither: it is closed while its task reads as ended
    /// now, as the tasks pack's own read shows the task to the caller. A held read holds the answer (`Err`) and a
    /// refused one refuses it; an answer withheld today is never read as open or as closed.
    fn team_closed(
        &self,
        team: &Team,
        by_its_rows: bool,
    ) -> Result<Result<bool, HeldAct>, Refusal> {
        if !of_peers(team) {
            return Ok(Ok(by_its_rows));
        }
        match self.task_seen(team.row.task)? {
            Nested::Done(seen) => Ok(Ok(seen.state.is_end())),
            Nested::Held(held) => Ok(Err(held)),
            Nested::DoneBefore => Err(Refusal::new(
                words::TASK_NOT_AT_HAND,
                "the task's answer is withheld today: whether its team of peers is closed is not guessed",
            )),
        }
    }

    /// `plan.team.get`: the team, its ballots, the count and the pick. A team of peers has none of them, and is
    /// closed while its task reads as ended.
    pub fn team_get(&self, args: TeamRef) -> Result<Answer, Refusal> {
        let team = self.load_team(args.task, args.team)?;
        let ballots = self.ballots(&team);
        // A market's pick is its settled award once closed, and until then the leader the referee's verdicts give.
        let settled = ballots
            .iter()
            .find(|ballot| ballot.row.sort == BallotSort::Settled);
        let (pick, closed) = match (&team.row.referee, settled) {
            (Some(_), Some(settled)) => (winner_of(settled), true),
            (Some(terms), None) => (
                award_of(terms, &team, &ballots, None).map(|(member, _)| member),
                false,
            ),
            (None, _) => {
                let pick = ballots
                    .iter()
                    .find(|ballot| ballot.row.sort == BallotSort::Pick)
                    .map(|ballot| ballot.row.member);
                (pick, pick.is_some())
            }
        };
        let closed = match self.team_closed(&team, closed)? {
            Ok(closed) => closed,
            Err(held) => return Ok(Answer::waiting_on(held)),
        };
        let count = count_of(&team, &ballots).map(|count| count.into_iter().collect());
        let seen = ballots
            .into_iter()
            .map(|Ballot { row, by, at }| {
                let (result, archived) = row
                    .record
                    .and_then(|record| self.result_of(record))
                    .map_or((None, false), |(text, archived)| (Some(text), archived));
                BallotSeen {
                    ballot: row.ballot,
                    sort: row.sort,
                    by,
                    at,
                    member: row.member,
                    result,
                    harness: row.harness,
                    model: row.model,
                    bid: row.bid,
                    score: row.score,
                    charged: row.charged,
                    archived,
                }
            })
            .collect();
        let TeamRow {
            task,
            team: id,
            pattern,
            lead,
            lead_run,
            members,
            referee,
            share,
            bounty,
        } = team.row;
        done(
            &TeamSeen {
                team: id,
                task,
                pattern,
                lead,
                lead_run,
                members,
                referee,
                share,
                bounty,
                started_by: team.started_by,
                started_at: team.started_at,
                ballots: seen,
                count,
                pick,
                closed,
            },
            Batch::new(),
        )
    }
}

/// The votes counted for each member voted for, by the old tally's rule: a complete set of explicit choices, or
/// nothing. The tally is unknown (`None`) while a member has not voted: never zero, never carried over. The lead's
/// vote counts when it was cast.
fn count_of(team: &Team, ballots: &[Ballot]) -> Option<BTreeMap<Id, u32>> {
    // Each voter's choice, looked up once by the voter (the old tally's keyed read).
    let choices: BTreeMap<Id, String> = ballots
        .iter()
        .filter(|ballot| ballot.row.sort == BallotSort::Vote)
        .map(|ballot| (ballot.by, ballot.row.member.to_hex()))
        .collect();
    let mut voters: Vec<Id> = team.row.members.clone();
    if choices.contains_key(&team.row.lead) {
        voters.push(team.row.lead);
    }
    let cast: Vec<(String, Option<&String>)> = voters
        .into_iter()
        .map(|voter| (voter.to_hex(), choices.get(&voter)))
        .collect();
    let participants: Vec<(Option<&str>, Option<&str>)> = cast
        .iter()
        .map(|(voter, choice)| (Some(voter.as_str()), choice.map(String::as_str)))
        .collect();
    let tally = tally_choices(&participants)?;
    Some(
        team.row
            .members
            .iter()
            .filter_map(|member| tally.get(&member.to_hex()).map(|votes| (*member, *votes)))
            .collect(),
    )
}

fn votes_for(count: &Option<BTreeMap<Id, u32>>, member: Id) -> u32 {
    count
        .as_ref()
        .and_then(|count| count.get(&member).copied())
        .unwrap_or(0)
}

/// Whether the team is a team of peers.
fn of_peers(team: &Team) -> bool {
    team.row.pattern == CoordinationPattern::Peer.as_str()
}

/// A team of peers keeps no ballot and no pick: each peer takes its own task of the board, and its lead closes the
/// board's task in the tasks pack. A submission or a pick for one is refused before anything is written (its vote
/// is refused as every vote outside a team of the shape vote is).
fn no_ballot_in_a_team_of_peers(team: &Team, what: &str) -> Result<(), Refusal> {
    if of_peers(team) {
        let why = format!("a team of peers has no {what}: each peer takes a task of the board");
        return Err(Refusal::new(words::TEAM_MALFORMED, why));
    }
    Ok(())
}

/// A verdict counts only when the market's own referee wrote it.
fn is_verdict(terms: &RefereeTerms, ballot: &Ballot) -> bool {
    ballot.row.sort == BallotSort::Pick && ballot.by == terms.referee
}

/// The winner a settled row names: its member, when it names the winning submission's record.
fn winner_of(settled: &Ballot) -> Option<Id> {
    settled.row.record.map(|_| settled.row.member)
}

/// The candidate the award follows, as (its member, its record): the old market's close in the mode "the best
/// refereed submission wins". Each candidate counts once, with the referee's current verdict on it (its latest;
/// `also` is one the act is about to write) and the time IT was handed in; of equal scores the earlier candidate
/// wins. An override is no verdict and moves nothing.
fn award_of(
    terms: &RefereeTerms,
    team: &Team,
    ballots: &[Ballot],
    also: Option<(Id, u32)>,
) -> Option<(Id, Id)> {
    let candidates: BTreeMap<Id, (Id, u64)> = ballots
        .iter()
        .filter(|ballot| ballot.row.sort == BallotSort::Submission)
        .filter_map(|ballot| Some((ballot.row.record?, (ballot.row.member, ballot.at.0))))
        .collect();
    let mut current: BTreeMap<Id, ((u64, Id), u32)> = BTreeMap::new();
    for ballot in ballots.iter().filter(|ballot| is_verdict(terms, ballot)) {
        let (Some(record), Some(score)) = (ballot.row.record, ballot.row.score) else {
            continue;
        };
        let written = (ballot.at.0, ballot.row.ballot);
        if current
            .get(&record)
            .is_none_or(|(stands, _)| *stands < written)
        {
            current.insert(record, (written, score));
        }
    }
    if let Some((record, score)) = also {
        current.insert(record, ((u64::MAX, record), score));
    }
    let scored: Vec<Submission> = current
        .iter()
        .filter_map(|(record, (_, score))| {
            candidates.get(record).map(|(member, at)| Submission {
                member: member.to_hex(),
                submission: record.to_hex(),
                at: *at,
                score: Some(f64::from(*score)),
                passed: None,
            })
        })
        .collect();
    let close = close_market(MarketMode::Best, false, &scored, team.row.bounty).ok()?;
    let (winner, submission) = (close.winner?, close.winning_submission?);
    candidates
        .iter()
        .find(|(record, (member, _))| record.to_hex() == submission && member.to_hex() == winner)
        .map(|(record, (member, _))| (*member, *record))
}
