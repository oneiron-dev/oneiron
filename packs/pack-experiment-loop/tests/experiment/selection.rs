use crate::set_up::*;
use core_pack_api::decls::setting::Value;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::live_give_up::INCONCLUSIVE_GIVE_UP_PASSES;
use pack_experiment_loop::{keys, verbs};

#[test]
fn experiment_campaign_uses_parent_selection_and_live_give_up() {
    let mut bed = bed();
    bed.vault.put_setting(keys::PASS_MAX_STEPS, Value::Int(1));
    bed.cohort(CasePurpose::HeldOut, "one serving", 1);
    let campaign = bed.open_with_speed();
    let of = CampaignRef { campaign };
    let (dev, cases) = bed.cohort(CasePurpose::Development, "search", 2);
    bed.teaches(INCUMBENT, &cases, false, Some(0));
    // The older perfect answer is strictly dominated. The other two trade speed for quality.
    let slow = bed.fork(campaign, INCUMBENT, "slow");
    let accurate = bed.fork(campaign, INCUMBENT, "accurate");
    let fast = bed.fork(campaign, INCUMBENT, "fast");
    bed.teaches(slow.hash, &cases, true, Some(250_000));
    bed.teaches(accurate.hash, &cases, true, Some(500_000));
    bed.teaches(fast.hash, &cases[..1], true, Some(MILLION));
    bed.teaches(fast.hash, &cases[1..], false, Some(MILLION));
    for candidate in [slow, accurate, fast] {
        bed.measured_and_ready(candidate, dev);
    }
    let first: Selection = bed.vault.owner(verbs::SELECT, &of, home());
    assert_eq!(first.candidates[0].hash, accurate.hash);

    // A successful child adds evidence to the accurate branch. UCB now explores the less
    // sampled frontier branch, even though the equally unexplored slow one passes more cases.
    let child = bed.fork(campaign, accurate.hash, "another accurate answer");
    bed.teaches(child.hash, &cases, true, Some(100_000));
    let _: Measured = bed.vault.owner(verbs::MEASURE, &ScoreArgs { candidate: child, cohort: dev }, home());
    let next: Selection = bed.vault.owner(verbs::SELECT, &of, home());
    assert_eq!(next.candidates[0].hash, fast.hash);
    let pass: Advanced = bed.vault.owner(verbs::ADVANCE, &AdvanceArgs {}, home());
    assert_eq!((pass.confirmed, pass.owed), (1, 2));
    assert_eq!(bed.verdicts(fast).len(), 1);

    let lost = bed.fork(campaign, INCUMBENT, "always wrong and slower");
    let (cohort, cases) = bed.cohort(CasePurpose::Development, "lost", 8);
    bed.teaches(INCUMBENT, &cases, true, Some(MILLION));
    bed.teaches(lost.hash, &cases, false, Some(0));
    let measured: Measured = bed.vault.owner(verbs::MEASURE, &ScoreArgs { candidate: lost, cohort }, home());
    assert_eq!(measured.cases, INCONCLUSIVE_GIVE_UP_PASSES);
    assert!(measured.cases < cases.len() as u32);
    assert_eq!(bed.paired_cases(lost, &cases), u64::from(measured.cases));
    let selection: Selection = bed.vault.owner(verbs::SELECT, &of, home());
    let kept = selection.candidates.iter().find(|c| c.hash == lost.hash).unwrap();
    assert_eq!((kept.state, kept.reason), (CandidateStateWord::Pruned, Some(MarkReason::Lost)));
    let undone: CandidateState = bed.vault.owner(verbs::READY, &lost, home());
    assert_eq!(undone.state, CandidateStateWord::Made, "a partial measure cannot qualify");
}

#[test]
fn experiment_scoring_verdict_uses_paired_estimate_intervals() {
    let mut bed = bed();
    let campaign = bed.open();
    let (dev, _) = bed.cohort(CasePurpose::Development, "development", 1);
    let (cohort, cases) = bed.cohort(CasePurpose::Reference, "paired", 10);
    let steady = bed.fork(campaign, INCUMBENT, "steady");
    let noisy = bed.fork(campaign, INCUMBENT, "noisy");
    let losing = bed.fork(campaign, INCUMBENT, "losing");
    // Identical arm averages, even identical marginal distributions. Four gains and no losses
    // put the paired interval above zero; six gains and two losses leave zero inside it.
    bed.passes(INCUMBENT, &cases[..4]);
    bed.passes(steady.hash, &cases[..8]);
    bed.passes(noisy.hash, &cases[2..]);
    for (candidate, after, expected) in [
        (steady, 800_000, VerdictWord::Better),
        (noisy, 800_000, VerdictWord::Unknown),
        (losing, 0, VerdictWord::NotBetter),
    ] {
        bed.measured_and_ready(candidate, dev);
        let args = ScoreArgs { candidate, cohort };
        let confirmed = expose_and_confirm(&mut bed.vault, args);
        assert_eq!(confirmed.word, expected);
        let shown = &bed.verdicts(candidate)[0];
        let axis = &shown.axes[0];
        assert_eq!((axis.before, axis.after, shown.word), (400_000, after, expected));
    }
}

