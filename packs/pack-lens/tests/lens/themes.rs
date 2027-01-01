use core_pack_api::SettingsInForce;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::Value::{Bool, Text};
use core_pack_api::rows::scope::Moment;
use pack_lens::forms::{AvatarIdentity, RenderArgs, Rendered, Slot, ViewerOverride};
use pack_lens::wire::atom::{LensAtom, LensText};
use pack_lens::wire::bounds::LensLimits;
use pack_lens::wire::generated_ui::*;
use pack_lens::wire::wire_ids::LensRenderId;
use pack_lens::{keys, verbs};
use proofs_host::{Build, Vault, log_place, refused};
use serde_json::{Value, json};

const APRIL: Moment = Moment(1_743_465_600_000); // 2025-04-01 00:00 UTC

fn chart() -> GeneratedUiRender {
    let mut root = super::set_up::component(
        "chart",
        "lens_atom_kit",
        "Chart",
        json!({
            "label":"Rain","width":80,"height":40,"color":"token:accent","values":[5,3]
        }),
    );
    root.fallback_text = LensText::new("Rain: 5, 3").unwrap();
    let initial =
        serde_json::from_value(json!({"dragging":{"type":"bool","value":false}})).unwrap();
    GeneratedUiCard::interactive(
        LensRenderId::new("weather").unwrap(),
        GeneratedLens::new(root).unwrap(),
        Vec::new(),
        initial,
    )
    .unwrap()
    .render()
    .unwrap()
}

fn worn(value: Value) -> SettingsInForce {
    [
        (keys::THEME_WORN, Text(value.to_string())),
        (keys::THEME_SEASONAL_MODE, Text("off".into())),
    ]
    .into()
}

