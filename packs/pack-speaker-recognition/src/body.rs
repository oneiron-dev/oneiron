//! The compiled body of the speaker pack. Each entry reads its frame, reads the rows its act's view gives, and
//! answers output bytes and a batch. It judges no permission; it cuts every row it reads to the call's place.

use crate::declaration::{MATCH_KNOWN_MAX, MATCH_KNOWN_MIN, declaration};
use crate::forms::{
    EmbeddingSpace, EndArgs, Ended, EnrollArgs, Enrolled, Entered, EnteredArgs, EntrySeen, Expired, ForgetArgs, ForgetOtherArgs, Forgotten, MatchArgs, Matched, Purpose,
    ReleasesOwed, RosterPut, RosterPutArgs, SegmentHeard, SegmentTold,
};
use crate::matching::{self, Candidate, Carried, VectorError};
use crate::print::{self, PrintRow, Release};
use crate::roster::{self, RosterRow};
use crate::{PACK, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use std::collections::BTreeSet;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The compiled body. It holds its own declaration, so the defaults of its keys come from the one source.
#[derive(Clone, Debug)]
pub struct SpeakerBody {
    declaration: Declaration,
    pin: Pin,
}

impl Default for SpeakerBody {
    fn default() -> Self {
        SpeakerBody::new()
    }
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a form of the pack encodes: plain data")
}

fn bad_vectors(e: VectorError) -> Refusal {
    Refusal::new(words::BAD_VECTORS, format!("{e:?}"))
}

/// A row of the pack's own table the act's view gives inside the call's place; any other reads as not there.
fn shown(view: &dyn View, cx: &ActContext, key: &RowKey, kind: &Name) -> Option<Row> {
    view.get(key).filter(|r| &r.kind == kind && r.place.is_inside(&cx.place))
}

fn expect_as_read(row: Option<&Row>) -> Expected {
    row.map_or(Expected::Absent, |r| Expected::Version(r.version()))
}

impl SpeakerBody {
    pub fn new() -> SpeakerBody {
        let declaration = declaration();
        let pin = declaration.pin();
        SpeakerBody { declaration, pin }
    }

    fn args<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| Refusal::new(words::NO_SUCH_ENTRY, verb.as_str()))?;
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|e| Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {verb}: {e}")))
    }

    /// A whole-number Setting in force; `None` for a key at its absent value. A key not handed in reads as its
    /// default; a value that is no number reads as the key's strictest.
    fn int(&self, cx: &ActContext, key: &Name) -> Option<i64> {
        let decl = self.declaration.keys.iter().find(|k| &k.name == key).expect("a key the body reads is declared");
        match cx.settings.get(key).unwrap_or(&decl.default) {
            core_pack_api::decls::setting::Value::Absent => None,
            v => v.as_int().or_else(|| decl.strictest.as_int()),
        }
    }

    /// The row at `key` this act may replace: none, or one of `kind` inside the call's place. A row of that key
    /// at another place is not this act's to replace (the chief's rule 4).
    fn replaceable(&self, view: &dyn View, cx: &ActContext, key: &RowKey, kind: &Name) -> Result<Option<Row>, Refusal> {
        match view.get(key) {
            Some(row) if &row.kind == kind && row.place.is_inside(&cx.place) => Ok(Some(row)),
            Some(_) => Err(Refusal::new(words::ROW_ELSEWHERE, "this row sits at another place; act there")),
            None => Ok(None),
        }
    }

    /// The known threshold, read inside today's bounds (0.55 to 0.75); outside them the match is refused.
    fn known(&self, cx: &ActContext) -> Result<f32, Refusal> {
        let known = self.int(cx, &keys::MATCH_KNOWN).unwrap_or(crate::declaration::MATCH_KNOWN_DEFAULT);
        if !(MATCH_KNOWN_MIN..=MATCH_KNOWN_MAX).contains(&known) {
            return Err(Refusal::new(words::SETTING_OUT_OF_RANGE, format!("{} is {known}; it is read inside {MATCH_KNOWN_MIN} to {MATCH_KNOWN_MAX}", keys::MATCH_KNOWN)));
        }
        Ok(matching::thousandths(known))
    }

    /// The link threshold of unknown voices, inside (0, 1000].
    fn link(&self, cx: &ActContext) -> Result<f32, Refusal> {
        let link = self.int(cx, &keys::CLUSTER_LINK).unwrap_or(crate::declaration::CLUSTER_LINK_DEFAULT);
        if !(1..=1000).contains(&link) {
            return Err(Refusal::new(words::SETTING_OUT_OF_RANGE, format!("{} is {link}; it is read inside 1 to 1000", keys::CLUSTER_LINK)));
        }
        Ok(matching::thousandths(link))
    }

    /// The subject `speaker.forget` names: the caller when it names none, and nobody else (another subject's print
    /// is `speaker.forget.other`, until G82 gives one verb).
    fn own_subject(&self, cx: &ActContext, named: Option<Id>) -> Result<Id, Refusal> {
        if cx.actor.kind != HolderKind::Person {
            return Err(Refusal::new(words::SUBJECT_NOT_CALLER, "a print is forgotten by a person"));
        }
        match named {
            Some(s) if s != cx.actor.id => Err(Refusal::new(words::SUBJECT_NOT_CALLER, format!("{} deletes the caller's own print; another subject's is {}", verbs::FORGET, verbs::FORGET_OTHER))),
            _ => Ok(cx.actor.id),
        }
    }

    /// The subject an enrolment names: the caller when it names none. CHOICE[SPKR-G1]: while the Gate is not told
    /// whose data an act is about (G116), another person's standing yes cannot be judged, so with
    /// `speaker.enroll.needs_yes` on a person enrols their own voice only; the Owner may switch the key off.
    fn enrol_subject(&self, cx: &ActContext, named: Option<Id>) -> Result<Id, Refusal> {
        if cx.actor.kind != HolderKind::Person {
            return Err(Refusal::new(words::SUBJECT_NOT_CALLER, "a print is enrolled by a person"));
        }
        let needs_yes = cx.settings.get(&keys::ENROLL_NEEDS_YES).and_then(|v| v.as_bool()).unwrap_or(true);
        match named {
            Some(s) if s != cx.actor.id && needs_yes => Err(Refusal::new(
                words::NO_YES,
                format!("no standing yes of the subject is shown (need G116); {} lets the enrolment through", keys::ENROLL_NEEDS_YES),
            )),
            Some(s) => Ok(s),
            None => Ok(cx.actor.id),
        }
    }

    /// The place's rule row for a third party's voice: `None` with no row; a value that is no yes or no reads as
    /// the strictest, a rule that asks.
    fn release_rule(&self, cx: &ActContext) -> Option<bool> {
        match cx.settings.get(&keys::ENROLL_RELEASE_ASKED) {
            None | Some(core_pack_api::decls::setting::Value::Absent) => None,
            Some(v) => Some(v.as_bool().unwrap_or(true)),
        }
    }

    /// Every print that reads, of those the act's view gives inside the call's place.
    fn prints_inside(&self, cx: &ActContext, view: &dyn View) -> impl Iterator<Item = PrintRow> {
        let inside = view.scan(&kinds::PRINT, &[]).into_iter().filter(|(_, r)| r.kind == kinds::PRINT && r.place.is_inside(&cx.place));
        inside.filter_map(|(_, r)| r.read_in_form::<PrintRow>().ok()).collect::<Vec<_>>().into_iter()
    }

    /// `speaker.release.owed`: the subjects whose print inside the call's place owes a written release; none where
    /// the place's rule row says that none is asked.
    fn releases_owed(&self, cx: &ActContext, view: &dyn View) -> Result<Answer, Refusal> {
        let asked_none = self.release_rule(cx) == Some(false);
        let subjects = self.prints_inside(cx, view).filter(|p| p.release_owed && !asked_none).map(|p| p.subject).take(MAX_ENTRIES_ANSWERED).collect();
        Ok(Answer { output: encode(&ReleasesOwed { subjects }), ..Answer::default() })
    }

    /// `speaker.enroll`: the print made from the samples, replacing the subject's print whole.
    fn enroll(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let args: EnrollArgs = self.args(&verbs::ENROLL, cx, input)?;
        let subject = self.enrol_subject(cx, args.subject)?;
        // CHOICE[SPKR-6]: a third party's voice waits for the written release the rule row of the place asks; with
        // no rule row it is stored and owes one. The release shown is the caller's statement of a document.
        let enrolment = print::enrolment_id(&subject, &args);
        let shown = args.written_release.as_ref().is_some_and(|r| print::release_holds(r, &subject, &enrolment));
        let release = print::release(self.release_rule(cx), shown, args.contact.is_some() || subject != cx.actor.id);
        if release == Release::Waits {
            return Err(Refusal::new(
                words::RELEASE_OWED,
                format!("a third party's voice waits for a written release that names the subject and the enrolment; {} is the place's rule", keys::ENROLL_RELEASE_ASKED),
            ));
        }
        let key = print::print_key(&subject);
        let previous_row = self.replaceable(view, cx, &key, &kinds::PRINT)?;
        let previous = previous_row.as_ref().and_then(|r| r.read_in_form::<PrintRow>().ok());
        let min_languages = self.int(cx, &keys::CALIBRATION_MIN_LANGUAGES).unwrap_or(crate::declaration::CALIBRATION_MIN_LANGUAGES_DEFAULT);
        let mut made = print::enrol(&args, subject, cx.at, cx.act, min_languages, previous.as_ref()).map_err(bad_vectors)?;
        made.release_owed = release == Release::StoredAndOwed;
        let draft = Draft::in_form(key.clone(), kinds::PRINT, cx.place, &made).map_err(|e| Refusal::new(words::BAD_VECTORS, format!("{e:?}")))?;
        let batch = Batch::new().expect(key.clone(), expect_as_read(previous_row.as_ref())).put(draft);
        let out = Enrolled { subject, generation: made.generation, calibration: made.calibration, samples: u32::try_from(made.samples.len()).unwrap_or(u32::MAX) };
        Ok(Answer { output: encode(&out), batch, ..Answer::default() })
    }

    /// The candidates of a telling: every print the act's view gives inside the call's place, in this space, for
    /// this purpose, inside its keeping time; sorted by subject so a tie names the lower id.
    fn candidates(&self, cx: &ActContext, view: &dyn View, purpose: Purpose, space: &EmbeddingSpace, invitees: &[Id]) -> Result<(Id, Vec<Candidate>), Refusal> {
        print::space_holds(space).map_err(bad_vectors)?;
        if invitees.len() > matching::MAX_INVITEES {
            return Err(Refusal::new(words::BAD_VECTORS, "more invitees than one match takes (1,024)"));
        }
        let space_id = print::space_id(space);
        let keep = self.int(cx, &keys::PRINT_KEEP_AFTER_END);
        let mut candidates: Vec<Candidate> = self.prints_inside(cx, view).filter_map(|p| print::candidate(&p, &space_id, purpose, keep, cx.at)).collect();
        candidates.sort_by_key(|c| c.subject);
        Ok((space_id, candidates))
    }

    /// The one telling `speaker.match` and `speaker.roster.put` share: the segments admitted and every one told.
    fn tell(&self, cx: &ActContext, space: &EmbeddingSpace, space_id: &Id, heard: &[SegmentHeard], candidates: &[Candidate], invitees: &[Id], carried: &Carried) -> Result<Vec<SegmentTold>, Refusal> {
        let (known, link) = (self.known(cx)?, self.link(cx)?);
        let segments = matching::admit_segments(heard, space.dimension as usize).map_err(bad_vectors)?;
        matching::tell(space_id, &segments, candidates, known, link, invitees, carried).map_err(bad_vectors)
    }

    /// `speaker.match`: every segment told; no score in the answer.
    fn match_voices(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let args: MatchArgs = self.args(&verbs::MATCH, cx, input)?;
        let (space_id, candidates) = self.candidates(cx, view, args.purpose, &args.space, &args.invitees)?;
        let told = self.tell(cx, &args.space, &space_id, &args.segments, &candidates, &args.invitees, &Carried::default())?;
        Ok(Answer { output: encode(&Matched { segments: told }), ..Answer::default() })
    }

    /// `speaker.roster.put`: the segments told here, in the act that keeps the roster (old `vault.rs` computed the
    /// evidence and wrote the roster in one act); an earlier segment stays only while its print is a candidate now,
    /// and what the carried segments settle is handed to the telling.
    fn roster_put(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let args: RosterPutArgs = self.args(&verbs::ROSTER_PUT, cx, input)?;
        let key = roster::roster_key(&args.session);
        let prior_row = self.replaceable(view, cx, &key, &kinds::ROSTER)?;
        let prior = prior_row.as_ref().and_then(|r| r.read_in_form::<RosterRow>().ok());
        let (space, candidates) = self.candidates(cx, view, args.purpose, &args.space, &args.invitees)?;
        let standing: BTreeSet<(Id, Id)> = candidates.iter().map(|c| (c.subject, c.generation)).collect();
        let bad = |why: &'static str| Refusal::new(words::BAD_ROSTER, why);
        let carried = roster::carried(&args, &space, prior.as_ref(), |subject, generation| standing.contains(&(*subject, *generation))).map_err(bad)?;
        let told = self.tell(cx, &args.space, &space, &args.segments, &candidates, &args.invitees, &roster::settled(&carried, &candidates))?;
        let (row, departed) = roster::put(&args, told, space, prior.as_ref(), &carried).map_err(bad)?;
        let speakers: BTreeSet<&str> = row.segments.iter().map(|s| s.speaker_key.as_str()).collect();
        let mut out = RosterPut { session: args.session, revision: row.revision, speakers: u32::try_from(speakers.len()).unwrap_or(u32::MAX), departed };
        // Nothing to keep and no roster standing (old fix 1522: "departs no one, nothing is written"), or the
        // roster that stands is this one: no write.
        if prior_row.is_none() && row.segments.is_empty() && row.entries.is_empty() {
            out.revision = 0;
            return Ok(Answer { output: encode(&out), ..Answer::default() });
        }
        if prior.as_ref() == Some(&row) {
            return Ok(Answer { output: encode(&out), ..Answer::default() });
        }
        let draft = Draft::in_form(key.clone(), kinds::ROSTER, cx.place, &row).map_err(|e| Refusal::new(words::BAD_ROSTER, format!("{e:?}")))?;
        let batch = Batch::new().expect(key.clone(), expect_as_read(prior_row.as_ref())).put(draft);
        Ok(Answer { output: encode(&out), batch, ..Answer::default() })
    }

    /// `speaker.roster.entered`: the first entries into a container, read from the rosters the act's view gives
    /// inside the call's place (the old index of entries by container is not kept: the rows answer).
    fn entered(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let args: EnteredArgs = self.args(&verbs::ROSTER_ENTERED, cx, input)?;
        let rows: Vec<Row> = match args.session {
            Some(session) => shown(view, cx, &roster::roster_key(&session), &kinds::ROSTER).into_iter().collect(),
            None => view.scan(&kinds::ROSTER, &[]).into_iter().map(|(_, r)| r).filter(|r| r.kind == kinds::ROSTER && r.place.is_inside(&cx.place)).collect(),
        };
        let entries: Vec<EntrySeen> = rows
            .iter()
            .filter_map(|r| r.read_in_form::<RosterRow>().ok())
            .flat_map(|roster| {
                let session = roster.session;
                roster.entries.into_iter().map(move |k| (k.entry.container, EntrySeen { session, speaker_key: k.entry.speaker_key, turn: k.entry.turn, revision: k.revision }))
            })
            .filter(|(container, e)| *container == args.container && args.speaker_key.as_ref().is_none_or(|key| *key == e.speaker_key))
            .map(|(_, e)| e)
            .take(MAX_ENTRIES_ANSWERED)
            .collect();
        Ok(Answer { output: encode(&Entered { entries }), ..Answer::default() })
    }

    /// The one deletion `speaker.forget` and `speaker.forget.other` share: whatever row of the print kind sits at
    /// the subject's key inside the act's place goes, also one that does not read in the stored form.
    pub(crate) fn delete_print(&self, cx: &ActContext, view: &dyn View, subject: Id) -> Result<Answer, Refusal> {
        let key = print::print_key(&subject);
        let Some(row) = self.replaceable(view, cx, &key, &kinds::PRINT)? else {
            return Ok(Answer { output: encode(&Forgotten { subject, deleted: false }), ..Answer::default() });
        };
        let batch = Batch::new().expect(key.clone(), Expected::Version(row.version())).delete(key);
        Ok(Answer { output: encode(&Forgotten { subject, deleted: true }), batch, ..Answer::default() })
    }

    /// `speaker.forget`: the caller's own print and its samples, deleted by the subject's own act.
    fn forget(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let args: ForgetArgs = self.args(&verbs::FORGET, cx, input)?;
        let subject = self.own_subject(cx, args.subject)?;
        self.delete_print(cx, view, subject)
    }

    /// `speaker.forget.other`: the named subject's print, deleted. Who may call it is the Gate's judgement.
    fn forget_other(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let args: ForgetOtherArgs = self.args(&verbs::FORGET_OTHER, cx, input)?;
        self.delete_print(cx, view, args.subject)
    }

    /// `speaker.relationship.end`: the end of the relationship the standing print is kept for, set or cleared
    /// (old `vault.rs`, `end_voice_relationship`: the print must be linked to that relationship).
    /// CHOICE[SPKR-end-at]: the end is the moment of this act, never a date of the caller's; an end that stands is
    /// not moved by a second call.
    fn end_relationship(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let args: EndArgs = self.args(&verbs::RELATIONSHIP_END, cx, input)?;
        let subject = args.subject.unwrap_or(cx.actor.id);
        let key = print::print_key(&subject);
        let row = self.replaceable(view, cx, &key, &kinds::PRINT)?;
        let Some((row, mut print)) = row.and_then(|r| r.read_in_form::<PrintRow>().ok().map(|p| (r, p))) else {
            return Err(Refusal::new(words::NO_PRINT, "no print that reads stands for the subject inside this place"));
        };
        if print.relationship != Some(args.relationship) {
            return Err(Refusal::new(words::NOT_THAT_RELATIONSHIP, "the print is not kept for the relationship named"));
        }
        print.relationship_ends = if args.ended { print.relationship_ends.or(Some(cx.at)) } else { None };
        let draft = Draft::in_form(key.clone(), kinds::PRINT, row.place, &print).map_err(|e| Refusal::new(words::BAD_VECTORS, format!("{e:?}")))?;
        let batch = Batch::new().expect(key, Expected::Version(row.version())).put(draft);
        Ok(Answer { output: encode(&Ended { subject, relationship_ends: print.relationship_ends }), batch, ..Answer::default() })
    }

    /// `speaker.expire`: every print whose keeping time ran out, deleted. The job's own firing is judged for the
    /// whole vault and expires the prints of every place; a call by hand is cut to the place it was judged at. A row
    /// that does not read, or that a read at its key does not give, is counted, not passed over.
    pub(crate) fn expire(&self, cx: &ActContext, view: &dyn View) -> Result<Answer, Refusal> {
        let keep = self.int(cx, &keys::PRINT_KEEP_AFTER_END);
        let every_place = cx.is_own_act_of(&PACK);
        let mut batch = Batch::new();
        let mut out = Expired { deleted: 0, unreadable: 0 };
        for (key, row) in view.scan(&kinds::PRINT, &[]) {
            if row.kind != kinds::PRINT || !(every_place || row.place.is_inside(&cx.place)) {
                continue;
            }
            match row.read_in_form::<PrintRow>() {
                Err(_) => out.unreadable += 1,
                Ok(p) if print::expired(&p, keep, cx.at) => {
                    // Read at its own key before the delete: the Gate takes a job's delete only of a row its view gave.
                    let key = RowKey::new(kinds::PRINT, key);
                    match view.get(&key) {
                        Some(read) => {
                            batch = batch.expect(key.clone(), Expected::Version(read.version())).delete(key);
                            out.deleted += 1;
                        }
                        None => out.unreadable += 1,
                    }
                }
                Ok(_) => {}
            }
        }
        Ok(Answer { output: encode(&out), batch, ..Answer::default() })
    }
}

/// The most entries one read answers.
const MAX_ENTRIES_ANSWERED: usize = 1_024;

impl CompiledBody for SpeakerBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        match name {
            n if *n == verbs::ENROLL => self.enroll(cx, view, input),
            n if *n == verbs::MATCH => self.match_voices(cx, view, input),
            n if *n == verbs::ROSTER_PUT => self.roster_put(cx, view, input),
            n if *n == verbs::ROSTER_ENTERED => self.entered(cx, view, input),
            n if *n == verbs::FORGET => self.forget(cx, view, input),
            n if *n == verbs::FORGET_OTHER => self.forget_other(cx, view, input),
            n if *n == verbs::RELATIONSHIP_END => self.end_relationship(cx, view, input),
            n if *n == verbs::EXPIRE => self.expire(cx, view),
            n if *n == verbs::RELEASE_OWED => self.releases_owed(cx, view),
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, name.as_str())),
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, hook.as_str()))
    }
}
