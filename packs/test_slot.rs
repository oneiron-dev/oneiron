#![cfg(test)]
//! Test inputs for the public model call and slot forms.

use forms_model_call::{Bind, CallAsked, CallKind, Message, Part, Role};
use forms_model_slot::{Route, SlotRequest};

pub fn text(words: &str) -> Part {
    Part::Text {
        text: words.into(),
        signature: None,
    }
}

pub fn message(role: Role, words: &str) -> Message {
    Message {
        role,
        parts: vec![text(words)],
    }
}

pub fn chat(role: &str, words: &str) -> CallAsked {
    CallAsked {
        bind: Bind::Role(role.into()),
        messages: vec![message(Role::User, words)],
        tools: vec![],
        params: Default::default(),
        schema: None,
        deadline: None,
        nobody_waits: false,
        voice: None,
    }
}

pub fn request(kind: CallKind, model: &str, provider: &str, codec: &str) -> SlotRequest {
    SlotRequest {
        kind,
        model: model.into(),
        route: Route {
            provider: provider.into(),
            codec: codec.into(),
            ..Default::default()
        },
        messages: vec![],
        tools: vec![],
        params: Default::default(),
        provider_options: Default::default(),
        schema: None,
        deadline: None,
        limits: Default::default(),
        voice: None,
        raw_controls: vec![],
    }
}
