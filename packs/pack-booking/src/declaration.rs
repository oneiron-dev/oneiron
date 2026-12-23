//! The declaration of the booking pack: everything the core carries it by. Data only.

use crate::body::INVITATION_OPEN;
use crate::forms::names as form;
use crate::{
    PACK, calendar, effects, jobs, keys, kinds, mail, payment, purposes, receipts, verbs, words,
};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{
    BILLING, OUTBOUND_SEND, REVERSIBLE_WORK, STANDING_GRANT_WORK,
};
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::grant::roles::{ADMIN, DELEGATE};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{
    AbsentEnd, ChangeHook, CompareRule, KeyDecl, Loss, PlaceKind, Sync, Value, ValueType,
};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_CLAIM, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, Indexed, KindDecl, Shape};
use core_pack_api::{
    ActPowerDecl, BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl,
    PortOperation, Reach, RolePreset, Undo, VerbDecl, Version, Words, act_power_name,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 5, 0);

/// Today's numbers, read from the old code.
pub mod defaults {
    /// `HOLD_TTL_SECS` (old `booking/lifecycle/transition.rs`): 300 seconds.
    pub const HOLD_TTL_SECS: i64 = 300;
    /// The sweep of lapsed holds: once an hour (the brief's default), in milliseconds.
    pub const HOLD_SWEEP_EVERY_MS: u64 = 3_600_000;
    /// `DEPOSIT_CHECKOUT_WINDOW_SECS` and `MAX_CHECKOUT_HOLD_TTL_SECS` (old `booking/lifecycle/deposit.rs`): 15 and
    /// 30 minutes.
    pub const CHECKOUT_TTL_SECS: i64 = 900;
    pub const CHECKOUT_MAX_SECS: i64 = 1_800;
    /// The settle job's cadence (the brief's default, 60 seconds), in milliseconds.
    pub const DEPOSIT_SETTLE_EVERY_MS: u64 = 60_000;
    /// The wait before a move of money that was not proved is tried again (old 300 seconds).
    pub const DEPOSIT_RETRY_SECS: i64 = 300;
    /// The old public view's fixed prefix (`booking/public_lens.rs`): 128 slots.
    pub const PUBLIC_SLOTS_PAGE_SIZE: i64 = 128;
    /// The pad around a taken slot (old `booking/lifecycle/occurrence.rs`): one day.
    pub const CONFIRM_ALTERNATIVES_PAD_SECS: i64 = 86_400;
}

