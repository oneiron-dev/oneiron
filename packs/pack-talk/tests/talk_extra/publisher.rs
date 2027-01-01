//! Gate adapter for tests that need an independent publisher or observer.
use crate::laboratory::*;
use core_pack_api::base::register::Refusal;
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookAt, HookDecl,
    HookOutcome, HookPoint, OutcomeKind, Pin, VerbPattern, VerbSelector, Version,
};

pub(super) struct Act<'a> {
    pub declaration: &'a Declaration,
    pub name: &'a Name,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub input: &'a [u8],
    pub core: &'a dyn CoreCalls,
}

pub(super) struct Publisher {
    declaration: Declaration,
    respond: fn(Act<'_>) -> Result<Answer, Refusal>,
    hooks: Vec<HookOutcome>,
}

impl Publisher {
    pub fn new(declaration: Declaration, respond: fn(Act<'_>) -> Result<Answer, Refusal>) -> Self {
        Self {
            declaration,
            respond,
            hooks: vec![],
        }
    }

    pub fn install(self, build: Build) -> Build {
        build.with_pack(self.declaration.clone(), self)
    }
}

impl CompiledBody for Publisher {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        (self.respond)(Act {
            declaration: &self.declaration,
            name,
            cx,
            view,
            input,
            core,
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(self.hooks.clone())
    }
}

/// An after hook adds a note so the Gate records even a read-only act's served rows.
pub(super) fn observe(verbs: Vec<VerbPattern>) -> Lab {
    let mut observer = Declaration::new(Name::new("read_observer"), Version::new(1, 0, 0));
    observer.body = BodyForm::Compiled;
    observer.hooks = vec![HookDecl {
        name: Name::new("read_observer.after"),
        at: HookAt::After(VerbSelector {
            verbs,
            keys: Vec::new(),
        }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::AddNote],
    }];
    let publisher = Publisher {
        declaration: observer,
        respond: |_| Ok(Answer::default()),
        hooks: vec![HookOutcome::AddNote("observed".into())],
    };
    Lab::with(
        pack_talk::declaration(),
        publisher.install(Build::default()),
    )
}
