//! Starts append disk and build information. Pinning and trainer specs must
//! still read the original forms without accepting an interrupted extension.

use crate::base::pin_of;
use crate::harness::bytes;
use crate::train_skill_dispatch::{SCRIPT, plan};
use core_pack_api::rows::store::BlobHash;
use pack_model_training::forms::buildcache::{InputValue, NamedInput, ReapiDigest, Step};
use pack_model_training::forms::*;
use pack_model_training::pure::{spec_of_built, spec_of_pinned, spec_of_plan};
use proofs_host::{decode, models::id};
use proptest::collection::vec;
use proptest::prelude::*;
use serde::{Serialize, de::DeserializeOwned};

fn pinned_plan() -> PinnedPlan {
    let version = |name, digit: &str| PinnedVersion { version: id(name), hash: digit.repeat(64) };
    PinnedPlan {
        skill: version("skill", "a"),
        program: version("program", "b"),
        entry: pin_of(SCRIPT, b"pass"),
        plan: plan(Destination::Here),
    }
}

fn forms() -> (PinDispatchArgs, TrainerSpec) {
    let pinned = pinned_plan();
    let pin = PinDispatchArgs {
        run: id("run"),
        runs_on: RunsOn::Here,
        base: Base::Scratch.pin(),
        recipe: "a".repeat(64),
        workload: Some(id("workload")),
        probes: Some(pinned.plan.evaluation.clone()),
        writes: pinned.plan.writes.clone(),
        plan: Some(pinned),
        on_disk: None,
    };
    let spec = TrainerSpec {
        spec: id("spec"),
        training: (BlobHash::of(b"rows"), id("record")),
        base: pin.base.clone(),
        recipe: pin.recipe.clone(),
        plan: pin.plan.clone(),
        on_disk: None,
    };
    (pin, spec)
}

fn disk_files() -> impl Strategy<Value = OnDisk> {
    let pin = (r"[a-z]{1,8}\.bin", any::<u64>(), any::<[u8; 32]>()).prop_map(|(name, bytes, hash)| FilePin {
        name,
        bytes,
        hash: BlobHash(hash),
    });
    let fetch = prop::option::of(r"https://[a-z]{1,8}\.example/[a-z]{1,8}");
    let data = ("/[a-z]{1,8}/[a-z]{1,8}", vec(pin, 1..4), fetch)
        .prop_map(|(folder, files, fetch)| DiskData { folder, files, fetch });
    (prop::option::of(data), vec(r"[a-z]{1,8}\.ckpt", 0..3))
        .prop_map(|(data, checkpoints)| OnDisk { data, checkpoints })
        .prop_filter("nonempty extension", |disk| disk.data.is_some() || !disk.checkpoints.is_empty())
}

fn steps() -> impl Strategy<Value = Vec<BuildStep>> {
    let argv = vec("[a-z0-9./_-]{1,12}", 1..5);
    let env = vec(("[A-Z_]{1,8}", "[a-z0-9/:]{0,8}"), 0..3);
    let platform = vec((r"(tool\.)?[a-z]{1,8}", "[a-z0-9._-]{1,8}"), 0..4);
    let outputs = vec(r"out/[a-z]{1,8}\.bin", 1..3);
    let input =
        (r"src/[a-z]{1,8}\.txt", any::<[u8; 32]>(), any::<u64>()).prop_map(|(name, hash, size_bytes)| {
            NamedInput { name, value: InputValue::Digest(ReapiDigest { hash, size_bytes }) }
        });
    let step = (argv, env, platform, outputs, vec(input, 0..3), any::<bool>()).prop_map(
        |(argv, env, platform, declared_outputs, inputs, build_again)| BuildStep {
            step: Step { argv, env, platform, declared_outputs, inputs },
            build_again,
        },
    );
    vec(step, 1..4)
}

