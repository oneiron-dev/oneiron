//! The compiled body of the judge pack. A read answers an empty batch; the job's verb answers counts.

use crate::declaration::{DEFAULT_RUNGS, declaration};
use crate::forms::{
    FitAsked, FitRow, FitsRun, FitsShown, LabelledAnswer, LabelsAsked, LabelsShown, PlacedLabel, RungSeated,
    RungsSeated,
};
use crate::model_forms::{self, Bind, CallKind, OffersAsked};
use crate::values::Rung;
use crate::{PACK, fit, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};

/// The purpose of a fit row's key: the place it is kept at and its fit key, never a label's or an answer's id.
const FIT_ROW_KEY: Purpose = Purpose::new("judge.fit.row");

/// The most labelled answers one run of the fit takes in: a ceiling that keeps the process alive, not a policy (rule 5
/// of the core page). A run over it is refused with [`words::LABELS_OVER_CEILING`] and fits nothing.
pub const LABELS_READ_CEILING: usize = 1 << 20;

/// The key of the fit row of `key` at `place`.
pub fn fit_row_key(place: &Place, key: &crate::forms::FitKey) -> RowKey {
    let place = postcard::to_allocvec(place).expect("a place encodes");
    let key = postcard::to_allocvec(key).expect("a fit key encodes");
    RowKey::by_id(kinds::TABLE_FIT, Id::of(FIT_ROW_KEY, &[&place, &key]))
}

/// The compiled body. It holds its own declaration, so the defaults of its keys are read from the one source.
#[derive(Clone, Debug)]
pub struct JudgeBody {
    declaration: Declaration,
    pin: Pin,
}

impl Default for JudgeBody {
    fn default() -> Self {
        Self::new()
    }
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("the pack's forms encode")
}

fn read_only(output: Vec<u8>) -> Answer {
    Answer { output, batch: Batch::new(), ..Answer::default() }
}

impl JudgeBody {
    pub fn new() -> JudgeBody {
        let declaration = declaration();
        let pin = declaration.pin();
        JudgeBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }

