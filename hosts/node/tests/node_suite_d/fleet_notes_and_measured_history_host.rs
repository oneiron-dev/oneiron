//! What a machine samples of its attempts, from the kernel's files and the cards' own table through the door's JSON,
//! the machine's Gate and its serving pass, to the history another machine tells as JSON.

#[path = "../../../../packs/pack-gpu-jobs/tests/fleet_runs/mod.rs"]
#[allow(dead_code)]
mod fleet_runs;

use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::{Value, ValueInForce};
use core_pack_api::rows::scope::Moment;
use fleet_runs::{Rig, facet, id, merged, set_vault, world};
use host_node::forms::Forms;
use host_node::outside::peaks::{Cards, Sampler};
use pack_gpu_jobs::declaration;
use pack_gpu_jobs::fleet::history::{HISTORY, HistoryAsk, NOTE, NoteAbout, NoteArgs, NoteRef};
use pack_gpu_jobs::fleet::measured::{Reported, SAMPLE_PERIOD_MS};
use pack_gpu_jobs::fleet::{REPORT, WRONG_MACHINE};
use pack_gpu_jobs::words;
use proofs_host::{decode, done, refused};
use serde::Serialize;
use serde_json::{Value as Json, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The unit of the attempt `key` as the kernel shows it, with one process.
fn unit(cgroups: &Path, key: Id, pid: u32) -> PathBuf {
    let unit = format!("oneiron-job-{}", key.to_hex());
    let slice = cgroups.join(format!("oneiron.slice/oneiron-job.slice/{unit}.slice"));
    let service = slice.join(format!("{unit}.service"));
    fs::create_dir_all(&service).unwrap();
    fs::write(slice.join("cgroup.procs"), "").unwrap();
    fs::write(service.join("cgroup.procs"), format!("{pid}\n")).unwrap();
    slice
}

/// `value` as the door takes it: its JSON, read as the form of `verb`, is the form's own bytes.
fn frame(forms: &Forms, verb: Name, value: &impl Serialize) -> ActInput {
    let text = serde_json::to_string(value).unwrap();
    let args = forms.args(&verb, &text, None).unwrap().unwrap();
    assert_eq!(args, postcard::to_allocvec(value).unwrap());
    ActInput {
        args,
        ..ActInput::default()
    }
}

#[test]
fn adapter_round_trip() {
    let core = core_gate::tables::core_decl().unwrap();
    let forms = Forms::of(&core, &[declaration()], &[pack_gpu_jobs::forms]);
    let mut rig = Rig::open();
    let (a, node) = (facet("a"), rig.node_id);
    rig.serve();
    let orders = [
        rig.order("on a card", node, a),
        rig.order("on none", node, a),
    ];
    rig.place();
    rig.serve();
    let running @ [on_a_card, on_none] = orders.map(|order| rig.key(order, 1));
    set_vault(&mut rig.home, SAMPLE_PERIOD_MS, Value::Int(2_000));
    let period: ValueInForce =
        rig.home
            .owner(Name::new("setting.read"), &SAMPLE_PERIOD_MS, world());
    let period_ms = period.value.as_int().unwrap() as u64;
    assert_eq!(period_ms, 2_000);
    rig.sync();

    // One attempt's unit on a kernel that keeps the peak, with a process on the card; the other's on one that does not.
    let folder = tempfile::tempdir().unwrap();
    let slice = unit(folder.path(), on_a_card, 41);
    fs::write(
        slice.join("memory.peak"),
        format!("{}\n", (3_u64 << 30) + 1),
    )
    .unwrap();
    let slice = unit(folder.path(), on_none, 42);
    fs::write(slice.join("memory.current"), format!("{}\n", 512 << 20)).unwrap();
    let table = Arc::new(Mutex::new("card-a, 200.5, 60\n"));
    let shown = table.clone();
    let mut sampler = Sampler::reading(folder.path(), move || {
        Some(Cards::of(&shown.lock().unwrap(), "card-a, 41, 2048\n"))
    });
    let from = rig.node.now();
    assert!(sampler.look(Moment(from), period_ms, &running));
    let early = Moment(from + period_ms - 1);
    assert!(!sampler.look(early, period_ms, &running), "a period apart");
    *table.lock().unwrap() = "card-a, 310, [N/A]\n";
    assert!(sampler.look(Moment(from + period_ms), period_ms, &running));
    rig.later(period_ms);

    // A report that is refused loses nothing: the next one carries the same samples. Only the machine reports.
    let told = Reported::new(rig.sample(&running), sampler.take());
    assert_eq!(told.sampled.as_ref().map(Vec::len), Some(2));
    let by_the_owner = frame(&forms, REPORT, &told);
    let refusal = refused(rig.home.owner_frame(REPORT, by_the_owner, world()));
    assert_eq!(refusal.word, WRONG_MACHINE);
    sampler.give_back(told.sampled.unwrap());
    let told = Reported::new(rig.sample(&running), sampler.take());
    let report = frame(&forms, REPORT, &told);
    let (_, receipt) = done(rig.node.owner_frame(REPORT, report, world()), &REPORT);
    assert_eq!(receipt.actor, Holder::machine(node));
    assert!(sampler.take().is_empty(), "what was told is not told again");

    // With nothing sampled the report is the sample's own bytes, and a tail that does not read is refused.
    let sample = rig.sample(&running);
    let mut plain = postcard::to_allocvec(&sample).unwrap();
    let unsampled = Reported::new(sample, Vec::new());
    assert_eq!(postcard::to_allocvec(&unsampled).unwrap(), plain);
    plain.push(7);
    let torn = ActInput {
        args: plain,
        ..ActInput::default()
    };
    let refusal = refused(rig.node.owner_frame(REPORT, torn, world()));
    assert_eq!(refusal.word, words::INPUT_UNREADABLE);

    rig.serve();
    rig.scope
        .end(node, on_a_card, words::EXITED, Some(0), 8_000);
    rig.serve();
    rig.place();

    // A note goes in as JSON too, and has no place for a name of its author's own choice.
    let note = NoteArgs {
        order: orders[0],
        attempt: Some(1),
        about: NoteAbout::Outcome,
        text: "loss 0.1".into(),
        replay: id("r1"),
    };
    let mut forged = json!(note);
    forged["author"] = json!(Holder::machine(node));
    let forged = forms.args(&NOTE, &forged.to_string(), None).unwrap();
    assert!(forged.is_err());
    let noted = rig.home.owner_frame(NOTE, frame(&forms, NOTE, &note), a);
    let NoteRef { note: noted } = decode(&done(noted, &NOTE).0);

    // Home tells it all, with what nobody could read as null.
    let nothing_asked = forms.args(&HISTORY, "{}", None).unwrap().unwrap();
    let default = postcard::to_allocvec(&HistoryAsk::default()).unwrap();
    assert_eq!(nothing_asked, default);
    let ask = frame(&forms, HISTORY, &merged());
    let (output, _) = done(rig.home.owner_frame(HISTORY, ask, world()), &HISTORY);
    let page = forms.output(&HISTORY, &output).unwrap();
    let entry = |event: Id| -> &Json {
        let entries = page["entries"].as_array().unwrap();
        let found = entries
            .iter()
            .find(|one| one["at"]["event"] == json!(event));
        &found.expect("the history tells it")["what"]
    };
    let ended = &entry(on_a_card)["Run"];
    let measured = json!({
        "peaks": { "ram_mib": 3_073, "vram_mib": 2_048, "power_mw": 310_000, "temperature_c": 60 },
        "samples": 2,
        "first": from,
        "last": from + 2_000,
        "period_ms": 2_000,
        "covered_ms": 4_000,
    });
    assert_eq!(ended["measured"], measured);
    assert_eq!(
        (&ended["end"]["exit"], &ended["covered_permille"]),
        (&json!(0), &json!(500))
    );
    let goes_on = &entry(on_none)["Run"];
    let peaks =
        json!({ "ram_mib": 512, "vram_mib": null, "power_mw": null, "temperature_c": null });
    assert_eq!(goes_on["measured"]["peaks"], peaks);
    assert_eq!(
        (&goes_on["end"], &goes_on["covered_permille"]),
        (&Json::Null, &Json::Null)
    );
    let told = &entry(noted)["Note"];
    assert_eq!(
        (&told["about"], &told["text"]),
        (&json!("Outcome"), &json!("loss 0.1"))
    );
}
