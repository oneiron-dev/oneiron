//! Every name this crate publishes: the packs, the port and its operations, and the scheduler's own verbs, kinds, keys,
//! effects, data classes, units and words. A name is spelled here once; the scheduler, its providers and its host say
//! it by this path. A provider's own verbs, rows and words stand under its own name, in its own pack.

use core_pack_api::base::register::Name;

/// The scheduler's pack: the one pack that offers the port, and the one a provider answers.
pub const PACK_COMPUTE: Name = Name::new("compute");

/// The packs that fill the port and are in this tree.
pub mod provider {
    use super::Name;
    pub const DAYTONA: Name = Name::new("provider.daytona");
    pub const AGENT37: Name = Name::new("provider.agent37");
    pub const MODAL: Name = Name::new("provider.modal");
    pub const GCP: Name = Name::new("provider.gcp");
    pub const AWS: Name = Name::new("provider.aws");
    /// The filler of the tests. No host links it.
    pub const STANDIN: Name = Name::new("provider.standin");
}

/// The port a provider fills.
pub const RENT: Name = Name::new("compute.rent");

/// Its operations. `up_told` and `exec_told` are filled by the scheduler itself.
pub mod op {
    use super::Name;
    pub const QUOTE: Name = Name::new("compute.rent.quote");
    pub const UP: Name = Name::new("compute.rent.up");
    pub const DOWN: Name = Name::new("compute.rent.down");
    pub const LOOK_UP: Name = Name::new("compute.rent.look_up");
    pub const METER: Name = Name::new("compute.rent.meter");
    pub const EXEC: Name = Name::new("compute.rent.exec");
    pub const EXEC_READ: Name = Name::new("compute.rent.exec_read");
    pub const WARM_CLAIM: Name = Name::new("compute.rent.warm_claim");
    pub const SNAPSHOT: Name = Name::new("compute.rent.snapshot");
    pub const UP_TOLD: Name = Name::new("compute.rent.up_told");
    pub const EXEC_TOLD: Name = Name::new("compute.rent.exec_told");
}

/// The forms, by the name a declaration says.
pub mod form {
    use super::Name;
    /// No input, or no answer.
    pub const NOTHING: Name = Name::new("compute.form.nothing");
    /// The row a job was armed for: the core's own frame.
    pub const ARMED: Name = Name::new("compute.form.armed");
    pub const QUOTE_ASK: Name = Name::new("compute.form.quote_ask");
    pub const QUOTE_REPLY: Name = Name::new("compute.form.quote_reply");
    pub const UP: Name = Name::new("compute.form.up");
    pub const DOWN: Name = Name::new("compute.form.down");
    pub const LOOK_UP: Name = Name::new("compute.form.look_up");
    pub const LOOKUP_REPLY: Name = Name::new("compute.form.lookup_reply");
    pub const RENT_STATE: Name = Name::new("compute.form.rent_state");
    pub const METER_ASK: Name = Name::new("compute.form.meter_ask");
    pub const METER_PAGE: Name = Name::new("compute.form.meter_page");
    pub const EXEC_ASK: Name = Name::new("compute.form.exec_ask");
    pub const EXEC_READ: Name = Name::new("compute.form.exec_read");
    pub const EXEC_SEEN: Name = Name::new("compute.form.exec_seen");
    pub const WARM_CLAIM: Name = Name::new("compute.form.warm_claim");
    pub const SNAPSHOT_ASK: Name = Name::new("compute.form.snapshot_ask");
    pub const UP_TOLD: Name = Name::new("compute.form.up_told");
    pub const EXEC_TOLD: Name = Name::new("compute.form.exec_told");
    pub const ACK: Name = Name::new("compute.form.ack");
    pub const COMPUTE_ASK: Name = Name::new("compute.form.compute_ask");
    pub const PLAN: Name = Name::new("compute.form.plan");
    pub const CASH_REQUEST: Name = Name::new("compute.form.cash_request");
    pub const CASH_EXPLAIN: Name = Name::new("compute.form.cash_explain");
    pub const ASK_EXPLAINED: Name = Name::new("compute.form.ask_explained");
    pub const RENT_CREDIT: Name = Name::new("compute.form.rent_credit");
    pub const RENT_CASH: Name = Name::new("compute.form.rent_cash");
    pub const ORDER_SUBMIT: Name = Name::new("compute.form.order_submit");
    pub const ORDER_CANCEL: Name = Name::new("compute.form.order_cancel");
    pub const ORDER_ASK: Name = Name::new("compute.form.order_ask");
    pub const ORDER_STATUS: Name = Name::new("compute.form.order_status");
    pub const LEASE_ASK: Name = Name::new("compute.form.lease_ask");
    pub const LEASE_DONE: Name = Name::new("compute.form.lease_done");
    pub const LEASE_RELEASE: Name = Name::new("compute.form.lease_release");
    pub const LEASE_EXEC: Name = Name::new("compute.form.lease_exec");
    pub const EXEC_READ_ARGS: Name = Name::new("compute.form.exec_read_args");
    pub const LEASES_ASK: Name = Name::new("compute.form.leases_ask");
    pub const LEASE_SEEN: Name = Name::new("compute.form.lease_seen");
    pub const LEASES_SEEN: Name = Name::new("compute.form.leases_seen");
    pub const ACCOUNT_BIND: Name = Name::new("compute.form.account_bind");
    pub const BUCKET_ENROLL: Name = Name::new("compute.form.bucket_enroll");
    pub const POLICY_PUT: Name = Name::new("compute.form.policy_put");
    pub const POLICY_REVOKE: Name = Name::new("compute.form.policy_revoke");
    pub const DRAW_RULE_PUT: Name = Name::new("compute.form.draw_rule_put");
    pub const PROVIDER_DRAIN: Name = Name::new("compute.form.provider_drain");
    pub const VOLUME_DESTROY: Name = Name::new("compute.form.volume_destroy");
    pub const UNKNOWN_LET_GO: Name = Name::new("compute.form.unknown_let_go");
    pub const WRITTEN: Name = Name::new("compute.form.written");
    pub const PASS_SEEN: Name = Name::new("compute.form.pass_seen");
    pub const CREDITS_ASK: Name = Name::new("compute.form.credits_ask");
    pub const CREDITS_SEEN: Name = Name::new("compute.form.credits_seen");
    pub const VOLUMES_ASK: Name = Name::new("compute.form.volumes_ask");
    pub const VOLUMES_SEEN: Name = Name::new("compute.form.volumes_seen");
    pub const PROVIDERS_SEEN: Name = Name::new("compute.form.providers_seen");
    pub const SETUP_ASK: Name = Name::new("compute.form.setup_ask");
    pub const SETUP_DRAFT: Name = Name::new("compute.form.setup_draft");
}