    fn args<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).expect("a declared verb");
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args)
            .map_err(|e| Refusal::new(words::INPUT_UNREADABLE, format!("the input of {verb} does not read as its form: {e}")))
    }

    /// The value in force of a key, or its default.
    fn value(&self, cx: &ActContext, key: &Name) -> Value {
        cx.settings
            .get(key)
            .cloned()
            .or_else(|| self.declaration.keys.iter().find(|k| &k.name == key).map(|k| k.default.clone()))
            .expect("a declared key")
    }

    /// The rungs of `judge.rungs` in order; a word that names no rung is left out.
    pub fn rungs_listed(&self, cx: &ActContext) -> Vec<Rung> {
        let listed = self.value(cx, &keys::RUNGS);
        let words: Vec<&str> = match &listed {
            Value::List(list) => list.iter().filter_map(|v| v.as_text()).collect(),
            _ => DEFAULT_RUNGS.to_vec(),
        };
        words.into_iter().filter_map(Rung::from_name).collect()
    }

    /// `judge.rungs`: each rung of the list, the role it binds under, and whether `model.offers` answers an able
    /// offer for that role here. The rule rung is this pack's own and always seated; the head is seated when a
    /// question has a head bound in `judge.head`.
    fn rungs(&self, cx: &ActContext, core: &dyn CoreCalls) -> Answer {
        let heads = matches!(self.value(cx, &keys::HEAD), Value::Map(m) if !m.is_empty());
        let rungs = self
            .rungs_listed(cx)
            .into_iter()
            .map(|rung| {
                let kind = match rung {
                    Rung::Rule => return RungSeated { rung, role: None, seated: true },
                    Rung::Head => return RungSeated { rung, role: None, seated: heads },
                    Rung::Large => CallKind::Generate,
                    Rung::DecisionWire | Rung::Precision | Rung::LabelRead => CallKind::Score,
                };
                let role = rung.name().to_string();
                let asked = OffersAsked { bind: Bind::Role(role.clone()), kind };
                let frame = ActInput { args: encode(&asked), ..ActInput::default() };
                let seated = match core.call_verb(&model_forms::names::OFFERS, &encode(&frame)) {
                    InnerCall::Done(bytes) => model_forms::able_offers(&bytes).is_some_and(|able| !able.is_empty()),
                    _ => false,
                };
                RungSeated { rung, role: Some(role), seated }
            })
            .collect();
        read_only(encode(&RungsSeated { rungs }))
    }

    /// The fit rows the view gives at a place `reached` names, each with its key and its place, in key order.
    fn fit_rows(&self, view: &dyn View, reached: impl Fn(&Place) -> bool) -> Result<Vec<(RowKey, Place, FitRow)>, Refusal> {
        let mut rows = Vec::new();
        for (key, row) in view.scan(&kinds::TABLE_FIT, &[]) {
            if row.kind != kinds::FIT || !reached(&row.place) {
                continue;
            }
            let fit: FitRow = row
                .read_in_form()
                .map_err(|e| Refusal::new(words::ROW_UNREADABLE, format!("a row of {} does not read as its form: {e}", kinds::FIT)))?;
            rows.push((RowKey::new(kinds::TABLE_FIT, key), row.place, fit));
        }
        rows.sort_by(|a, b| a.2.key.cmp(&b.2.key));
        Ok(rows)
    }

    /// `judge.fit.read`: the fits of one question (one version, or all) AT the call's place, the place the Gate judged
    /// this read at. A fit sits at the place of the labels it was fitted on, so a fit of labels at another place (a
    /// narrower one too) reads as one that is not there: read it by a call at that place.
    pub(crate) fn fit_read(&self, cx: &ActContext, view: &dyn View, asked: FitAsked) -> Result<Answer, Refusal> {
        let fits = self
            .fit_rows(view, |place| *place == cx.place)?
            .into_iter()
            .map(|(_, _, f)| f)
            .filter(|f| f.key.question == asked.question && asked.version.is_none_or(|v| v == f.key.version))
            .collect();
        Ok(read_only(encode(&FitsShown { fits })))
    }

    /// Apply the answer's fit under the call's `judge.fit.use`. Making and reading fits do not depend on the switch.
    pub fn chance_in_use(&self, cx: &ActContext, fit: Option<&FitRow>, raw_permille: u16) -> u16 {
        let fit_use = self.value(cx, &keys::FIT_USE) == Value::Bool(true);
        fit::chance_in_use(fit_use, fit, raw_permille)
    }

    /// The fit of `labels`, the answer of the read of the labelled answers: each labelled answer with the place its
    /// label row sits at, `None` for a row that did not read as its form. A read NOT SERVED fits and deletes nothing,
    /// and the run's receipt ends in `judge.labels_not_served`.
    /// A fit is fitted from the labelled answers of ONE place and its row sits at that place. The pack's own job,
    /// judged for the whole vault, fits every place handed in and writes each fit at the place of its labels; a run by
    /// hand touches only the rows of the place it runs at. The row of a group that is no longer fitted (its labels were
    /// erased, or too few stand) is deleted at every place the run reaches, also when the read answered no label at
    /// all (an erase of every label takes every fit), except: a place where a row did not read keeps its fits, and a
    /// read that did not answer deletes nothing. A row that does not read is counted in the answer, never left out in
    /// silence.
    pub(crate) fn fit_from(&self, cx: &ActContext, view: &dyn View, labels: LabelsRead) -> Result<Answer, Refusal> {
        let LabelsRead::Served(labels) = labels else {
            return Ok(Answer { output: encode(&FitsRun::default()), ends_in: Some(words::LABELS_NOT_SERVED), ..Answer::default() });
        };
        if labels.len() > LABELS_READ_CEILING {
            return Err(Refusal::new(words::LABELS_OVER_CEILING, format!("{} labelled answers; one run takes in at most {LABELS_READ_CEILING}", labels.len())));
        }
        let own_job = cx.is_own_act_of(&PACK);
        let reached = |place: &Place| own_job || *place == cx.place;
        let mut by_place: BTreeMap<Place, Vec<LabelledAnswer>> = BTreeMap::new();
        let mut unread_at: BTreeSet<Place> = BTreeSet::new();
        let mut unreadable = 0u32;
        for PlacedLabel { place, label } in labels {
            if !reached(&place) {
                continue;
            }
            match label {
                Some(pair) => by_place.entry(place).or_default().push(pair),
                None => {
                    unreadable = unreadable.saturating_add(1);
                    unread_at.insert(place);
                }
            }
        }
        let mut batch = Batch::new();
        let mut kept = BTreeSet::new();
        for (place, labelled) in &by_place {
            if unread_at.contains(place) {
                continue;
            }
            // No bar above the structural floor: a thin fit says how thin it is (`fit_pairs`, `check_pairs`).
            for row in fit::fit_all(labelled, fit::MIN_FIT_PAIRS, cx.at) {
                let key = fit_row_key(place, &row.key);
                let draft = Draft::in_form(key.clone(), kinds::FIT, *place, &row)
                    .map_err(|e| Refusal::new(words::ROW_UNREADABLE, format!("a fit row does not encode: {e}")))?;
                batch = batch.put(draft);
                kept.insert(key);
            }
        }
        let mut removed = 0u32;
        for (key, place, _) in self.fit_rows(view, reached)? {
            if !kept.contains(&key) && !unread_at.contains(&place) {
                batch = batch.delete(key);
                removed += 1;
            }
        }
        let run = FitsRun { written: u32::try_from(kept.len()).unwrap_or(u32::MAX), removed, unreadable };
        Ok(Answer { output: encode(&run), batch, ..Answer::default() })
    }
}