/// The friend-hangout preset row, bytes unchanged from the old repository
/// (`crates/oneiron/src/booking/companion_preset/presets/friend_hangout_v1.json`).
pub const FRIEND_HANGOUT_PRESET: &[u8] = include_bytes!("../presets/friend_hangout_v1.json");

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    // The rows; a page shown to whoever holds its token (guarded). ONLY WHILE THE INVITATION IS OPEN (closed in
    // this version): the invitation's job armed by a press (not guarded: the armed job is the send and asks at its
    // own firing); the invitation handed to calendar's send (guarded).
    d.effects = vec![
        EffectDecl {
            name: effects::ROWS,
            guarded: false,
        },
        EffectDecl {
            name: effects::SHOWN_TO_PUBLIC,
            guarded: true,
        },
    ];
    if INVITATION_OPEN {
        d.effects.extend([
            EffectDecl {
                name: effects::INVITATION_ARMED,
                guarded: false,
            },
            EffectDecl {
                name: effects::SENT_OUTSIDE,
                guarded: true,
            },
        ]);
    }
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.act_powers = vec![
        ActPowerDecl::open(verbs::RESCHEDULE),
        ActPowerDecl::open(verbs::CANCEL),
        ActPowerDecl::shut(verbs::PAYMENT_FILLER_SET, Loss::MoneyLeaving),
    ];
    d.jobs = vec![
        JobDecl::new(jobs::HOLD_SWEEP, When::Setting(keys::HOLD_SWEEP_EVERY))
            .on_the_home_machine()
            .may_be_taken_again()
            .under_power(jobs::HOLD_SWEEP),
        JobDecl::hearing(jobs::HEARD).under_power(jobs::HEARD),
        JobDecl::new(
            jobs::DEPOSIT_SETTLE,
            When::Setting(keys::DEPOSIT_SETTLE_EVERY),
        )
        .on_the_home_machine()
        .may_be_taken_again()
        .under_power(jobs::DEPOSIT_SETTLE),
        JobDecl::new(jobs::CHECKOUT_EXPIRE, When::PerArming)
            .at_its_subject()
            .under_power(jobs::CHECKOUT_EXPIRE)
            .on_the_home_machine()
            .may_be_taken_again(),
    ];
    if INVITATION_OPEN {
        d.jobs.push(
            JobDecl::new(jobs::INVITE_SEND, When::PerArming)
                .at_its_subject()
                .under_power(jobs::INVITE_SEND)
                .on_the_home_machine()
                .may_be_taken_again(),
        );
    }
    // What `calendar` says of an event that carries a booking: the event itself, a status (a cancel said in
    // calendar, with its basis), a new wall time. Only changes after the install are told.
    d.hears = vec![calendar::EVENT, calendar::STATUS, calendar::WALL_TIME];
    d.ports_offered = vec![payment_port()];
    // The Grant it asks for itself: its sweep and its work, with the read and the work that show them their
    // rows, and the four verbs of `calendar` its body calls inside a caller's act (every holder on the way of a
    // nested call holds the called verb's power). ONLY WHILE THE INVITATION IS OPEN (closed in this version), one
    // send: the invitation's job and the verb of calendar's it calls, with the six verbs of mail's that calendar
    // calls inside it; the job is an outbound send, so it asks unless a row of the Owner's says otherwise.
    let invitation = [jobs::INVITE_SEND, calendar::INVITE_SEND]
        .into_iter()
        .chain(mail::CALLED_BY_THE_INVITATION)
        .filter(|_| INVITATION_OPEN);
    d.grant_asked = GrantAsked {
        powers: [
            jobs::HOLD_SWEEP,
            jobs::HEARD,
            jobs::DEPOSIT_SETTLE,
            jobs::CHECKOUT_EXPIRE,
            powers::READ,
            powers::WORK,
            calendar::BUSY,
            calendar::READ,
            calendar::EVENT_PUT,
            calendar::EVENT_CANCEL,
        ]
        .into_iter()
        .chain(invitation)
        .collect(),
    };
    d.words = Words {
        purposes: purposes::ALL
            .iter()
            .map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name"))
            .collect(),
        receipt_words: receipts::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    d.files = vec![
        FileDecl::of("PACK.md", PACK_TEXT),
        FileDecl::of("presets/friend_hangout_v1.json", FRIEND_HANGOUT_PRESET),
    ];
    d
}

/// The port `booking.payment`: six operations a payment connector pack fills, one filler for each vault. All
/// answer inside the vault; the connector declares its own requests that leave it.
fn payment_port() -> PortDecl {
    let op = |name: Name, request: Name, answer: Name| {
        PortOperation::new(name, Reach::Inside, request, answer)
    };
    PortDecl::new(payment::PORT, form::PAYMENT_REF, form::PAYMENT_SEEN)
        .with(op(payment::OPEN, form::PAYMENT_OPEN, form::PAYMENT_SEEN))
        .with(op(payment::READ, form::PAYMENT_REF, form::PAYMENT_SEEN))
        .with(op(
            payment::CAPTURE,
            form::PAYMENT_CAPTURE,
            form::PAYMENT_SEEN,
        ))
        .with(op(payment::VOID, form::PAYMENT_REF, form::PAYMENT_SEEN))
        .with(op(
            payment::REFUND,
            form::PAYMENT_REFUND,
            form::PAYMENT_SEEN,
        ))
        .with(op(
            payment::FIND_REFUNDS,
            form::PAYMENT_REF,
            form::REFUNDS_FOUND,
        ))
}

