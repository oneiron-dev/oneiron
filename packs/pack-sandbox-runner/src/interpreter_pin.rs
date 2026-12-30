// PORTED FROM crates/oneiron-agent-runtime/src/code_sandbox/quickjs.rs @ fc850abbb26
//! The pinned interpreter of the fence inside the program: before it is offered, its bytes are a WebAssembly
//! component of bounded size whose hash is the pinned one (the hash is the core's one place: the caller compares
//! it), and it passes a readiness probe: one step that must answer exactly the expected text. The clock and the
//! random numbers the probe sees are the caller's (a4), so the answer is fixed.

/// Ceiling on the interpreter's file (a bound of the parser; the old one).
pub const MAX_INTERPRETER_BYTES: usize = 64 * 1024 * 1024;
/// The WebAssembly component preamble: the magic, then the component layer's version.
pub const COMPONENT_PREAMBLE: &[u8; 8] = b"\0asm\x0d\0\x01\0";
/// The moment the probe's clock import answers, in milliseconds since 1970.
pub const READINESS_PROBE_CLOCK_MS: u64 = 1_700_000_000_000;
/// The seed of the probe's random import.
pub const READINESS_PROBE_SEED: [u8; 32] = [7; 32];
/// The probe's program. It checks the arithmetic, that the clock is the caller's, that no process or reachable fetch
/// exists, and that the host's imports are typed functions. The imports' names are the old host's; the spine names
/// the port's imports here (`PORTED.md`).
pub const READINESS_PROBE_SCRIPT: &str = "const xs = [1,2,3].map(x => x * 7); finish(JSON.stringify({sum:xs.reduce((a,b)=>a+b,0), now:Date.now(), clean:typeof process === 'undefined' && (typeof fetch === 'undefined' || !Object.getOwnPropertyDescriptor(globalThis, 'fetch').configurable), typed:typeof self !== 'undefined' && [vault.search, vault.claims.put, vault.claims.supersede, vault.edges.put, vault.recall].every(f => typeof f === 'function') && !('verbs' in self) && typeof ask === 'function' && ['speak','think','express'].every(k => typeof self[k] === 'function') && typeof sandbox.fs.read_file === 'function' && typeof sandbox.credential.call === 'function' && typeof oneiron.clock.now_unix_ms === 'function' && typeof oneiron.random.bytes === 'function'}));";
/// The one answer that passes the probe.
pub const READINESS_PROBE_ANSWER: &str =
    r#"{"sum":42,"now":1700000000000,"clean":true,"typed":true}"#;

/// The interpreter's bytes before they are compiled: bounded, and a component, not a core module or native code.
///
/// # Errors
/// `interpreter component size or preamble refused`.
pub fn check_interpreter_bytes(bytes: &[u8]) -> Result<(), &'static str> {
    if bytes.len() > MAX_INTERPRETER_BYTES || !bytes.starts_with(COMPONENT_PREAMBLE) {
        return Err("interpreter component size or preamble refused");
    }
    Ok(())
}

/// The probe passed: the step finished, answered exactly [`READINESS_PROBE_ANSWER`] and wrote no file. A failure
/// names which check failed (FIX 7262) in a fixed word: the guest's own text never enters a refusal that may be kept.
///
/// # Errors
/// `interpreter readiness probe did not finish`, `... wrote a file`, `... answered another text`.
pub fn check_readiness_probe(
    done: bool,
    observation: &str,
    output_files: usize,
) -> Result<(), &'static str> {
    if !done {
        return Err("interpreter readiness probe did not finish");
    }
    if output_files != 0 {
        return Err("interpreter readiness probe wrote a file");
    }
    if observation != READINESS_PROBE_ANSWER {
        return Err("interpreter readiness probe answered another text");
    }
    Ok(())
}

/// Unforgeable proof token that an interpreter passed [`probe_fence_readiness`] or
/// [`probe_in_program_readiness`]. Because its field is private to this module, no caller can
/// report `in_program_proved == true` without executing and passing the readiness probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadinessProof {
    _private: (),
}

/// Runs the canary readiness probe directly against any [`core_pack_api::runner::InProgramFence`]:
/// verifies fail-closed bare `load`, deterministic input/concat/output under bounded fuel via
/// `load_with_context`, fuel accounting, exact match via [`check_readiness_probe`], and post-end
/// `sandbox.guest_ended` trapping.
///
/// # Errors
/// Returns a fixed diagnostic reason when any probe check fails.
pub fn probe_fence_readiness(
    interpreter: &dyn core_pack_api::runner::InProgramFence,
) -> Result<ReadinessProof, &'static str> {
    run_probe(interpreter)
}

/// Runs the readiness probe against an [`crate::InProgram`] interpreter, caching only the
/// immutable [`crate::InProgram::default`] result.
///
/// # Errors
/// Returns a fixed diagnostic reason when any probe check fails.
pub fn probe_in_program_readiness(
    interpreter: &crate::InProgram,
) -> Result<ReadinessProof, &'static str> {
    // The host uses the default interpreter. Its configuration is immutable; remember
    // failures too. A non-default memory limit must pass its own probe, not borrow this one.
    static DEFAULT: std::sync::OnceLock<Result<ReadinessProof, &'static str>> =
        std::sync::OnceLock::new();
    if *interpreter == crate::InProgram::default() {
        *DEFAULT.get_or_init(|| probe_fence_readiness(interpreter))
    } else {
        probe_fence_readiness(interpreter)
    }
}