/// What the read of the labelled answers gave a run of the fit. Only an answer the read verb SERVED is fitted on and
/// deletes fits; an empty answer that was served deletes the fits it no longer holds.
pub(crate) enum LabelsRead {
    /// Each labelled answer with the place its label row sits at, `None` for a row that did not read as its form.
    Served(Vec<PlacedLabel>),
    /// A page of the read refused, held, done with its answer not at hand, not read as its form, or a cursor that does
    /// not move on: nothing is fitted or deleted, and the receipt says so.
    NotServed,
}

impl LabelsRead {
    /// `judge.fit.run` reads standing-questions' labels through `standq.labels`, never its table.
    /// Each page is a nested call under the caller's audience.
    pub(crate) fn of(core: &dyn CoreCalls) -> LabelsRead {
        LabelsRead::paged(|after| {
            let frame = ActInput { args: encode(&LabelsAsked { after, ..LabelsAsked::default() }), ..ActInput::default() };
            core.call_verb(&verbs::STANDQ_LABELS, &encode(&frame))
        })
    }

    /// The pages `call` answers for each cursor, from the first. A page over [`LABELS_READ_CEILING`] ends the read
    /// (`fit_from` refuses it); a cursor that does not move on ends it NOT SERVED, or the read could never end.
    pub(crate) fn paged(mut call: impl FnMut(Option<Vec<u8>>) -> InnerCall) -> LabelsRead {
        let mut labels = Vec::new();
        let mut after: Option<Vec<u8>> = None;
        loop {
            let InnerCall::Done(bytes) = call(after.clone()) else {
                return LabelsRead::NotServed;
            };
            let Ok((page, [])) = postcard::take_from_bytes::<LabelsShown>(&bytes) else {
                return LabelsRead::NotServed;
            };
            labels.extend(page.labels);
            match page.next {
                None => return LabelsRead::Served(labels),
                Some(_) if labels.len() > LABELS_READ_CEILING => return LabelsRead::Served(labels),
                Some(next) if after.as_ref().is_none_or(|before| next > *before) => after = Some(next),
                Some(_) => return LabelsRead::NotServed,
            }
        }
    }
}

impl CompiledBody for JudgeBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &verbs::RUNGS {
            Ok(self.rungs(cx, core))
        } else if name == &verbs::FIT_READ {
            let asked = self.args(name, cx, input)?;
            self.fit_read(cx, view, asked)
        } else if name == &verbs::FIT_RUN {
            self.fit_from(cx, view, LabelsRead::of(core))
        } else {
            Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the judge pack has no entry {name}")))
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the judge pack declares no hook {hook}")))
    }
}