/// The scheduler's verbs.
pub mod verb {
    use super::Name;
    pub const PLAN: Name = Name::new("compute.plan");
    pub const ORDER_SUBMIT: Name = Name::new("compute.order.submit");
    pub const ORDER_CANCEL: Name = Name::new("compute.order.cancel");
    pub const ORDER_STATUS: Name = Name::new("compute.order.status");
    pub const CREDITS_STATUS: Name = Name::new("compute.credits.status");
    pub const LEASES_LIST: Name = Name::new("compute.leases.list");
    pub const LEASE_READ: Name = Name::new("compute.lease.read");
    pub const LEASE_DONE: Name = Name::new("compute.lease.done");
    pub const LEASE_UNDO_DONE: Name = Name::new("compute.lease.undo_done");
    pub const LEASE_EXEC: Name = Name::new("compute.lease.exec");
    pub const LEASE_RELEASE: Name = Name::new("compute.lease.release");
    pub const LEASE_EXPIRE: Name = Name::new("compute.lease.expire");
    pub const EXEC_READ: Name = Name::new("compute.exec.read");
    pub const VOLUMES_AUDIT: Name = Name::new("compute.volumes.audit");
    pub const VOLUME_DESTROY: Name = Name::new("compute.volume.destroy");
    pub const PROVIDERS_LIST: Name = Name::new("compute.providers.list");
    pub const PROVIDER_DRAIN: Name = Name::new("compute.provider.drain");
    pub const UNKNOWN_LET_GO: Name = Name::new("compute.unknown.let_go");
    pub const CASH_REQUEST: Name = Name::new("compute.cash.request");
    pub const CASH_EXPLAIN: Name = Name::new("compute.cash.explain");
    pub const SETUP_DRAFT: Name = Name::new("compute.setup.draft");
    pub const LEASE_RENT_CREDIT_USD: Name = Name::new("compute.lease.rent_credit_usd");
    pub const LEASE_RENT_CREDIT_JPY: Name = Name::new("compute.lease.rent_credit_jpy");
    pub const LEASE_RENT_SECONDS: Name = Name::new("compute.lease.rent_seconds");
    pub const LEASE_RENT_CASH_USD: Name = Name::new("compute.lease.rent_cash_usd");
    pub const ACCOUNT_BIND: Name = Name::new("compute.account.bind");
    pub const BUCKET_ENROLL: Name = Name::new("compute.bucket.enroll");
    pub const POLICY_PUT: Name = Name::new("compute.policy.put");
    pub const POLICY_REVOKE: Name = Name::new("compute.policy.revoke");
    pub const DRAW_RULE_PUT: Name = Name::new("compute.draw_rule.put");
    pub const LOOP_PLACE: Name = Name::new("compute.loop.place");
    pub const LOOP_METER: Name = Name::new("compute.loop.meter");
    pub const LOOP_SWEEP: Name = Name::new("compute.loop.sweep");
    pub const METER_ACCOUNT: Name = Name::new("compute.meter.account");
    pub const RENT_TOLD: Name = Name::new("compute.rent.told");
    pub const EXEC_TOLD: Name = Name::new("compute.exec.told");
}

