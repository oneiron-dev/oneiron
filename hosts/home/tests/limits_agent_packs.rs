//! Nothing is limited until somebody sets a limit (row limits-not-set-in-agent-packs). On a scratch vault with nothing
//! set a lead writes its 41st report line and its 201st message of a day through the kit's own pieces, and a promise of
//! ten thousand bytes is taken. A number the Owner sets holds as soon as he has set it.
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::{AbsentEnd, KeyDecl, Value as Setting};
use core_pack_api::rows::scope::{Moment, Place};
use pack_commitments::forms::{
    Birth, BirthKind, Content, Made, MakeArgs, Party, PartyKind, Promise, PromiseRef, PromiseSeen,
    Schedule, Stated, Strength,
};
use proofs_host::kit::Kit;
use proofs_host::program::{Seat, tagged, text, with};
use proofs_host::{Build, Vault, refused};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The lead kit's budgets and paces.
const LEAD: &str = "talk.lead.defaults";

/// Every number of the row that starts not set. The home links neither pack-room-participation nor pack-tagging: their
/// own tests hold theirs.
const NOT_SET: [&str; 52] = [
    "health.cards.read_limit",
    "loop.reply.kept_bytes_max",
    "loop.console.inline_bytes",
    "loop.try.wrap_after_ms",
    "artifacts.carry.offers",
    "artifacts.briefing.max_bytes",
    "artifacts.export.name_max_bytes",
    "artifacts.export.media_type_max_bytes",
    "volume.question.max_names",
    "volume.outcome.horizon_seconds",
    "extract.speakers",
    "coach.distill.sessions",
    "commitments.text_max",
    "commitments.reference_max",
    "commitments.schedule_text_max",
    "critic.ref_bytes_max",
    "critic.id_bytes_max",
    "critic.flaw_kind_bytes_max",
    "critic.lens_bytes_max",
    "critic.edit_bytes_max",
    "dreamer.wake.wrap_after_ms",
    "dreamer.wake.land_ms",
    "dreamer.stewardship.reminder.quoted_chars",
    "dreamer.stewardship.reminder.wording_bytes",
    "resolve.recheck.turns_per_run",
    "keepsake.stated_bytes",
    "lens.text_max",
    "lens.token_max",
    "lens.prop_expression_depth",
    "lens.ref.snippet_chars",
    "lensadopt.intent_text_max",
    "notes.auto.min_chars",
    "persona.kit.room",
    "persona.kit.cases",
    "persona.kit.exchanges",
    "savedquery.filter.text_max_bytes",
    "seatattach.ended_kept",
    "skills.fit.analysis_bytes",
    "standq.ask.deadline",
    "standq.ask.neighbour_scan",
    "standq.ask.source_bytes",
    "talk.stream.idle_after",
    "talk.turn.addressed_max",
    "talk.turn.parts_max",
    "talk.stream.parts_max",
    "talk.read.room_page_max",
    "views.section.reason_bytes",
    "plan.shape.models_max",
    "plan.ref_bytes_max",
    "plan.cut.line_bytes_max",
    "plan.cut.brief_bytes_max",
    "plan.cut.read_first_max",
];

/// The Owner sets one budget of the lead kit's map.
fn set_budget(kit: &Kit, group: &str, name: &str, most: u64) {
    let mut map = kit.setting(LEAD);
    map[group][name] = json!(most);
    kit.set(LEAD, tagged(&map));
}

#[test]
fn a_lead_writes_its_41st_report_line_until_the_owner_sets_fewer() {
    let kit = Kit::new("reports", &["notes", "talk"]);
    let seats = ["lead", "reader", "carrier"];
    let [lead, reader, carrier] = seats.map(|label| kit.member_seat(label));
    let lane = kit.scope(&[&lead, &carrier]);
    let desk = kit.scope(&[&carrier, &reader]);
    let source = json!({"vault": kit.status["vault"], "lead": lead.id});
    let profile = json!({"source": with(&lane, source),
        "desk": with(&desk, json!({"to": reader.id}))});
    let report = |day: &str, lines: usize| {
        // Seven lines stand beside the things it moved.
        let moved = (7..lines).map(|tray| format!("Sowed tray {tray}"));
        let input = json!({"kind": "report", "from": lead.id, "to": reader.id, "day": day,
            "action": "Water the trays by noon", "moved": moved.collect::<Vec<_>>()});
        let note = kit.filed(&lead, &lane["place"], "request", &input);
        let frame = kit.request(&lead, &lane, &note, &kit.setting(LEAD), &input);
        kit.run(&carrier, "report", &profile, &frame)
    };
    let written = report("2026-12-19", 41).is("done");
    let note = json!({"note": written.refs[0]});
    let view = kit.owner_at(&desk["place"], "notes.brief.view", note);
    assert_eq!(text(&view["text"]).lines().count(), 41);

    set_budget(&kit, "desk", "report_lines_per_day", 40);
    report("2026-12-20", 41)
        .refused()
        .because("refused", "over-limit");
    report("2026-12-20", 40).is("done");
}