/// The kinds. The event type and the page are Entities of Memory's with their terms as the document; the four
/// claims are about `calendar`'s event and go with its erase (a claim's key starts with its subject); the tables
/// hold ids, states and moments.
fn declared_kinds() -> Vec<KindDecl> {
    let entity = |name: Name, with: &[Name]| {
        let mut kind = KindDecl::new(
            name,
            TABLE_ENTITY,
            Shape::Entity {
                document: Some(DocumentForm::Text),
            },
        );
        kind.erased_with = with
            .iter()
            .cloned()
            .chain([KIND_LINEAGE, KIND_ARCHIVE_MARK])
            .collect();
        kind
    };
    let claim = |name: Name| {
        let mut claim = KindDecl::new(name, TABLE_CLAIM, Shape::Claim);
        claim.indexed = Indexed {
            words: false,
            vector: false,
            graph: true,
        };
        claim
    };
    vec![
        entity(kinds::EVENT_TYPE, &[]).both_stand(),
        // The page's published state and its holds are keyed under the page's stored id: they go with it.
        entity(
            kinds::PAGE,
            &[kinds::PAGE_STATE, kinds::HOLD, kinds::DEPOSIT],
        )
        .both_stand(),
        KindDecl::new(kinds::PAGE_STATE, kinds::PAGE_STATE, Shape::Table).both_stand(),
        claim(kinds::STATUS).both_stand(),
        claim(kinds::EVENT_TYPE_REF),
        claim(kinds::BOOKER),
        claim(kinds::SOURCE_PAGE),
        KindDecl::new(kinds::BOOKING, kinds::BOOKING, Shape::Table)
            .goes_with(&[calendar::EVENT])
            .both_stand(),
        KindDecl::new(kinds::TOKEN, kinds::TOKEN, Shape::Table).goes_with(&[calendar::EVENT]),
        KindDecl::new(kinds::HOLD, kinds::HOLD, Shape::Table),
        // A checkout's row is keyed under its page, a booking's deposit under its event: each goes with its own.
        KindDecl::new(kinds::DEPOSIT, kinds::DEPOSIT, Shape::Table)
            .goes_with(&[calendar::EVENT])
            .both_stand(),
        KindDecl::new(kinds::PAYMENT_FILLER, kinds::PAYMENT_FILLER, Shape::Table).both_stand(),
    ]
}

