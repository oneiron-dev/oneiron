// SPDX-License-Identifier: Apache-2.0
//! Exercise the same live paths as the component conformance suites. No
//! context is created (or even probed) during model observation or serving.
#[cfg(feature = "room-turn")]
pub fn room_turn() -> Result<(), String> {
    use neon_decode_room_turn::{room_replay, CacheMode};
    let depth = room_replay::DEPTHS[0];
    room_replay::probes(depth)?; // fork, shared pages, session.score, batch suffix
    for mode in [CacheMode::Fp16, CacheMode::Q8_0] {
        room_replay::snapshot_probe(depth, mode)?;
    }
    let r = room_replay::replay(depth, false, false)?; // plain vs ngram_copy
    if r.turns != 50 || r.board[0] == 0 || r.edit[0] == 0 {
        return Err("incomplete room-turn replay".into());
    }
    println!("room-turn ok: {} tokens compared", r.compared_tokens);
    Ok(())
}

#[cfg(feature = "metal")]
pub fn metal() -> Result<(), String> {
    use neon_metal_3abc::{metal_live, parity, proof, startup_check, Neon3abcContext};
    // A live build checks the device before its first context; a refused
    // device fails this command with the reason.
    let startup = startup_check();
    if metal_live() {
        startup.clone()?;
    }
    let (sdpa, edges) = parity::decode_edges()?;
    let mut ctx = Neon3abcContext::small()?;
    let (score, matrix) = parity::matrix(&mut ctx)?;
    proof::answer4(&mut Neon3abcContext::small()?)?;
    println!("metal_live={} sdpa_cases={} max_error={sdpa} q8_score_cases={} max_error={score}",
             metal_live(), edges.len(), matrix.len());
    println!("{}", metal_startup(&startup));
    Ok(())
}

/// One JSON line: the device, its Apple GPU family and the startup check, or
/// plainly that no device is live. `comparisons` counts the gating outputs;
/// the advisory ones never decide `passed` (a mismatch there is a finding).
#[cfg(feature = "metal")]
fn metal_startup(startup: &Result<neon_metal_3abc::StartupCheck, String>) -> String {
    use serde_json::{json, Value};
    let number = |x: f64| if x == 0.0 { json!(0) } else { json!(x) };
    match startup {
        Ok(c) => json!({
            "metal_device": c.device,
            "metal_family": format!("apple{}", c.apple_family),
            "startup_check": {
                "passed": c.passed,
                "contract": c.contract,
                "max_abs_diff": number(c.max_abs_diff),
                "bound": number(c.bound),
                "comparisons": c.comparisons,
                "advisory_comparisons": c.advisory_comparisons,
                "advisory_mismatches": c.advisory_mismatches,
                "advisory_first_mismatch": c.advisory_first_mismatch,
            },
        }),
        Err(reason) => json!({
            "metal_device": Value::Null,
            "metal_family": Value::Null,
            "startup_check": Value::Null,
            "reason": reason,
        }),
    }
    .to_string()
}

#[cfg(all(test, feature = "metal"))]
mod tests {
    use neon_metal_3abc::{StartupCheck, BOUND, CONTRACT};

    fn passed(advisory_first_mismatch: Option<String>) -> StartupCheck {
        StartupCheck {
            device: "Apple M4 Max".into(),
            apple_family: 9,
            passed: true,
            contract: CONTRACT,
            max_abs_diff: 0.0,
            bound: BOUND,
            cases: 18,
            comparisons: 64,
            failed_case: None,
            failure: None,
            advisory_comparisons: 24,
            advisory_mismatches: advisory_first_mismatch.is_some().into(),
            advisory_first_mismatch,
        }
    }

    #[test]
    fn metal_startup_line_names_device_family_and_check() {
        assert_eq!(
            super::metal_startup(&Ok(passed(None))),
            format!(
                r#"{{"metal_device":"Apple M4 Max","metal_family":"apple9","startup_check":{{"passed":true,"contract":"{CONTRACT}","max_abs_diff":0,"bound":0,"comparisons":64,"advisory_comparisons":24,"advisory_mismatches":0,"advisory_first_mismatch":null}}}}"#
            )
        );
        let first = "case 6 (score K=17 prefix=33: grouped prefix, coop_b32 head): tile summaries: bits differ from the C99 oracle at byte 0 of 1088";
        assert!(super::metal_startup(&Ok(passed(Some(first.into()))))
            .ends_with(&format!(r#""advisory_mismatches":1,"advisory_first_mismatch":"{first}"}}}}"#)));
        assert_eq!(
            super::metal_startup(&Err("no Metal device is live".into())),
            r#"{"metal_device":null,"metal_family":null,"startup_check":null,"reason":"no Metal device is live"}"#
        );
    }
}
