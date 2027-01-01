#![cfg(test)]
//! A test pack with a typed call handler. The Gate still installs the declared
//! forms, powers and effects and checks each request and answer.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
};
use proofs_host::{Build, Vault, decode, models::encode};
use serde::{Serialize, de::DeserializeOwned};

pub fn installed(build: Build) -> Vault {
    let declarations = build.compiled.clone();
    let mut vault = Vault::open(build);
    for decl in &declarations {
        vault.install(decl);
    }
    vault
}

pub struct Call<'a> {
    pub name: &'a Name,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub input: &'a [u8],
    pub core: &'a dyn CoreCalls,
}

impl Call<'_> {
    pub fn args<T: DeserializeOwned>(&self) -> T {
        decode(&decode::<ActInput>(self.input).args)
    }
}

pub struct Probe<F> {
    pin: Pin,
    handler: F,
}

impl<F: Fn(Call<'_>) -> Result<Answer, Refusal>> CompiledBody for Probe<F> {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        (self.handler)(Call {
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
        unreachable!("this test pack declares no hooks")
    }
}

pub fn probe<F>(decl: &Declaration, handler: F) -> Probe<F>
where
    F: Fn(Call<'_>) -> Result<Answer, Refusal> + Send + Sync + 'static,
{
    Probe {
        pin: decl.pin(),
        handler,
    }
}

pub fn answer(value: &impl Serialize) -> Answer {
    Answer {
        output: encode(value),
        ..Answer::default()
    }
}
