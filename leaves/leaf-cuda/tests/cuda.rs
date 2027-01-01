//! CPU checks. components/cuda-kernels/proof/on_a_card.sh exercises the actual card.

use leaf_cuda::{Arch, Card, DRIVER_CALLS, Module, Refusal, parity, reference};

const PTX: &[u8] = b"// .target sm_86\n.version 7.8\n.target sm_89, debug\n.address_size 64\n";

#[test]
fn missing_driver_and_missing_symbols_have_distinct_refusals() {
    let absent = "libcuda-that-no-machine-has.so.1";
    let error = Card::open_with(absent, 0).err().unwrap();
    assert!(matches!(&error, Refusal::NoDriver { library, .. } if library == absent));
    assert!(
        error
            .to_string()
            .starts_with("no CUDA driver library on this machine")
    );

    let system = if cfg!(target_os = "macos") {
        "libSystem.B.dylib"
    } else {
        "libc.so.6"
    };
    assert!(DRIVER_CALLS.contains(&"cuModuleLoadDataEx"));
    assert_eq!(
        Card::open_with(system, 0).err(),
        Some(Refusal::DriverLacks {
            library: system.to_owned(),
            call: DRIVER_CALLS[0],
        })
    );
}

#[test]
fn text_and_binary_modules_require_the_declared_arch() {
    let other = Arch::new(8, 6);
    let wrong = Refusal::OtherArch {
        built_for: Arch::SM_89,
        wanted: other,
    };
    assert_eq!(Module::new(PTX, other), Err(wrong.clone()));
    let cubin = b"\x7fELF\x02\x01\x01";
    for (bytes, text) in [(PTX, true), (cubin.as_slice(), false)] {
        let module = Module::new(bytes, Arch::SM_89).unwrap();
        assert_eq!(module.arch(), Arch::SM_89);
        assert_eq!(module.is_text(), text);
        assert_eq!(module.fits(Arch::SM_89), Ok(()));
        assert_eq!(module.fits(other), Err(wrong.clone()));
        let image = module.load_with_log(|image, _| Ok(image.to_vec())).unwrap();
        let mut expected = bytes.to_vec();
        if text {
            expected.push(0);
        }
        assert_eq!(image, expected);
    }
    for (input, why) in [
        ("no module at all", "PTX text with no .target line"),
        (".target sm_89\0\n", "neither a cubin nor PTX text"),
    ] {
        assert_eq!(
            Module::new(input.as_bytes(), Arch::SM_89),
            Err(Refusal::NotAModule { why })
        );
    }
}

#[test]
fn refused_load_carries_the_driver_error_and_log() {
    let module = Module::new(PTX, Arch::SM_89).unwrap();
    let log = "ptxas fatal parsing error";
    let error = module
        .load_with_log::<()>(|_, room| {
            assert!(room.iter().all(|&byte| byte == 0));
            room[..log.len()].copy_from_slice(log.as_bytes());
            Err(Refusal::Driver {
                call: "cuModuleLoadDataEx",
                code: 218,
                name: "CUDA_ERROR_INVALID_PTX".into(),
            })
        })
        .unwrap_err();
    assert_eq!(
        error,
        Refusal::Load {
            call: "cuModuleLoadDataEx",
            code: 218,
            name: "CUDA_ERROR_INVALID_PTX".into(),
            log: log.into(),
        }
    );
    let message = error.to_string();
    assert!(message.contains("CUDA_ERROR_INVALID_PTX") && message.ends_with(log));
}

#[test]
fn the_two_kept_forms_name_sm_89_and_the_same_entry() {
    let entries = |bytes: &[u8]| {
        let module = Module::new(bytes, Arch::SM_89).unwrap();
        assert!(module.is_text());
        module.entries()
    };
    let rust = entries(include_bytes!(
        "../../../components/cuda-kernels/built/fused_cross_entropy.rust.sm_89.ptx"
    ));
    let hand = entries(include_bytes!(
        "../../../components/cuda-kernels/hand/fused_cross_entropy.hand.sm_89.ptx"
    ));
    assert_eq!(rust, hand);
    assert_eq!(rust.len(), 1);
    assert_eq!(rust[0].name, "fused_cross_entropy");
}

#[test]
fn every_bf16_number_round_trips() {
    for bits in 0..=u16::MAX {
        let value = reference::from_bf16(bits);
        assert_eq!(value.to_bits(), u32::from(bits) << 16);
        if value.is_nan() {
            assert!(reference::from_bf16(reference::to_bf16(value)).is_nan());
        } else {
            assert_eq!(reference::to_bf16(value), bits);
        }
    }
}

#[test]
fn cross_entropy_matches_closed_form_softmax() {
    // With embeddings (ln n, 0), row (a, b) assigns weight n^a to entry n.
    let embedding: Vec<_> = (1..=11).flat_map(|n| [(n as f32).ln(), 0.0]).collect();
    let hidden = [1.0, 0.0, 0.0, 1.0, 2.0, 0.0];
    let losses = reference::fused_cross_entropy(&hidden, &embedding, &[3, 10, 0], 2, 11).unwrap();
    assert_eq!(losses.len(), 3);
    for (loss, inverse) in losses.iter().zip([66.0f64 / 4.0, 11.0, 506.0]) {
        assert!(
            (f64::from(*loss) - inverse.ln()).abs() < 1e-5,
            "{loss} vs ln({inverse})"
        );
    }
}

#[test]
fn a_reused_buffer_cannot_pass_on_previous_results() {
    let expected = [2.25f32, 0.5, 3.75];
    let mut loss = expected;
    for count in [0, 3, 0, 2] {
        let result = parity::launch_on_nan(&mut loss[..], &expected, 3e-3, |rows| {
            assert!(rows.iter().all(|row| row.is_nan()));
            rows[..count].copy_from_slice(&expected[..count]);
            Ok(())
        })
        .unwrap();
        let complete = count == expected.len();
        assert_eq!(result.verdict(), if complete { "ok" } else { "FAILED" });
        assert_eq!(result.worst().is_nan(), !complete);
    }
}