#[test]
fn only_pre_pin_campaigns_use_the_current_confirmation_bar() {
    use core_pack_api::CompiledBody;
    use core_pack_api::base::{fingerprint::Id, register::Name};
    use core_pack_api::rows::{
        form,
        scope::Moment,
        store::{Row, RowKey, View},
    };
    use pack_experiment_loop::{body, declaration, kinds};
    use proofs_host::{decode, done, models::encode, openings::overlaid};
    use serde::{Deserialize, Serialize};

    #[derive(Serialize, Deserialize)]
    struct Axis {
        axis: Id,
        kind: AxisKind,
        from: AxisFrom,
    }

    // The saved record before confirmation policy became part of the campaign pin.
    #[derive(Serialize, Deserialize)]
    struct Saved {
        target: Target,
        goal: RowKey,
        goal_revision: u64,
        goal_version: Id,
        axes: Vec<Axis>,
        incumbent: VersionHash,
        scorer: Scorer,
        axis_filler: Option<Name>,
        replaces: Option<Id>,
        state: CampaignStateWord,
        opened_at: Moment,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        confirm_min_families: Option<i64>,
    }

    // OPEN pins the axis names to the exact campaign bytes it writes. Simulate old
    // records only when SELECT and CONFIRM read them.
    struct CampaignSnapshot<'a> {
        rows: &'a dyn View,
        pin: Option<i64>,
    }

    impl CampaignSnapshot<'_> {
        fn campaign(&self, mut row: Row) -> Row {
            if row.kind == kinds::CAMPAIGN {
                let mut saved: Saved = row.read_in_form().unwrap();
                assert_eq!(saved.confirm_min_families, Some(10));
                saved.confirm_min_families = self.pin;
                row.body = form::encode(&saved).unwrap();
            }
            row
        }
    }

    impl View for CampaignSnapshot<'_> {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.rows.get(key).map(|row| self.campaign(row))
        }

        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.rows.scan(table, prefix).into_iter().map(|(key, row)| (key, self.campaign(row))).collect()
        }

        fn seq(&self) -> u64 {
            self.rows.seq()
        }
    }

    use VerdictWord::{Better, Unknown};
    for (pin, live, expected) in [
        (None, 2, Better),
        (None, 4, Unknown),
        (Some(-5), 10, Better),
        (Some(0), 10, Better),
        (Some(2), 10, Better),
        (Some(3), 2, Unknown),
        (Some(7), 2, Unknown),
        (Some(10), 2, Unknown),
    ] {
        let opened = pin.filter(|&n| n > 0).unwrap_or(10);
        let initial = overlaid(&declaration(), body(), move |pack, name, cx, view, frame, core| {
            if pin == Some(opened) || (*name != verbs::SELECT && *name != verbs::CONFIRM) {
                return None;
            }
            Some(pack.call(name, cx, &CampaignSnapshot { rows: view, pin }, frame, core))
        });
        let mut bed = bed_with_loop(initial);
        if opened != 10 {
            few_families_suffice(&mut bed, opened);
        }
        let ready = bed.ready_candidate("different confirmation rules");
        few_families_suffice(&mut bed, live);
        let campaign = ready.campaign;
        let of = CampaignRef { campaign };
        let v = &mut bed.vault;
        v.reopen();
        let (bytes, _) = done(v.owner_answer(verbs::SELECT, &of, home()), &verbs::SELECT);
        let selection: Selection = decode(&bytes);
        assert_eq!(selection.confirm_min_families, pin);
        let prefix = encode(&(
            &selection.campaign,
            &selection.target,
            selection.incumbent,
            &selection.goal,
            selection.goal_revision,
            &selection.candidates,
        ));
        assert_eq!(bytes, [prefix, encode(&pin)].concat());
        let verdict = expose_and_confirm(v, ready.serving());
        assert_eq!(verdict.word, expected, "pin {pin:?}, setting {live}");
        let _: CampaignState = v.owner(verbs::CLOSE, &of, home());
        let (_, row) = v.rows_and_reopen().into_iter().find(|(k, _)| k.table == kinds::CAMPAIGN).unwrap();
        let stored: Saved = row.read_in_form().unwrap();
        assert_eq!((stored.state, stored.confirm_min_families), (CampaignStateWord::Closed, Some(opened)));
        assert_eq!(selection.campaign.campaign, campaign);
        assert_eq!(selection.campaign.state, CampaignStateWord::Running);
        assert_eq!(stored.goal_revision, selection.goal_revision);
        assert_eq!(stored.target, selection.target);
        assert_eq!(stored.goal, selection.goal);
        assert_eq!(stored.incumbent, selection.incumbent);
    }
}