/// The verbs.
fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [effects::ROWS];
    // A press that arms the invitation's job says so: the rows, and the send it arms; while the invitation is
    // closed it arms nothing and says its rows alone.
    let arming: &[Name] = if INVITATION_OPEN {
        &[effects::ROWS, effects::INVITATION_ARMED]
    } else {
        &fx
    };
    let write = |name: Name, input, output, undo| {
        VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &fx)
    };
    let press = |name: Name, input, output, undo| {
        VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, arming)
    };
    // An answer that carries a bearer link (the page's token, a hold's, a booking's cancel and move tokens) is
    // kept nowhere: a press again is answered by the body, from digests.
    let unkept = |verb: VerbDecl| VerbDecl {
        answer_not_kept: true,
        ..verb
    };
    let mut declared = vec![
        VerbDecl::read(verbs::SLOTS, form::SLOTS_QUERY, form::SLOTS_SHOWN),
        VerbDecl::read(verbs::BOOKING_READ, form::BOOKING_REF, form::BOOKING_SEEN),
        // A hold lapses by itself and a new hold of the session replaces it; no verb releases one: no undo is said.
        unkept(write(
            verbs::HOLD,
            form::HOLD_ASK,
            form::HELD,
            Undo::Unstated,
        )),
        unkept(
            press(
                verbs::CONFIRM,
                form::CONFIRM_ASK,
                form::CONFIRMED,
                Undo::ByVerb {
                    verb: verbs::CANCEL,
                },
            )
            .calling(payment::PORT, payment::READ),
        ),
        press(
            verbs::RESCHEDULE,
            form::MOVE_ASK,
            form::MOVED,
            Undo::ByVerb {
                verb: verbs::RESCHEDULE,
            },
        ),
        press(
            verbs::CANCEL,
            form::CANCEL_ASK,
            form::CANCELLED,
            Undo::OneWay,
        ),
        // A put replaces the terms whole and answers no earlier terms: nothing here restores them, so no undo is said.
        write(
            verbs::EVENT_TYPE_PUT,
            form::EVENT_TYPE_PUT,
            form::EVENT_TYPE_STORED,
            Undo::Unstated,
        ),
        write(
            verbs::PAGE_PUT,
            form::PAGE_PUT,
            form::PAGE_STORED,
            Undo::Unstated,
        ),
        // Publishing shows derived offers to anyone who holds the page's token: a send, and a guarded effect
        // (`checkin.class.outbound_send` until a class for "open to the public" stands, G90).
        unkept(VerbDecl::write(
            verbs::PAGE_PUBLISH,
            form::PAGE_REF,
            form::PUBLISHED,
            OUTBOUND_SEND,
            Undo::ByVerb {
                verb: verbs::PAGE_UNPUBLISH,
            },
            &[effects::ROWS, effects::SHOWN_TO_PUBLIC],
        )),
        write(
            verbs::PAGE_UNPUBLISH,
            form::PAGE_REF,
            form::PAGE_STORED,
            Undo::ByVerb {
                verb: verbs::PAGE_PUBLISH,
            },
        ),
        // CLOSED UNTIL G58 (it answers `booking.deposit_not_offered`).
        write(
            verbs::PAYMENT_FILLER_SET,
            form::FILLER,
            form::FILLER,
            Undo::Unstated,
        ),
        // CLOSED UNTIL G58 (the checkout, the Owner's return and the two jobs of the deposit: the first two answer
        // `booking.deposit_not_offered`, the jobs find nothing). The declarations stand for the code kept in the tree.
        // The checkout opens an authorisation at the far side; the lease's job lets it go.
        write(
            verbs::CHECKOUT_OPEN,
            form::CHECKOUT_ASK,
            form::CHECKOUT_OPENED,
            Undo::Unstated,
        )
        .calling(payment::PORT, payment::OPEN),
        // The Owner's return of a deposit: the act that owes money back (billing, as the brief declares it); the
        // settle job moves the money. Money that went back does not come back: one-way. In no preset but the
        // Owner's (the design's choice 3).
        VerbDecl::write(
            verbs::DEPOSIT_RETURN,
            form::DEPOSIT_RETURN_ASK,
            form::DEPOSIT_RETURNED,
            BILLING,
            Undo::OneWay,
            &fx,
        )
        .calling(payment::PORT, payment::READ),
        // The two jobs of the deposit: the body refuses any call but the pack's own firing.
        write(
            jobs::DEPOSIT_SETTLE,
            form::CORE_FRAME,
            form::COUNT,
            Undo::Unstated,
        )
        .calling(payment::PORT, payment::READ)
        .calling(payment::PORT, payment::CAPTURE)
        .calling(payment::PORT, payment::VOID)
        .calling(payment::PORT, payment::REFUND)
        .calling(payment::PORT, payment::FIND_REFUNDS),
        write(
            jobs::CHECKOUT_EXPIRE,
            form::CORE_FRAME,
            form::COUNT,
            Undo::Unstated,
        )
        .calling(payment::PORT, payment::READ)
        .calling(payment::PORT, payment::VOID),
        // The sweep's verb: the body refuses any call but the pack's own firing.
        write(
            jobs::HOLD_SWEEP,
            form::CORE_FRAME,
            form::COUNT,
            Undo::Unstated,
        ),
        // The entry that hears, and the entry of the pack's work: only the core calls them.
        // A move or a cancel heard from calendar arms the invitation's job as a press does.
        VerbDecl {
            callers: Callers::CoreOnly,
            ..VerbDecl::write(
                jobs::HEARD,
                form::CORE_FRAME,
                form::COUNT,
                STANDING_GRANT_WORK,
                Undo::Unstated,
                arming,
            )
        },
    ];
    if INVITATION_OPEN {
        // The invitation's job: an outbound send, one-way; the body refuses any call but the pack's own firing. It
        // writes no row itself: what it does is hand the booking's invitation to calendar's send.
        declared.push(VerbDecl::write(
            jobs::INVITE_SEND,
            form::CORE_FRAME,
            form::COUNT,
            OUTBOUND_SEND,
            Undo::OneWay,
            &[effects::ROWS, effects::SENT_OUTSIDE],
        ));
    }
    declared
}