#[test]
fn pins_override_milestones_and_calendar_without_resetting_a_drag() {
    let mut provider = ThemeProvider::default();
    let mut settings = SettingsInForce::new();
    let resolve = |p: &ThemeProvider, s: &SettingsInForce| p.resolve(s, APRIL).unwrap();
    let milestone = ThemeSignal::Milestone("agent.first-bloom".into());
    provider.rules.push(ThemeRule {
        input: milestone.clone(),
        equals: "yes".into(),
        overlay: "Folio".into(),
    });
    provider.overlays.insert(
        "Folio".into(),
        serde_json::from_value(json!({
            "components":{"chart":"archival-folio"}
        }))
        .unwrap(),
    );
    // No signal yet: the fallback is the viewer's calendar at this instant.
    let north = resolve(&provider, &settings);
    assert_eq!(north.choice, ThemeChoice::Calendar("Sakura".into()));
    settings.insert(keys::THEME_HEMISPHERE, Text("south".into()));
    assert_eq!(resolve(&provider, &settings).choice, ThemeChoice::Worn);
    provider.calendar.push(CalendarEntry {
        locale: "en-AU".into(),
        hemisphere: "south".into(),
        month: 4,
        overlay: "Safelight".into(),
    });
    settings.insert(keys::THEME_CALENDAR_LOCALE, Text("en-AU".into()));
    assert_eq!(resolve(&provider, &settings).public.variant, "Darkroom");
    provider.signals.insert(milestone.clone(), "yes".into());
    let signal = resolve(&provider, &settings);
    assert_eq!(
        signal.choice,
        ThemeChoice::Signal(milestone, "Folio".into())
    );
    assert_eq!(
        signal.public.components.chart.as_deref(),
        Some("archival-folio")
    );
    settings.insert(keys::THEME_SEASONAL_MODE, Text("pin".into()));
    settings.insert(keys::THEME_SEASONAL_PIN, Text("Hourlight-night".into()));
    let night = resolve(&provider, &settings);
    assert_eq!(night.choice, ThemeChoice::Pin("Hourlight-night".into()));
    assert_eq!(night.public.tokens["--oi-texture"], "shikishi");
    assert_eq!(night.public.tokens["--oi-accent"], "#C97B84");
    assert_eq!(night.public.ornaments["thread"], "gold");
    settings.insert(keys::THEME_SEASONAL_MODE, Text("off".into()));
    assert_eq!(resolve(&provider, &settings).public.variant, "Day");
    let mut surface = GeneratedUiSurfaceCapabilities::all_atom_kit();
    let mut mount = chart().with_theme(night);
    assert_eq!(
        mount.renderer_for_atom(&mut surface, &mount.render.nodes[0].atom),
        Some("watercolour-wash")
    );
    let drag = GeneratedUiStatePatch::Replace {
        path: "/$state/dragging".into(),
        value: SelfUiStateValue::Bool(true),
    };
    mount.render.state =
        apply_generated_ui_state_patch(&mount.render.state, &mount.render.state, &[drag]).unwrap();
    let before = mount.render.clone();
    let id = mount.mount_id().clone();
    let anchors: Vec<_> = mount.block_anchors().cloned().collect();
    let old = mount.theme.tokens.clone();
    let patch = mount.change_theme(north).unwrap();
    assert_eq!(
        serde_json::to_value(&patch).unwrap()["type"],
        "theme.changed"
    );
    assert_eq!(mount.theme.variant, "Sakura");
    assert_eq!(
        mount.renderer_for_atom(&mut surface, &mount.render.nodes[0].atom),
        Some("precision-studio")
    );
    assert_eq!(
        patch.tokens["--oi-components-chart"].as_deref(),
        Some("precision-studio")
    );
    assert_eq!(patch.tokens["--oi-ornament-thread"], None);
    for key in old.keys().chain(mount.theme.tokens.keys()) {
        assert!(key.starts_with("--oi-"));
        assert_eq!(
            patch.tokens.contains_key(key),
            old.get(key) != mount.theme.tokens.get(key)
        );
    }
    settings.insert(keys::THEME_SEASONAL_MODE, Text("pin".into()));
    settings.insert(keys::THEME_SEASONAL_PIN, Text("Sakura".into()));
    let same = resolve(&provider, &settings);
    assert_eq!(same.choice, ThemeChoice::Pin("Sakura".into()));
    assert!(mount.change_theme(same).is_none());
    assert_eq!(mount.render, before);
    assert_eq!(mount.mount_id(), &id);
    assert!(mount.block_anchors().eq(&anchors));

    for (seed, variant) in [
        ("Tea Paper", "Day"),
        ("Lamplight", "Lamplight"),
        ("Safelight", "Darkroom"),
        ("Hourlight-dawn", "Dawn"),
        ("Hourlight-noon", "Noon"),
        ("Hourlight-dusk", "Dusk"),
        ("Hourlight-night", "Hearthlight"),
    ] {
        let theme = resolve(&provider, &worn(json!({"seed":seed})));
        assert_eq!(theme.public.variant, variant);
        let expected = if seed.starts_with("Hourlight") {
            "watercolour-wash"
        } else {
            "precision-studio"
        };
        assert_eq!(theme.public.components.chart.as_deref(), Some(expected));
    }
    let mut custom = worn(json!({
        "vault":{"components":{"card":"paper-cut","chart":"archival-folio"}},
        "world":{"components":{"divider":"rule"}},
        "project":{"components":{"map":"atlas"}},
        "person":{"components":{"chart":"inked"}},
        "variation":{"components":{"empty_state":null}},
        "device_accessibility":{"components":{"divider":"bold"}}
    }));
    let mixed = resolve(&provider, &custom);
    assert_eq!(mixed.public.components.chart.as_deref(), Some("inked"));
    assert_eq!(mixed.public.components.card.as_deref(), Some("paper-cut"));
    assert_eq!(mixed.public.components.extra["map"], "atlas");
    assert_eq!(mixed.origins["components.chart"].layer, ThemeLayer::Person);
    assert!(mixed.origins["components.empty_state"].cleared);
    assert_eq!(mixed.public.components.empty_state, None);
    let cleared = resolve(
        &provider,
        &worn(json!({
            "world":{"components":{"chart":"inked"}},
            "project":{"components":{"chart":null}}
        })),
    );
    assert_eq!(cleared.public.components.chart, None);
    assert!(cleared.origins["components.chart"].cleared);
    custom.remove(&keys::THEME_SEASONAL_MODE);
    let seasonal = resolve(&provider, &custom);
    assert_eq!(
        seasonal.origins["components.chart"].layer,
        ThemeLayer::Overlay("Folio".into())
    );
    assert_eq!(seasonal.public.components.divider.as_deref(), Some("bold"));
}

fn about() -> RenderArgs {
    crate::set_up::render_slot(Slot {
        pack: pack_lens::PACK,
        view: pack_lens::builtin::VIEW_ABOUT.into(),
    })
}