/// The kinds of its rows.
pub mod kind {
    use super::Name;
    pub const ACCOUNT: Name = Name::new("compute.account");
    pub const POLICY: Name = Name::new("compute.policy");
    pub const BUCKET: Name = Name::new("compute.bucket");
    pub const DRAW_RULE: Name = Name::new("compute.draw_rule");
    pub const SNAPSHOT: Name = Name::new("compute.snapshot");
    pub const METER_FAIL: Name = Name::new("compute.meter_fail");
    pub const DOMAIN: Name = Name::new("compute.domain");
    pub const PERMIT: Name = Name::new("compute.permit");
    pub const ROUTE: Name = Name::new("compute.route");
    /// The Owner's one yes to one exact offer.
    pub const CASH_YES: Name = Name::new("compute.cash_yes");
    pub const LEASE: Name = Name::new("compute.lease");
    pub const LEASE_STATE: Name = Name::new("compute.lease_state");
    pub const EXEC: Name = Name::new("compute.exec");
    pub const BOX_USAGE: Name = Name::new("compute.box_usage");
    pub const VOLUME_USAGE: Name = Name::new("compute.volume_usage");
    pub const UNKNOWN: Name = Name::new("compute.unknown");
    pub const NOTICE: Name = Name::new("compute.notice");
    pub const ALL: [Name; 17] = [
        ACCOUNT,
        POLICY,
        BUCKET,
        DRAW_RULE,
        SNAPSHOT,
        METER_FAIL,
        DOMAIN,
        PERMIT,
        ROUTE,
        CASH_YES,
        LEASE,
        LEASE_STATE,
        EXEC,
        BOX_USAGE,
        VOLUME_USAGE,
        UNKNOWN,
        NOTICE,
    ];
}

/// Its Settings.
pub mod key {
    use super::Name;
    pub const ENABLED: Name = Name::new("compute.enabled");
    pub const CASH_ENABLED: Name = Name::new("compute.cash.enabled");
    pub const CASH_CAP: Name = Name::new("compute.cash.cap");
    pub const PROVIDERS_ALLOWED: Name = Name::new("compute.providers.allowed");
    pub const RENT_FILLED_BY_TRUSTED: Name = Name::new("compute.rent.filled_by_trusted");
    pub const BURN_WINDOW_MS: Name = Name::new("compute.burn.window_ms");
    pub const LOOP_PLACE_EVERY: Name = Name::new("compute.loop.place_every");
    pub const LOOP_METER_EVERY: Name = Name::new("compute.loop.meter_every");
    pub const LOOP_SWEEP_EVERY: Name = Name::new("compute.loop.sweep_every");
    pub const PLAN_CANDIDATES_MAX: Name = Name::new("compute.plan.candidates_max");
    pub const EXEC_OUT_MAX_BYTES: Name = Name::new("compute.exec.out_max_bytes");
    pub const EXEC_TIMEOUT_MAX_MS: Name = Name::new("compute.exec.timeout_max_ms");
}

/// What its verbs do.
pub mod effect {
    use super::Name;
    pub const ROWS: Name = Name::new("compute.effect.rows");
    pub const RENT: Name = Name::new("compute.effect.rent");
    pub const CASH: Name = Name::new("compute.effect.cash");
    pub const CASH_REQUEST: Name = Name::new("compute.effect.cash_request");
    pub const POLICY: Name = Name::new("compute.effect.policy");
    pub const RELEASE: Name = Name::new("compute.effect.release");
    pub const DESTROY: Name = Name::new("compute.effect.destroy");
    pub const ALL: [Name; 7] = [ROWS, RENT, CASH, CASH_REQUEST, POLICY, RELEASE, DESTROY];
}

