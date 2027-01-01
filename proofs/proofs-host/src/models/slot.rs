//! Keep the model slot declaration and the answer-retention promise on the wire in sync.
use super::encode;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::{ActInput, Answer, BodyForm, Declaration, EffectDecl, Undo, VerbDecl, Version};
use forms_model_call::{CallKind, Failure, FailureClass, Finish, Part, SlotAnswer, Terminal};
use forms_model_slot::{ModelHere, SlotDescribed, SlotRequest};

pub(super) struct Slot {
    pub pack: Name,
    pub describe: Name,
    pub serve: Name,
    pub answers: Name,
    pub kind: CallKind,
    pub answer_not_kept: bool,
}

impl Slot {
    pub fn declaration(self) -> Declaration {
        const SLOT: Name = Name::new("model.slot");
        let mut d = Declaration::new(self.pack, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.grant_asked.powers = [self.describe.clone(), self.serve.clone()].into();
        d.effects = vec![EffectDecl {
            name: self.answers.clone(),
            guarded: false,
        }];
        let describe = VerbDecl::read(
            self.describe,
            Name::new("model.form.nothing"),
            Name::new("model.form.slot_described"),
        )
        .filling(SLOT, Name::new("model.slot.describe"));
        let mut serve = VerbDecl::write(
            self.serve,
            Name::new("model.form.slot_request"),
            Name::new("model.form.slot_answer"),
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[self.answers],
        )
        .filling(SLOT, Name::new("model.slot.serve"));
        serve.answer_not_kept = self.answer_not_kept;
        d.verbs = vec![describe, serve];
        d.ports_filled = vec![SLOT];
        d
    }

    pub fn answer(
        &self,
        verb: &Name,
        input: &[u8],
        models: impl FnOnce() -> Vec<String>,
        serve: impl FnOnce(SlotRequest) -> Option<Vec<Part>>,
    ) -> Answer {
        let output = if verb == &self.describe {
            let here = |model| ModelHere {
                model,
                ready: true,
                kinds: vec![self.kind],
            };
            encode(&SlotDescribed {
                models: models().into_iter().map(here).collect(),
                serve_keeps_no_answer: self.answer_not_kept,
            })
        } else {
            let frame: ActInput = crate::decode(input);
            let answer = match serve(crate::decode(&frame.args)) {
                Some(parts) => SlotAnswer::Served {
                    parts,
                    terminal: Terminal {
                        finish: Finish::Stop,
                        usage: None,
                        model_answered: None,
                        partial: None,
                    },
                },
                None => SlotAnswer::Failed(Failure::of(FailureClass::InvalidRequest)),
            };
            encode(&answer)
        };
        Answer {
            output,
            ..Answer::default()
        }
    }
}
