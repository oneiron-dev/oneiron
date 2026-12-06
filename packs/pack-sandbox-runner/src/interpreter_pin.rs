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
    }

    #[test]
    fn fix_7262_a_failed_probe_names_which_check_failed_in_a_fixed_word_with_no_guest_text() {
        let seen = r#"{"sum":42,"clean":false,"marker":"guest-text"}"#;
        assert_eq!(check_readiness_probe(false, seen, 0), Err("interpreter readiness probe did not finish"));
        assert_eq!(check_readiness_probe(true, seen, 2), Err("interpreter readiness probe wrote a file"));
        let refused = check_readiness_probe(true, seen, 0).unwrap_err();
        assert_eq!(refused, "interpreter readiness probe answered another text");
        assert!(!refused.contains("guest-text"));
        // A `fetch` the host installs is accepted only when it cannot be reconfigured by the guest.
        assert!(
            READINESS_PROBE_SCRIPT
                .contains("!Object.getOwnPropertyDescriptor(globalThis, 'fetch').configurable")
        );
    }
}
