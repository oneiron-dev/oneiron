#[path = "../laboratory/mod.rs"]
mod laboratory;

mod limits;
mod owner_key_readmit;
mod owner_key_upgrade;
mod pack_catalogue_setting_classes;
mod project_read_root_lead_within_reach;
mod run_measure;
mod seat_spend_can_be_added_up;
mod setting_and_checkin_authority;
mod setting_project_grant_fold;
mod shallow_machine_fetch;
mod signed_seat_slot;
mod standing_access_rows_cleanup;
mod the_last_use_of_what_a_read_was_handed;
mod threads_by_member;
mod versions_beside_stand;

impl laboratory::Lab {
    #[track_caller]
    fn applied_offline(&mut self, answer: core_gate::CallAnswer) {
        use core_gate::{CallAnswer, ReceiptEnd};
        use laboratory::{OWNER, done};
        let receipt = if let CallAnswer::Held { held, receipt } = answer {
            done(self.answer(OWNER, held, core_checkin::Reply::ApproveOnce));
            let report = self.tick();
            for refusal in report.refused {
                assert_eq!(refusal.word, core_replica::words::PEER_UNREACHABLE);
            }
            report
                .receipts
                .into_iter()
                .find(|r| r.call == receipt.call)
                .expect("confirmed call resumed")
        } else {
            done(answer).1
        };
        assert_eq!(receipt.end, ReceiptEnd::Applied);
    }
}
