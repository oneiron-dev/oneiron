//! A team at work on one task: `plan.team.start`, `plan.team.vote`, `plan.team.submit`, `plan.team.record`,
//! `plan.team.get`. The team and each ballot are rows written from the task: its readers read them and its erase
//! takes them. The count and the pick are read from the rows, which meet as a set.

use super::plan::task_key;
use super::{Act, done, encode, refuse};
use crate::forms::{BallotPut, BallotRow, BallotSeen, BallotSort, RecordArgs, Recorded, RefereeTerms, SubmitArgs, TeamRef, TeamRow, TeamSeen, TeamStartArgs, TeamStarted, VoteArgs};
use crate::market::{MarketMode, MarketRefusal, Member, Shares, Submission, close_market, shares_of, spend_share};
use crate::team_observations::tally_choices;
use crate::team_shape::CoordinationPattern;
use crate::{ceilings, keys, kinds, purposes, receipts, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{NewRecord, RecordBody, RecordId, Source, WriterClass, record_key};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Batch, RowKey};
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

fn team_key(task: Id, team: Id) -> RowKey {
    RowKey::new(kinds::TEAM, [task.to_stored().as_slice(), b"/", team.to_stored().as_slice()].concat())
}

fn ballots_prefix(task: Id, team: Id) -> Vec<u8> {
    [task.to_stored().as_slice(), b"/", team.to_stored().as_slice(), b"/"].concat()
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
        let none = || refuse(words::NO_SUCH_TEAM, "no team with that id on that task at this place");
        let found = self.view.get(&team_key(task, team)).filter(|row| row.kind == kinds::TEAM && row.place.is_inside(&self.cx.place)).ok_or_else(none)?;
        let row = found.read_in_form::<TeamRow>().map_err(|_| refuse(words::ROW_UNREADABLE, "the team's row does not read as its form"))?;
        if row.task != task || row.team != team {
            return Err(none());
        }
        Ok(Team { row, place: found.place, started_by: found.stamp.who, started_at: found.stamp.when })
    }

    fn ballots(&self, team: &Team) -> Vec<Ballot> {
        self.view
            .scan(&kinds::BALLOT, &ballots_prefix(team.row.task, team.row.team))
            .into_iter()
            .filter_map(|(_, found)| {
                let row = found.read_in_form::<BallotRow>().ok()?;
                (found.kind == kinds::BALLOT && row.team == team.row.team && row.task == team.row.task).then_some(Ballot { row, by: found.stamp.who, at: found.stamp.when })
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
        (row.kind == kinds::SUBMISSION).then(|| row.read::<RecordBody>()).flatten().map(|body| (body.text, archived))
    }

    fn put_ballot(&self, team: &Team, own: &[u8], row: &BallotRow) -> Result<Batch, Refusal> {
        let key = RowKey::new(kinds::BALLOT, [ballots_prefix(team.row.task, team.row.team).as_slice(), own].concat());
        let draft = self.draft(key, &kinds::BALLOT, team.place, row)?;
        self.core.memory().put_table_row(self.view, self.kind(&kinds::BALLOT), &self.writer(), draft, &[task_key(team.row.task)])
    }

    fn reference(&self, what: &str, text: &str) -> Result<(), Refusal> {
        self.fits(what, text.len(), &keys::REF_BYTES_MAX)
    }

    /// `plan.team.start`: the team and, for a market, its referee, fixed now. The setter is the proved caller and
    /// the time is the act's: the input names neither. A start on the same terms answers the team that stands.
    pub fn team_start(&self, args: TeamStartArgs) -> Result<Answer, Refusal> {
        let malformed = |why: String| refuse(words::TEAM_MALFORMED, why);
        let pattern = CoordinationPattern::from_token(&args.pattern).filter(|pattern| pattern.is_team()).ok_or_else(|| malformed(format!("{:?} is no shape of a team", args.pattern)))?;
        self.under("the members of one team", args.members.len(), ceilings::MEMBERS)?;
        let width = u32::try_from(args.members.len()).unwrap_or(u32::MAX);
        if !pattern.admits_width(width) {
            return Err(malformed(format!("a team of the shape {} has at least {} members", pattern.as_str(), pattern.min_width())));
        }
        let mut once = args.members.clone();
        once.sort();
        once.dedup();
        if once.len() != args.members.len() {
            return Err(malformed("a member is named twice".into()));
        }
        match (&args.referee, pattern == CoordinationPattern::Market) {
            (None, true) => return Err(malformed("a market names its referee at the start".into())),
            (Some(_), false) => return Err(malformed("only a market has a referee".into())),
            (Some(terms), true) => {
                self.reference("the referee's rule", &terms.rule)?;
                self.reference("the referee's digest", &terms.digest)?;
                // The old market's bound on a reference: not empty, and no NUL.
                if [&terms.rule, &terms.digest].iter().any(|text| text.trim().is_empty() || text.contains('\0')) {
                    return Err(malformed("a referee has a rule and the digest of its contract, each without NUL".into()));
                }
            }
            (None, false) => {}
        }
        // No act names the run it belongs to (the core's need G76), so nothing proves that the caller IS the run it
        // names: a lead's run is never written on the caller's word.
        if args.lead_run.is_some() {
            return Err(refuse(words::LEAD_RUN_NOT_PROVED, "the start names a lead's run, and no act proves the run it belongs to: start the team as its proved lead, with no run"));
        }
        if let Some(held) = self.task_stands(args.task)? {
            return Ok(Answer::waiting_on(held));
        }
        // The team's rows are written at the place the act was judged at, from the task: its readers read them.
        let (task, place) = (task_key(args.task), self.cx.place);
        // The lead is the proved actor, who holds the lead's power here. One lead has one team on a task: the
        // team's id is made from the task and its lead, never from the terms handed in.
        let lead = self.me();
        let team = Id::of(purposes::TEAM, &[&args.task.to_stored(), &lead.to_stored()]);
        let key = team_key(args.task, team);
        if let Some(stands) = self.view.get(&key) {
            let stands = stands.read_in_form::<TeamRow>().map_err(|_| refuse(words::ROW_UNREADABLE, "the team's row does not read as its form"))?;
            // The same terms again answer the team that stands (its shares stay as they were cut); other terms are refused.
            return if (stands.pattern.as_str(), &stands.members, &stands.referee) == (pattern.as_str(), &args.members, &args.referee) {
                Ok(done(&TeamStarted { team, already_stood: true }, Batch::new())?.ending_in(receipts::TEAM_STARTED))
            } else {
                Err(refuse(words::TEAM_TERMS_CHANGED, "this lead's team on the task stands with other terms: one lead has one team on a task"))
            };
        }
        // A market's shares are cut now, from the pool and the bounty share in force now, and kept in the team's row.
        let shares = match &args.referee {
            Some(terms) => shares_of(terms.pool, self.setting(&keys::MARKET_BOUNTY_SHARE), args.members.len()).ok_or_else(|| malformed(format!("the key {} lies in 0..=999 per mille", keys::MARKET_BOUNTY_SHARE)))?,
            None => Shares { each: 0, bounty: 0 },
        };
        let row = TeamRow { task: args.task, team, pattern: pattern.as_str().to_owned(), lead, lead_run: None, members: args.members, referee: args.referee, share: shares.each, bounty: shares.bounty };
        let batch = self.core.memory().put_table_row(self.view, self.kind(&kinds::TEAM), &self.writer(), self.draft(key, &kinds::TEAM, place, &row)?, &[task])?;
        Ok(done(&TeamStarted { team, already_stood: false }, batch)?.ending_in(receipts::TEAM_STARTED))
    }

    /// The team for a ballot: the caller is one of its members (or, for a vote, its lead) and no pick stands.
    fn open_team_of_a_member(&self, task: Id, team: Id, or_its_lead: bool) -> Result<Team, Refusal> {
        let team = self.load_team(task, team)?;
        if !team.row.members.contains(&self.me()) && !(or_its_lead && team.row.lead == self.me()) {
            return Err(refuse(words::NOT_OF_THE_TEAM, "the caller is no member of the team"));
        }
        if team.row.referee.is_none() && self.ballots(&team).iter().any(|ballot| ballot.row.sort == BallotSort::Pick) {
            return Err(refuse(words::TEAM_FINISHED, "the team has its pick"));
        }
        Ok(team)
    }

    /// `plan.team.vote`: one vote for each member and for the lead, in a team of the shape vote; a new vote of the
    /// same voter stands in place of the one before. The voter is the proved caller, never a field of the input.
    pub fn team_vote(&self, args: VoteArgs) -> Result<Answer, Refusal> {
        let team = self.open_team_of_a_member(args.task, args.team, true)?;
        if team.row.pattern != CoordinationPattern::Vote.as_str() {
            return Err(refuse(words::TEAM_MALFORMED, "a vote is taken in a team of the shape vote"));
        }
        if !team.row.members.contains(&args.choice) {
            return Err(refuse(words::NOT_OF_THE_TEAM, "the member voted for is no member of the team"));
        }
        let me = self.me().to_stored();
        let ballot = ballot_id(team.row.team, BallotSort::Vote, &[&me]);
        let row = BallotRow { task: args.task, team: args.team, ballot, sort: BallotSort::Vote, member: args.choice, record: None, harness: String::new(), model: String::new(), bid: None, score: None, charged: None };
        let batch = self.put_ballot(&team, &[b"vote/".as_slice(), &me].concat(), &row)?;
        Ok(done(&BallotPut { ballot }, batch)?.ending_in(receipts::VOTED))
    }

    /// `plan.team.submit`: the member's result, with the harness and the model behind it as the member states
    /// them. The words are a record written from the task; the ballot holds its id. A later submission of the
    /// same member stands in place of the one before, whose record is kept.
    pub fn team_submit(&self, args: SubmitArgs) -> Result<Answer, Refusal> {
        let team = self.open_team_of_a_member(args.task, args.team, false)?;
        self.reference("the harness", &args.harness)?;
        self.reference("the model", &args.model)?;
        if args.result.trim().is_empty() {
            return Err(refuse(words::INPUT_UNREADABLE, "a submission has a result"));
        }
        self.fits("a submission's result", args.result.len(), &keys::BRIEF_BYTES_MAX)?;
        let me = self.me().to_stored();
        let writer = self.writer();
        let source = match writer.writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Generated,
            _ => Source::ToolOutput,
        };
        let origin = Id::of(purposes::SUBMISSION, &[&team.row.team.to_stored(), &me, &self.cx.act.to_stored()]).to_stored().to_vec();
        let new = NewRecord { place: team.place, text: args.result, fields: BTreeMap::new(), source, level: level::PRIVATE, written_from: vec![task_key(team.row.task)], origin };
        let (RecordId(record), batch) = self.core.memory().put_record(self.view, self.kind(&kinds::SUBMISSION), &writer, new)?;
        let ballot = ballot_id(team.row.team, BallotSort::Submission, &[&me]);
        let row = BallotRow { task: args.task, team: args.team, ballot, sort: BallotSort::Submission, member: self.me(), record: Some(record), harness: args.harness, model: args.model, bid: args.bid, score: None, charged: None };
        let mut batch = batch.and(self.put_ballot(&team, &[b"submission/".as_slice(), &me].concat(), &row)?);
        // The member's submission before this one is set aside: archived, never deleted.
        let before = self.ballots(&team).into_iter().find(|ballot| ballot.row.sort == BallotSort::Submission && ballot.row.member == self.me()).and_then(|ballot| ballot.row.record);
        if let Some(earlier) = before.filter(|earlier| *earlier != record) {
            if self.core.memory().read_row(self.view, &record_key(RecordId(earlier))).is_some() {
                batch = batch.and(self.core.memory().archive(self.view, &writer, &record_key(RecordId(earlier)))?);
            }
        }
        Ok(done(&BallotPut { ballot }, batch)?.ending_in(receipts::SUBMITTED))
    }

    /// `plan.team.record`. A team that is no market: the lead's pick (named, or read from the count of the votes),
    /// written once; the other members' results are archived, not destroyed. A market: the referee's verdict on
    /// one member's submission, charged to that member's share; from the lead or an Owner an override, which is
    /// logged beside the referee's result and moves no award.
    pub fn team_record(&self, args: RecordArgs) -> Result<Answer, Refusal> {
        let team = self.load_team(args.task, args.team)?;
        let ballots = self.ballots(&team);
        match team.row.referee.clone() {
            Some(terms) => self.market_record(&team, &terms, &ballots, args),
            None => self.lead_record(&team, &ballots, args),
        }
    }

    fn lead_record(&self, team: &Team, ballots: &[Ballot], args: RecordArgs) -> Result<Answer, Refusal> {
        if team.row.lead != self.me() {
            return Err(refuse(words::NOT_OF_THE_TEAM, "only the team's lead records its pick"));
        }
        let count = count_of(team, ballots);
        if let Some(stands) = ballots.iter().find(|ballot| ballot.row.sort == BallotSort::Pick) {
            // The pick is written once: the same record again answers it; another pick is refused.
            return if args.pick.is_none_or(|pick| pick == stands.row.member) {
                Ok(done(&Recorded { team: team.row.team, pick: Some(stands.row.member), votes: votes_for(&count, stands.row.member), archived: 0 }, Batch::new())?.ending_in(receipts::FINISHED))
            } else {
                Err(refuse(words::TEAM_FINISHED, "the team has its pick"))
            };
        }
        let pick = match args.pick {
            Some(pick) if team.row.members.contains(&pick) => pick,
            Some(_) => return Err(refuse(words::NOT_OF_THE_TEAM, "the member picked is no member of the team")),
            // The most votes of a tally that is known; of members with the same count, the one whose id sorts first.
            None => count.as_ref().and_then(|count| count.iter().max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0))).map(|(member, _)| *member)).ok_or_else(|| refuse(words::NOTHING_TO_PICK, "a member has not voted yet, so the tally is unknown, and the record names no pick"))?,
        };
        let ballot = ballot_id(team.row.team, BallotSort::Pick, &[]);
        let row = BallotRow { task: team.row.task, team: team.row.team, ballot, sort: BallotSort::Pick, member: pick, record: None, harness: String::new(), model: String::new(), bid: None, score: None, charged: None };
        let mut batch = self.put_ballot(team, b"pick", &row)?;
        let mut archived = 0u32;
        // Data with no copy: the other members' submissions are archived, never deleted, and still read.
        for loser in ballots.iter().filter(|ballot| ballot.row.sort == BallotSort::Submission && ballot.row.member != pick) {
            if let Some(record) = loser.row.record {
                batch = batch.and(self.core.memory().archive(self.view, &self.writer(), &record_key(RecordId(record)))?);
                archived += 1;
            }
        }
        Ok(done(&Recorded { team: team.row.team, pick: Some(pick), votes: votes_for(&count, pick), archived }, batch)?.ending_in(receipts::FINISHED))
    }

    fn market_record(&self, team: &Team, terms: &RefereeTerms, ballots: &[Ballot], args: RecordArgs) -> Result<Answer, Refusal> {
        let member = args.pick.filter(|pick| team.row.members.contains(pick)).ok_or_else(|| refuse(words::NOT_OF_THE_TEAM, "a market's record names one member of the team"))?;
        let me = self.me();
        let blank = BallotRow { task: team.row.task, team: team.row.team, ballot: team.row.team, sort: BallotSort::Override, member, record: None, harness: String::new(), model: String::new(), bid: None, score: None, charged: None };
        if me != terms.referee {
            // An override: the lead's or an Owner's. It is logged beside the referee's result; the award follows the referee.
            if me != team.row.lead && !self.cx.actor_is_owner(&self.core.owners()?) {
                return Err(refuse(words::NOT_OF_THE_TEAM, "a market's score comes from its referee; an override is the lead's or an Owner's"));
            }
            let by = me.to_stored();
            let ballot = ballot_id(team.row.team, BallotSort::Override, &[&by]);
            let batch = self.put_ballot(team, &[b"override/".as_slice(), &by].concat(), &BallotRow { ballot, ..blank })?;
            return Ok(done(&Recorded { team: team.row.team, pick: award_of(terms, team, ballots, None), votes: 0, archived: 0 }, batch)?.ending_in(receipts::FINISHED));
        }
        // Only the referee fixed before the work scores a market: its own identity, and the digest pinned at the start.
        if args.digest.as_deref() != Some(terms.digest.as_str()) {
            return Err(refuse(words::TEAM_MALFORMED, "the verdict's digest is not the one fixed at the team's start"));
        }
        let submission = ballots.iter().find(|ballot| ballot.row.sort == BallotSort::Submission && ballot.row.member == member).ok_or_else(|| refuse(words::NOTHING_TO_PICK, "the member has no submission the referee could score"))?;
        let charged = args.charged.unwrap_or(0);
        // The member's share is the one cut at the team's start; every verdict so far is charged to it.
        let spent = ballots.iter().filter(|ballot| is_verdict(terms, ballot) && ballot.row.member == member).fold(0u64, |sum, ballot| sum.saturating_add(ballot.row.charged.unwrap_or(0)));
        let standing = Member { member: member.to_hex(), active: true, protected: false, share: team.row.share, earned: 0, spent };
        match spend_share(false, Some(&standing), charged) {
            Ok(_) => {}
            Err(MarketRefusal::ShareSpent(short)) => return Err(refuse(words::MARKET_SHARE_SPENT, format!("the member's share has {} left and the verdict charges {}", short.left, short.asked))),
            Err(_) => return Err(refuse(words::NOT_OF_THE_TEAM, "the member is not in the market")),
        }
        let (by, act) = (member.to_stored(), self.cx.act.to_stored());
        let ballot = ballot_id(team.row.team, BallotSort::Pick, &[&by, &act]);
        let verdict = BallotRow { ballot, sort: BallotSort::Pick, record: submission.row.record, harness: submission.row.harness.clone(), model: submission.row.model.clone(), score: Some(args.score.unwrap_or(0)), charged: Some(charged), ..blank };
        let batch = self.put_ballot(team, &[b"pick/".as_slice(), &by, b"/", &act].concat(), &verdict)?;
        // The award after this verdict: the market's close over every verdict of the referee, this one included.
        let award = award_of(terms, team, ballots, Some((member, args.score.unwrap_or(0))));
        Ok(done(&Recorded { team: team.row.team, pick: award, votes: 0, archived: 0 }, batch)?.ending_in(receipts::FINISHED))
    }

    /// `plan.team.get`: the team, its ballots, the count and the pick.
    pub fn team_get(&self, args: TeamRef) -> Result<Answer, Refusal> {
        let team = self.load_team(args.task, args.team)?;
        let ballots = self.ballots(&team);
        let pick = match &team.row.referee {
            Some(terms) => award_of(terms, &team, &ballots, None),
            None => ballots.iter().find(|ballot| ballot.row.sort == BallotSort::Pick).map(|ballot| ballot.row.member),
        };
        let count = count_of(&team, &ballots).map(|count| count.into_iter().collect());
        let seen = ballots
            .into_iter()
            .map(|Ballot { row, by, at }| {
                let (result, archived) = row.record.and_then(|record| self.result_of(record)).map_or((None, false), |(text, archived)| (Some(text), archived));
                BallotSeen { ballot: row.ballot, sort: row.sort, by, at, member: row.member, result, harness: row.harness, model: row.model, bid: row.bid, score: row.score, charged: row.charged, archived }
            })
            .collect();
        let TeamRow { task, team: id, pattern, lead, lead_run, members, referee, share, bounty } = team.row;
        done(&TeamSeen { team: id, task, pattern, lead, lead_run, members, referee, share, bounty, started_by: team.started_by, started_at: team.started_at, ballots: seen, count, pick }, Batch::new())
    }
}

