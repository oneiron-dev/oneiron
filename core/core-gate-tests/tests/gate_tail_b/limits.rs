use crate::laboratory::{Lab, id};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_decls::grant::{Holder, Reach};
use core_gate::core_body::part_b::grant::{BLOCK, RELEASE};
use core_grant::{Change, ChangeSet, Limit, LimitKind};

pub(super) fn key_power(key: Name) -> Name {
    core_grant::judge::setting_key_power(&key).unwrap()
}

pub(super) fn set_limits(key: Name) -> [LimitKind; 3] {
    let restrict = |power| LimitKind::Restrict {
        removes: [power].into(),
    };
    [
        LimitKind::Deny,
        restrict(core_setting::ACT_SET),
        restrict(key_power(key)),
    ]
}

impl Lab {
    fn edit_limit(&mut self, verb: Name, change: Change) -> Id {
        let change_set_id = id(&format!("{verb}-{}", self.clock));
        let set = ChangeSet {
            change_set_id,
            authored_under: Some(self.owner_grant()),
            change,
        };
        self.owner(verb, &set);
        change_set_id
    }

    pub(super) fn block(&mut self, subject: Holder, reach: Reach, kind: LimitKind) -> Id {
        let limit = Limit {
            subject,
            reach,
            kind,
            expires: None,
        };
        let set = self.edit_limit(BLOCK, Change::Block(limit));
        self.gate
            .folded
            .grant
            .limits(subject)
            .find(|l| l.change_set_id == set)
            .expect("issued limit")
            .id
    }

    pub(super) fn release(&mut self, limit: Id) {
        self.edit_limit(RELEASE, Change::ReleaseLimit(limit));
    }
}
