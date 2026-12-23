//! The records a person crosses a switch of the model under them with: exchanges, cases and rulings. An exchange and
//! a case name turns of a landed document and hold none of its words: a read takes the bytes from the document as the
//! reader's view gives it. A ruling holds its words once, written once, behind the same quote door.

use super::claims::subject_field;
use super::writes::{ClaimWrite, Stance, written};
use super::read;
use crate::card::{hex, unhex};
use crate::declaration::{ACCEPT_BY_OWNER, ACCEPT_BY_PERSON};
use crate::forms::{CaseArgs, CaseRef, CaseSeen, CaseWritten, Cases, ClaimState, ExchangeArgs, ExchangeSeen, ExchangeWritten, Exchanges, ExchangesArgs, ExchangesWritten, KitCut, KitSection, RulingArgs, RulingSeen, RulingWritten, Rulings, Signal, TurnListArgs, TurnRef, TurnSeen, Turns, predicates};
use crate::turn::Shelf;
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
pub(super) const PERSON: &str = "person";

pub(super) type Fields = BTreeMap<String, String>;

/// The most exchanges one call adds: a ceiling in code that keeps an act bounded, set high; no policy.
pub const EXCHANGES_MAX: usize = 1 << 16;

/// What the adds of ONE call share: the documents named, each read once; the exchanges that stand, read once for a
/// person when an add meets one; and the exchanges this call has added so far.
struct Adding<'a> {
    shelf: Shelf<'a>,
    standing: BTreeMap<Id, Vec<(RowKey, ExchangeArgs)>>,
    added: BTreeMap<Id, (RowKey, ExchangeArgs)>,
}

pub(super) fn enc<T: Serialize>(value: &T) -> String {
    hex(&postcard::to_allocvec(value).expect("plain data encodes"))
}

pub(super) fn dec<T: DeserializeOwned>(fields: &Fields, name: &str) -> Option<T> {
    postcard::from_bytes(&unhex(fields.get(name)?)?).ok()
}

pub(super) fn fields(person: &Id, rest: &[(&str, Option<String>)]) -> Fields {
    let rest = rest.iter().filter_map(|(name, value)| Some((name.to_string(), value.clone()?)));
    std::iter::once((PERSON.to_string(), subject_field(person))).chain(rest).collect()
}

/// A stored exchange. A field a later version adds is a new key: a row stored before it reads without it.
pub(super) fn exchange_of(person: Id, fields: &Fields) -> Option<ExchangeArgs> {
    let text = |name: &str| fields.get(name).cloned().unwrap_or_default();
    Some(ExchangeArgs { person, asked: dec(fields, "asked")?, said: dec(fields, "said")?, next: dec(fields, "next"), signal: dec(fields, "signal")?, model: text("model"), session: text("session"), at: Moment(fields.get("at")?.parse().ok()?) })
}

pub(super) fn ruling_of(person: Id, body: &RecordBody) -> Option<RulingArgs> {
    let about = body.fields.get("about").map(|names| names.split(' ').filter_map(|name| Name::parse(name).ok()).collect()).unwrap_or_default();
    Some(RulingArgs { person, words: body.text.clone(), said_at: Moment(body.fields.get("said_at")?.parse().ok()?), said_in: dec(&body.fields, "said_in")?, about, replaces: dec(&body.fields, "replaces") })
}

/// The rows of a book no verb of this pack wrote, named for the reader.
pub(super) fn not_the_packs(section: KitSection, rows: Vec<RowKey>) -> Vec<KitCut> {
    rows.into_iter().map(|row| KitCut { section, row, why: words::NOT_THE_PACKS_ROW }).collect()
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    written(output, ClaimState::Live, batch)
}

