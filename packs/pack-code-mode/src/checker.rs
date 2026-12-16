//! Optional feedback on the handed-in program. No checker answer is a run failure.

use crate::forms::{self, CheckerRequest, MAX_TYPE_DIAGNOSTICS, TypeDiagnostics};
use crate::keys;
use crate::typed_prepare::ProgramLanguage;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::{ActContext, CoreCalls, PortAnswer, PortCall};

pub const PORT: Name = Name::new("codemode.checker");
pub const CHECK: Name = Name::new("codemode.checker.check");

pub(crate) fn feedback(
    cx: &ActContext,
    core: &dyn CoreCalls,
    language: ProgramLanguage,
    program: &str,
    declarations_dts: Option<String>,
) -> TypeDiagnostics {
    if language != ProgramLanguage::TypeScript {
        return TypeDiagnostics::not_checked();
    }
    if matches!(cx.settings.get(&keys::TYPECHECK), Some(Value::Name(n)) if n.as_str() == "off") {
        return TypeDiagnostics::off();
    }
    let Some(declarations_dts) = declarations_dts else {
        return TypeDiagnostics::not_checked();
    };
    let request = forms::encode(&CheckerRequest {
        declarations_dts,
        program_ts: program.to_owned(),
    });
    match core.call_port(&PortCall::new(PORT, CHECK), &request, None) {
        PortAnswer::Answered(bytes) => bounded_answer(&bytes),
        PortAnswer::Refused(_) => TypeDiagnostics::unavailable(),
        _ => TypeDiagnostics::failed(),
    }
}

fn bounded_answer(bytes: &[u8]) -> TypeDiagnostics {
    let Some(mut answer) = forms::read::<TypeDiagnostics>(bytes) else {
        return TypeDiagnostics::failed();
    };
    let dropped = answer
        .diagnostics
        .len()
        .saturating_sub(MAX_TYPE_DIAGNOSTICS);
    answer.diagnostics.truncate(MAX_TYPE_DIAGNOSTICS);
    answer.truncated = answer
        .truncated
        .saturating_add(u32::try_from(dropped).unwrap_or(u32::MAX));
    answer
}