/// The votes counted for each member voted for, by the old tally's rule: a complete set of explicit choices, or
/// nothing. The tally is unknown (`None`) while a member has not voted: never zero, never carried over. The lead's
/// vote counts when it was cast.
fn count_of(team: &Team, ballots: &[Ballot]) -> Option<BTreeMap<Id, u32>> {
    let choice_of = |voter: Id| ballots.iter().find(|ballot| ballot.row.sort == BallotSort::Vote && ballot.by == voter).map(|ballot| ballot.row.member.to_hex());
    let mut voters: Vec<Id> = team.row.members.clone();
    if choice_of(team.row.lead).is_some() {
        voters.push(team.row.lead);
    }
    let cast: Vec<(String, Option<String>)> = voters.into_iter().map(|voter| (voter.to_hex(), choice_of(voter))).collect();
    let participants: Vec<(Option<&str>, Option<&str>)> = cast.iter().map(|(voter, choice)| (Some(voter.as_str()), choice.as_deref())).collect();
    let tally = tally_choices(&participants)?;
    Some(team.row.members.iter().filter_map(|member| tally.get(&member.to_hex()).map(|votes| (*member, *votes))).collect())
}

fn votes_for(count: &Option<BTreeMap<Id, u32>>, member: Id) -> u32 {
    count.as_ref().and_then(|count| count.get(&member).copied()).unwrap_or(0)
}

