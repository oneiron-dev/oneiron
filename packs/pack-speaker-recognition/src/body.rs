//! The compiled body of the speaker pack. Each entry reads its frame, reads the rows its act's view gives, and
//! answers output bytes and a batch. It judges no permission; it cuts every row it reads to the call's place.

use crate::declaration::{MATCH_KNOWN_MAX, MATCH_KNOWN_MIN, declaration};
use crate::forms::{EnrollArgs, Enrolled, Entered, EnteredArgs, EntrySeen, ForgetArgs, Forgotten, MatchArgs, Matched, RosterPut, RosterPutArgs};
use crate::matching::{self, VectorError};
use crate::print::{self, PrintRow};
use crate::roster::{self, PutRefused, RosterRow};
use crate::{keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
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

    /// The subject a forget names: the caller when it names none. While no verb is free for its subject and an
    /// Owner's for another (G82), a person forgets their own print only.
    fn own_subject(&self, cx: &ActContext, named: Option<Id>) -> Result<Id, Refusal> {
        if cx.actor.kind != HolderKind::Person {
            return Err(Refusal::new(words::SUBJECT_NOT_CALLER, "a print is forgotten by a person"));
        }
        match named {
            Some(s) if s != cx.actor.id => Err(Refusal::new(words::SUBJECT_NOT_CALLER, "another person's print is forgotten by an Owner (need G82)")),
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

    fn print_of(&self, view: &dyn View, cx: &ActContext, subject: &Id) -> Option<(Row, PrintRow)> {
        let row = shown(view, cx, &print::print_key(subject), &kinds::PRINT)?;
        let print = row.read_in_form::<PrintRow>().ok()?;
        (print.subject == *subject).then_some((row, print))
    }

    /// `speaker.enroll`: the print made from the samples, replacing the subject's print whole.
    fn enroll(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let args: EnrollArgs = self.args(&verbs::ENROLL, cx, input)?;
        let subject = self.enrol_subject(cx, args.subject)?;
        // CHOICE[SPKR-6]: a third party's voice waits for the written release its place's law asks.
        if print::release_owed(&args.jurisdiction, args.written_release.as_ref(), args.contact.is_some() || subject != cx.actor.id) {
            return Err(Refusal::new(words::RELEASE_OWED, "the law the host resolved asks a written release for a third party's voice; none is shown"));
        }
        let key = print::print_key(&subject);
        let previous_row = self.replaceable(view, cx, &key, &kinds::PRINT)?;
        let previous = previous_row.as_ref().and_then(|r| r.read_in_form::<PrintRow>().ok());
        let min_languages = self.int(cx, &keys::CALIBRATION_MIN_LANGUAGES).unwrap_or(crate::declaration::CALIBRATION_MIN_LANGUAGES_DEFAULT);
        let made = print::enrol(&args, subject, cx.at, min_languages, previous.as_ref()).map_err(bad_vectors)?;
        let draft = Draft::in_form(key.clone(), kinds::PRINT, cx.place, &made).map_err(|e| Refusal::new(words::BAD_VECTORS, format!("{e:?}")))?;
        let batch = Batch::new().expect(key.clone(), expect_as_read(previous_row.as_ref())).put(draft);
        let out = Enrolled { subject, generation: made.generation, calibration: made.calibration, samples: u32::try_from(made.samples.len()).unwrap_or(u32::MAX) };
        Ok(Answer { output: encode(&out), batch, ..Answer::default() })
    }

    /// The candidates of a match: every print the act's view gives inside the call's place, in this space, for
    /// this purpose, inside its keeping time; sorted by subject so a tie names the lower id.
    fn candidates(&self, cx: &ActContext, view: &dyn View, space: &Id, purpose: crate::forms::Purpose) -> Vec<matching::Candidate> {
        let keep = self.int(cx, &keys::PRINT_KEEP_AFTER_END);
        let mut found: Vec<matching::Candidate> = view
            .scan(&kinds::TABLE_PRINT, &[])
            .into_iter()
            .filter(|(_, r)| r.kind == kinds::PRINT && r.place.is_inside(&cx.place))
            .filter_map(|(_, r)| r.read_in_form::<PrintRow>().ok())
            .filter_map(|p| print::candidate(&p, space, purpose, keep, cx.at))
            .collect();
        found.sort_by_key(|c| c.subject);
        found
    }

    /// `speaker.match`: every segment told; no score in the answer.
    fn match_voices(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let args: MatchArgs = self.args(&verbs::MATCH, cx, input)?;
        print::space_holds(&args.space).map_err(bad_vectors)?;
        if args.invitees.len() > matching::MAX_INVITEES {
            return Err(Refusal::new(words::BAD_VECTORS, "more invitees than one match takes"));
        }
        let (known, link) = (self.known(cx)?, self.link(cx)?);
        let space = print::space_id(&args.space);
        let segments = matching::admit_segments(&args.segments, args.space.dimension as usize).map_err(bad_vectors)?;
        let candidates = self.candidates(cx, view, &space, args.purpose);
        let told = matching::tell(&space, &segments, &candidates, known, link, &args.invitees).map_err(bad_vectors)?;
        Ok(Answer { output: encode(&Matched { segments: told }), ..Answer::default() })
    }

    /// `speaker.roster.put`: the session's roster, every print it names checked again now.
    fn roster_put(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let args: RosterPutArgs = self.args(&verbs::ROSTER_PUT, cx, input)?;
        print::space_holds(&args.space).map_err(bad_vectors)?;
        let space = print::space_id(&args.space);
        let key = roster::roster_key(&args.session);
        let prior_row = self.replaceable(view, cx, &key, &kinds::ROSTER)?;
        let prior = prior_row.as_ref().and_then(|r| r.read_in_form::<RosterRow>().ok());
        let keep = self.int(cx, &keys::PRINT_KEEP_AFTER_END);
        let current = |subject: &Id, generation: u64| {
            self.print_of(view, cx, subject)
                .is_some_and(|(_, p)| p.generation == generation && print::candidate(&p, &space, args.purpose, keep, cx.at).is_some())
        };
        let row = roster::put(&args, space, prior.as_ref(), current).map_err(|e| match e {
            PutRefused::Bad(why) => Refusal::new(words::BAD_ROSTER, why),
            PutRefused::PrintChanged => Refusal::new(words::PRINT_CHANGED, "a segment is told by a print that is not the subject's print now; not kept"),
        })?;
        let draft = Draft::in_form(key.clone(), kinds::ROSTER, cx.place, &row).map_err(|e| Refusal::new(words::BAD_ROSTER, format!("{e:?}")))?;
        let batch = Batch::new().expect(key.clone(), expect_as_read(prior_row.as_ref())).put(draft);
        let out = RosterPut { session: args.session, revision: row.revision, speakers: count_speakers(&row) };
        Ok(Answer { output: encode(&out), batch, ..Answer::default() })
    }

    /// `speaker.roster.entered`: the first entries into a container, read from the rosters the act's view gives
    /// inside the call's place (the old index of entries by container is not kept: the rows answer).
    fn entered(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let args: EnteredArgs = self.args(&verbs::ROSTER_ENTERED, cx, input)?;
        let rows: Vec<Row> = match args.session {
            Some(session) => shown(view, cx, &roster::roster_key(&session), &kinds::ROSTER).into_iter().collect(),
            None => view.scan(&kinds::TABLE_ROSTER, &[]).into_iter().map(|(_, r)| r).filter(|r| r.kind == kinds::ROSTER && r.place.is_inside(&cx.place)).collect(),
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

    /// `speaker.forget`: the print and its samples deleted by the subject's own act.
    fn forget(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let args: ForgetArgs = self.args(&verbs::FORGET, cx, input)?;
        let subject = self.own_subject(cx, args.subject)?;
        let Some((row, _)) = self.print_of(view, cx, &subject) else {
            return Ok(Answer { output: encode(&Forgotten { subject, deleted: false }), ..Answer::default() });
        };
        let key = print::print_key(&subject);
        let batch = Batch::new().expect(key.clone(), Expected::Version(row.version())).delete(key);
        Ok(Answer { output: encode(&Forgotten { subject, deleted: true }), batch, ..Answer::default() })
    }

    /// `speaker.expire`: every print whose keeping time ran out, deleted by the same one routine as a forget. Its
    /// own firing and a call by hand alike delete only inside the place the act was judged at.
    fn expire(&self, cx: &ActContext, view: &dyn View) -> Result<Answer, Refusal> {
        let keep = self.int(cx, &keys::PRINT_KEEP_AFTER_END);
        let mut batch = Batch::new();
        let mut deleted: u64 = 0;
        for (key, row) in view.scan(&kinds::TABLE_PRINT, &[]) {
            if row.kind != kinds::PRINT || !row.place.is_inside(&cx.place) {
                continue;
            }
            let Ok(p) = row.read_in_form::<PrintRow>() else { continue };
            if print::expired(&p, keep, cx.at) {
                let key = RowKey::new(kinds::TABLE_PRINT, key);
                batch = batch.expect(key.clone(), Expected::Version(row.version())).delete(key);
                deleted += 1;
            }
        }
        Ok(Answer { output: encode(&deleted), batch, ..Answer::default() })
    }
}

/// The most entries one read answers.
const MAX_ENTRIES_ANSWERED: usize = 1_024;

fn count_speakers(row: &RosterRow) -> u32 {
    let keys: std::collections::BTreeSet<&str> = row.segments.iter().map(|s| s.speaker_key.as_str()).collect();
    u32::try_from(keys.len()).unwrap_or(u32::MAX)
}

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
            n if *n == verbs::EXPIRE => self.expire(cx, view),
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, name.as_str())),
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, hook.as_str()))
    }
}
