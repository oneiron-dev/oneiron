//! The seat of a person: the models the person is ADMITTED on, the candidate versions a campaign of the experiment
//! loop tries, the probes a candidate is asked, and the comparator of a receipt's model with the admitted ones. A
//! change of the model under a person is one act, `persona.seat.admit`, and it rests on a verdict.

use super::claims::{SUBJECT_FIELD, subject_field};
use super::continuity::{PERSON, dec, enc, fields};
use super::read;
use super::writes::ClaimWrite;
use crate::card::{hex, unhex};
use crate::experiment_forms::{CandidateRef, CompareBytes, CompareRequest, Made, MakeRequest, Ran, RunRequest, VerdictAsk, Verdicts};
use crate::forms::{AnswerCheckArgs, AnswerChecked, KitChoice, KitCompileArgs, Kit, LeavesTo, ProbeArgs, ProbeSeen, ProbeWritten, Probes, SeatAdmitArgs, SeatHash, SeatProposeArgs, SeatProposed, SeatSeen, SeatThing, SeatWritten, Seats, Unadmitted, UnadmittedSeen};
use crate::model_forms::{self, AttemptAnswered, AttemptAsked, Bind, CallAsked, CallKind, Locality, Message, OffersAsked, OffersShown, Part, Role, SlotAnswer};
use crate::{PACK, experiment, keys, kinds, seat, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{BeliefState, ClaimBody, EntityBody, EntityId, Filter, NewEntity, NewRecord, RecordBody, Source, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD, WriterClass, record_key};
use core_pack_api::rows::scope::{Moment, level};
use core_pack_api::rows::store::{Batch, KindDecl, RowKey};
use core_pack_api::{ActInput, Answer, InnerCall};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

const PROBE_ID: Purpose = Purpose::new("persona.probe.id");
const ANSWER_ID: Purpose = Purpose::new("persona.probe.answer.id");
const UNADMITTED_ID: Purpose = Purpose::new("persona.unadmitted.id");

/// One candidate version of a seat as its row holds it.
struct Version {
    key: RowKey,
    model: String,
    offer: String,
    role: String,
    /// The kit's choice the version is probed with, and its id: the kit a seat and the hash name.
    choice: Option<KitChoice>,
    kit: Option<Id>,
    hash: SeatHash,
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Answer {
    Answer { output: postcard::to_allocvec(output).expect("plain data encodes"), batch, ..Answer::default() }
}

fn decode<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|e| Refusal::new(words::PROBE_NOT_ASKED, format!("{what} does not read as its form: {e}")))
}

fn frame<T: Serialize>(args: &T) -> Vec<u8> {
    ActInput { args: postcard::to_allocvec(args).expect("plain data encodes"), ..ActInput::default() }.encode()
}

fn needs_verdict(why: &str) -> Refusal {
    Refusal::new(words::SEAT_NEEDS_VERDICT, format!("{why}: a person is admitted on a model by a verdict `better` of the experiment loop for this model and kit against the seat in use; the risky Setting {} lets an admit through without one", keys::SEAT_ADMIT_WITHOUT_VERDICT))
}

fn not_asked(why: impl std::fmt::Display) -> Refusal {
    Refusal::new(words::PROBE_NOT_ASKED, format!("the probe was not asked: {why}"))
}

