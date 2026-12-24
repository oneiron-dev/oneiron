//! The CPU side of the crate: what holds on a machine with no card and no driver. The parity of the kept kernels
//! with the reference on a card is `components/cuda-kernels/proof/on_a_card.sh`.

use std::path::Path;

use leaf_cuda::{Arch, Card, DRIVER_CALLS, Module, Refusal, parity, reference};

/// The vocabulary entries the kept kernels take at one step: their block.
const KERNEL_BLOCK: usize = 8;
/// The tolerance `on_a_card.sh` states for a form's parity.
const TOLERANCE: f32 = 3e-3;

#[test]
fn opening_the_driver_where_there_is_none_is_a_plain_refusal() {
    let absent = "libcuda-that-no-machine-has.so.1";
    match Card::open_with(absent, 0) {
        Err(Refusal::NoDriver { library, why }) => {
            assert_eq!(library, absent);
            let said = Refusal::NoDriver { library, why }.to_string();
            assert!(
                said.starts_with("no CUDA driver library on this machine"),
                "{said}"
            );
        }
        Err(other) => panic!("another refusal than the plain one: {other}"),
        Ok(_) => panic!("a card was opened through a library that does not exist"),
    }
}

#[test]
fn a_module_is_taken_as_bytes_with_its_arch_and_one_for_another_arch_is_refused() {
    let text = b"// built by anyone\n.version 7.8\n.target sm_89\n.address_size 64\n";
    let other = Arch::new(8, 6);

    let module = Module::new(text, Arch::SM_89).expect("PTX text with the arch it names");
    assert!(module.is_text());
    assert_eq!(module.arch(), Arch::SM_89);
    // Handed in with another arch than its own text names: refused when it is taken. No driver was asked: there
    // is none in this test.
    assert_eq!(
        Module::new(text, other),
        Err(Refusal::OtherArch {
            built_for: Arch::SM_89,
            wanted: other
        })
    );
    // For a card of another arch: refused by the question `Card::load` asks before it asks the driver.
    assert_eq!(module.fits(Arch::SM_89), Ok(()));
    assert_eq!(
        module.fits(other),
        Err(Refusal::OtherArch {
            built_for: Arch::SM_89,
            wanted: other
        })
    );

    // A cubin is bytes too; its arch is the one it is handed in with, and the same question refuses it.
    let cubin = Module::new(b"\x7fELF\x02\x01\x01", Arch::SM_89).expect("a cubin with its arch");
    assert!(!cubin.is_text());
    assert_eq!(
        cubin.fits(other),
        Err(Refusal::OtherArch {
            built_for: Arch::SM_89,
            wanted: other
        })
    );

    assert_eq!(
        Module::new(b"no module at all", Arch::SM_89),
        Err(Refusal::NotAModule {
            why: "PTX text with no .target line"
        })
    );
}

#[test]
fn the_cpu_reference_matches_a_plain_softmax_loss_on_planted_inputs() {
    // Planted so that the softmax is known in closed form: entry v's embedding is (ln(v + 1), 0), so a hidden state
    // (a, b) has the logits a * ln(v + 1) and the softmax (v + 1)^a / sum over u of (u + 1)^a.
    let vocab = 11;
    assert_ne!(
        vocab % KERNEL_BLOCK,
        0,
        "a vocabulary that is no multiple of the kernel's block"
    );
    let embedding: Vec<f32> = (0..vocab)
        .flat_map(|v| [((v + 1) as f32).ln(), 0.0])
        .collect();
    let hidden = [1.0, 0.0, 0.0, 1.0, 2.0, 0.0];
    let targets = [3, 10, 0];

    let losses = reference::fused_cross_entropy(&hidden, &embedding, &targets, 2, vocab)
        .expect("planted inputs of matching sizes");

    // -ln of the target's softmax: (3 + 1) / 66; 1 / 11 (every logit is 0); (0 + 1)^2 / 506.
    let plain = [(66.0f64 / 4.0).ln(), 11.0f64.ln(), 506.0f64.ln()];
    assert_eq!(losses.len(), plain.len());
    for (row, (loss, plain)) in losses.iter().zip(plain).enumerate() {
        assert!(
            (f64::from(*loss) - plain).abs() < 1e-5,
            "row {row}: {loss} against {plain}"
        );
    }
}

#[test]
fn the_two_kept_forms_name_sm_89_and_the_same_entry() {
    let kept = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components/cuda-kernels");
    let form = |file: &str| {
        let path = kept.join(file);
        let bytes = std::fs::read(&path).unwrap_or_else(|why| panic!("{}: {why}", path.display()));
        // `Module::new` refuses text whose `.target` line names another arch than the one handed in.
        let module = Module::new(&bytes, Arch::SM_89)
            .unwrap_or_else(|why| panic!("{}: {why}", path.display()));
        assert!(module.is_text(), "{} is kept as text", path.display());
        module.entries()
    };

    let rust = form("built/fused_cross_entropy.rust.sm_89.ptx");
    let hand = form("hand/fused_cross_entropy.hand.sm_89.ptx");

    assert_eq!(rust.len(), 1, "the Rust form holds one kernel: {rust:?}");
    assert_eq!(rust[0].name, "fused_cross_entropy");
    assert_eq!(
        rust, hand,
        "the two forms declare the same entry with the same parameters"
    );
}

