//! The linux-scope filler. Gate owns the send; the host owns the unit.

mod body;
pub mod forms;

use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::secret::{RequestClass, RequestShape};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    BodyForm, Callers, Declaration, EffectDecl, FileDecl, FormWalker, PortDecl, PortOperation,
    Reach, Undo, VerbDecl, Version,
};
use forms::names::*;

#[derive(Clone, Debug)]
pub struct LinuxScopeBody {
    declaration: Declaration,
}

pub fn body() -> LinuxScopeBody {
    LinuxScopeBody {
        declaration: declaration(),
    }
}

pub const PACK: Name = Name::new("linux-scope");
pub const VERSION: Version = Version::new(0, 1, 0);
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");
pub const HOST: &str = "linux-scope.host";

const PORT: Name = Name::new(HOST);
const SCOPE: Name = Name::new("gpu.scope");
const JOURNAL: Name = Name::new("linux-scope.journal");
const OUTCOME: Name = Name::new("linux-scope.outcome");
const RECEIPT: &str = "/scope/receipt";
/// What the journal calls a pending force stop. It leaves by the same operation as a graceful one; the name keeps
/// the two apart, so that a pending graceful stop does not swallow a force.
const FORCED_STOP: Name = Name::new("linux-scope.host.stop_force");
const BAD_INPUT: Name = Name::new("linux-scope.input_unreadable");
const BAD_ANSWER: Name = Name::new("linux-scope.answer_unreadable");
const UNANSWERED: Name = Name::new("linux-scope.host_unanswered");
const BAD_ROW: Name = Name::new("linux-scope.journal_unreadable");

pub fn forms<W: FormWalker>(w: &mut W) {
    forms::walk(w);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Describe,
    Launch,
    LookUp,
    Stop,
    Signal,
    Output,
    Forget,
}

impl Op {
    const ALL: [Self; 7] = [
        Self::Describe,
        Self::Launch,
        Self::LookUp,
        Self::Stop,
        Self::Signal,
        Self::Output,
        Self::Forget,
    ];

    fn suffix(self) -> &'static str {
        match self {
            Self::Describe => "describe",
            Self::Launch => "launch",
            Self::LookUp => "look_up",
            Self::Stop => "stop",
            Self::Signal => "signal",
            Self::Output => "output",
            Self::Forget => "forget",
        }
    }

    fn under(self, parent: Name) -> Name {
        Name::parse(&format!("{parent}.{}", self.suffix())).expect("a declared operation name")
    }

    fn path(self) -> String {
        format!("/scope/{}", self.suffix())
    }

    fn class(self) -> RequestClass {
        match self {
            Self::Describe | Self::LookUp | Self::Output => RequestClass::Read,
            Self::Launch | Self::Stop | Self::Signal => RequestClass::Write,
            Self::Forget => RequestClass::Destructive,
        }
    }

    fn entry(self) -> VerbDecl {
        let name = self.under(PACK);
        let verb = match self {
            Self::Describe => VerbDecl::read(name, NOTHING, SCOPE_FACTS),
            Self::LookUp => VerbDecl::write(
                name,
                SCOPE_KEY,
                SCOPE_STATE,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[JOURNAL],
            ),
            Self::Output => VerbDecl::read(name, SCOPE_OUTPUT_ASK, SCOPE_OUTPUT_BYTES),
            Self::Launch => mutation(name, SCOPE_LAUNCH),
            Self::Signal => mutation(name, SCOPE_SIGNAL),
            Self::Stop | Self::Forget => mutation(name, SCOPE_KEY),
        };
        verb.filling(SCOPE, self.under(SCOPE))
            .calling(PORT, self.under(PORT))
    }
}

fn mutation(name: Name, input: Name) -> VerbDecl {
    let mut verb = VerbDecl::write(
        name,
        input,
        SCOPE_STATE,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[JOURNAL],
    );
    verb.on_outcome = Some(OUTCOME);
    verb
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d.kinds.push(KindDecl::new(JOURNAL, JOURNAL, Shape::Table));
    // The journal table's own writes are unguarded; only the host mutations below are guarded.
    d.effects.push(EffectDecl {
        name: JOURNAL,
        guarded: false,
    });
    d.ports_filled.push(SCOPE);
    let mut host = PortDecl::new(PORT, REQUEST_FRAME, FAR_ANSWER);
    for op in Op::ALL {
        let mut entry = op.entry();
        let operation = op.under(PORT);
        let effect = op.class() != RequestClass::Read;
        if effect {
            // Guard the host action, not the journal write shared with the outcome entry.
            d.effects.push(EffectDecl {
                name: operation.clone(),
                guarded: true,
            });
            entry.effects.push(operation.clone());
            // An inconclusive receipt is not a reason to offer another send.
            d.never_sent_again.push((PORT, operation.clone()));
        }
        d.verbs.push(entry);
        let reach = if effect {
            Reach::EffectOutside
        } else {
            Reach::ReadOutside
        };
        host.operations.push(PortOperation {
            look_up: effect,
            ..PortOperation::new(operation, reach, REQUEST_FRAME, FAR_ANSWER)
        });
        d.requests.shapes.push(RequestShape {
            host: HOST.into(),
            method: "POST".into(),
            path: op.path(),
            class: op.class(),
        });
    }
    d.ports_offered.push(host);
    d.requests.shapes.push(RequestShape {
        host: HOST.into(),
        method: "GET".into(),
        path: RECEIPT.into(),
        class: RequestClass::Read,
    });
    d.verbs.push(VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::write(
            OUTCOME,
            OUTCOME_TOLD,
            NOTHING,
            STANDING_GRANT_WORK,
            Undo::Unstated,
            &[JOURNAL],
        )
    });
    d.grant_asked.powers = d.verbs.iter().map(|v| v.power.clone()).collect();
    d.words.error_words = vec![BAD_INPUT, BAD_ANSWER, UNANSWERED, BAD_ROW];
    d
}

#[cfg(test)]
mod tests;
