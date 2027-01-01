//! The BudgetHit hook enqueues work. The tell verb records the passed thresholds.

use crate::declaration::declaration;
use crate::forms::{BudgetHit, TellArgs, TellRow, Told, cap_prefix, told_key};
use crate::ladder::{levels_in_force, step};
use crate::{HOOK_LEVEL, keys, kinds, limits, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Draft, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Phase, Pin, VerbDecl,
    WorkTry,
};

/// One mark per whole percentage from 0 to 100.
pub const MOST_LEVELS: usize = 101;
/// The ceiling on the bytes of a line's key in a mark's key.
pub const MOST_LINE_KEY_BYTES: usize = 256;

#[derive(Clone, Debug)]
pub struct BudgetBody {
    pin: Pin,
    limits_read: VerbDecl,
}

impl Default for BudgetBody {
    fn default() -> Self {
        Self::new()
    }
}

impl BudgetBody {
    pub fn new() -> BudgetBody {
        let d = declaration();
        let pin = d.pin();
        let limits_read = d
            .verbs
            .into_iter()
            .find(|v| v.name == verbs::LIMITS_READ)
            .expect("budget.limits.read is declared");
        BudgetBody { pin, limits_read }
    }

    fn told(view: &dyn View, line: &[u8], period: u64, cap: u64) -> Vec<u8> {
        let prefix = cap_prefix(line, period, cap);
        view.scan(&kinds::TABLE_TOLD, &prefix)
            .into_iter()
            .filter_map(|(key, _)| match key.strip_prefix(prefix.as_slice()) {
                Some([share]) => Some(*share),
                _ => None,
            })
            .collect()
    }

    // Two hits can enqueue the same threshold before either tell runs. Recheck its mark here.
    fn tell(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let unreadable = |why: String| Refusal::new(words::INPUT_UNREADABLE, format!("budget.tell: {why}"));
        let args: TellArgs = postcard::from_bytes(&WorkTry::read(input)?.bytes).map_err(|e| unreadable(e.to_string()))?;
        if args.passed.len() > MOST_LEVELS || args.line.len() > MOST_LINE_KEY_BYTES {
            return Err(unreadable(format!("more than {MOST_LEVELS} levels, or a line's key over {MOST_LINE_KEY_BYTES} bytes")));
        }
        if args.passed.iter().any(|p| p.share > 100) || args.passed.windows(2).any(|w| w[0].share >= w[1].share) {
            return Err(unreadable("the levels passed are shares from 0 to 100, lowest first, none twice".into()));
        }
        let standing = Self::told(view, &args.line, args.period, args.cap);
        let mut batch = Batch::new();
        let mut told = Told::default();
        for passed in args.passed.iter().filter(|p| !standing.contains(&p.share)) {
            // NEED[G84]: a notice to the payer that is no ask has no form; the mark says the payer is owed it.
            let row = TellRow { at: cx.at, agent_told: passed.agent_told, payer_owed: passed.payer_owed };
            let key = told_key(&args.line, args.period, args.cap, passed.share);
            batch = batch.put(Draft::in_form(key, kinds::TOLD, cx.place, &row).map_err(|e| unreadable(format!("a mark does not encode: {e:?}")))?);
            told.marks_written += 1;
        }
        let answer = Answer { output: postcard::to_allocvec(&told).expect("a count encodes"), batch, ..Answer::default() };
        Ok(if told.marks_written == 0 { answer } else { answer.ending_in(args.said.receipt()) })
    }

    fn level(&self, cx: &ActContext, view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        let unreadable = || Refusal::new(words::HOOK_POINT_UNREADABLE, "budget.level reads the moment BudgetHit after a hold or a settle");
        if point.phase != Phase::After {
            return Err(unreadable());
        }
        let hit: BudgetHit = postcard::from_bytes(&point.args).map_err(|_| unreadable())?;
        if hit.line.len() > MOST_LINE_KEY_BYTES {
            return Err(unreadable());
        }
        let levels = levels_in_force(cx.settings.get(&keys::LEVELS));
        let step = step(&levels, hit.held, hit.spent, hit.cap, &Self::told(view, &hit.line, hit.period, hit.cap));
        let mut out = Vec::new();
        // The issuer drains later samples behind outstanding tells for this line.
        if let Some(text) = step.said.text() {
            out.push(HookOutcome::AddNote(text.to_owned()));
        }
        if !step.passed.is_empty() {
            let args = TellArgs { line: hit.line, period: hit.period, cap: hit.cap, passed: step.passed, said: step.said };
            out.push(HookOutcome::Enqueue { verb: verbs::TELL, input: postcard::to_allocvec(&args).expect("a tell encodes") });
        }
        Ok(out)
    }
}

impl CompiledBody for BudgetBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &verbs::LIMITS_CHANGE {
            return limits::change(cx, view, input, core);
        }
        if name == &verbs::LIMITS_READ {
            return limits::read(&self.limits_read, cx, view, input);
        }
        if name != &verbs::TELL {
            return Err(no_such_entry(name));
        }
        self.tell(cx, view, input)
    }

    fn hook(&self, hook: &Name, cx: &ActContext, view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        if hook != &HOOK_LEVEL {
            return Err(no_such_entry(hook));
        }
        self.level(cx, view, point)
    }

    fn budget_progress(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.hook(hook, cx, view, point)
    }
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is not a verb or hook of the budget pack"))
}