#[test]
fn stock_overlays_meet_contrast_profiles_on_every_seed() {
    let provider = ThemeProvider::default();
    for seed in provider.overlays.keys() {
        let mut settings = worn(json!({"seed":seed}));
        settings.insert(keys::THEME_SEASONAL_MODE, Text("pin".into()));
        for pin in provider.overlays.keys() {
            settings.insert(keys::THEME_SEASONAL_PIN, Text(pin.clone()));
            for profile in ["standard", "colorblind_safe", "high"] {
                settings.insert(keys::THEME_CONTRAST_PROFILE, Text(profile.into()));
                let theme = provider
                    .resolve(&settings, APRIL)
                    .unwrap_or_else(|err| panic!("{pin} over {seed} ({profile}): {err}"));
                assert_eq!(theme.choice, ThemeChoice::Pin(pin.clone()));
            }
        }
    }

    let declaration = pack_lens::declaration();
    let mut vault = Vault::open(Build::default().with_pack(declaration.clone(), pack_lens::body()));
    vault.install(&declaration);
    let seed = json!({"seed":"Safelight"});
    vault.put_setting(keys::THEME_WORN, Text(seed.to_string()));
    vault.put_setting(keys::THEME_SEASONAL_MODE, Text("pin".into()));
    vault.put_setting(keys::THEME_SEASONAL_PIN, Text("Lamplight".into()));
    let drawn: Rendered = vault.owner(verbs::RENDER, &about(), log_place());
    let theme = drawn.isolated_theme().unwrap();
    assert_eq!(theme.variant, "Lamplight");
    assert_eq!(theme.tokens["--oi-surface"], "#F9E9CF");
    assert_eq!(theme.tokens["--oi-accent"], "#9E4F22");
}

