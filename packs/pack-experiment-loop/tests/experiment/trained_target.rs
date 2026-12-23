//! What a campaign over a skill that trains a model needs of the loop: an agent opens it, and a run answers with a
//! record at the sealed band, as `train.test` keeps the answers it measured.

use crate::set_up::*;
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_grant::Reach;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::verbs;
use proofs_host::{decode, done, refused};

/// The names of a campaign's axes are its opener's words: an agent's are a model's output, kept as such.
#[test]
fn an_agent_opens_a_campaign_and_its_axes_are_read_back() {
    let mut bed = bed();
    let coach = bed.vault.let_in_agent("Coach", Some(home()));
    bed.vault.name_agent(coach.person);
    let holder = Holder::person(coach.person);
    bed.vault.give(holder, None, &[verbs::OPEN], Reach::Vault);
    let args = bed.open_args(quality(), None);
    let opened: CampaignState = bed
        .vault
        .done_by(Some(coach.key), verbs::OPEN, &args, home());
    let candidate = bed.fork(opened.campaign, INCUMBENT, "a change");
    let (cohort, cases) = bed.cohort(CasePurpose::Development, "dev", 1);
    bed.passes(candidate.hash, &cases);
    let measured = bed.measured_and_ready(candidate, cohort);
    let axes: Vec<&str> = measured
        .axes
        .iter()
        .map(|axis| axis.name.as_str())
        .collect();
    assert_eq!(axes, [QUALITY]);
}

/// No act with a pack on its way is given a record at the sealed band, so no nested read of the loop's grades it. Whoever
/// wrote the record is given it in the act she calls herself; another member is not, by the same verbs.
#[test]
fn a_sealed_output_is_graded_for_the_person_who_wrote_it_and_for_no_other_member() {
    let mut bed = bed();
    let (wren, bo) = (bed.writer, bed.vault.let_in("Bo", Some(home())));
    let powers = [
        PUT_RECORD,
        verbs::MEASURE,
        verbs::RUN_KEEP,
        verbs::OUTPUT_DIGEST,
    ];
    for person in [wren.person, bo.person] {
        let holder = Holder::person(person);
        bed.vault.give(holder, None, &powers, Reach::Vault);
    }
    let campaign = bed.open();
    let candidate = bed.fork(campaign, INCUMBENT, "a change");
    let (cohort, cases) = bed.cohort(CasePurpose::Development, "dev", 1);
    let outputs = [
        (INCUMBENT, wrong_output()),
        (candidate.hash, passing_output(&cases[0])),
    ];
    for (version, text) in outputs {
        let sealed = PutRecordInput {
            kind: Name::new("memory.record"),
            text,
            fields: Default::default(),
            source: Source::UserStated,
            level: level::SEALED,
            written_from: Vec::new(),
            origin: version.to_vec(),
            occurred: None,
        };
        let put = bed.vault.call_at(Some(wren), PUT_RECORD, &sealed, home());
        let output: RowKey = decode(&done(put, &PUT_RECORD).0);
        let standing = (version, cases[0].clone(), output);
        let _: () = bed.vault.owner(BENCH_TEACH_STANDING, &standing, home());
    }
    let scored = ScoreArgs { candidate, cohort };
    let unseen = refused(bed.vault.call_as(&bo.key, verbs::MEASURE, &scored, home()));
    assert_eq!(
        unseen.word.as_str(),
        "experiment.output_not_shown",
        "{unseen}"
    );
    let measured: Measured = bed
        .vault
        .done_by(Some(wren.key), verbs::MEASURE, &scored, home());
    let quality = &measured.axes[0];
    assert_eq!((quality.before, quality.after), (0, 1_000_000));
}
