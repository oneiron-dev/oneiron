//! The compiled body: the hook at `BudgetHit` compares and enqueues; `budget.tell` writes the marks in one batch;
//! `budget.left` reads the caller's own line. A body does not write: it answers a batch.

use crate::declaration::declaration;
use crate::forms::{BudgetHit, LeftArgs, TellArgs, TellRow, Told, period_prefix, told_key};
use crate::ladder::{Mark, read_levels, step};
use crate::{HOOK_LEVEL, PACK, keys, kinds, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Draft, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Phase, Pin, read_input};
use serde::de::DeserializeOwned;

#[derive(Clone, Debug)]
pub struct BudgetBody {
    declaration: Declaration,
    pin: Pin,
}

impl Default for BudgetBody {
    fn default() -> Self {
        Self::new()
    }
}

impl BudgetBody {
    pub fn new() -> BudgetBody {
        let declaration = declaration();
        let pin = declaration.pin();
        BudgetBody { declaration, pin }
    }

    fn args_of<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|e| Refusal::new(words::INPUT_UNREADABLE, format!("{verb}: {e}")))
    }

    /// The marks that stand for one line in one period, as this act's view gives them.
    fn marks(view: &dyn View, line: &[u8], period: u64) -> Vec<(u8, TellRow)> {
        let prefix = period_prefix(line, period);
        view.scan(&kinds::TABLE_TOLD, &prefix)
            .into_iter()
            .filter_map(|(key, row)| {
                let [share] = key.strip_prefix(prefix.as_slice())? else { return None };
                Some((*share, row.read_in_form::<TellRow>().ok()?))
            })
            .collect()
    }

    /// `budget.tell`: only the pack's own act (its hook's enqueue). In one batch: a mark for each level newly passed
    /// that has none yet, the marks measured again at this cap, the marks above the present share removed. A repeat
    /// (two moments before the first telling committed) finds the marks and writes nothing again.
    fn tell(&self, cx: &ActContext, view: &dyn View, args: TellArgs) -> Result<Answer, Refusal> {
        if !cx.is_own_act_of(&PACK) {
            return Err(Refusal::new(words::TELL_IS_THE_HOOKS, "budget.tell is enqueued by the hook budget.level; a level is told by the line's own moment"));
        }
        let standing = Self::marks(view, &args.line, args.period);
        let mut batch = Batch::new();
        let mut told = Told::default();
        for share in &args.passed {
            if standing.iter().any(|(s, _)| s == share) {
                continue;
            }
            let row = TellRow { at: cx.at, cap: args.cap, agent_told: true, payer_told: args.payer_told };
            batch = batch.put(self.draft(cx, &args, *share, &row)?);
            told.marks_written += 1;
        }
        for (share, row) in standing.iter().filter(|(s, _)| args.remeasured.contains(s)) {
            batch = batch.put(self.draft(cx, &args, *share, &TellRow { cap: args.cap, ..row.clone() })?);
        }
        for share in args.removed.iter().filter(|s| standing.iter().any(|(m, _)| m == *s)) {
            batch = batch.delete(told_key(&args.line, args.period, *share));
            told.marks_removed += 1;
        }
        // NEED[G84]: a notice to the payer that is no ask has no form; the mark records that the payer is owed it.
        let output = postcard::to_allocvec(&told).expect("counts encode");
        Ok(Answer { output, batch, ..Answer::default() })
    }

    fn draft(&self, cx: &ActContext, args: &TellArgs, share: u8, row: &TellRow) -> Result<Draft, Refusal> {
        Draft::in_form(told_key(&args.line, args.period, share), kinds::TOLD, cx.place.clone(), row)
            .map_err(|e| Refusal::new(words::INPUT_UNREADABLE, format!("a mark does not encode: {e:?}")))
    }

    /// The hook after `BudgetHit`: compare held plus spent with the levels in force and the marks; for a level newly
    /// passed, its words as a note and the enqueue of `budget.tell`; a mark above the present share at a new cap is
    /// removed by the same verb.
    fn level(&self, cx: &ActContext, view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        let unreadable = || Refusal::new(words::HOOK_POINT_UNREADABLE, "budget.level reads the moment BudgetHit after a hold or a settle");
        if point.phase != Phase::After {
            return Err(unreadable());
        }
        let hit: BudgetHit = postcard::from_bytes(&point.args).map_err(|_| unreadable())?;
        let value = cx.settings.get(&keys::LEVELS).ok_or_else(|| Refusal::new(words::LEVELS_UNREADABLE, "budget.levels has no value in force"))?;
        let levels = read_levels(value).map_err(|why| Refusal::new(words::LEVELS_UNREADABLE, format!("budget.levels: {why}")))?;
        let marks: Vec<Mark> = Self::marks(view, &hit.line, hit.period).into_iter().map(|(share, row)| Mark { share, cap: row.cap }).collect();
        let step = step(&levels, hit.held, hit.spent, hit.cap, &marks);
        let mut out = Vec::new();
        if let Some(text) = step.words {
            out.push(HookOutcome::AddNote(text.to_owned()));
        }
        if !step.is_empty() {
            let args = TellArgs { line: hit.line, period: hit.period, cap: hit.cap, passed: step.passed, payer_told: step.payer_told, removed: step.removed, remeasured: step.remeasured };
            // The enqueued input is the core's whole frame, as every call of the body is handed (`read_input`).
            let args = postcard::to_allocvec(&args).expect("a tell encodes");
            out.push(HookOutcome::Enqueue { verb: verbs::TELL, input: ActInput { args, ..ActInput::default() }.encode() });
        }
        Ok(out)
    }
}

impl CompiledBody for BudgetBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &verbs::TELL {
            self.tell(cx, view, self.args_of(name, cx, input)?)
        } else if name == &verbs::LEFT {
            let LeftArgs {} = self.args_of(name, cx, input)?;
            // NEED[G151]: no read of the line the caller's own work is paid on; nothing stands in for it.
            Err(Refusal::new(words::LINE_NOT_READ, "the core gives no read of the line this act is paid on (need G151)"))
        } else {
            Err(no_such_entry(name))
        }
    }

    fn hook(&self, hook: &Name, cx: &ActContext, view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        if hook != &HOOK_LEVEL {
            return Err(no_such_entry(hook));
        }
        self.level(cx, view, point)
    }
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is not a verb or hook of the budget pack"))
}