fn pinned_steps(steps: &[BuildStep], served: &[bool]) -> Vec<PinnedStep> {
    steps
        .iter()
        .enumerate()
        .map(|(at, step)| {
            let key = ReapiDigest { hash: [at as u8; 32], size_bytes: 140 + at as u64 };
            let step = step.step.clone();
            let made = if served.get(at) == Some(&true) {
                let outputs =
                    step.declared_outputs.iter().map(|name| pin_of(name, name.as_bytes())).collect();
                StepMade::Served { result: id(&format!("built-{at}")), outputs }
            } else {
                StepMade::Built
            };
            PinnedStep { step, key, made }
        })
        .collect()
}

fn appended<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(before: T, after: T) {
    let (base, full) = (bytes(&before), bytes(&after));
    assert!(full.len() > base.len() && full.starts_with(&base));
    for (wire, expected) in [(&base, before), (&full, after)] {
        let (value, rest) = postcard::take_from_bytes::<T>(wire).unwrap();
        assert_eq!(value, expected);
        assert!(rest.is_empty());
    }
    for end in base.len() + 1..full.len() {
        assert!(postcard::from_bytes::<T>(&full[..end]).is_err(), "accepted prefix of length {end}");
    }
}

fn start(value: &impl Serialize, expected: StartInput<StartArgs>) -> Vec<u8> {
    let wire = bytes(value);
    assert_eq!(decode::<StartInput<StartArgs>>(&wire), expected);
    let words = serde_json::to_value(value).unwrap();
    assert_eq!(serde_json::from_value::<StartInput<StartArgs>>(words).unwrap(), expected);
    wire
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn starts_extend_the_skill_form_in_order(files in disk_files(), steps in steps()) {
        let (run, skill) = (id("run"), id("skill"));
        let by_skill = SkillStart { run, skill, program: None, plan: plan(Destination::Here) };
        let base = start(&by_skill, StartInput::Skill(Box::new(by_skill.clone())));
        for disk in [None, Some(files)] {
            let on_disk = disk.clone().unwrap_or_default();
            let by_disk = DiskStart { run, skill, program: None, plan: by_skill.plan.clone(), on_disk: on_disk.clone() };
            let with_disk = start(&by_disk, StartInput::OnDisk(Box::new(by_disk.clone())));
            prop_assert!(with_disk.starts_with(&base));
            prop_assert_eq!(by_disk.split(), (by_skill.clone(), on_disk.clone()));
            let build = BuildStart {
                run, skill, program: None, plan: by_skill.plan.clone(), on_disk, build_steps: steps.clone(),
            };
            let expected = StartInput::Build(Box::new(build.clone()));
            prop_assert!(start(&build, expected.clone()).starts_with(&with_disk));
            if disk.is_none() {
                let mut words = serde_json::json!(build);
                words.as_object_mut().unwrap().remove("on_disk");
                prop_assert_eq!(serde_json::from_value::<StartInput<StartArgs>>(words).unwrap(), expected);
            }
            prop_assert_eq!(build.split(), (by_skill.clone(), disk, steps.clone()));
        }
    }

    #[test]
    fn disk_extensions_are_optional_and_indivisible(files in disk_files()) {
        let (mut pin, spec) = forms();
        pin.probes = None;
        pin.writes.clear();
        appended(pin.clone(), PinDispatchArgs { on_disk: Some(files.clone()), ..pin });
        appended(spec.clone(), TrainerSpec { on_disk: Some(files.clone()), ..spec });
        if let Some(data) = files.data {
            let seen = InputsSeen { spec: id("spec"), manifest: Vec::new(), bytes: Vec::new(), data: None };
            appended(seen.clone(), InputsSeen { data: Some(data), ..seen });
        }
    }

    #[test]
    fn build_pins_and_specs_omit_empty_steps_and_reject_truncation(
        steps in steps(), served in vec(any::<bool>(), 0..4),
    ) {
        let (pin, spec) = forms();
        let mut pinning = Pinning::from(pin);
        let mut trainer = BuiltSpec { spec, build: Vec::new() };
        prop_assert_eq!(pinning.bytes(), bytes(&pinning.pin));
        prop_assert_eq!(trainer.bytes(), bytes(&trainer.spec));
        prop_assert_eq!(Pinning::read(&pinning.bytes()), Some(pinning.clone()));
        prop_assert_eq!(BuiltSpec::read(&trainer.bytes()), Some(trainer.clone()));
        pinning.build = pinned_steps(&steps, &served);
        trainer.build = pinning.build.clone();
        let (request, spec) = (pinning.bytes(), trainer.bytes());
        prop_assert_eq!(Pinning::read(&request), Some(pinning.clone()));
        prop_assert_eq!(BuiltSpec::read(&spec), Some(trainer));
        prop_assert_eq!(decode::<Pinning>(&request), pinning.clone());
        prop_assert_eq!(serde_json::from_value::<Pinning>(serde_json::json!(pinning)).unwrap(), pinning);
        for end in 0..request.len() {
            prop_assert_eq!(Pinning::read(&request[..end]), None);
        }
        for end in 0..spec.len() {
            prop_assert_eq!(BuiltSpec::read(&spec[..end]), None);
        }
    }

    #[test]
    fn the_spec_binds_each_source_of_work(
        mut files in disk_files(), steps in steps(), at in any::<prop::sample::Index>(),
    ) {
        let (rows, plan) = (BlobHash::of(b"rows"), pinned_plan());
        let alone = spec_of_plan(&rows, &plan);
        let pinned = |disk| spec_of_pinned(&rows, &plan, disk);
        prop_assert_eq!(pinned(None), alone);
        let disk = pinned(Some(&files));
        prop_assert_ne!(disk, alone);
        let build = pinned_steps(&steps, &[]);
        let served = pinned_steps(&steps, &vec![true; steps.len()]);
        let step = at.index(build.len());
        let mut rekeyed = build.clone();
        rekeyed[step].key.hash[0] ^= 1;
        prop_assert_ne!(
            spec_of_built(&rows, &plan, None, &build),
            spec_of_built(&rows, &plan, Some(&files), &build)
        );
        for data in [None, Some(&files)] {
            let work = |steps: &[PinnedStep]| spec_of_built(&rows, &plan, data, steps);
            prop_assert_eq!(work(&[]), pinned(data));
            let spec = work(&build);
            prop_assert_ne!(spec, pinned(data));
            prop_assert_ne!(spec, work(&served));
            prop_assert_ne!(spec, work(&rekeyed));
        }
        if let Some(data) = &mut files.data {
            let file = at.index(data.files.len());
            data.files[file].hash.0[0] ^= 1;
        } else {
            let name = at.index(files.checkpoints.len());
            files.checkpoints[name].push('x');
        }
        prop_assert_ne!(spec_of_pinned(&rows, &plan, Some(&files)), disk);
    }
}

#[test]
fn only_steps_running_locally_add_tools_to_the_request() {
    let step = |tool: &str, version: &str| BuildStep {
        step: Step {
            argv: vec!["cc".into()],
            platform: vec![(format!("{TOOL}{tool}"), version.into()), ("device".into(), "class-a".into())],
            declared_outputs: vec!["out/a.bin".into()],
            ..Step::default()
        },
        build_again: false,
    };
    let steps = [step("cc", "14"), step("ld", "2"), step("cc", "14"), step("python3", "3")];
    let tool = |name: &str, version: &str| gpu::Tool { name: name.into(), version: version.into() };
    let mut resources = plan(Destination::Here).resources;
    resources.tools.push(tool("python3", "3"));
    assert_eq!(request_of(&resources, &pinned_steps(&steps, &[true; 4])), resources);
    let asked = request_of(&resources, &pinned_steps(&steps, &[false, true, false, false]));
    resources.tools.push(tool("cc", "14"));
    assert_eq!(asked, resources);
}