#[test]
fn each_form_is_launched_on_a_loss_buffer_poisoned_with_nan() {
    let reference = [2.25f32, 0.5, 3.75];
    // One loss buffer for every form, as in the proof. Before the first launch it holds numbers, as a form before
    // could have left them.
    let mut loss = reference.to_vec();
    let mut handed = Vec::new();
    // A stand-in form that stores nothing, then one that stores the reference, then the first again: what each is
    // handed is kept.
    for stores in [false, true, false] {
        parity::launch_on_nan(&mut loss[..], &reference, TOLERANCE, |rows| {
            handed.push(rows.to_vec());
            if stores {
                rows.copy_from_slice(&reference);
            }
            Ok(())
        })
        .expect("rows on the host take a launch");
    }

    assert_eq!(handed.len(), 3, "each form was launched once");
    for (form, rows) in handed.iter().enumerate() {
        assert!(
            rows.iter().all(|row| row.is_nan()),
            "form {form} was handed {rows:?} before its launch, not NaN"
        );
    }
}

#[test]
fn a_form_that_stores_no_loss_reads_failed() {
    let reference = [2.25f32, 0.5, 3.75];
    // The buffer holds the reference already, as the form before left it on the card.
    let mut loss = reference.to_vec();

    let stored_nothing = parity::launch_on_nan(&mut loss[..], &reference, TOLERANCE, |_| Ok(()))
        .expect("rows on the host take a launch");
    assert_eq!(stored_nothing.verdict(), "FAILED", "{stored_nothing:?}");

    let stored = parity::launch_on_nan(&mut loss[..], &reference, TOLERANCE, |rows| {
        rows.copy_from_slice(&reference);
        Ok(())
    })
    .expect("rows on the host take a launch");
    assert_eq!(stored.verdict(), "ok", "{stored:?}");
}

#[test]
fn a_driver_call_is_added_by_one_line_in_one_table() {
    let source = include_str!("../src/driver.rs");
    assert!(!DRIVER_CALLS.is_empty());
    for call in DRIVER_CALLS {
        // The call's line of the table: the name the crate calls it by, its symbol, its arguments.
        let lines = source
            .lines()
            .filter(|line| line.contains(&format!(" = \"{call}\": fn(")))
            .count();
        assert_eq!(lines, 1, "{call} has {lines} lines in the table");
    }
    // No call is looked up anywhere but through the table: the one lookup is the table's own.
    assert_eq!(source.matches("Library::call(").count(), 1);
    // The call this step added that way: the module load that takes the room for the driver's error log.
    assert!(DRIVER_CALLS.contains(&"cuModuleLoadDataEx"));

    // The lookup follows the table: a library that is no driver lacks the table's first call, and the refusal
    // names that call.
    let no_driver = if cfg!(target_os = "macos") {
        "libSystem.B.dylib"
    } else {
        "libc.so.6"
    };
    match Card::open_with(no_driver, 0) {
        Err(Refusal::DriverLacks { library, call }) => {
            assert_eq!((library.as_str(), call), (no_driver, DRIVER_CALLS[0]));
        }
        Err(other) => panic!("another refusal than the lacking call: {other}"),
        Ok(_) => panic!("a card was opened through a library that is no driver"),
    }
}

#[test]
fn a_text_module_reaches_the_driver_ending_in_one_zero_byte_and_a_refused_load_carries_the_drivers_log()
 {
    const LOG: &str =
        "ptxas application ptx input, line 3; fatal   : Parsing error near 'sm_89': syntax error";
    let text = b"// built by anyone\n.version 7.8\n.target sm_89\n.address_size 64\n";
    let module = Module::new(text, Arch::SM_89).expect("PTX text with the arch it names");

    // A stand-in for the driver's load: it keeps the image it is handed, prints its log into the room as the driver
    // does (the text, then a zero byte) and refuses.
    let mut handed = Vec::new();
    let refused: Result<(), Refusal> = module.load_with_log(|image, room| {
        handed = image.to_vec();
        assert!(room.iter().all(|byte| *byte == 0), "the room is zeroed");
        room[..LOG.len()].copy_from_slice(LOG.as_bytes());
        Err(Refusal::Driver {
            call: "cuModuleLoadDataEx",
            code: 218,
            name: String::from("CUDA_ERROR_INVALID_PTX"),
        })
    });

    assert_eq!(handed.len(), text.len() + 1);
    assert_eq!((&handed[..text.len()], handed[text.len()]), (&text[..], 0));
    match refused {
        Err(Refusal::Load {
            call,
            code,
            name,
            log,
        }) => {
            assert_eq!((call, code), ("cuModuleLoadDataEx", 218));
            assert_eq!(log, LOG);
            let said = Refusal::Load {
                call,
                code,
                name,
                log,
            }
            .to_string();
            assert!(said.contains("CUDA_ERROR_INVALID_PTX"), "{said}");
            assert!(said.ends_with(LOG), "{said}");
        }
        other => panic!("not the refused load with the driver's log: {other:?}"),
    }

    // Text that holds a zero byte of its own is refused when it is taken: the driver would stop reading there.
    assert_eq!(
        Module::new(b".version 7.8\n.target sm_89\0\n", Arch::SM_89),
        Err(Refusal::NotAModule {
            why: "neither a cubin nor PTX text"
        })
    );
    // A load the driver takes hands back what the driver made.
    assert_eq!(module.load_with_log(|_, _| Ok(7)), Ok(7));
}
