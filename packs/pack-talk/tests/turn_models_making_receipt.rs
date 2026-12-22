//! `talk.read.turn_models` names the model that made each turn: what the Gate recorded when the post was made in a try
//! that asked a model, and none for a person's post.

mod laboratory;

use core_gate::core_body::part_a::scope::History;
use core_pack_api::body::EFFECT_A_MODEL_ANSWERS;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::{pack_holder, powers};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, PortDecl, Undo, VerbDecl, Version,
    WorkDecl, WorkTry,
};
use laboratory::*;
use pack_talk::forms::*;
use pack_talk::verbs;

const PACK: Name = Name::new("model");
const ORDER: Name = Name::new("model.order");
const WRITE: Name = Name::new("model.write");
const ASK_MODEL: Name = Name::new("model.ask_model");
const FORM: Name = Name::new("model.form");
const ROWS: Name = Name::new("model.rows");

/// A pack whose work asks a model and posts what it said, both in one try.
fn writer() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_offered = vec![PortDecl::new(Name::new("model.slot"), FORM, FORM)];
    d.effects = vec![EffectDecl {
        name: ROWS,
        guarded: false,
    }];
    let write =
        |name, class, effect| VerbDecl::write(name, FORM, FORM, class, Undo::Unstated, &[effect]);
    d.verbs = vec![
        write(ORDER, REVERSIBLE_WORK, ROWS),
        VerbDecl {
            callers: Callers::CoreOnly,
            ..write(WRITE, STANDING_GRANT_WORK, ROWS)
        },
        write(ASK_MODEL, REVERSIBLE_WORK, EFFECT_A_MODEL_ANSWERS),
    ];
    d.work = vec![WorkDecl::new(WRITE)];
    let asked = [
        powers::WORK,
        powers::READ,
        WRITE,
        ASK_MODEL,
        verbs::TURN_POST,
    ];
    d.grant_asked.powers = asked.into_iter().collect();
    d
}

struct Writer;

impl CompiledBody for Writer {
    fn pin(&self) -> Pin {
        writer().pin()
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let answer = Answer::default();
        if *name == WRITE {
            let (model, post): (ActInput, ActInput) = decode(&WorkTry::read(input)?.bytes);
            for (verb, input) in [(ASK_MODEL, model), (verbs::TURN_POST, post)] {
                let told = core.call_verb(&verb, &input.encode());
                assert!(matches!(told, InnerCall::Done(_)), "{verb}: {told:?}");
            }
            return Ok(answer);
        }
        let args = decode::<ActInput>(input).args;
        if *name == ORDER {
            return Ok(answer.enqueuing(WRITE, &cx.act.to_stored(), args));
        }
        let (asked, answered): (String, Option<String>) = decode(&args);
        Ok(answer.served_by(&asked, answered.as_deref()))
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The model that answered stands for the one that was asked, on the trunk and in a thread alike.
#[test]
fn trunk_and_indexed_thread_use_each_posts_making_receipt() {
    let more = Build::default().with_pack(writer(), Writer);
    let mut lab = Lab::with(pack_talk::declaration(), more);
    lab.join_with(pack_holder(&PACK).id, History::Full);
    let room = lab.room.id;
    let mut thread = None;
    for _ in 0..2 {
        let args = ReadTurnModelsArgs {
            room,
            thread,
            after: None,
        };
        let mut head = thread;
        for made in [Some(("cedar", None)), Some(("pine", Some("birch"))), None] {
            let to = TurnPlacing {
                thread,
                head,
                ..placing(room, None)
            };
            let post = turn(to, "words");
            let frame = |place, args| ActInput {
                place,
                args,
                ..ActInput::default()
            };
            match made {
                Some(names) => {
                    let post = frame(Some(lab.room.place), raw(&post));
                    done(
                        lab.call(None, ORDER, &(frame(None, raw(&names)), post)),
                        &ORDER,
                    );
                    lab.vault.ticks(3);
                }
                None => drop(lab.post_with(None, verbs::TURN_POST, &post)),
            }
            let told: TurnModels = lab.done(None, verbs::READ_TURN_MODELS, &args);
            head = told.turns.last().map(|turn| turn.turn);
        }
        let told: TurnModels = lab.done(None, verbs::READ_TURN_MODELS, &args);
        let models: Vec<_> = told.turns.iter().map(|t| t.model.as_deref()).collect();
        assert_eq!(models, [Some("cedar"), Some("birch"), None]);
        thread = head;
    }
}