/// Whom `persona.case.accept_by` lets make a case live.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AcceptBy {
    /// Whoever holds `persona.case.accept`: nobody is singled out.
    Holder,
    /// The person the case is about, and an Owner.
    Person,
    Owner,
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

    /// The documents this call names, each read once through the act's view.
    pub(super) fn shelf(&self) -> Shelf<'_> {
        Shelf::new(|key| self.document(key))
    }

    /// The bytes of a turn a WRITE names: the document shown to the caller, at the version named.
    fn turn_named(&self, shelf: &Shelf, turn: &TurnRef) -> Result<String, Refusal> {
        shelf.turn_at_its_version(turn).ok_or_else(|| Refusal::new(words::TURN_NOT_SHOWN, "the turn named is not in the document shown at that version: read the turns again"))
    }

    /// THE QUOTE DOOR: where `said` sits in the turn it names, read through the act's view.
    fn quoted(&self, shelf: &Shelf, said: &str, turn: &TurnRef) -> Result<(u32, u32), Refusal> {
        turn::span_of(&self.turn_named(shelf, turn)?, said).ok_or_else(|| Refusal::new(words::QUOTE_NOT_VERBATIM, "the quote is not a byte-for-byte part of the turn it names"))
    }

    /// A PERSON'S BOOK IS THEIRS: an exchange, a ruling and a live case of `person` are written by that person, as the
    /// Gate proved the writer, or by an Owner who decided the call. No other holder of the verb's power writes into
    /// another's book.
    pub(super) fn own_book(&self, person: &Id, what: &str) -> Result<(), Refusal> {
        if &self.write_context().writer.id == person || super::direct_owner_access(self.core) {
            Ok(())
        } else {
            Err(Refusal::new(
                words::NOT_THE_SUBJECT,
                format!("{what} is written by the person it is of, or by an Owner"),
            ))
        }
    }

    /// The records of `kind` about `person` that the view gives at the place of the act, each with its row's version.
    pub(super) fn records(&self, kind: &Name, person: &Id) -> Vec<(RowKey, Id, RecordBody)> {
        let filter = Filter { kinds: vec![kind.clone()], inside: Some(self.cx.place), ..Filter::default() };
        let rows = self.memory.read_rows(self.view, &TABLE_RECORD, &filter, 0).into_iter().filter_map(|seen| Some((seen.key, seen.row.version(), seen.row.read::<RecordBody>()?)));
        rows.filter(|(_, _, body)| body.fields.get(PERSON) == Some(&subject_field(person))).collect()
    }

    /// THE PACK'S OWN ROWS: the records of `kind` about `person` that a verb of this pack could have written, read
    /// by `own`, and the keys of the others (`cut`). The core's `memory.put_record` writes a pack's record kind with
    /// no door of the pack's (need PACK-RECORD-KIND-GUARD), so every read of a book judges the row's proved writer
    /// (`RecordBody.writer`, which the Gate holds to the stamp) as the verb would have: no such row is ever served.
    pub(super) fn own_records<T>(
        &self,
        kind: &Name,
        person: &Id,
        own: impl Fn(&RowKey, Id, &RecordBody) -> Option<T>,
    ) -> (Vec<(RowKey, Id, T)>, Vec<RowKey>) {
        let (mut kept, mut cut) = (Vec::new(), Vec::new());
        for (key, version, body) in self.records(kind, person) {
            match own(&key, version, &body) {
                Some(read) => kept.push((key, version, read)),
                None => cut.push(key),
            }
        }
        (kept, cut)
    }

    /// True when the shown row version was made by an Owner-opened act (`Direct`, `Named`, or
    /// `SettingOpen`), authenticated from the making receipt by the Gate rather than a caller field.
    pub(super) fn made_by_owner_access(&self, key: &RowKey, version: Id) -> bool {
        self.core
            .version_made_by_owner_access(self.view, key, version)
    }

    /// The exchanges of `person` as `persona.exchange.add` writes them: by the person or an
    /// Owner-opened act, a signal only by an Owner-opened act with the next message named.
    pub(super) fn exchanges(&self, person: &Id) -> (Vec<(RowKey, Id, ExchangeArgs)>, Vec<RowKey>) {
        self.own_records(&kinds::EXCHANGE, person, |key, version, body| {
            let stored = exchange_of(*person, &body.fields)?;
            let by_self = body.writer.id == *person;
            let by_owner = (!by_self || stored.signal != Signal::Unmarked)
                && self.made_by_owner_access(key, version);
            ((by_self || by_owner)
                && (stored.signal == Signal::Unmarked || (by_owner && stored.next.is_some())))
            .then_some(stored)
        })
    }

    /// The rulings of `person` as `persona.ruling.add` writes them: by an Owner-opened act.
    pub(super) fn rulings(&self, person: &Id) -> (Vec<(RowKey, Id, RulingArgs)>, Vec<RowKey>) {
        self.own_records(&kinds::RULING, person, |key, version, body| {
            self.made_by_owner_access(key, version)
                .then(|| ruling_of(*person, body))
                .flatten()
        })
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
        let new = NewRecord {
            place: self.cx.place,
            text,
            fields,
            source,
            level: level::PRIVATE,
            written_from,
            origin: origin.to_stored().to_vec(),
            occurred: None,
        };
        let (id, batch) = self.memory.put_record(self.view, kind, &cx, new)?;
        Ok((record_key(id), batch))
    }

    /// `persona.turn.list`: the turns of a landed document the caller is shown, each with its reference.
    pub fn turn_list(&self, args: TurnListArgs) -> Result<Answer, Refusal> {
        let Some(landed) = self.shelf().document(&args.document) else { return read(&Turns::default()) };
        let seen = |(segment, block): (Id, &str)| TurnSeen { turn: TurnRef { document: args.document.clone(), version: landed.version, segment }, text: block.to_owned() };
        read(&Turns { turns: landed.blocks().map(seen).collect() })
    }

    /// `persona.exchange.add`: three references, no words, into the book of the person who spoke (`own_book`). A
    /// signal other than `Unmarked` says what the owner's next message meant: an Owner's own word, and only with
    /// that message named. The asked and said turns of a person are ONE record, written once: the same add again
    /// answers it, and an add that differs in `next` or in the signal is refused and changes nothing.
    pub fn exchange_add(&self, kind: &KindDecl, args: ExchangeArgs) -> Result<Answer, Refusal> {
        let mut adding = Adding {
            shelf: self.shelf(),
            standing: BTreeMap::new(),
            added: BTreeMap::new(),
        };
        let (exchange, batch) = self.exchange_one(kind, &args, &mut adding)?;
        done(&ExchangeWritten { exchange }, batch)
    }

    /// `persona.exchange.add_all`: the exchanges of a session in ONE act. Each passes every door of
    /// `persona.exchange.add`; the documents they name are read once for the call, so a session of any length is
    /// added with one read of its document where one add for each exchange reads it once for each.
    pub fn exchange_add_all(
        &self,
        kind: &KindDecl,
        args: ExchangesArgs,
    ) -> Result<Answer, Refusal> {
        if args.exchanges.len() > EXCHANGES_MAX {
            return Err(Refusal::new(words::VALUE_REFUSED, format!("one call adds at most {EXCHANGES_MAX} exchanges (the ceiling EXCHANGES_MAX)")));
        }
        let mut adding = Adding { shelf: self.shelf(), standing: BTreeMap::new(), added: BTreeMap::new() };
        let (mut exchanges, mut batch) = (Vec::with_capacity(args.exchanges.len()), Batch::default());
        for one in &args.exchanges {
            let (exchange, put) = self.exchange_one(kind, one, &mut adding)?;
            exchanges.push(exchange);
            batch = batch.and(put);
        }
        done(&ExchangesWritten { exchanges }, batch)
    }

    /// One exchange of a call: every door, then the record. `adding` holds what the adds of one call share.
    fn exchange_one(
        &self,
        kind: &KindDecl,
        args: &ExchangeArgs,
        adding: &mut Adding,
    ) -> Result<(RowKey, Batch), Refusal> {
        self.own_book(&args.person, "an exchange")?;
        if args.signal != Signal::Unmarked
            && !(args.next.is_some() && super::direct_owner_access(self.core))
        {
            return Err(Refusal::new(words::SIGNAL_IS_THE_OWNERS, "a signal says what the owner's next message meant: an Owner states it, with that message named in `next`; anyone else adds the exchange unmarked"));
        }
        let turns: Vec<&TurnRef> = [Some(&args.asked), Some(&args.said), args.next.as_ref()].into_iter().flatten().collect();
        for turn in &turns {
            self.turn_named(&adding.shelf, turn)?;
        }
        // An exchange is its two turns, by the BYTES named (document and segment), not by the document's version:
        // the same two turns named again after the document grew are the same exchange.
        let same = |a: &TurnRef, b: &TurnRef| a.document == b.document && a.segment == b.segment;
        let the_one = |stored: &ExchangeArgs| stored.person == args.person && same(&stored.asked, &args.asked) && same(&stored.said, &args.said);
        let as_added = |stored: &ExchangeArgs| stored.signal == args.signal && match (&stored.next, &args.next) {
            (Some(a), Some(b)) => same(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        let stands = |standing: Option<&(RowKey, ExchangeArgs)>| match standing {
            Some((exchange, stored)) if as_added(stored) => Ok((exchange.clone(), Batch::default())),
            _ => Err(Refusal::new(words::EXCHANGE_STANDS, "an exchange of these two turns stands with another `next` or another signal: an exchange is written once")),
        };
        // The origin is (person, asked, said) by their bytes: the exchanges this call added are found by it, not by a scan.
        let named = |turn: &TurnRef| enc(&(&turn.document, &turn.segment));
        let origin = Id::of(EXCHANGE_ID, &[&args.person.to_stored(), named(&args.asked).as_bytes(), named(&args.said).as_bytes()]);
        if let Some(earlier) = adding.added.get(&origin) {
            return stands(Some(earlier));
        }
        let stored = fields(&args.person, &[("asked", Some(enc(&args.asked))), ("said", Some(enc(&args.said))), ("next", args.next.as_ref().map(enc)), ("signal", Some(enc(&args.signal))), ("model", Some(args.model.clone())), ("session", Some(args.session.clone())), ("at", Some(args.at.0.to_string()))]);
        // Memory refuses a second record of one origin: the add of a new exchange reads no other exchange, and only
        // an add that meets a standing one reads the person's exchanges, once for the call.
        match self.record(kind, String::new(), stored, &turns, origin) {
            Ok((exchange, batch)) => {
                adding.added.insert(origin, (exchange.clone(), args.clone()));
                Ok((exchange, batch))
            }
            Err(refusal) if refusal.word.as_str() == "memory.row_exists" => {
                let standing = adding.standing.entry(args.person).or_insert_with(|| self.exchanges(&args.person).0.into_iter().map(|(key, _, stored)| (key, stored)).collect());
                stands(standing.iter().find(|(_, stored)| the_one(stored)))
            }
            Err(refusal) => Err(refusal),
        }
    }

    /// `persona.exchange.list`: each exchange as stored, with the words its turns read as now. Each document named
    /// is read once for the whole list.
    pub fn exchange_list(&self, person: Id) -> Result<Answer, Refusal> {
        let shelf = self.shelf();
        let seen = |(exchange, stored): (RowKey, ExchangeArgs)| ExchangeSeen { asked: shelf.turn(&stored.asked), said: shelf.turn(&stored.said), next: stored.next.as_ref().and_then(|turn| shelf.turn(turn)), exchange, stored };
        let (stored, cut) = self.exchanges(&person);
        let mut exchanges: Vec<ExchangeSeen> = stored.into_iter().map(|(key, _, stored)| seen((key, stored))).collect();
        exchanges.sort_by(|a, b| (a.stored.at, &a.exchange).cmp(&(b.stored.at, &b.exchange)));
        read(&Exchanges { exchanges, cut: not_the_packs(KitSection::Exchange, cut) })
    }

    /// `persona.ruling.add`: the words as they were said, written once under the fingerprint of (person, said at,
    /// words), into the book of the person they were said to, by an Owner alone, behind the quote door.
    /// The same three again answer the row that stands and write nothing. No verb changes a ruling: a later one
    /// names the one it stands in for, and the older row is not touched.
    pub fn ruling_add(&self, kind: &KindDecl, args: RulingArgs) -> Result<Answer, Refusal> {
        self.own_book(&args.person, "a ruling")?;
        // The quote door proves that words sit in a turn, not who said them: a ruling is an Owner's to add, so the
        // person never writes its own words into what it was told.
        if !super::direct_owner_access(self.core) {
            return Err(Refusal::new(words::RULING_IS_THE_OWNERS, "a ruling is what an Owner said: an Owner adds it, quoting his turn"));
        }
        if args.words.trim().is_empty() {
            return Err(Refusal::new(words::VALUE_REFUSED, "a ruling has words"));
        }
        self.quoted(&self.shelf(), &args.words, &args.said_in)?;
        // The ruling to stand in for is read by its key: an add reads no other ruling.
        let stands_here = |old: &RowKey| {
            let row = self.memory.read_row(self.view, old).filter(|row| row.kind == kinds::RULING && row.place.is_inside(&self.cx.place));
            row.filter(|row| self.made_by_owner_access(old, row.version()))
                .and_then(|row| row.read::<RecordBody>())
                .is_some_and(|body| body.fields.get(PERSON) == Some(&subject_field(&args.person)))
        };
        if args.replaces.as_ref().is_some_and(|old| !stands_here(old)) {
            return Err(Refusal::new(words::NO_SUCH_ROW, "the ruling to stand in for is no ruling of this person shown here"));
        }
        let about = args.about.iter().map(Name::as_str).collect::<Vec<_>>().join(" ");
        let stored = fields(&args.person, &[("said_at", Some(args.said_at.0.to_string())), ("said_in", Some(enc(&args.said_in))), ("about", Some(about)), ("replaces", args.replaces.as_ref().map(enc))]);
        let origin = Id::of(RULING_ID, &[&args.person.to_stored(), &args.said_at.0.to_be_bytes(), args.words.as_bytes()]);
        match self.record(kind, args.words.clone(), stored, &[&args.said_in], origin) {
            Ok((ruling, batch)) => done(&RulingWritten { ruling }, batch),
            Err(refusal) if refusal.word.as_str() == "memory.row_exists" => {
                let standing = self.rulings(&args.person).0.into_iter().find(|(_, _, stored)| stored.said_at == args.said_at && stored.words == args.words);
                let (ruling, _, _) = standing.ok_or(refusal)?;
                done(&RulingWritten { ruling }, Batch::default())
            }
            Err(refusal) => Err(refusal),
        }
    }

    /// `persona.ruling.list`: every ruling as it was added, and the later ones that stand in for it. A ruling holds
    /// its words, so it reads on when its turn's document is archived for a newer one; the view gives it to no
    /// reader who is not shown the document it was written from.
    pub fn ruling_list(&self, person: Id) -> Result<Answer, Refusal> {
        let (stored, cut) = self.rulings(&person);
        let later = |old: &RowKey| stored.iter().filter(|(_, _, ruling)| ruling.replaces.as_ref() == Some(old)).map(|(key, _, _)| key.clone()).collect();
        let mut rulings: Vec<RulingSeen> = stored.iter().map(|(ruling, _, args)| RulingSeen { replaced_by: later(ruling), ruling: ruling.clone(), stored: args.clone() }).collect();
        rulings.sort_by(|a, b| (a.stored.said_at, &a.ruling).cmp(&(b.stored.said_at, &b.ruling)));
        read(&Rulings { rulings, cut: not_the_packs(KitSection::Ruling, cut) })
    }

    /// Who the Setting in force singles out: nobody while it is empty; every unknown value is the Owner's side.
    fn accept_by(&self) -> AcceptBy {
        match self
            .cx
            .settings
            .get(&keys::CASE_ACCEPT_BY)
            .and_then(Value::as_text)
        {
            Some("") => AcceptBy::Holder,
            Some(ACCEPT_BY_PERSON) => AcceptBy::Person,
            _ => AcceptBy::Owner,
        }
    }

    /// `persona.case.propose`: each quote passes the quote door, then the case is stated as ONE claim of Memory's
    /// about the person, written from the documents quoted. `owner`: an Owner decided this call.
    pub fn case_propose(&self, kind: &KindDecl, args: CaseArgs) -> Result<Answer, Refusal> {
        if let Some(why) = case::refused(&args) {
            return Err(Refusal::new(words::VALUE_REFUSED, why));
        }
        let cx = self.write_context();
        let by = self.accept_by();
        // Who states it is judged before any turn is read: a refusal tells nothing of a document.
        let stance = match cx.writer.class {
            // Memory approves a person's word at birth: where an Owner alone makes a case live, only he states one.
            WriterClass::Human
                if by == AcceptBy::Owner && !super::direct_owner_access(self.core) =>
            {
                return Err(owners_alone());
            }
            // Under `person` a person's word is live at birth in their OWN casebook; into another's, an Owner's alone.
            WriterClass::Human
                if by == AcceptBy::Person
                    && cx.writer.id != args.person
                    && !super::direct_owner_access(self.core) =>
            {
                return Err(Refusal::new(
                    words::NOT_THE_SUBJECT,
                    format!(
                        "under {} = `{ACCEPT_BY_PERSON}` a person states a case about themself; a case of another person is an Owner's to state",
                        keys::CASE_ACCEPT_BY
                    ),
                ));
            }
            WriterClass::Human => Stance { source: Source::UserStated, stake: Stake::Critical },
            // CHOICE[who-promotes-a-case]: under `person`, nothing critical hangs on a case the person states about
            // itself and Memory approves it at birth; every other case of an agent waits for an accept.
            WriterClass::Agent => Stance {
                source: Source::Generated,
                stake: if by == AcceptBy::Person && cx.writer.id == args.person {
                    Stake::Ordinary
                } else {
                    Stake::Critical
                },
            },
            _ => Stance { source: Source::ToolOutput, stake: Stake::Critical },
        };
        let shelf = self.shelf();
        let at = |quote: &crate::forms::Quote| self.quoted(&shelf, &quote.words, &quote.said_in).map(|(start, len)| case::QuoteAt { said_in: quote.said_in.clone(), start, len, said_at: quote.said_at });
        let quotes = args.quotes.iter().map(at).collect::<Result<Vec<_>, Refusal>>()?;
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

    /// `persona.case.accept`: a case that waits becomes live. Who may: whoever holds the power while
    /// `persona.case.accept_by` singles nobody out; an Owner, whatever it says; under `person` also the person the
    /// case is about, for their own casebook. An agent's accept is not built: Memory takes an accept from a human
    /// alone, and the refusal names that need.
    fn accept_case_subject_check(
        &self,
        kind: &KindDecl,
        key: &RowKey,
        opened: bool,
    ) -> Result<(), Refusal> {
        let none = || {
            Refusal::new(
                words::NO_SUCH_ROW,
                "no claim of this kind with that key is shown to the caller here",
            )
        };
        let read = self.claims().one(&kind.name, key).ok_or_else(none)?;
        if !opened && read.subject != self.cx.actor.id && !super::direct_owner_access(self.core) {
            return Err(Refusal::new(
                words::NOT_THE_SUBJECT,
                "a proposed value is accepted by the person it is about",
            ));
        }
        Ok(())
    }

    pub fn case_accept(&self, kind: &KindDecl, args: CaseRef) -> Result<Answer, Refusal> {
        let by = self.accept_by();
        if by == AcceptBy::Owner && !super::direct_owner_access(self.core) {
            return Err(owners_alone());
        }
        if self.write_context().writer.class != WriterClass::Human {
            return Err(Refusal::new(
                words::AGENT_ACCEPT_NOT_BUILT,
                "an agent's accept of a case is not built: Memory takes an accept from a human alone (need CASE-ACCEPT-AGENT)",
            ));
        }
        self.accept_case_subject_check(kind, &args.claim, by != AcceptBy::Person)?;
        let (claim, batch) = self.accept(kind, &args.claim, false)?;
        written(&CaseWritten { claim, state: ClaimState::Live }, ClaimState::Live, batch)
    }

    /// `persona.case.strike`: a case is withdrawn; Memory closes it and keeps it as history. Who may: an Owner, any
    /// case; the one who proposed a case, while it waits; a person, a case of their own casebook. No other holder of
    /// the power takes a case out of another's casebook.
    pub fn case_strike(&self, kind: &KindDecl, args: CaseRef) -> Result<Answer, Refusal> {
        let case = self.claims().one(&kind.name, &args.claim).ok_or_else(|| Refusal::new(words::NO_SUCH_ROW, "no case with that key is shown to the caller here"))?;
        let cx = self.write_context();
        let own_proposal = case.claim.writer.id == cx.writer.id && case.claim.approval == ApprovalState::Proposed;
        let own_casebook = cx.writer.class == WriterClass::Human && case.subject == cx.writer.id;
        if !(own_proposal || own_casebook || super::direct_owner_access(self.core)) {
            return Err(Refusal::new(words::NOT_THE_SUBJECT, "a case is struck by an Owner, by the one who proposed it while it waits, or by the person whose casebook it is in"));
        }
        let batch = self.memory.withdraw_claim(self.view, &cx, &args.claim)?;
        done(&args, batch)
    }

    /// `persona.case.list`: the live cases of `person`, each with its quotes read now from their turns through the
    /// reader's view; and the ones that wait, for an Owner, for the person they are about, and for the one who
    /// proposed each when that one may read the book at all (a reader the Owner names): a case is served to no other
    /// reader before its accept. A struck case is not listed.
    pub fn case_list(&self, person: Id) -> Result<Answer, Refusal> {
        let filter = Filter { kinds: vec![kinds::CASE], inside: Some(self.cx.place), ..Filter::default() };
        let claims = self.claims();
        let now = self.cx.at;
        let reader = self.cx.actor.id;
        let state = |claim: &ClaimBody| match (claim.belief, claim.approval) {
            (BeliefState::Believed, ApprovalState::Approved) if claim.believed_at(now) && claim.holds_at(now) => Some(ClaimState::Live),
            (BeliefState::Believed, ApprovalState::Proposed) => Some(ClaimState::Proposed),
            _ => None,
        };
        let shelf = self.shelf();
        let seen = |key: RowKey, claim: ClaimBody| {
            let state = state(&claim).filter(|_| claims.subject_of(&claim.subject) == Some(person))?;
            let books_readers_only = matches!(
                self.core.grant_basis(),
                core_pack_api::decls::grant::GrantBasis::LegacyOpening { giver: None, .. }
            );
            if state == ClaimState::Proposed
                && !(claim.writer.id == reader
                    || person == reader
                    || (super::direct_owner_access(self.core) && !books_readers_only))
            {
                return None;
            }
            let (text, quotes_gone) = case::rendered(&claim.value, &mut |quote| turn::at_span(&shelf.turn(&quote.said_in)?, quote.start, quote.len).map(str::to_owned));
            Some(CaseSeen { claim: key, state, text, quotes_gone })
        };
        let rows = self.memory.read_rows(self.view, &TABLE_CLAIM, &filter, 0).into_iter();
        read(&Cases { cases: rows.filter_map(|row| seen(row.key, row.row.read::<ClaimBody>()?)).collect() })
    }
}