fn run_probe(
    interpreter: &dyn core_pack_api::runner::InProgramFence,
) -> Result<ReadinessProof, &'static str> {
    use crate::forms::{GuestProgram, Op};
    use crate::{values, words};
    use core_pack_api::base::register::Name;
    use core_pack_api::declaration::ContentHash;
    use core_pack_api::decls::setting::Value;
    use core_pack_api::runner::{
        FENCE_IN_PROGRAM, FenceLoadContext, GuestOrigin, GuestStep, HELP, ImportAnswer,
        RunnerStart, with_manifest,
    };

    // The native stack machine has no JS, file or clock API. Test its real boundary: the
    // only way out is a named import. Answer it locally; no host operation is performed.
    const PROBE_FUEL: u64 = 10_000;
    let input = READINESS_PROBE_CLOCK_MS.to_string().into_bytes();
    let program = GuestProgram::new(
        vec![HELP],
        vec![
            Op::Bytes(br#"{"sum":42,"now":"#.to_vec()),
            Op::Input,
            Op::Import(HELP),
            Op::Concat,
            Op::Bytes(br#","clean":true,"typed":true}"#.to_vec()),
            Op::Concat,
            Op::Done,
        ],
    );
    let code = program.encode();
    let mut fuel = PROBE_FUEL;
    match interpreter.load(&code, &input, &mut fuel) {
        Err(word) if word == words::FENCE_NOT_ADMITTED_HERE && fuel == PROBE_FUEL => {}
        _ => return Err("in-program fence bare load did not fail closed"),
    }
    let start = RunnerStart::new(
        ContentHash::of(&code),
        input.clone(),
        FENCE_IN_PROGRAM,
        vec![HELP],
    );
    let run_labelled = Value::Name(Name::new(values::RUN_LABELLED));
    let ctx = FenceLoadContext::new(GuestOrigin::Own, &start)
        .with_unproven_fence(Some(&run_labelled))
        .with_in_program_proved(false);
    let (loaded, _manifest) =
        with_manifest(|| interpreter.load_with_context(&ctx, &code, &input, &mut fuel));
    let mut guest = loaded.map_err(|_| "interpreter readiness probe did not finish")?;
    if fuel >= PROBE_FUEL {
        return Err("interpreter readiness probe did not spend fuel");
    }
    match guest.step(None, &mut fuel) {
        GuestStep::Import { import, args } if import == HELP && args == input => {}
        _ => return Err("interpreter readiness probe asked another import"),
    }
    let answer = ImportAnswer::Answered { output: input };
    let GuestStep::Done { output } = guest.step(Some(answer), &mut fuel) else {
        return Err("interpreter readiness probe did not finish");
    };
    let text = std::str::from_utf8(&output)
        .map_err(|_| "interpreter readiness probe answered another text")?;
    check_readiness_probe(true, text, 0)?;

    // Stepping an ended guest must trap with `sandbox.guest_ended`.
    match guest.step(None, &mut fuel) {
        GuestStep::Trapped { word } if word == words::GUEST_ENDED => {
            Ok(ReadinessProof { _private: () })
        }
        _ => Err("interpreter readiness probe did not end guest cleanly"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_bounded_component_is_compiled() {
        assert_eq!(check_interpreter_bytes(b"\0asm\x0d\0\x01\0rest"), Ok(()));
        let refused = Err("interpreter component size or preamble refused");
        // A core module (version 1) and native code are not the interpreter.
        assert_eq!(check_interpreter_bytes(b"\0asm\x01\0\0\0rest"), refused);
        assert_eq!(check_interpreter_bytes(b"\x7fELF\x02\x01\x01\0"), refused);
        let mut huge = COMPONENT_PREAMBLE.to_vec();
        huge.resize(MAX_INTERPRETER_BYTES + 1, 0);
        assert_eq!(check_interpreter_bytes(&huge), refused);
    }

    #[test]
    fn the_probe_passes_only_on_the_exact_answer_of_a_finished_step() {
        assert_eq!(
            check_readiness_probe(true, READINESS_PROBE_ANSWER, 0),
            Ok(())
        );
        assert!(check_readiness_probe(false, READINESS_PROBE_ANSWER, 0).is_err());
        assert!(check_readiness_probe(true, READINESS_PROBE_ANSWER, 1).is_err());
        // A clock that is not the caller's shows in the answer.
        let own_clock = READINESS_PROBE_ANSWER.replace("1700000000000", "1700000000001");
        assert!(check_readiness_probe(true, &own_clock, 0).is_err());
        assert!(READINESS_PROBE_ANSWER.contains(&READINESS_PROBE_CLOCK_MS.to_string()));
        assert!(probe_in_program_readiness(&crate::InProgram::default()).is_ok());
        assert!(probe_in_program_readiness(&crate::InProgram { memory_bytes: 4 }).is_err());
    }
}
