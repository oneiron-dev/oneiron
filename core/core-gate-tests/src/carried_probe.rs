//! Need G34 (carried calls): doors of a forward over a carry session, through the real Gate on a rooted vault in a
//! folder (fixtures in `crate::carried_call`).

mod forward {
    use crate::carried_call::{Ask, ask, home, installed, noted, of, owner_runs, written};
    use crate::g1::{at, call_signed_at, done, never_asks, second_person};
    use core_base::register::Name;
    use core_decls::grant::Holder;
    use core_pack_api::ActInput;

    /// Design part e: the core's own direct-only list, as the Gate's table of verbs holds it: every write that
    /// appends a signed act, changes a Grant, a mode row, a pack, a person, a Setting or a roster, and every erase;
    /// a read of the same notions is not on it.
    #[test]
    fn the_cores_writes_that_sign_or_change_power_are_direct_only_and_its_reads_are_not() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let gate = installed(&dir);
        let read = gate.read_state(at(2_000));
        let direct_only = |verb: &str| read.verbs.get(&Name::parse(verb).expect("a verb name")).unwrap_or_else(|| panic!("{verb} is in the table")).entry.direct_only;
        for verb in ["grant.give", "grant.take_back", "checkin.write_mode_row", "pack.give_grant", "people.invite", "vault.hand_root_on", "setting.set", "scope.make_room", "project.revise", "memory.erase", "secret.reveal"] {
            assert!(direct_only(verb), "{verb} is direct-only");
        }
        for verb in ["grant.show", "setting.read", "people.read", "target.write"] {
            assert!(!direct_only(verb), "{verb} is not direct-only");
        }
    }

    /// Correction 6 (money): a forward whose frame names a payer line and an amount is refused
    /// `gate.carry_payer_not_bound`: a forward pays only from the line of the session's place.
    #[test]
    fn a_forward_that_names_a_payer_or_an_amount_is_refused() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let mut gate = installed(&dir);
        let payer = core_base::fingerprint::Id::of(core_base::fingerprint::Purpose::new("test.gate.carried_call"), &[b"a line of the caller's"]);
        owner_runs(&mut gate, "start", b"buy", Ask { payer: Some(payer), amount: Some(5), ..ask("target.buy", b"buy") }, 2_000);
        assert_eq!(noted(&gate, b"buy").as_deref(), Some("gate.carry_payer_not_bound|true"));
        assert_eq!(written(&gate, b"buy"), None);
    }

    /// The confused deputy stays shut (probe 6 kept for a forward): Bob may start the relay's run but holds no
    /// power of the target's; his forward is judged on his own power and refused by Grant's word.
    #[test]
    fn a_callers_forward_is_judged_on_the_callers_own_power() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let mut gate = installed(&dir);
        let (bob, device, key) = second_person(&mut gate);
        let give = core_grant::fold::Give {
            holder: Holder::person(bob),
            role: None,
            powers: [of("relay", "start")].into_iter().collect(),
            reach: core_grant::Reach::At(home()),
            kind: core_grant::GrantKind::Ordinary,
            line_maxima: Default::default(),
            widens: None,
        };
        done(crate::g1::call(&mut gate, "give bob the relay", "grant.give", &give, crate::open::vault_place(), at(1_500)));
        never_asks(&mut gate, bob, core_checkin::classes::REVERSIBLE_WORK, at(1_510));
        let args = postcard::to_allocvec(&(b"deputy".to_vec(), ask("target.write", b"deputy"))).expect("a test value encodes");
        done(call_signed_at(&mut gate, &device, &key, "bob starts", &of("relay", "start"), ActInput { args, ..ActInput::default() }, home(), at(2_000)));
        let _ = gate.tick(at(2_010), crate::tick::TickBudget::default());
        assert_eq!(noted(&gate, b"deputy"), Some(format!("{}|true", core_grant::words::MISSING_POWER)));
        assert_eq!(written(&gate, b"deputy"), None);
    }
}
