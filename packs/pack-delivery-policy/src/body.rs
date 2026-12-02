//! The body: the read verb `delivery.judge` and the hook before a send.

use crate::forms::{JudgeArgs, JudgeEnd, Judged, WaitBand, window_closed};
use crate::ladder::{self, Decision, Send};
use crate::{HOOK_BEFORE_SEND, PACK, VERB_JUDGE, declaration, keys, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin};

/// The compiled body of the delivery pack. It keeps no state.
pub struct DeliveryBody;

impl CompiledBody for DeliveryBody {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name != &VERB_JUDGE {
            return Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{PACK} has no entry {name}")));
        }
        let decl = declaration();
        let verb = decl.verbs.iter().find(|v| v.name == VERB_JUDGE).expect("declared");
        let frame = core_pack_api::read_input(verb, &cx.place, input)?;
        let args: JudgeArgs = postcard::from_bytes(&frame.args)
            .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the arguments do not read as delivery.form.judge_args"))?;
        let judged = judge(cx, &args)?;
        Ok(Answer { output: postcard::to_allocvec(&judged).expect("a form encodes"), ..Answer::default() })
    }

    /// The hook before a send. It holds nothing and notes nothing: a window says when its OWNER may be interrupted,
    /// and the keys this hook is handed are those of the person the act is for, the sender, never the receiver's
    /// (G182; the hold itself is the Gate's ask with a delay, G181). Of the old door's frozen ambient set (old
    /// `outbound/window_door.rs`, `"email" => verb == "send"`) an email send is ambient: `mail.message.send` is never
    /// held and never noted as held. It never grants.
    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        if hook != &HOOK_BEFORE_SEND {
            return Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{PACK} has no hook {hook}")));
        }
        // NAMES[channels]: whether a `channels.send` interrupts is its platform's `describe`, not given yet: judged by
        // nothing here.
        Ok(vec![HookOutcome::Continue])
    }
}

/// The parts of a send every judgement takes from the act: its moment and `delivery.window.closed`.
fn send_of(cx: &ActContext) -> Send {
    let wait_only = matches!(cx.settings.get(&keys::WINDOW_CLOSED), Some(Value::Name(n)) if n.as_str() == window_closed::WAIT);
    // No source of a person's active states is handed (see NOTES.md, DELIV-N4).
    Send { now_s: cx.at.0 / 1000, wait_only, ..Send::default() }
}

/// `delivery.judge`: the ladder over the caller's own windows. About another person their window is not readable
/// here (G182): refused, never answered from the caller's own rows.
fn judge(cx: &ActContext, args: &JudgeArgs) -> Result<Judged, Refusal> {
    let own = cx.for_whom.kind == HolderKind::Person && cx.for_whom.id == args.receiver;
    if !own {
        return Err(Refusal::new(
            words::WINDOW_NOT_READABLE,
            format!("the window of another person is not readable by this pack yet (need G182); {} is answered for oneself", VERB_JUDGE),
        ));
    }
    let send = Send {
        platform: Some(ladder::normalize_platform(args.platform.as_str())),
        interrupts: args.interrupts,
        quiet_form: args.quiet_form,
        picked_by_sender: args.picked_by_sender,
        ..send_of(cx)
    };
    let (windows, unread) = ladder::members_of(cx.settings.get(&keys::WINDOW));
    let resolution = ladder::resolve(&send, &windows);
    let key = resolution.matched.then_some(keys::WINDOW);
    let (end, until) = match resolution.effective {
        Decision::Now => (JudgeEnd::Now, None),
        Decision::Quiet { .. } => (JudgeEnd::Degraded, None),
        Decision::Held { until_s, .. } => (JudgeEnd::HeldUntil, until_s.map(|s| Moment(s * 1000))),
    };
    Ok(Judged::Own { end, key, until, unread })
}

/// The band of a wait of `seconds` (`None`: no known end): the asker about another person learns no time.
pub fn band_of(seconds: Option<u64>) -> WaitBand {
    match seconds {
        None => WaitBand::NoKnownEnd,
        Some(s) if s <= 3_600 => WaitBand::WithinAnHour,
        Some(s) if s <= 6 * 3_600 => WaitBand::WithinSixHours,
        Some(s) if s <= 86_400 => WaitBand::WithinADay,
        Some(_) => WaitBand::Longer,
    }
}
