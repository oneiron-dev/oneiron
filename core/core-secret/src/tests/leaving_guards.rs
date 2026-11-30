//! The guards before a secret leaves are Secret's Settings (the owner's ruling of 1 Dec 2026):
//! each refusal names the Setting that would let it through, and the value in force the Gate
//! hands in decides. No ask and no wait is added.

use super::second_pass::{WitnessingWriter, digest};
use super::*;
use crate::custody::{CarriedCustody, CustodySection, ExportAsk, ExportBasis, lend_under, prepare_export, reveal_under, write_custody_section_under};
use crate::settings::{KEY_ARCHIVE_CARRIES_VALUES, KEY_LEND_NEEDS_BASIS, KEY_REVEAL_NEEDS_BASIS, LeavingGuards};
use core_base::register::Refusal;

#[derive(Default)]
struct Written(u32);

impl CustodySection for Written {
    fn take_kept_value(&mut self, _: Handle, _: &CarriedCustody, _: Option<&[u8]>) -> Result<(), Refusal> {
        self.0 += 1;
        Ok(())
    }
}

#[test]
fn each_refusal_before_a_secret_leaves_names_the_setting_that_would_let_it_through() {
    let mut ks = Keystore::in_memory();
    let mut writer = WitnessingWriter::open(&mut ks);
    let record = keep(&mut ks, &fake_openai_key('g'), false);
    let relaxed = LeavingGuards { reveal_needs_basis: false, lend_needs_basis: false, archive_carries_values: false };

    let ask = || RevealAsk { to: id("model"), why: "read it".into(), basis: None };
    let refused = reveal_under(&record, ask(), &LeavingGuards::DEFAULTS).unwrap_err();
    assert!(refused.word == words::REVEAL_WITHOUT_BASIS && refused.why.contains(KEY_REVEAL_NEEDS_BASIS.as_str()), "{refused}");
    let opened = reveal_under(&record, ask(), &relaxed).unwrap();
    assert!(matches!(opened.receipt, CustodyReceipt::Revealed { basis: RevealBasis::GuardRelaxed, .. }), "the receipt says the guard was relaxed");

    let refused = lend_under(&record, LendAsk { basis: None, ..lend_ask(100) }, &LeavingGuards::DEFAULTS).unwrap_err();
    assert!(refused.word == words::LEND_WITHOUT_BASIS && refused.why.contains(KEY_LEND_NEEDS_BASIS.as_str()), "{refused}");
    assert_eq!(lend_under(&record, LendAsk { basis: None, ..lend_ask(100) }, &relaxed).unwrap().lend.basis, LendBasis::GuardRelaxed);

    let export = || prepare_export(std::slice::from_ref(&record), ExportAsk { basis: ExportBasis::OwnersOwn { owner: id("owner"), act: id("export") }, archive: id("archive") }).unwrap();
    let opened = export();
    let commit = writer.commit(&opened.records.iter().map(digest).collect::<Vec<_>>());
    let mut section = Written::default();
    let refused = write_custody_section_under(&mut section, &ks, &opened.records, opened.pending, &commit, &relaxed).unwrap_err();
    assert!(refused.word == words::ARCHIVE_VALUES_OFF && refused.why.contains(KEY_ARCHIVE_CARRIES_VALUES.as_str()), "{refused}");
    assert_eq!(section.0, 0, "nothing left custody");
    let opened = export();
    let commit = writer.commit(&opened.records.iter().map(digest).collect::<Vec<_>>());
    assert_eq!(write_custody_section_under(&mut section, &ks, &opened.records, opened.pending, &commit, &LeavingGuards::DEFAULTS).unwrap(), 1, "the Owner's archive carries his secrets by default");
}