/// The Setting keys, including a separate Owner-only default for each privileged act.
fn declared_keys() -> Vec<KeyDecl> {
    let int = |name, n: i64| {
        KeyDecl::new(
            name,
            Value::Int(n),
            Value::Int(n),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault])
    };
    // A cap nobody has set is no cap; one that is set binds.
    let not_set = |name| {
        KeyDecl::new(
            name,
            Value::Absent,
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
        .at(&[PlaceKind::Vault])
    };
    let every = Trigger::Every {
        period_ms: defaults::HOLD_SWEEP_EVERY_MS,
        first: None,
    }
    .to_value();
    let settle = Trigger::Every {
        period_ms: defaults::DEPOSIT_SETTLE_EVERY_MS,
        first: None,
    }
    .to_value();
    vec![
        KeyDecl::new(
            keys::DEPOSIT_SETTLE_EVERY,
            settle.clone(),
            settle,
            CompareRule::NotComparable,
        )
        .on_change(ChangeHook {
            jobs_armed_again: vec![jobs::DEPOSIT_SETTLE],
            waits_cleared: Vec::new(),
        }),
        int(keys::CHECKOUT_TTL_SECS, defaults::CHECKOUT_TTL_SECS),
        int(keys::CHECKOUT_MAX_SECS, defaults::CHECKOUT_MAX_SECS),
        int(keys::DEPOSIT_RETRY_SECS, defaults::DEPOSIT_RETRY_SECS),
        KeyDecl::new(
            keys::DEPOSIT_HOST_CANCEL_REFUND,
            Value::Text("full".into()),
            Value::Text("full".into()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Row])
        .rows_of(&[kinds::EVENT_TYPE])
        .sync(Sync::Install),
        KeyDecl::new(
            keys::HOLD_SWEEP_EVERY,
            every.clone(),
            every,
            CompareRule::NotComparable,
        )
        .on_change(ChangeHook {
            jobs_armed_again: vec![jobs::HOLD_SWEEP],
            waits_cleared: Vec::new(),
        }),
        // Off: a booking that has started is not moved (it keeps a no-show's deposit rule whole).
        KeyDecl::new(
            keys::RESCHEDULE_AFTER_START,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault]),
        int(keys::HOLD_TTL_SECS, defaults::HOLD_TTL_SECS),
        int(
            keys::PUBLIC_SLOTS_PAGE_SIZE,
            defaults::PUBLIC_SLOTS_PAGE_SIZE,
        ),
        not_set(keys::EVENT_TYPE_MAX_LENGTHS),
        int(
            keys::CONFIRM_ALTERNATIVES_PAD_SECS,
            defaults::CONFIRM_ALTERNATIVES_PAD_SECS,
        ),
    ]
}

/// The Owner holds every power. An admin and an agent's Grant (`delegate`): all but the publish (the brief's
/// preset row; the design's choice 3: a preset, not a lock).
fn role_presets() -> Vec<RolePreset> {
    let all = [
        verbs::SLOTS,
        verbs::BOOKING_READ,
        verbs::HOLD,
        verbs::CONFIRM,
        verbs::RESCHEDULE,
        verbs::CANCEL,
        act_power_name(verbs::RESCHEDULE.as_str()).expect("booking.power.reschedule"),
        act_power_name(verbs::CANCEL.as_str()).expect("booking.power.cancel"),
        verbs::EVENT_TYPE_PUT,
        verbs::PAGE_PUT,
        verbs::PAGE_UNPUBLISH,
    ];
    [ADMIN, DELEGATE]
        .into_iter()
        .map(|role| RolePreset {
            role,
            powers: all.iter().cloned().collect(),
        })
        .collect()
}
