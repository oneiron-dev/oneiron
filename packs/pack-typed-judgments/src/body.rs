//! The compiled body of the judge pack. A read answers an empty batch; the job's verb answers counts.

use crate::declaration::{DEFAULT_RUNGS, FIT_PAIRS_ENOUGH, declaration};
use crate::forms::{FitAsked, FitRow, FitsRun, FitsShown, LabelledAnswer, RungSeated, RungsSeated};
use crate::model_forms::{self, Bind, CallKind, OffersAsked, OffersShown};
use crate::values::Rung;
use crate::{fit, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeSet;

/// The purpose of a fit row's key: the place it is kept at and its fit key, never a label's or an answer's id.
const FIT_ROW_KEY: Purpose = Purpose::new("judge.fit.row");

// NAMES[standing-questions]: the table of its label rows, as its brief names the kind.
/// The table the fit reads its labelled answers from.
pub const TABLE_LABEL: Name = Name::new("standq.label");

/// The most label rows one run of the fit reads: a ceiling that keeps the process alive, not a policy (rule 5 of the
/// core page). A run over it is refused with [`words::LABELS_OVER_CEILING`] and fits nothing.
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
            .map(|rung| match rung {
                Rung::Rule => RungSeated { rung, role: None, seated: true },
                Rung::Head => RungSeated { rung, role: None, seated: heads },
                _ => {
                    let role = rung.name().to_string();
                    let asked = OffersAsked { bind: Bind::Role(role.clone()), kind: CallKind::Score };
                    let frame = ActInput { args: encode(&asked), ..ActInput::default() };
                    let seated = match core.call_verb(&model_forms::names::OFFERS, &encode(&frame)) {
                        InnerCall::Done(bytes) => postcard::from_bytes::<OffersShown>(&bytes).is_ok_and(|s| !s.able.is_empty()),
                        _ => false,
                    };
                    RungSeated { rung, role: Some(role), seated }
                }
            })
            .collect();
        read_only(encode(&RungsSeated { rungs }))
    }

    /// The fit rows at the call's place, in key order.
    fn fits_here(&self, cx: &ActContext, view: &dyn View) -> Result<Vec<(RowKey, FitRow)>, Refusal> {
        let mut rows = Vec::new();
        for (key, row) in view.scan(&kinds::TABLE_FIT, &[]) {
            if row.kind != kinds::FIT || !row.place.is_inside(&cx.place) {
                continue;
            }
            let fit: FitRow = row
                .read_in_form()
                .map_err(|e| Refusal::new(words::ROW_UNREADABLE, format!("a row of {} does not read as its form: {e}", kinds::FIT)))?;
            rows.push((RowKey::new(kinds::TABLE_FIT, key), fit));
        }
        rows.sort_by(|a, b| a.1.key.cmp(&b.1.key));
        Ok(rows)
    }

    /// `judge.fit.read`: the fits of one question (one version, or all) at the call's place.
    fn fit_read(&self, cx: &ActContext, view: &dyn View, asked: FitAsked) -> Result<Answer, Refusal> {
        let fits = self
            .fits_here(cx, view)?
            .into_iter()
            .map(|(_, f)| f)
            .filter(|f| f.key.question == asked.question && asked.version.is_none_or(|v| v == f.key.version))
            .collect();
        Ok(read_only(encode(&FitsShown { fits })))
    }

    /// `judge.fit.run`: fit every question with enough labelled answers at the call's place, write each group's row,
    /// and delete the rows of a group that is no longer fitted (its rows were erased, or too few stand). A call by
    /// hand is cut to the call's place, as the job's own act is at the vault's.
    fn fit_run(&self, cx: &ActContext, view: &dyn View) -> Result<Answer, Refusal> {
        let rows = view.scan(&TABLE_LABEL, &[]);
        if rows.len() > LABELS_READ_CEILING {
            return Err(Refusal::new(words::LABELS_OVER_CEILING, format!("{} label rows; one run reads at most {LABELS_READ_CEILING}", rows.len())));
        }
        let labelled: Vec<LabelledAnswer> = rows
            .into_iter()
            .filter(|(_, row)| row.place.is_inside(&cx.place))
            .filter_map(|(_, row)| row.read::<LabelledAnswer>())
            .collect();
        let made = fit::fit_all(&labelled, FIT_PAIRS_ENOUGH, cx.at);
        let mut batch = Batch::new();
        let mut kept = BTreeSet::new();
        for row in &made {
            let key = fit_row_key(&cx.place, &row.key);
            kept.insert(key.clone());
            let draft = Draft::in_form(key, kinds::FIT, cx.place, row)
                .map_err(|e| Refusal::new(words::ROW_UNREADABLE, format!("a fit row does not encode: {e}")))?;
            batch = batch.put(draft);
        }
        let mut removed = 0u32;
        for (key, _) in self.fits_here(cx, view)? {
            if !kept.contains(&key) {
                batch = batch.delete(key);
                removed += 1;
            }
        }
        let run = FitsRun { written: u32::try_from(made.len()).unwrap_or(u32::MAX), removed };
        Ok(Answer { output: encode(&run), batch, ..Answer::default() })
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
            self.fit_run(cx, view)
        } else {
            Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the judge pack has no entry {name}")))
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the judge pack declares no hook {hook}")))
    }
}