#[test]
fn private_theme_and_etag_stay_with_the_viewer() {
    let mut vault = Vault::open(Build::default());
    let owner = vault.owner_person();
    let mut provider = ThemeProvider::default();
    let avatar = serde_json::from_value(json!({"cast":"override-cast","variant":"local"})).unwrap();
    let viewer = ViewerOverride {
        nickname: Some("nickname-sentinel".into()),
        avatar: Some(avatar),
    };
    provider
        .viewers
        .insert(owner.0, [("light".into(), viewer)].into());
    let body = pack_lens::body().with_theme_provider(provider);
    vault.build = Build::default().with_pack(pack_lens::declaration(), body);
    vault.reopen();
    vault.install(&pack_lens::declaration());
    let place = log_place();
    let member = vault.let_in("guest", Some(place));
    let layers = json!({"seed":"Hourlight-night", "person":{
        "style":{"brush":"old", "reference":"location-sentinel"},
        "styleDelta":{"brush":"private-brush"},
        "avatars":{"paper":[
            {"cast":"cast-sentinel","variant":"spring","season":"spring",
             "accessories":["pin-sentinel"],"animations":["blink"]},
            {"cast":"cast-sentinel","variant":"summer","season":"summer"}]
        }
    }});
    vault.put_setting(keys::THEME_WORN, Text(layers.to_string()));
    vault.put_setting(keys::THEME_SEASONAL_MODE, Text("off".into()));
    let mut args = about();
    let private: Rendered = vault.owner(verbs::RENDER, &args, place);
    assert!(!private.render.is_empty() && private.not_modified.is_none());
    let wire = postcard::to_allocvec(&private).unwrap();
    assert_eq!(postcard::from_bytes::<Rendered>(&wire).unwrap(), private);
    args.if_none_match = Some(private.etag.clone().unwrap());
    let hit: Rendered = vault.owner(verbs::RENDER, &args, place);
    assert_eq!(hit.not_modified, Some(true));
    assert!(hit.render.is_empty() && hit.reads.is_empty());
    assert_eq!(hit.etag, private.etag);
    let public: Rendered = vault.done_by(Some(member.key), verbs::RENDER, &args, place);
    assert!(public.not_modified.is_none() && !public.render.is_empty());
    assert_ne!(public.etag, private.etag);
    assert!(!public.render.contains("privateTheme"));
    let isolated = serde_json::to_string(&private.isolated_theme().unwrap()).unwrap();
    for marker in [
        "cast-sentinel",
        "nickname-sentinel",
        "location-sentinel",
        "private-brush",
        "pin-sentinel",
        "override-cast",
    ] {
        assert!(private.render.contains(marker), "{marker}");
        assert!(!public.render.contains(marker), "{marker}");
        assert!(!isolated.contains(marker));
    }
    assert_eq!(
        public.isolated_theme().unwrap(),
        private.isolated_theme().unwrap()
    );
    assert_eq!(public.fingerprint, private.fingerprint);
    let details: Value = serde_json::from_str(&private.render).unwrap();
    assert_eq!(details["privateTheme"]["style"]["brush"], "private-brush");
    assert_eq!(
        details["privateTheme"]["avatars"]["paper"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(GeneratedUiRender::decode_json(&public.render).is_ok());
}

#[test]
fn matching_avatar_names_show_their_origins() {
    let local = AvatarIdentity {
        handle: "cloud".into(),
        name: "Cloud".into(),
        origin: "home".into(),
        external: false,
    };
    let visitor = AvatarIdentity {
        origin: "visitor-studio".into(),
        external: true,
        ..local.clone()
    };
    let roster = [local.clone(), visitor.clone()];
    assert!(avatar_label(&visitor, &roster, Some("Cloud")).contains("visitor-studio"));
    assert!(avatar_label(&local, &roster, None).contains("home"));
}

#[test]
fn quiet_or_reduced_motion_freezes_the_drawing_and_preserves_the_chart() {
    let mut provider = ThemeProvider::default();
    let surface = GeneratedUiSurfaceCapabilities::all_atom_kit();
    let svg = r#"<svg><circle r="4">
        <animate attributeName="opacity" from="0" to="1" dur="1s"/>
        </circle></svg>"#;
    let drawing = lower_svg_to_drawing(svg, "Cloud", &LensLimits::SEED).unwrap();
    let motion: GeneratedUiComponentAtom = serde_json::from_value(json!({
        "catalog":"lens_atom_kit","name":"Motion","props":{
            "label":"Cloud","color":"token:accent","width":80,"height":40,"drawing":drawing
        }
    }))
    .unwrap();
    let base = worn(json!({}));
    let solve = |settings: &SettingsInForce| provider.resolve(settings, APRIL).unwrap();
    let mut mounted = chart().with_theme(solve(&base));
    let normal = mounted.theme.tokens.clone();
    let moving = mounted.component_inputs(&surface, &motion).unwrap();
    assert_eq!(moving["drawing"]["motion"].as_array().unwrap().len(), 1);
    for key in [keys::THEME_QUIET_FOCUS, keys::THEME_REDUCED_MOTION] {
        let mut quiet = base.clone();
        quiet.insert(key, Bool(true));
        mounted.change_theme(solve(&quiet));
        let still = mounted.component_inputs(&surface, &motion).unwrap();
        assert_eq!(still["drawing"]["motion"], json!([]));
        assert_eq!(still["drawing"]["nodes"], moving["drawing"]["nodes"]);
        assert_eq!(still["label"], "Cloud");
        let LensAtom::Component(chart) = &mounted.render.nodes[0].atom else {
            panic!("chart lowered")
        };
        assert_eq!(
            mounted.component_inputs(&surface, chart).unwrap()["values"],
            json!([5, 3])
        );
        assert_eq!(
            mounted.render.fallback_text,
            LensText::new("Rain: 5, 3").unwrap()
        );
        for token in [
            "--oi-focus",
            "--oi-selection",
            "--oi-accent",
            "--oi-text",
            "--oi-surface",
        ] {
            assert_eq!(mounted.theme.tokens[token], normal[token]);
        }
    }
    let dark = json!({"look":{"text":"#FFF9EE"}});
    let broken = worn(json!({"device_accessibility":dark}));
    assert!(
        provider
            .resolve(&broken, APRIL)
            .unwrap_err()
            .to_string()
            .contains("WCAG")
    );
    let fixed = worn(json!({"world":dark,"variation":{"look":{"text":"#000000"}}}));
    assert_eq!(solve(&fixed).public.tokens["--oi-text"], "#000000");
    provider.overlays.insert(
        "Flat".into(),
        serde_json::from_value(json!({
            "look":{"series":{"markers":["dot","dot","dot"]}}
        }))
        .unwrap(),
    );
    let invalid = [
        (keys::THEME_SEASONAL_MODE, Text("pin".into())),
        (keys::THEME_SEASONAL_PIN, Text("Flat".into())),
        (keys::THEME_CONTRAST_PROFILE, Text("colorblind_safe".into())),
    ]
    .into();
    let error = provider.resolve(&invalid, APRIL).unwrap_err();
    assert!(error.to_string().contains("color-blind"));
}

#[test]
fn only_authorized_changes_reach_the_viewer_and_revocation_masks_the_next_read() {
    let declaration = pack_lens::declaration();
    let mut vault = Vault::open(Build::default().with_pack(declaration.clone(), pack_lens::body()));
    vault.install(&declaration);
    let place = log_place();
    let reader = vault.let_in("reader", Some(place));
    let outsider = vault.let_in("outsider", None);
    let holder = Holder::person(reader.person);
    let draw =
        |v: &mut Vault| -> Rendered { v.done_by(Some(reader.key), verbs::RENDER, &about(), place) };
    let seed = draw(&mut vault);
    let theme = seed.isolated_theme().unwrap();
    assert_eq!(theme.components.chart.as_deref(), Some("precision-studio"));
    assert!(!theme.frozen());
    assert_eq!(theme.tokens["--oi-contrast-profile"], "standard");
    assert_eq!(theme.sound_haptics, "off");
    assert!(!theme.ornaments.is_empty());
    assert!(!seed.render.contains("privateTheme"));
    let layers = json!({"vault":{"components":{"chart":"inked"}},
        "person":{"components":{"divider":"bold"},"style":{"medium":"secret-ink"},
        "avatars":{"a":[{"cast":"secret-cast","variant":"noon"}]}}});
    let worn = layers.to_string();
    let settings = [
        (keys::THEME_WORN, "", worn.as_str()),
        (keys::THEME_SEASONAL_MODE, "auto_calendar", "pin"),
        (keys::THEME_SEASONAL_PIN, "", "Sakura"),
        (keys::THEME_CALENDAR_LOCALE, "en-US", "en-AU"),
        (keys::THEME_HEMISPHERE, "north", "south"),
        (keys::THEME_CONTRAST_PROFILE, "standard", "high"),
        (keys::THEME_SOUND_HAPTICS, "off", "haptics"),
    ]
    .map(|(key, default, value)| (key, Text(default.to_owned()), Text(value.to_owned())));
    let flags = [
        (keys::THEME_QUIET_FOCUS, Bool(false), Bool(true)),
        (keys::THEME_REDUCED_MOTION, Bool(false), Bool(true)),
        (keys::THEME_ORNAMENTS, Bool(true), Bool(false)),
    ];
    let mut previous = theme;
    for (key, default, value) in settings.into_iter().chain(flags) {
        let declared = declaration.keys.iter().find(|k| k.name == key).unwrap();
        assert_eq!(declared.default, default);
        let denied = vault.set_signed(Some(outsider.key), key.clone(), value.clone());
        assert_eq!(refused(denied).word, core_grant::words::MISSING_POWER);
        let before = draw(&mut vault).isolated_theme().unwrap();
        assert_eq!(before, previous);
        vault.put_setting(key.clone(), value);
        let after = draw(&mut vault).isolated_theme().unwrap();
        if key == keys::THEME_WORN {
            assert_eq!(before.components.chart.as_deref(), Some("precision-studio"));
            assert_eq!(after.components.chart.as_deref(), Some("inked"));
            assert_eq!(after.components.divider.as_deref(), Some("bold"));
        }
        if key == keys::THEME_SEASONAL_PIN {
            assert_ne!(before.variant, "Sakura");
            assert_eq!(after.variant, "Sakura");
        }
        previous = after;
    }
    let masked = draw(&mut vault);
    let prefs = masked.isolated_theme().unwrap();
    assert_eq!(prefs.tokens["--oi-contrast-profile"], "high");
    assert!(prefs.reduced_motion && prefs.quiet_focus);
    assert_eq!(prefs.sound_haptics, "haptics");
    assert!(prefs.ornaments.is_empty());
    assert!(!masked.render.contains("secret-"));
    let power = core_pack_api::act_power_name(verbs::RENDER.as_str()).unwrap();
    assert!(
        !vault
            .act_power_judgement(&verbs::RENDER, holder, place)
            .is_allowed()
    );
    let grant = vault.grant(holder, None, std::slice::from_ref(&power), Reach::At(place));
    let allowed = vault
        .act_power_judgement(&verbs::RENDER, holder, place)
        .into_result()
        .unwrap();
    assert_eq!(allowed.power, power);
    let unmasked = draw(&mut vault);
    assert!(unmasked.render.contains("secret-ink"));
    assert!(unmasked.render.contains("secret-cast"));
    assert_eq!(unmasked.isolated_theme().unwrap(), prefs);
    vault.take_back(grant);
    assert!(!draw(&mut vault).render.contains("secret-"));
}