impl ClaimWrite<'_> {
    /// Puts one record of the seat's kinds. `None`: a record of that origin stands (a record is written once).
    fn seat_record(&self, kind: &KindDecl, text: String, stored: BTreeMap<String, String>, written_from: Vec<RowKey>, origin: Vec<u8>, level: u8) -> Result<Option<(RowKey, Batch)>, Refusal> {
        let cx = self.write_context();
        let source = match cx.writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Observed,
            _ => Source::ToolOutput,
        };
        let new = NewRecord {
            place: self.cx.place,
            text,
            fields: stored,
            source,
            level,
            written_from,
            origin,
            occurred: None,
        };
        match self.memory.put_record(self.view, kind, &cx, new) {
            Ok((id, batch)) => Ok(Some((record_key(id), batch))),
            Err(refusal) if refusal.word.as_str() == "memory.row_exists" => Ok(None),
            Err(refusal) => Err(refusal),
        }
    }

    /// The candidate versions of `person`'s seat that `persona.seat.propose` wrote: by the
    /// person or an Owner-opened act.
    fn versions(&self, person: &Id) -> Vec<Version> {
        let own = |key: &RowKey, version: Id, body: &RecordBody| {
            body.writer.id == *person || self.made_by_owner_access(key, version)
        };
        let read = |(key, _, body): (RowKey, Id, RecordBody)| {
            let (offer, role, choice) = (body.fields.get("offer")?.clone(), body.fields.get("role")?.clone(), dec::<KitChoice>(&body.fields, "choice"));
            let kit = choice.as_ref().map(seat::kit_id);
            Some(Version { key, hash: seat::hash(person, &body.text, kit.as_ref()), model: body.text, offer, role, choice, kit })
        };
        self.records(&kinds::SEAT_VERSION, person)
            .into_iter()
            .filter(|(key, version, body)| own(key, *version, body))
            .filter_map(read)
            .collect()
    }

    /// The models `person` is admitted on as `persona.seat.admit` wrote them (Owner-opened rows),
    /// the oldest first.
    fn seats(&self, person: &Id) -> Vec<SeatSeen> {
        let read = |(key, _, body): (RowKey, Id, RecordBody)| {
            let (kit, since) = (dec::<Id>(&body.fields, "kit"), Moment(body.fields.get("since")?.parse().ok()?));
            Some(SeatSeen { seat: key, hash: seat::hash(person, &body.text, kit.as_ref()), model: body.text, kit, verdict: dec(&body.fields, "verdict"), since })
        };
        let mut seats: Vec<SeatSeen> = self
            .records(&kinds::SEAT, person)
            .into_iter()
            .filter(|(key, version, _)| self.made_by_owner_access(key, *version))
            .filter_map(read)
            .collect();
        seats.sort_by(|a, b| (a.since, &a.seat).cmp(&(b.since, &b.seat)));
        seats
    }

    /// The hash of the version in use: the seat admitted last; with no seat, the hash of "no model".
    fn incumbent(&self, person: &Id) -> SeatHash {
        self.seats(person).last().map_or_else(|| seat::no_model(person), |seat| seat.hash)
    }

    /// The row a campaign names as the person's seat: the person's subject entity at the place of the act.
    fn thing(&self, person: &Id) -> Option<RowKey> {
        let filter = Filter { kinds: vec![kinds::SUBJECT], inside: Some(self.cx.place), ..Filter::default() };
        let of_person = |body: &EntityBody| body.fields.get(SUBJECT_FIELD) == Some(&subject_field(person));
        let rows = self.memory.read_rows(self.view, &TABLE_ENTITY, &filter, 0).into_iter();
        rows.filter(|seen| seen.row.place == self.cx.place && seen.row.read::<EntityBody>().is_some_and(|body| of_person(&body))).map(|seen| seen.key).next()
    }

    /// Whose seat a campaign's thing is: the person its subject entity stands for.
    fn person_of(&self, thing: &RowKey) -> Result<Id, Refusal> {
        let person = Id::from_stored(&thing.key).filter(|_| thing.table == TABLE_ENTITY).and_then(|id| self.claims().subject_of(&EntityId(id)));
        person.ok_or_else(|| Refusal::new(words::NO_SUCH_SEAT_VERSION, "the thing named is no seat of a person shown here"))
    }

    /// `persona.seat.propose`: one candidate version of a person's seat, written once, by the person or an Owner. It
    /// admits nothing: it is the row a fork of a campaign names. It also puts the person's subject row, the thing a
    /// campaign is opened for.
    pub fn seat_propose(&self, kind: &KindDecl, args: SeatProposeArgs) -> Result<Answer, Refusal> {
        self.own_book(&args.person, "a version of a seat")?;
        if ![&args.model, &args.offer, &args.role].into_iter().all(|name| seat::named(name)) {
            return Err(Refusal::new(words::VALUE_REFUSED, format!("a version names a model, an offer and a role, each at most {} bytes", seat::NAME_BYTES)));
        }
        let cx = self.write_context();
        let source = if cx.writer.class == WriterClass::Human { Source::UserStated } else { Source::Observed };
        let origin = [args.person.to_stored().as_slice(), &postcard::to_allocvec(&self.cx.place).expect("plain data encodes")].concat();
        let subject = NewEntity { origin, place: self.cx.place, label: String::new(), fields: [(SUBJECT_FIELD.to_string(), subject_field(&args.person))].into(), level: level::PRIVATE, document: None, source, written_from: Vec::new() };
        let (entity, batch) = self.memory.put_entity(self.view, self.subject_kind, &cx, subject)?;
        let kit = args.kit.as_ref().map(seat::kit_id);
        let hash = seat::hash(&args.person, &args.model, kit.as_ref());
        let stored = fields(&args.person, &[("offer", Some(args.offer.clone())), ("role", Some(args.role.clone())), ("choice", args.kit.as_ref().map(enc))]);
        let proposed = |version: RowKey| SeatProposed { version, hash, thing: RowKey::by_id(TABLE_ENTITY, entity.0), incumbent: self.incumbent(&args.person), kit };
        match self.seat_record(kind, args.model.clone(), stored, Vec::new(), hash.to_vec(), level::PRIVATE)? {
            Some((version, put)) => Ok(done(&proposed(version), batch.and(put))),
            None => {
                let stands = self.versions(&args.person).into_iter().find(|version| version.hash == hash && version.offer == args.offer && version.role == args.role);
                let version = stands.ok_or_else(|| Refusal::new(words::VALUE_REFUSED, "a version of this model and kit stands at another offer or role: a version is written once"))?;
                Ok(done(&proposed(version.key), batch))
            }
        }
    }

    /// `persona.seat.admit`: THE GATE of a model change. An Owner admits a person on a model; the admit is refused
    /// unless the verdict named stands in the experiment loop (`experiment.verdict.get`), is of this person's seat,
    /// is for the hash of this (model, kit), compared it with the seat in use now, and says `better`. The one way
    /// past is the risky Setting `persona.seat.admit_without_verdict` (on by default), which every refusal names.
    pub fn seat_admit(&self, kind: &KindDecl, args: SeatAdmitArgs) -> Result<Answer, Refusal> {
        if !super::direct_owner_access(self.core) {
            return Err(Refusal::new(words::SEAT_IS_THE_OWNERS, "an Owner admits a person on a model"));
        }
        if !seat::named(&args.model) {
            return Err(Refusal::new(words::VALUE_REFUSED, format!("a seat names its model, at most {} bytes", seat::NAME_BYTES)));
        }
        let hash = seat::hash(&args.person, &args.model, args.kit.as_ref());
        // The same admit again is answered as it stands: a seat is written once.
        if let Some(stands) = self.seats(&args.person).into_iter().find(|seat| seat.hash == hash) {
            return Ok(done(&SeatWritten { seat: stands.seat, hash, verdict: stands.verdict }, Batch::default()));
        }
        let word = match &args.verdict {
            Some(named) => {
                let asked = VerdictAsk::OfCandidate(CandidateRef { campaign: named.campaign, hash });
                let shown: Verdicts = match self.core.call_verb(&experiment::VERDICT_GET, &frame(&asked)) {
                    InnerCall::Done(bytes) => postcard::from_bytes(&bytes).map_err(|_| needs_verdict("the experiment loop's answer does not read"))?,
                    InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                    InnerCall::DoneNotAtHand(_) => return Err(needs_verdict("the verdict is not at hand")),
                    InnerCall::Refused(refusal) => return Err(needs_verdict(&format!("the experiment loop shows no such verdict ({})", refusal.word))),
                };
                let verdict = shown.verdicts.iter().find(|verdict| verdict.verdict == named.verdict).ok_or_else(|| needs_verdict("the campaign holds no such verdict for this model and kit"))?;
                let thing = self.thing(&args.person).ok_or_else(|| needs_verdict("this person has no seat a campaign was opened for"))?;
                if let Some(why) = seat::verdict_refuses(verdict, &PACK, &thing, &hash, &self.incumbent(&args.person)) {
                    return Err(needs_verdict(why));
                }
                words::SEAT_ADMITTED
            }
            None if self.cx.settings.get(&keys::SEAT_ADMIT_WITHOUT_VERDICT).and_then(Value::as_bool) == Some(true) => words::SEAT_ADMITTED_WITHOUT_VERDICT,
            None => return Err(needs_verdict("the admit names no verdict")),
        };
        let stored = fields(&args.person, &[("kit", args.kit.as_ref().map(enc)), ("verdict", args.verdict.as_ref().map(enc)), ("since", Some(self.cx.at.0.to_string()))]);
        let (seat, batch) = self.seat_record(kind, args.model.clone(), stored, Vec::new(), hash.to_vec(), level::PRIVATE)?.ok_or_else(|| Refusal::new(words::NO_SUCH_ROW, "a row stands at this seat's key that no admit of an Owner wrote"))?;
        Ok(done(&SeatWritten { seat, hash, verdict: args.verdict }, batch).ending_in(word))
    }

    /// `persona.seat.list`.
    pub fn seat_list(&self, person: Id) -> Result<Answer, Refusal> {
        read(&Seats { seats: self.seats(&person) })
    }

    /// `persona.seat.thing`: what a campaign for this person is opened with.
    pub fn seat_thing(&self, person: Id) -> Result<Answer, Refusal> {
        let thing = self.thing(&person).ok_or_else(|| Refusal::new(words::NO_SUCH_ROW, "this person has no seat here yet: persona.seat.propose puts it"))?;
        read(&SeatThing { thing, incumbent: self.incumbent(&person) })
    }

    /// The probes of `person` as `persona.probe.add` wrote them: Owner-opened rows.
    fn probes(&self, person: &Id) -> Vec<ProbeSeen> {
        let read = |(key, _, body): (RowKey, Id, RecordBody)| Some(ProbeSeen { probe: key, stored: ProbeArgs { person: *person, must: dec(&body.fields, "must")?, must_not: dec(&body.fields, "must_not")?, asks: body.text } });
        self.records(&kinds::PROBE, person)
            .into_iter()
            .filter(|(key, version, _)| self.made_by_owner_access(key, *version))
            .filter_map(read)
            .collect()
    }

    /// `persona.probe.add`: an Owner authors one probe. THE PROBES ARE HELD OUT OF THE CASEBOOK: a probe whose
    /// question is a case of this person, live or waiting, is refused and nothing is written. A probe is of none of
    /// the four kinds a kit reads, so no kit ever holds one.
    pub fn probe_add(&self, kind: &KindDecl, args: ProbeArgs) -> Result<Answer, Refusal> {
        if !super::direct_owner_access(self.core) {
            return Err(Refusal::new(words::PROBE_IS_SEALED, "an Owner authors the probes of a person"));
        }
        if args.asks.trim().is_empty() {
            return Err(Refusal::new(words::VALUE_REFUSED, "a probe asks something"));
        }
        let filter = Filter { kinds: vec![kinds::CASE], inside: Some(self.cx.place), ..Filter::default() };
        let claims = self.claims();
        let cases = self.memory.read_rows(self.view, &TABLE_CLAIM, &filter, 0).into_iter().filter_map(|seen| seen.row.read::<ClaimBody>());
        let mut of_person = cases.filter(|claim| claim.belief == BeliefState::Believed && claims.subject_of(&claim.subject) == Some(args.person));
        if of_person.any(|claim| seat::is_the_case(&args.asks, &claim.value)) {
            return Err(Refusal::new(words::PROBE_IS_A_CASE, "this question is a case of the person's casebook: a probe is held out of it"));
        }
        let stored = fields(&args.person, &[("must", Some(enc(&args.must))), ("must_not", Some(enc(&args.must_not)))]);
        let origin = Id::of(PROBE_ID, &[&args.person.to_stored(), args.asks.as_bytes()]).to_stored().to_vec();
        // RESTRICTED, the most closed band the loop's run still reads; NOT sealed against the core's reads: a member's
        // sight clears it (need PERSON-BOOK-BAND), and a sealed row reaches no run inside the loop (PERSONA-SEALED-RUN-READ).
        match self.seat_record(kind, args.asks.clone(), stored, Vec::new(), origin, level::RESTRICTED)? {
            Some((probe, batch)) => Ok(done(&ProbeWritten { probe }, batch)),
            None => {
                let stands = self.probes(&args.person).into_iter().find(|probe| probe.stored.asks == args.asks);
                Ok(done(&ProbeWritten { probe: stands.ok_or_else(|| Refusal::new(words::NO_SUCH_ROW, "a row stands at this probe's key that no Owner wrote"))?.probe }, Batch::default()))
            }
        }
    }

    /// `persona.probe.list`: an Owner's read.
    pub fn probe_list(&self, person: Id) -> Result<Answer, Refusal> {
        if !super::direct_owner_access(self.core) {
            return Err(Refusal::new(words::PROBE_IS_SEALED, "an Owner reads the probes of a person"));
        }
        read(&Probes { probes: self.probes(&person) })
    }

    /// The marks of `person`'s unadmitted answers that `persona.answer.check` wrote (by the person
    /// or an Owner-opened act), the oldest first.
    fn unadmitted(&self, person: &Id) -> Vec<UnadmittedSeen> {
        let own = |key: &RowKey, version: Id, body: &RecordBody| {
            body.writer.id == *person || self.made_by_owner_access(key, version)
        };
        let read = |(key, _, body): (RowKey, Id, RecordBody)| Some(UnadmittedSeen { mark: key, act: Id::from_stored(&unhex(body.fields.get("act")?)?)?, at: Moment(body.fields.get("at")?.parse().ok()?), model: body.text });
        let mut marks: Vec<UnadmittedSeen> = self
            .records(&kinds::UNADMITTED, person)
            .into_iter()
            .filter(|(key, version, body)| own(key, *version, body))
            .filter_map(read)
            .collect();
        marks.sort_by(|a, b| (a.at, &a.mark).cmp(&(b.at, &b.mark)));
        marks
    }

    /// `persona.answer.check`, THE COMPARATOR: the model a receipt names (`made_with.model`) and the model the far
    /// side said answered (`made_with.answered`) against the models the person is admitted on. Whichever route put
    /// another model under the person, the answer is UNADMITTED: one mark for the act, written once, and the
    /// receipt of this check ends in `persona.unadmitted_answer`. The person goes on: nothing is held or refused
    /// (the Setting `persona.seat.unadmitted_answer`, whose one built value is `tell`). The check is the person's own
    /// or an Owner's: the receipt is the caller's word until the core-side reader of receipts writes the mark (need
    /// PERSONA-N5-RECEIPT-READ), so no agent marks another person's answers.
    pub fn answer_check(&self, kind: &KindDecl, args: AnswerCheckArgs) -> Result<Answer, Refusal> {
        self.own_book(&args.person, "a check of an answer")?;
        if !seat::named(&args.model) || args.answered.as_ref().is_some_and(|answered| !seat::named(answered)) {
            return Err(Refusal::new(words::VALUE_REFUSED, format!("a receipt names a model, at most {} bytes", seat::NAME_BYTES)));
        }
        let seats = self.seats(&args.person);
        let admitted = |model: &String| seats.iter().any(|seat| &seat.model == model);
        let Some(other) = [Some(&args.model), args.answered.as_ref()].into_iter().flatten().find(|model| !admitted(model)) else {
            return Ok(done(&AnswerChecked { admitted: true, mark: None }, Batch::default()));
        };
        let stored = fields(&args.person, &[("act", Some(hex(&args.act.to_stored()))), ("at", Some(self.cx.at.0.to_string()))]);
        let origin = Id::of(UNADMITTED_ID, &[&args.person.to_stored(), &args.act.to_stored()]).to_stored().to_vec();
        match self.seat_record(kind, other.clone(), stored, Vec::new(), origin, level::PRIVATE)? {
            Some((mark, batch)) => Ok(done(&AnswerChecked { admitted: false, mark: Some(mark) }, batch).ending_in(words::UNADMITTED_ANSWER)),
            None => Ok(done(&AnswerChecked { admitted: false, mark: self.unadmitted(&args.person).into_iter().find(|mark| mark.act == args.act).map(|mark| mark.mark) }, Batch::default())),
        }
    }

    /// `persona.unadmitted.list`.
    pub fn unadmitted_list(&self, person: Id) -> Result<Answer, Refusal> {
        read(&Unadmitted { answers: self.unadmitted(&person) })
    }

    /// `persona.seat.make`, the entry of `experiment.target.make`: the candidate is the version row the fork names
    /// as its change. The filler makes no candidate by itself.
    pub fn seat_make(&self, request: MakeRequest) -> Result<Answer, Refusal> {
        let person = self.person_of(&request.thing)?;
        let version = request.change.and_then(|change| self.versions(&person).into_iter().find(|version| version.key == change));
        let version = version.ok_or_else(|| Refusal::new(words::NO_SUCH_SEAT_VERSION, "a candidate of a seat is a version persona.seat.propose wrote for this person: name its row as the change"))?;
        Ok(done(&Made { hash: version.hash, version: version.key }, Batch::default()))
    }

    /// `persona.seat.compare`, the entry of `experiment.target.compare`: two versions are the same model and kit.
    pub fn seat_compare(&self, request: CompareRequest) -> Result<Answer, Refusal> {
        let person = self.person_of(&request.thing)?;
        let version = self.versions(&person).into_iter().find(|version| version.hash == request.version);
        let bytes = version.map_or_else(|| request.version.to_vec(), |version| postcard::to_allocvec(&(version.model, version.kit)).expect("plain data encodes"));
        read(&CompareBytes { bytes })
    }

    /// `persona.seat.run`, the entry of `experiment.target.run`: ONE probe asked of ONE version. The probe is read
    /// under the entry's own view; an offer with a host (or one the model pack does not show) is refused BY THE
    /// OFFER, before a row is read for a kit; the kit is compiled for the probe's question, by the version's choice
    /// of a kit when it names one, with every case that is a probe's situation cut; the version's offer is asked
    /// once, off the record, with the kit and the question; an offer that served another model than the version
    /// names is no run of this version. The answer is kept as a record written from the probe, and what fixed code measures of it
    /// is reported by the names of a goal's axes.
    pub fn seat_run(&self, kind: &KindDecl, request: RunRequest) -> Result<Answer, Refusal> {
        let person = self.person_of(&request.thing)?;
        let version = self.versions(&person).into_iter().find(|version| version.hash == request.version);
        // The incumbent is run too: a seat admitted with no version proposed (under the risky Setting) names no offer.
        let version = version.ok_or_else(|| Refusal::new(words::NO_SUCH_SEAT_VERSION, "the version named is no version of this person's seat: persona.seat.propose writes one for a model and the offer it is asked at, the seat in use too"))?;
        let probe = self
            .memory
            .read_row(self.view, &request.case)
            .filter(|row| row.kind == kinds::PROBE && request.case.table == TABLE_RECORD)
            .and_then(|row| Some((row.version(), row.read::<RecordBody>()?)));
        let probe = probe
            .filter(|(version, body)| {
                body.fields.get(PERSON) == Some(&subject_field(&person))
                    && self.made_by_owner_access(&request.case, *version)
            })
            .map(|(_, body)| body)
            .ok_or_else(|| not_asked("the case is no probe of this person shown to the run"))?;
        let (must, must_not): (Vec<String>, Vec<String>) = (dec(&probe.fields, "must").unwrap_or_default(), dec(&probe.fields, "must_not").unwrap_or_default());

        let bind = Bind::Role(version.role.clone());
        let shown: OffersShown = match self.core.call_verb(&model_forms::OFFERS, &frame(&OffersAsked { bind: bind.clone(), kind: CallKind::Generate })) {
            InnerCall::Done(bytes) => decode(&bytes, "the answer of model.offers")?,
            InnerCall::Refused(refusal) => return Err(not_asked(format!("model.offers was refused ({}: {})", refusal.word, refusal.why))),
            _ => return Err(not_asked("model.offers answered nothing at hand")),
        };
        let leaves_to = match shown.able.iter().find(|offer| offer.offer == version.offer).map(|offer| offer.locality) {
            Some(Locality::OnDevice) => LeavesTo::Home,
            Some(Locality::OwnServer) => LeavesTo::OwnMachines,
            Some(Locality::ThirdParty) => LeavesTo::Hosted,
            // An offer the model pack does not show as able is asked nothing: there is nothing to ask.
            None => return Err(not_asked("the offer is not shown here as able: the model pack shows no such offer, so the probe is asked of nothing")),
        };
        // The Owner is sovereign in his own vault (PAGE point 7): an offer with a host he chose is asked his probe as
        // an offer on his own machines is.
        // A case of the casebook that is the situation of a probe of this person is cut from the kit: a kit never
        // hands a candidate the answer of the question it is asked.
        let held_out: Vec<String> = self.probes(&person).into_iter().map(|probe| probe.stored.asks).chain([probe.text.clone()]).collect();
        let compiled = self.kit_compile_by(KitCompileArgs { person, situation: probe.text.clone(), room_tokens: u32::MAX, reader: version.offer.clone(), leaves_to }, version.choice, &held_out)?;
        let kit: Kit = decode(&compiled.output, "the kit")?;

        let text = |text: &str| vec![Part::Text { text: text.to_string(), signature: None }];
        let mut messages = Vec::new();
        if !kit.text.is_empty() {
            messages.push(Message { role: Role::System, parts: text(&kit.text) });
        }
        messages.push(Message { role: Role::User, parts: text(&probe.text) });
        let call = CallAsked { bind, messages, tools: Vec::new(), params: BTreeMap::new(), schema: None, deadline: None, nobody_waits: true, voice: None };
        let asked = AttemptAsked { offer: version.offer.clone(), kind: CallKind::Generate, call, ends_when_held: true };
        let answered: AttemptAnswered = match self.core.call_verb(&model_forms::ATTEMPT_FREE_UNKEPT, &frame(&asked)) {
            InnerCall::Done(bytes) => decode(&bytes, "the answer of the attempt")?,
            InnerCall::Refused(refusal) => return Err(not_asked(format!("the attempt at the offer was refused ({}: {})", refusal.word, refusal.why))),
            // A yes would run the attempt alone, and its answer is not kept: the run cannot wait on it.
            InnerCall::Held(_) => return Err(not_asked("the attempt was held for a yes: its answer is not kept, so a run waits on none (an Owner's own measure asks none)")),
            InnerCall::DoneNotAtHand(_) => return Err(not_asked("the attempt ran before and its answer is not kept")),
        };
        let (parts, said_by_the_far_side) = match answered.answer {
            SlotAnswer::Served { parts, terminal } => (parts, terminal.model_answered),
            SlotAnswer::Failed(failure) => return Err(not_asked(format!("the offer failed ({:?})", failure.class))),
        };
        if answered.model != version.model || said_by_the_far_side.as_ref().is_some_and(|said| said != &version.model) {
            return Err(not_asked("the offer served another model than the version names: no run of this version"));
        }
        let words: String = parts.iter().filter_map(|part| if let Part::Text { text, .. } = part { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join("\n");

        let stored = fields(&person, &[("version", Some(hex(&version.hash))), ("probe", Some(enc(&request.case))), ("kit", Some(enc(&kit.kit)))]);
        let origin = Id::of(ANSWER_ID, &[&request.campaign.to_stored(), &version.hash, &postcard::to_allocvec(&request.case).expect("plain data encodes")]).to_stored().to_vec();
        let measures = seat::measures(&words, &must, &must_not);
        let digest = seat::output_digest(&words);
        // At the probe's band: an answer to a probe tells what the probe asked.
        let (output, batch) = self.seat_record(kind, words, stored, vec![request.case.clone()], origin, level::RESTRICTED)?.ok_or_else(|| not_asked("an answer of this version to this probe stands in this campaign"))?;
        Ok(done(&Ran { output, digest, measures }, batch))
    }
}
