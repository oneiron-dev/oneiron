//! The records a person crosses a switch of the model under them with: exchanges, cases and rulings. An exchange and
//! a case name turns of a landed document and hold none of its words: a read takes the bytes from the document as the
//! reader's view gives it. A ruling holds its words once, written once, behind the same quote door.

use super::claims::subject_field;
use super::writes::{ClaimWrite, Stance, written};
use super::read;
use crate::card::{hex, unhex};
use crate::declaration::{ACCEPT_BY_OWNER, ACCEPT_BY_PERSON};
use crate::forms::{CaseArgs, CaseRef, CaseSeen, CaseWritten, Cases, ClaimState, ExchangeArgs, ExchangeSeen, ExchangeWritten, Exchanges, RulingArgs, RulingSeen, RulingWritten, Rulings, TurnListArgs, TurnRef, TurnSeen, Turns, predicates};
use crate::{case, keys, kinds, turn, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{ApprovalState, BeliefState, ClaimBody, EntityId, Filter, NewRecord, RecordBody, Source, Stake, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD, WriterClass, record_key};
use core_pack_api::rows::scope::{Moment, level};
use core_pack_api::rows::store::{Batch, KindDecl, RowKey};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

const EXCHANGE_ID: Purpose = Purpose::new("persona.exchange.id");
const RULING_ID: Purpose = Purpose::new("persona.ruling.id");
const CASE_ID: Purpose = Purpose::new("persona.case.id");
/// The field of a record that names whose it is: the person's stored id, in hex.
const PERSON: &str = "person";

type Fields = BTreeMap<String, String>;

fn enc<T: Serialize>(value: &T) -> String {
    hex(&postcard::to_allocvec(value).expect("plain data encodes"))
}

fn dec<T: DeserializeOwned>(fields: &Fields, name: &str) -> Option<T> {
    postcard::from_bytes(&unhex(fields.get(name)?)?).ok()
}

fn fields(person: &Id, rest: &[(&str, Option<String>)]) -> Fields {
    let rest = rest.iter().filter_map(|(name, value)| Some((name.to_string(), value.clone()?)));
    std::iter::once((PERSON.to_string(), subject_field(person))).chain(rest).collect()
}

/// A stored exchange. A field a later version adds is a new key: a row stored before it reads without it.
fn exchange_of(person: Id, fields: &Fields) -> Option<ExchangeArgs> {
    let text = |name: &str| fields.get(name).cloned().unwrap_or_default();
    Some(ExchangeArgs { person, asked: dec(fields, "asked")?, said: dec(fields, "said")?, next: dec(fields, "next"), signal: dec(fields, "signal")?, model: text("model"), session: text("session"), at: Moment(fields.get("at")?.parse().ok()?) })
}

fn ruling_of(person: Id, body: &RecordBody) -> Option<RulingArgs> {
    let about = body.fields.get("about").map(|names| names.split(' ').filter_map(|name| Name::parse(name).ok()).collect()).unwrap_or_default();
    Some(RulingArgs { person, words: body.text.clone(), said_at: Moment(body.fields.get("said_at")?.parse().ok()?), said_in: dec(&body.fields, "said_in"), about, replaces: dec(&body.fields, "replaces") })
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    written(output, ClaimState::Live, batch)
}

fn owners_alone() -> Refusal {
    Refusal::new(words::ACCEPT_IS_THE_OWNERS, format!("the Setting {} is `{ACCEPT_BY_OWNER}`: an Owner alone makes a case live; `{ACCEPT_BY_PERSON}` lets the person state its own", keys::CASE_ACCEPT_BY))
}

impl ClaimWrite<'_> {
    /// A landed document as the act's view gives it now: the version of its row and its whole text. `None` for a
    /// key that is no entity's, and where Memory gives the reader no document (not there, withheld, an edit hidden).
    fn document(&self, key: &RowKey) -> Option<(Id, String)> {
        let row = self.memory.read_row(self.view, key).filter(|_| key.table == TABLE_ENTITY)?;
        Some((row.version(), self.memory.read_document(self.view, EntityId(Id::from_stored(&key.key)?))?))
    }

    /// The bytes of a turn a stored row names, read now. The segment is the fingerprint of the bytes, so whatever
    /// version the document has now, the answer is the bytes that were named or nothing.
    fn turn_now(&self, turn: &TurnRef) -> Option<String> {
        self.document(&turn.document).and_then(|(_, text)| turn::block_of(&text, &turn.segment).map(str::to_owned))
    }

    /// The bytes of a turn a WRITE names: the document shown to the caller, at the version named.
    fn turn_named(&self, turn: &TurnRef) -> Result<String, Refusal> {
        let shown = self.document(&turn.document).filter(|(version, _)| version == &turn.version);
        shown.and_then(|(_, text)| turn::block_of(&text, &turn.segment).map(str::to_owned)).ok_or_else(|| Refusal::new(words::TURN_NOT_SHOWN, "the turn named is not in the document shown at that version: read the turns again"))
    }

    /// THE QUOTE DOOR: where `said` sits in the turn it names, read through the act's view.
    fn quoted(&self, said: &str, turn: &TurnRef) -> Result<(u32, u32), Refusal> {
        turn::span_of(&self.turn_named(turn)?, said).ok_or_else(|| Refusal::new(words::QUOTE_NOT_VERBATIM, "the quote is not a byte-for-byte part of the turn it names"))
    }

    /// The records of `kind` about `person` that the view gives at the place of the act.
    fn records(&self, kind: &Name, person: &Id) -> Vec<(RowKey, RecordBody)> {
        let filter = Filter { kinds: vec![kind.clone()], inside: Some(self.cx.place), ..Filter::default() };
        let rows = self.memory.read_rows(self.view, &TABLE_RECORD, &filter, 0).into_iter().filter_map(|seen| Some((seen.key, seen.row.read::<RecordBody>()?)));
        rows.filter(|(_, body)| body.fields.get(PERSON) == Some(&subject_field(person))).collect()
    }

    fn exchanges(&self, person: &Id) -> Vec<(RowKey, ExchangeArgs)> {
        self.records(&kinds::EXCHANGE, person).into_iter().filter_map(|(key, body)| Some((key, exchange_of(*person, &body.fields)?))).collect()
    }

    fn rulings(&self, person: &Id) -> Vec<(RowKey, RulingArgs)> {
        self.records(&kinds::RULING, person).into_iter().filter_map(|(key, body)| Some((key, ruling_of(*person, &body)?))).collect()
    }

    /// Puts one record, written from the documents its turns sit in: the erase of such a document reaches it. A
    /// record is written once: Memory refuses a second put at its key.
    fn record(&self, kind: &KindDecl, text: String, fields: Fields, turns: &[&TurnRef], origin: Id) -> Result<(RowKey, Batch), Refusal> {
        let cx = self.write_context();
        let source = match cx.writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Observed,
            _ => Source::ToolOutput,
        };
        let mut written_from: Vec<RowKey> = turns.iter().map(|turn| turn.document.clone()).collect();
        written_from.sort();
        written_from.dedup();
        let new = NewRecord { place: self.cx.place, text, fields, source, level: level::PRIVATE, written_from, origin: origin.to_stored().to_vec() };
        let (id, batch) = self.memory.put_record(self.view, kind, &cx, new)?;
        Ok((record_key(id), batch))
    }

    /// `persona.turn.list`: the turns of a landed document the caller is shown, each with its reference.
    pub fn turn_list(&self, args: TurnListArgs) -> Result<Answer, Refusal> {
        let Some((version, text)) = self.document(&args.document) else { return read(&Turns::default()) };
        let seen = |block: &str| TurnSeen { turn: TurnRef { document: args.document.clone(), version, segment: turn::segment_id(block) }, text: block.to_owned() };
        read(&Turns { turns: turn::blocks(&text).map(seen).collect() })
    }

    /// `persona.exchange.add`: three references, no words. The same asked and said turns of a person are one record.
    pub fn exchange_add(&self, kind: &KindDecl, args: ExchangeArgs) -> Result<Answer, Refusal> {
        let turns: Vec<&TurnRef> = [Some(&args.asked), Some(&args.said), args.next.as_ref()].into_iter().flatten().collect();
        for turn in &turns {
            self.turn_named(turn)?;
        }
        if let Some((exchange, _)) = self.exchanges(&args.person).into_iter().find(|(_, stored)| stored.asked == args.asked && stored.said == args.said) {
            return done(&ExchangeWritten { exchange }, Batch::default());
        }
        let stored = fields(&args.person, &[("asked", Some(enc(&args.asked))), ("said", Some(enc(&args.said))), ("next", args.next.as_ref().map(enc)), ("signal", Some(enc(&args.signal))), ("model", Some(args.model.clone())), ("session", Some(args.session.clone())), ("at", Some(args.at.0.to_string()))]);
        let origin = Id::of(EXCHANGE_ID, &[&args.person.to_stored(), enc(&args.asked).as_bytes(), enc(&args.said).as_bytes()]);
        let (exchange, batch) = self.record(kind, String::new(), stored, &turns, origin)?;
        done(&ExchangeWritten { exchange }, batch)
    }

    /// `persona.exchange.list`: each exchange as stored, with the words its turns read as now.
    pub fn exchange_list(&self, person: Id) -> Result<Answer, Refusal> {
        let seen = |(exchange, stored): (RowKey, ExchangeArgs)| ExchangeSeen { asked: self.turn_now(&stored.asked), said: self.turn_now(&stored.said), next: stored.next.as_ref().and_then(|turn| self.turn_now(turn)), exchange, stored };
        let mut exchanges: Vec<ExchangeSeen> = self.exchanges(&person).into_iter().map(seen).collect();
        exchanges.sort_by(|a, b| (a.stored.at, &a.exchange).cmp(&(b.stored.at, &b.exchange)));
        read(&Exchanges { exchanges })
    }

    /// `persona.ruling.add`: the words as they were said, written once under the fingerprint of (person, said at,
    /// words). The same three again answer the row that stands and write nothing. No verb changes a ruling: a later
    /// one names the one it stands in for, and the older row is not touched.
    pub fn ruling_add(&self, kind: &KindDecl, args: RulingArgs) -> Result<Answer, Refusal> {
        if args.words.trim().is_empty() {
            return Err(Refusal::new(words::VALUE_REFUSED, "a ruling has words"));
        }
        match &args.said_in {
            Some(turn) => drop(self.quoted(&args.words, turn)?),
            None if self.write_context().writer.class != WriterClass::Human => return Err(Refusal::new(words::QUOTE_NOT_VERBATIM, "only a person adds a ruling that names no turn; an agent names the turn that holds the words")),
            None => {}
        }
        let rulings = self.rulings(&args.person);
        if args.replaces.as_ref().is_some_and(|old| !rulings.iter().any(|(key, _)| key == old)) {
            return Err(Refusal::new(words::NO_SUCH_ROW, "the ruling to stand in for is no ruling of this person shown here"));
        }
        if let Some((ruling, _)) = rulings.into_iter().find(|(_, stored)| stored.said_at == args.said_at && stored.words == args.words) {
            return done(&RulingWritten { ruling }, Batch::default());
        }
        let about = args.about.iter().map(Name::as_str).collect::<Vec<_>>().join(" ");
        let stored = fields(&args.person, &[("said_at", Some(args.said_at.0.to_string())), ("said_in", args.said_in.as_ref().map(enc)), ("about", Some(about)), ("replaces", args.replaces.as_ref().map(enc))]);
        let origin = Id::of(RULING_ID, &[&args.person.to_stored(), &args.said_at.0.to_be_bytes(), args.words.as_bytes()]);
        let (ruling, batch) = self.record(kind, args.words.clone(), stored, &args.said_in.iter().collect::<Vec<_>>(), origin)?;
        done(&RulingWritten { ruling }, batch)
    }

    /// `persona.ruling.list`: every ruling as it was added, and the later ones that stand in for it.
    pub fn ruling_list(&self, person: Id) -> Result<Answer, Refusal> {
        let stored = self.rulings(&person);
        let later = |old: &RowKey| stored.iter().filter(|(_, ruling)| ruling.replaces.as_ref() == Some(old)).map(|(key, _)| key.clone()).collect();
        let mut rulings: Vec<RulingSeen> = stored.iter().map(|(ruling, args)| RulingSeen { replaced_by: later(ruling), ruling: ruling.clone(), stored: args.clone() }).collect();
        rulings.sort_by(|a, b| (a.stored.said_at, &a.ruling).cmp(&(b.stored.said_at, &b.ruling)));
        read(&Rulings { rulings })
    }

    /// True unless the Setting in force says `person`: the default and every unknown value are the Owner's side.
    fn accept_by_owner(&self) -> bool {
        self.cx.settings.get(&keys::CASE_ACCEPT_BY).and_then(Value::as_text) != Some(ACCEPT_BY_PERSON)
    }

    /// `persona.case.propose`: each quote passes the quote door, then the case is stated as ONE claim of Memory's
    /// about the person, written from the documents quoted. `owner`: an Owner decided this call.
    pub fn case_propose(&self, kind: &KindDecl, args: CaseArgs, owner: bool) -> Result<Answer, Refusal> {
        if let Some(why) = case::refused(&args) {
            return Err(Refusal::new(words::VALUE_REFUSED, why));
        }
        let at = |quote: &crate::forms::Quote| self.quoted(&quote.words, &quote.said_in).map(|(start, len)| case::QuoteAt { said_in: quote.said_in.clone(), start, len, said_at: quote.said_at });
        let quotes = args.quotes.iter().map(at).collect::<Result<Vec<_>, Refusal>>()?;
        let cx = self.write_context();
        let by_owner = self.accept_by_owner();
        let stance = match cx.writer.class {
            // Memory approves a person's word at birth: where an Owner alone makes a case live, only he states one.
            WriterClass::Human if by_owner && !owner => return Err(owners_alone()),
            WriterClass::Human => Stance { source: Source::UserStated, stake: Stake::Critical },
            // CHOICE[who-promotes-a-case]: under `person`, nothing critical hangs on a case the person states about
            // itself and Memory approves it at birth; every other case of an agent waits for an accept.
            WriterClass::Agent => Stance { source: Source::Generated, stake: if !by_owner && cx.writer.id == args.person { Stake::Ordinary } else { Stake::Critical } },
            _ => Stance { source: Source::ToolOutput, stake: Stake::Critical },
        };
        let value = case::text(&args, &quotes);
        // One predicate for each case: two cases are two beliefs, never two values of one.
        let id = hex(&Id::of(CASE_ID, &[&args.person.to_stored(), value.as_bytes()]).to_stored()[1..13]);
        let predicate = Name::parse(&format!("{}.c{id}", predicates::CASE)).expect("a name of lower-case hex");
        let mut sources: Vec<RowKey> = quotes.iter().map(|quote| quote.said_in.document.clone()).collect();
        sources.sort();
        sources.dedup();
        let (claim, state, batch) = self.state_as(kind, args.person, predicate, value, self.cx.at, sources, cx, stance)?;
        written(&CaseWritten { claim, state }, state, batch)
    }

    /// `persona.case.accept`: a case that waits becomes live. Who may: under `owner`, an Owner; under `person`, a
    /// person who holds the verb's power. An agent's accept under `person` (the person itself, a companion) is not
    /// built: Memory takes an accept from a human alone, and the refusal names that need.
    pub fn case_accept(&self, kind: &KindDecl, args: CaseRef, owner: bool) -> Result<Answer, Refusal> {
        if self.accept_by_owner() && !owner {
            return Err(owners_alone());
        }
        if self.write_context().writer.class != WriterClass::Human {
            return Err(Refusal::new(words::AGENT_ACCEPT_NOT_BUILT, format!("under {} = `{ACCEPT_BY_PERSON}` an agent's accept of a case is not built: Memory takes an accept from a human alone (need CASE-ACCEPT-AGENT)", keys::CASE_ACCEPT_BY)));
        }
        let (claim, batch) = self.accept(kind, &args.claim, false)?;
        written(&CaseWritten { claim, state: ClaimState::Live }, ClaimState::Live, batch)
    }

    /// `persona.case.strike`: a live case is withdrawn; Memory closes it and keeps it as history.
    pub fn case_strike(&self, kind: &KindDecl, args: CaseRef) -> Result<Answer, Refusal> {
        self.claims().one(&kind.name, &args.claim).ok_or_else(|| Refusal::new(words::NO_SUCH_ROW, "no case with that key is shown to the caller here"))?;
        let batch = self.memory.withdraw_claim(self.view, &self.write_context(), &args.claim)?;
        done(&args, batch)
    }

    /// `persona.case.list`: the live cases of `person` and the ones that wait, each with its quotes read now from
    /// their turns through the reader's view. A struck case is not listed.
    pub fn case_list(&self, person: Id) -> Result<Answer, Refusal> {
        let filter = Filter { kinds: vec![kinds::CASE], inside: Some(self.cx.place), ..Filter::default() };
        let claims = self.claims();
        let now = self.cx.at;
        let state = |claim: &ClaimBody| match (claim.belief, claim.approval) {
            (BeliefState::Believed, ApprovalState::Approved) if claim.believed_at(now) && claim.holds_at(now) => Some(ClaimState::Live),
            (BeliefState::Believed, ApprovalState::Proposed) => Some(ClaimState::Proposed),
            _ => None,
        };
        let seen = |key: RowKey, claim: ClaimBody| {
            let state = state(&claim).filter(|_| claims.subject_of(&claim.subject) == Some(person))?;
            let (text, quotes_gone) = case::rendered(&claim.value, &mut |quote| turn::at_span(&self.turn_now(&quote.said_in)?, quote.start, quote.len).map(str::to_owned));
            Some(CaseSeen { claim: key, state, text, quotes_gone })
        };
        let rows = self.memory.read_rows(self.view, &TABLE_CLAIM, &filter, 0).into_iter();
        read(&Cases { cases: rows.filter_map(|row| seen(row.key, row.row.read::<ClaimBody>()?)).collect() })
    }
}

impl ClaimWrite<'_> {
    /// `persona.kit.compile`: declared; the body is built in the next commit.
    pub fn kit_compile(&self, _args: crate::forms::KitCompileArgs, _owner: bool) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "persona.kit.compile is declared and not built yet"))
    }
}