/// The day's 200 messages before the one under proof stand in the broker's journal, written with its key in the form
/// its piece writes them: each run of the piece reads the whole journal, so 201 runs would read it 201 times.
#[test]
fn a_lead_writes_its_201st_message_of_a_day_until_the_owner_sets_fewer() {
    let kit = Kit::new("bus", &["notes", "talk"]);
    let seats = ["broker", "lead", "helper"];
    let [broker, lead, helper] = seats.map(|label| kit.member_seat(label));
    let member = |seat: &Seat, role: &str, assistants: Value| {
        let [inbox, delivery] = [(); 2].map(|()| kit.scope(&[&broker, seat]));
        json!({"role": role, "assistants": assistants, "inbox": inbox, "delivery": delivery})
    };
    let mut roster = json!({});
    roster[text(&lead.id)] = member(&lead, "lead", json!([helper.id]));
    roster[text(&helper.id)] = member(&helper, "assistant", json!([]));
    let profile = json!({"broker": broker.id, "seat": broker.id, "revision": "profile-1", "roster": roster,
        "journal": kit.scope(&[&broker]), "deny": [], "line_prefix": []});
    let send = |input: Value| {
        let inbox = &roster[text(&lead.id)]["inbox"];
        let note = kit.filed(&lead, &inbox["place"], "bus-in", &input);
        let frame = kit.request(&lead, inbox, &note, &kit.setting(LEAD), &input);
        kit.run(&broker, text(&input["kind"]), &profile, &frame)
    };
    let task = json!({"id": "ask", "kind": "delegate", "to": helper.id, "title": "Seeds",
        "text": "Count the seedlings in tray 2", "part": 1, "parts": 1});
    let asked = json!({"note": send(task).is("done").refs[0]});
    let delivery = &roster[text(&helper.id)]["delivery"]["place"];
    let view = kit.owner_at(delivery, "notes.brief.view", asked);
    let asked: Value = serde_json::from_str(text(&view["text"])).unwrap();
    for nth in 1..=200 {
        let event = format!("message {nth}");
        let sent = json!({"actor": lead.id, "kind": "reply", "event": event, "order": nth + 1});
        kit.filed(&broker, &profile["journal"]["place"], "bus-journal", &sent);
    }
    let message = |id: &str| {
        let reply = json!({"id": id, "kind": "reply", "to": helper.id, "re": asked["id"],
            "text": "Tray 3 too", "part": 1, "parts": 1});
        send(reply)
    };
    message("the 201st").is("done");

    set_budget(&kit, "bus", "messages_per_day", 200);
    message("the 202nd")
        .refused()
        .because("refused", "over-limit");
}

#[test]
fn a_commitment_of_ten_thousand_bytes_is_taken_until_the_owner_sets_a_smaller_size() {
    use pack_commitments::{keys, verbs, words};
    let build = Build::default()
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(pack_commitments::declaration(), pack_commitments::body());
    let mut vault = Vault::open(build);
    vault.install(&pack_tasks::declaration());
    vault.install(&pack_commitments::declaration());
    let id = |name: &str| Id::of(Purpose::new("test.limits"), &[name.as_bytes()]);
    let home = Place::whole_world(id("home"));
    let due = Moment(vault.now() + 86_400_000);
    let promised = |said: &str| MakeArgs {
        promise: Promise {
            obligor: Party {
                kind: PartyKind::Owner,
                entity: id("the debtor"),
            },
            counterpart: id("the counterpart"),
            content: Content {
                text: said.into(),
                payload_ref: None,
            },
            schedule: Some(Schedule::Once { due }),
            strength: Strength::Commitment,
            stated: Stated::Open,
            birth: Birth {
                kind: BirthKind::SurfaceAction,
                reference: "surface/action/1".into(),
            },
            lead_seconds: None,
        },
        task: None,
        born_from: Vec::new(),
        extracted: false,
    };
    let tables = "Send the tide tables to the harbour. ".repeat(300);
    let whole = &tables[..10_000];
    let Made { promise, .. } = vault.owner(verbs::MAKE, &promised(whole), home);
    let kept: PromiseSeen = vault.owner(verbs::GET, &PromiseRef { promise }, home);
    assert_eq!(kept.value.content.text, whole);

    vault.put_setting(keys::TEXT_MAX, Setting::Int(8_192));
    let refusal = refused(vault.owner_answer(verbs::MAKE, &promised(whole), home));
    assert_eq!(refusal.word, words::TEXT_TOO_LONG);
    let _: Made = vault.owner(verbs::MAKE, &promised(&whole[..8_192]), home);
}

#[test]
fn every_number_of_the_row_starts_not_set_and_every_switch_on_its_free_side() {
    let home = host_home::linked::linked();
    let keys = home.compiled.iter().flat_map(|pack| &pack.keys);
    let keys: BTreeMap<&str, &KeyDecl> = keys.map(|key| (key.name.as_str(), key)).collect();
    let key = |name: &str| *keys.get(name).unwrap_or_else(|| panic!("no key {name}"));
    for name in NOT_SET {
        assert_eq!(key(name).default, Setting::Absent, "{name}");
        assert_eq!(key(name).absent, Some(AbsentEnd::Loosest), "{name}");
    }
    for (name, free) in [
        ("critic.outcome.needs_anchor", Setting::Bool(false)),
        ("slate.offer_never_ask", Setting::Bool(true)),
        ("lensadopt.adopt_layout_only", Setting::Bool(true)),
        ("lensadopt.select_own_proposal", Setting::Bool(true)),
        ("persona.case.accept_by", Setting::Text(String::new())),
        ("persona.seat.admit_without_verdict", Setting::Bool(true)),
        ("skills.admit.ask_on_more_needs", Setting::Bool(false)),
        (
            "skills.protected.agent_or_verdict_admit",
            Setting::Bool(true),
        ),
        ("skills.fit.advisory_ask", Setting::Bool(false)),
        ("tasks.open_to_take", Setting::Bool(true)),
    ] {
        assert_eq!(key(name).default, free, "{name}");
    }
}