/// A verdict counts only when the market's own referee wrote it.
fn is_verdict(terms: &RefereeTerms, ballot: &Ballot) -> bool {
    ballot.row.sort == BallotSort::Pick && ballot.by == terms.referee
}

/// The member the award follows: the old market's close in the mode "the best refereed submission wins", over
/// every verdict of the referee (and one more, `also`, that the act is about to write). Of equal scores the member
/// who submitted earlier wins. An override is no verdict and moves nothing.
fn award_of(terms: &RefereeTerms, team: &Team, ballots: &[Ballot], also: Option<(Id, u32)>) -> Option<Id> {
    let submitted_at = |member: Id| ballots.iter().find(|ballot| ballot.row.sort == BallotSort::Submission && ballot.row.member == member).map_or(0, |ballot| ballot.at.0);
    let scored = |member: Id, verdict: String, score: Option<u32>| Submission { member: member.to_hex(), submission: verdict, at: submitted_at(member), score: score.map(f64::from), passed: None };
    let mut verdicts: Vec<Submission> = ballots.iter().filter(|ballot| is_verdict(terms, ballot)).map(|ballot| scored(ballot.row.member, ballot.row.ballot.to_hex(), ballot.row.score)).collect();
    verdicts.extend(also.map(|(member, score)| scored(member, String::new(), Some(score))));
    let winner = close_market(MarketMode::Best, false, &verdicts, team.row.bounty).ok()?.winner?;
    team.row.members.iter().copied().find(|member| member.to_hex() == winner)
}