/// The classes of data a workload may hold. There is none by default.
pub mod data {
    use super::Name;
    pub const PUBLIC: Name = Name::new("compute.data.public");
    pub const SOURCE: Name = Name::new("compute.data.source");
    pub const PRIVATE: Name = Name::new("compute.data.private");
}

/// The units amounts are in. Each paid verb takes one of them and no other.
pub mod unit {
    use super::Name;
    /// Credit worth a millionth of a US dollar.
    pub const USD_MICRO: Name = Name::new("compute.credit.usd_micro");
    /// Credit worth a millionth of a yen.
    pub const JPY_MICRO: Name = Name::new("compute.credit.jpy_micro");
    pub const SECOND: Name = Name::new("compute.second");
    const CENT: &str = "usd.cent";
    /// The unit of every cash line of a vault: the core's word, which this crate does not publish anew.
    pub const USD_CENT: Name = Name::new(CENT);
}

/// Why something cannot be had, or was not done: the words of a `Blocked`, a `DenialAt`, a refusal and a notice.
pub mod words {
    use super::Name;
    pub const OFF: Name = Name::new("compute.off");
    pub const CASH_OFF: Name = Name::new("compute.cash_off");
    pub const UNSUPPORTED: Name = Name::new("compute.unsupported");
    pub const ISOLATION: Name = Name::new("compute.isolation");
    pub const FOREIGN_ON_HOST: Name = Name::new("compute.foreign_on_host");
    pub const EGRESS: Name = Name::new("compute.egress");
    pub const DATA_CLASS: Name = Name::new("compute.data_class");
    pub const REGION: Name = Name::new("compute.region");
    pub const IMAGE: Name = Name::new("compute.image");
    pub const ARCH: Name = Name::new("compute.arch");
    pub const MOUNT: Name = Name::new("compute.mount");
    pub const TOO_LARGE: Name = Name::new("compute.too_large");
    pub const DEADLINE: Name = Name::new("compute.deadline");
    pub const PROVIDER_NOT_ALLOWED: Name = Name::new("compute.provider_not_allowed");
    pub const PROVIDER_NOT_INSTALLED: Name = Name::new("compute.provider_not_installed");
    pub const ACCOUNT_OFF: Name = Name::new("compute.account_off");
    pub const ACCOUNT_FULL: Name = Name::new("compute.account_full");
    pub const NOT_BOUND: Name = Name::new("compute.not_bound");
    pub const STALE_READING: Name = Name::new("compute.stale_reading");
    pub const PARTIAL_READING: Name = Name::new("compute.partial_reading");
    pub const NO_LINE: Name = Name::new("compute.no_line");
    pub const LINE_MISMATCH: Name = Name::new("compute.line_mismatch");
    pub const UNCAPPED: Name = Name::new("compute.uncapped");
    pub const CAP_REACHED: Name = Name::new("compute.cap_reached");
    pub const NO_ROOM: Name = Name::new("compute.no_room");
    pub const STOP_NEW: Name = Name::new("compute.stop_new");
    pub const END_ALL: Name = Name::new("compute.end_all");
    pub const QUOTA_EXHAUSTED: Name = Name::new("compute.quota_exhausted");
    pub const COOLDOWN: Name = Name::new("compute.cooldown");
    pub const EXPIRING: Name = Name::new("compute.expiring");
    pub const OFFER_CHANGED: Name = Name::new("compute.offer_changed");
    pub const OFFER_EXPIRED: Name = Name::new("compute.offer_expired");
    /// The account could be charged money, or nobody can say that it could not.
    pub const CASH_POSSIBLE: Name = Name::new("compute.cash_possible");
    pub const AUTO_TOP_UP: Name = Name::new("compute.auto_top_up");
    pub const BILLING_OFF: Name = Name::new("compute.billing_off");
    pub const UNCOVERED_COST: Name = Name::new("compute.uncovered_cost");
    pub const NO_DRAW_RULE: Name = Name::new("compute.no_draw_rule");
    pub const DRAW_RULE: Name = Name::new("compute.draw_rule");
    pub const BUSY: Name = Name::new("compute.busy");
    pub const NO_START_BOUND: Name = Name::new("compute.no_start_bound");
    pub const INTERRUPTIBLE: Name = Name::new("compute.interruptible");
    pub const IN_DOUBT: Name = Name::new("compute.in_doubt");
    pub const NEVER_CREATED: Name = Name::new("compute.never_created");
    pub const NOT_CONFIRMED: Name = Name::new("compute.not_confirmed");
    pub const EXCESS: Name = Name::new("compute.excess");
    pub const UNPRICED: Name = Name::new("compute.unpriced");
    pub const UNMANAGED_OVERLAP: Name = Name::new("compute.unmanaged_overlap");
    pub const VOLUME_OVER_CAP: Name = Name::new("compute.volume_over_cap");
    pub const VOLUME_HELD: Name = Name::new("compute.volume_held");
    pub const UNKNOWN_RESOURCE: Name = Name::new("compute.unknown_resource");
    pub const IDLE: Name = Name::new("compute.idle");
    pub const EXPIRED: Name = Name::new("compute.expired");
    pub const NOT_OWNER: Name = Name::new("compute.not_owner");
    pub const NOT_THE_SCHEDULER: Name = Name::new("compute.not_the_scheduler");
    pub const NOT_THE_PROVIDER: Name = Name::new("compute.not_the_provider");
    pub const NOT_OWN_ACT: Name = Name::new("compute.not_own_act");
    pub const BAD_FORM: Name = Name::new("compute.bad_form");
    pub const NOT_FOUND: Name = Name::new("compute.not_found");
    pub const STALE_ROW: Name = Name::new("compute.stale_row");
    pub const NO_YES: Name = Name::new("compute.no_yes");
    pub const YES_USED: Name = Name::new("compute.yes_used");
    pub const PLACED: Name = Name::new("compute.placed");
    pub const CANCELLED: Name = Name::new("compute.cancelled");
    pub const DONE: Name = Name::new("compute.done");
    pub const UNDONE: Name = Name::new("compute.undone");
    pub const RECORDED: Name = Name::new("compute.recorded");
    pub const RELEASED: Name = Name::new("compute.released");
    pub const ASKED: Name = Name::new("compute.asked");
    pub const DENIED_BY_PROVIDER: Name = Name::new("compute.denied_by_provider");
    /// The body of this verb is not written yet.
    pub const NOT_BUILT: Name = Name::new("compute.not_built");
    pub const ALL: [Name; 70] = [
        OFF,
        CASH_OFF,
        UNSUPPORTED,
        ISOLATION,
        FOREIGN_ON_HOST,
        EGRESS,
        DATA_CLASS,
        REGION,
        IMAGE,
        ARCH,
        MOUNT,
        TOO_LARGE,
        DEADLINE,
        PROVIDER_NOT_ALLOWED,
        PROVIDER_NOT_INSTALLED,
        ACCOUNT_OFF,
        ACCOUNT_FULL,
        NOT_BOUND,
        STALE_READING,
        PARTIAL_READING,
        NO_LINE,
        LINE_MISMATCH,
        UNCAPPED,
        CAP_REACHED,
        NO_ROOM,
        STOP_NEW,
        END_ALL,
        QUOTA_EXHAUSTED,
        COOLDOWN,
        EXPIRING,
        OFFER_CHANGED,
        OFFER_EXPIRED,
        CASH_POSSIBLE,
        AUTO_TOP_UP,
        BILLING_OFF,
        UNCOVERED_COST,
        NO_DRAW_RULE,
        DRAW_RULE,
        BUSY,
        NO_START_BOUND,
        INTERRUPTIBLE,
        IN_DOUBT,
        NEVER_CREATED,
        NOT_CONFIRMED,
        EXCESS,
        UNPRICED,
        UNMANAGED_OVERLAP,
        VOLUME_OVER_CAP,
        VOLUME_HELD,
        UNKNOWN_RESOURCE,
        IDLE,
        EXPIRED,
        NOT_OWNER,
        NOT_THE_SCHEDULER,
        NOT_THE_PROVIDER,
        NOT_OWN_ACT,
        BAD_FORM,
        NOT_FOUND,
        STALE_ROW,
        NO_YES,
        YES_USED,
        PLACED,
        CANCELLED,
        DONE,
        UNDONE,
        RECORDED,
        RELEASED,
        ASKED,
        DENIED_BY_PROVIDER,
        NOT_BUILT,
    ];
}
