//! The home pick and the residence level: "Settings on a Machine, capped by its Grant" (DESIGN.md
//! 3.4; step 2, 4.2). Machine declares the two keys at the place "a machine"
//! (`core_decls::setting::PlaceKind::Machine`), and the pure check that a residence level is within what
//! the machine's Grant admits. Whether a machine may become the home machine is Replica's, at the
//! hand-over; Machine gives the pick and the value Replica needs ([`HomeCandidate`]).

use crate::naming::AgentReachDefault;
use crate::{MachineId, MachinePart, MachineState, Residence, powers, words};
use core_decls::grant::Holder;
use core_grant::{GrantPart, Reach, Verdict, judge_with};
use core_people::{ActDraft, PeoplePart};
use core_base::register::{Name, Refusal};
use core_rows::scope::Moment;
use core_scope::ParentChain;
use core_decls::setting::{
    AbsentEnd, CompareRule, KeyDecl, PlaceKind, SuppliedRule, Sync, Value, ValueType,
};
use core_setting::{
    ACT_SET, KeyTable, SettingActPayload, SettingPart, SettingPlace, SlotId, SlotRead,
    SlotStanding, SlotWrite,
};
use core_vault::ActId;
use serde::{Deserialize, Serialize};

/// The residence level of a machine: an owner's Setting at the machine, travelling as his signed
/// act (`sync: vault`).
pub const KEY_RESIDENCE: Name = Name::new("machine.residence");
/// The pick of the home machine, read as a Setting at each machine: true at the picked machine.
pub const KEY_HOME_PICK: Name = Name::new("machine.home_pick");
/// Whether a machine may be removed while no other machine that is in keeps everything. Off by
/// default; the guard is [`crate::removal::removal_leaves_a_full_copy`].
pub const KEY_REMOVE_LAST_FULL_COPY: Name = Name::new("machine.remove_last_full_copy");
/// How long the stop of a supplied door waits for an in-flight connection or challenge before
/// forcing stop, in milliseconds. Absent (the default): no timeout (the drain waits for live lines
/// and proved calls).
pub const KEY_DOOR_STOP_WAIT_MS: Name = Name::new("machine.door_stop_wait_ms");
/// How long one query to the GPU card tool (`nvidia-smi`) may wait for a first answer, in
/// milliseconds. Knob starting at 4,000 ms; 0 means no deadline.
pub const KEY_CARD_TOOL_WAIT_MS: Name = Name::new("machine.card_tool_wait_ms");
/// Default wait for [`KEY_CARD_TOOL_WAIT_MS`]: 4 seconds.
pub const CARD_TOOL_WAIT_DEFAULT_MS: i64 = 4_000;
/// How many characters of a start the door/hook shows inline before its map names the reads for
/// the rest. Knob starting at 2,000 characters; 0 means show the whole start.
pub const KEY_START_SHOWN_CHARS: Name = Name::new("machine.start_shown_chars");
/// Default inline preview length for [`KEY_START_SHOWN_CHARS`]: 2,000 characters.
pub const START_SHOWN_DEFAULT_CHARS: i64 = 2_000;
/// How much fuel one step of a guest's JavaScript program may burn on this machine, in the fence's
/// units (about one an instruction). A step ends where the program calls a verb, or ends. Knob
/// starting at 2,000,000,000 units; 0 means no fuel cap.
pub const KEY_CODE_GUEST_BUDGET: Name = Name::new("machine.code_guest.budget");
/// Default fuel of a step for [`KEY_CODE_GUEST_BUDGET`]: 2,000,000,000 units.
pub const CODE_GUEST_BUDGET_DEFAULT: i64 = 2_000_000_000;
/// Where this machine's WebSocket door listens: a bindable host/network address or Unix socket
/// path. Default: loopback with an ephemeral port (`127.0.0.1:0`).
pub const KEY_WS_LISTEN: Name = Name::new("machine.ws_listen");
/// Default listen address of a machine's WebSocket door when [`KEY_WS_LISTEN`] is unset or
/// unreadable.
pub const DEFAULT_WS_LISTEN: &str = "127.0.0.1:0";
/// Reachable outside-door address carried in invitation lines made on this machine: empty (`""`,
/// default) means none is known (invites still succeed and say so, and join takes an address beside
/// the line).
pub const KEY_WS_ADDRESS: Name = Name::new("machine.ws_address");
/// Whether this machine's outside WebSocket door accepts plain (unsealed) TCP connections on a
/// place that is not loopback (for a route that seals by itself). Default: `false` (sealed TLS 1.3
/// only beyond loopback; plain stays served on loopback and Unix sockets).
pub const KEY_WS_PLAIN_BEYOND_LOOPBACK: Name = Name::new("machine.ws_plain_beyond_loopback");
/// Pace between automatic redial attempts after a network peer link drops or is refused, in
/// milliseconds. Install-local knob with no fixed retry cap and no upper cap; non-positive values
/// fall back to [`PEER_REDIAL_DEFAULT_MS`].
pub const KEY_PEER_REDIAL_MS: Name = Name::new("machine.peer_redial_ms");
/// Default redial pace for [`KEY_PEER_REDIAL_MS`]: 500 milliseconds.
pub const PEER_REDIAL_DEFAULT_MS: i64 = 500;
/// Which machines of a rooted vault an agent's Grant counts on (GR-8), at the vault: `any_admitted_machine` (the
/// default: every machine that is in) or `named_only` (only a machine named for the agent by `machine.name_agent`, and
/// the one machine of a vault that has one machine in). Risky: it decides whether an agent's writes on a machine not
/// named for it run or wait for a holder's tap. Any other word is refused ([`agent_reach_default_rule`]); a value that
/// does not read, and a slot that does not stand settled, read as `named_only` ([`agent_reach_default`]).
pub const KEY_AGENT_REACH_DEFAULT: Name = Name::new("machine.agent_reach_default");
/// Where this machine's HTTP MCP door listens on loopback: empty (`""`, default) means not served;
/// otherwise a loopback socket address (`127.0.0.1:<port>` or `[::1]:<port>`). Non-loopback
/// addresses are refused before commit and before bind.
pub const KEY_MCP_HTTP_LISTEN: Name = Name::new("machine.mcp_http_listen");

/// A validated loopback TCP socket address for [`KEY_MCP_HTTP_LISTEN`]. Construction is impossible
/// for any non-loopback IP, hostname, Unix path, URL, or padded text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoopbackListen(std::net::SocketAddr);

impl LoopbackListen {
    /// Parses `raw`: empty string means unset (`Ok(None)`); otherwise requires an exact loopback
    /// `SocketAddr` literal (`addr.ip().is_loopback()`), refusing any non-loopback address.
    pub fn parse(raw: &str) -> Result<Option<Self>, Refusal> {
        if raw.is_empty() {
            return Ok(None);
        }
        if raw.trim() != raw {
            return Err(Refusal::new(
                words::MCP_HTTP_NOT_LOOPBACK,
                "machine.mcp_http_listen must be empty or a loopback socket address with no surrounding whitespace",
            ));
        }
        let addr: std::net::SocketAddr = raw.parse().map_err(|_| {
            Refusal::new(
                words::MCP_HTTP_NOT_LOOPBACK,
                "machine.mcp_http_listen must be empty or a loopback socket address (127.0.0.1:<port> or [::1]:<port>)",
            )
        })?;
        if !addr.ip().is_loopback() {
            return Err(Refusal::new(
                words::MCP_HTTP_NOT_LOOPBACK,
                "machine.mcp_http_listen refuses non-loopback addresses: use 127.0.0.1:<port> or [::1]:<port>",
            ));
        }
        Ok(Some(Self(addr)))
    }

    /// Parses a Setting [`Value`] for [`KEY_MCP_HTTP_LISTEN`].
    pub fn of_value(value: &Value) -> Result<Option<Self>, Refusal> {
        let text = value.as_text().ok_or_else(|| {
            Refusal::new(
                words::MCP_HTTP_NOT_LOOPBACK,
                "machine.mcp_http_listen takes a text loopback socket address or empty string",
            )
        })?;
        Self::parse(text)
    }

    pub fn addr(&self) -> std::net::SocketAddr {
        self.0
    }
}

/// The step profile of this machine's host (chapter 9, "The measurement row"): [`STEP_PROFILE_OFF`] (the default),
/// [`STEP_PROFILE_ALL`], or the names of the verbs to record, separated by commas or spaces. Turned while the host
/// runs, like a log between normal and debug; it changes no answer and no receipt.
pub const KEY_STEP_PROFILE: Name = Name::new("machine.step_profile");
/// No call is recorded and no clock is read for a profile.
pub const STEP_PROFILE_OFF: &str = "off";
/// Every verb is recorded.
pub const STEP_PROFILE_ALL: &str = "all";

/// Which compiled-in ML-DSA-87 provider serves on this machine: `"fastpq"` (the second provider,
/// default) or `"ml-dsa"` (the first provider, `ml-dsa` 0.1.2). Install-local and risky: only the
/// Owner (or a Grant naming it) may switch crypto providers, and an unreadable or unknown value
/// falls back safely to the first provider (`"ml-dsa"`).
pub const KEY_MLDSA87_PROVIDER: Name = Name::new("machine.crypto.mldsa87_provider");
/// The second ML-DSA-87 provider (vendored four-target fastpq): the default.
pub const MLDSA87_PROVIDER_FASTPQ: &str = "fastpq";
/// The first ML-DSA-87 provider (`ml-dsa` 0.1.2): fallback and strictest setting value.
pub const MLDSA87_PROVIDER_ML_DSA: &str = "ml-dsa";

/// Resolves [`KEY_MLDSA87_PROVIDER`] to a compiled-in provider; an unknown value or wrong type
/// falls back to the first provider (`ml-dsa` 0.1.2).
pub fn mldsa87_provider_of_value(value: &Value) -> core_secret::signing::MlDsa87ProviderId {
    value
        .as_text()
        .and_then(core_secret::signing::MlDsa87ProviderId::parse)
        .unwrap_or(core_secret::signing::MlDsa87ProviderId::RustCrypto)
}

/// Extra host paths this machine's Owner lets every job unit on this machine read, read-only
/// (`Value::List` of `Value::Text` absolute paths). Default: empty (nothing more than row 1's
/// view). Install-local and risky: only the Owner (or a Grant of the Owner's naming this key)
/// may change it; an unreadable or conflicted row reads as empty (nothing more).
pub const KEY_UNIT_READABLE_PATHS: Name = Name::new("machine.unit_readable_paths");

/// Plain-words description shown where Settings are described (`setting.set` schema): warns that
/// every unit of every orderer on this machine reads the named host paths read-only.
pub const UNIT_READABLE_PATHS_TEXT: &str = "`machine.unit_readable_paths` (a List of Text \
    absolute host paths, at Machine, risky, empty by default) names extra host paths that stand \
    read-only in every job unit's view on this machine: every unit of every orderer on this \
    machine reads these. Leave it empty for nothing more; a named path that cannot be bound \
    refuses the unit's start.";

/// Decodes [`KEY_UNIT_READABLE_PATHS`] from a Setting [`Value`]: a list of text host paths,
/// deduplicated in order. Any other value kind, or a list holding a non-text entry, cannot be
/// read and yields empty (nothing more than row 1's view).
pub fn unit_readable_paths_of_value(value: &Value) -> Vec<std::path::PathBuf> {
    let Some(items) = value.as_list() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(items.len());
    let mut seen = std::collections::BTreeSet::new();
    for item in items {
        let Some(text) = item.as_text() else {
            return Vec::new();
        };
        if seen.insert(text) {
            out.push(std::path::PathBuf::from(text));
        }
    }
    out
}

/// The extra host paths named by [`KEY_UNIT_READABLE_PATHS`] in force on `machine`. Where the
/// Setting is unset, missing from `keys`, unreadable, or conflicted, returns empty (nothing more
/// than row 1's view).
pub fn unit_readable_paths_in_force(
    view: &dyn core_rows::store::View,
    keys: &KeyTable,
    machine: &MachineId,
) -> Vec<std::path::PathBuf> {
    let at = core_setting::ReadAt {
        machine: Some(machine.0),
        ..core_setting::ReadAt::vault()
    };
    match core_setting::value_in_force(view, keys, &KEY_UNIT_READABLE_PATHS, &at) {
        Ok(in_force) if in_force.standing == core_setting::SlotStanding::Settled => {
            unit_readable_paths_of_value(&in_force.value)
        }
        _ => Vec::new(),
    }
}

/// What [`KEY_STEP_PROFILE`] asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepProfile {
    Off,
    All,
    Verbs(std::collections::BTreeSet<String>),
}

impl StepProfile {
    /// The words of the Setting; a value of another type, or one that names nothing, is off.
    pub fn of_value(value: &Value) -> StepProfile {
        let Value::Text(text) = value else {
            return StepProfile::Off;
        };
        let named = text.split([',', ' ']).filter(|word| !word.is_empty());
        let verbs: std::collections::BTreeSet<String> = named.map(String::from).collect();
        match verbs.len() {
            0 => StepProfile::Off,
            1 if verbs.contains(STEP_PROFILE_OFF) => StepProfile::Off,
            1 if verbs.contains(STEP_PROFILE_ALL) => StepProfile::All,
            _ => StepProfile::Verbs(verbs),
        }
    }
}

/// The six residence levels (CROSS-ARCH-0024 `#my-network`, item 02: "Thin, shallow (the default),
/// follow worlds, recent N months, predicted, full copy"), in the page's order.
// TRIAL[machine-9]: the levels are not one order of "how much": thin and shallow hold less than each of the three middle levels and full copy holds most, but follow worlds, recent N months and predicted cut along different axes (worlds, time, the home's walk), so the number names a level and orders only that chain; the key `machine.residence` is declared with no order for this reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[repr(u8)]
pub enum ResidenceLevel {
    Thin = 1,
    Shallow = 2,
    FollowWorlds = 3,
    RecentMonths = 4,
    Predicted = 5,
    FullCopy = 6,
}

impl ResidenceLevel {
    /// "shallow (the default)".
    pub const DEFAULT: ResidenceLevel = ResidenceLevel::Shallow;
    const ALL: [ResidenceLevel; 6] = [
        ResidenceLevel::Thin,
        ResidenceLevel::Shallow,
        ResidenceLevel::FollowWorlds,
        ResidenceLevel::RecentMonths,
        ResidenceLevel::Predicted,
        ResidenceLevel::FullCopy,
    ];

    pub fn of(residence: Residence) -> Result<ResidenceLevel, Refusal> {
        ResidenceLevel::ALL
            .into_iter()
            .find(|l| *l as u8 == residence.0)
            .ok_or_else(|| Refusal::new(words::RESIDENCE_UNKNOWN, "a residence level is one of the six, 1 to 6"))
    }
    pub fn of_value(value: &Value) -> Result<ResidenceLevel, Refusal> {
        let n = value.as_int().filter(|n| (1..=6).contains(n)).ok_or_else(|| {
            Refusal::new(words::RESIDENCE_UNKNOWN, "the value of machine.residence is a level from 1 to 6")
        })?;
        ResidenceLevel::of(Residence(n as u8))
    }
    pub fn residence(self) -> Residence {
        Residence(self as u8)
    }
    pub fn value(self) -> Value {
        Value::Int(self as i64)
    }
    /// The level's row in [`RESIDENCE_LEVELS`].
    pub fn row(self) -> &'static ResidenceLevelRow {
        RESIDENCE_LEVELS.iter().find(|r| r.level == self).expect("the table holds each of the six levels (tested)")
    }
}

/// One level of the residence dial, as data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResidenceLevelRow {
    /// The level's number ([`Residence`]), its place in the page's list.
    pub number: u8,
    pub level: ResidenceLevel,
    /// The page's name for it.
    pub name: &'static str,
    /// What a machine at this level holds, always inside what its Grant admits ("Grants cap every
    /// level", `#my-network` item 03).
    pub holds: &'static str,
    /// Whether a machine at this level can become the home machine.
    pub may_become_home: bool,
}

/// The six levels, in the page's order and with its names: CROSS-ARCH-0024 `#my-network` item 02
/// ("Thin, shallow (the default), follow worlds, recent N months, predicted, full copy"), item 04
/// ("Only a full copy can become home"), `#path-e-residence` and ARCH-0023b `#partial-sync` ("On
/// enrol it takes the root document and a thin index of the current windows: what exists, titles
/// and times"), `#predicted-level` ("Home computes PPR over the worlds the machine may hold").
/// Replica's `RESIDENCE_LEVELS` is the same table read from the same page, word for word; Replica
/// sits above Machine, so the two are compared where both are seen (the Gate).
pub const RESIDENCE_LEVELS: &[ResidenceLevelRow] = &[
    ResidenceLevelRow {
        number: 1,
        level: ResidenceLevel::Thin,
        name: "thin",
        // The page names the thin level and says nothing of what it holds: this line is Replica's reading.
        holds: "no copy of the vault: it asks a serving machine over the wire",
        may_become_home: false,
    },
    ResidenceLevelRow {
        number: 2,
        level: ResidenceLevel::Shallow,
        name: "shallow (the default)",
        holds: "the root document, a thin index of the current windows (what exists, titles and times) and what it opened",
        may_become_home: false,
    },
    ResidenceLevelRow {
        number: 3,
        level: ResidenceLevel::FollowWorlds,
        name: "follow worlds",
        holds: "every row of the worlds it follows",
        may_become_home: false,
    },
    ResidenceLevelRow {
        number: 4,
        level: ResidenceLevel::RecentMonths,
        name: "recent N months",
        holds: "every row written in the last N months",
        may_become_home: false,
    },
    ResidenceLevelRow {
        number: 5,
        level: ResidenceLevel::Predicted,
        name: "predicted",
        holds: "the structure, and the windows and entity documents the home machine's walk over its admitted worlds predicts",
        may_become_home: false,
    },
    ResidenceLevelRow {
        number: 6,
        level: ResidenceLevel::FullCopy,
        name: "full copy",
        holds: "everything its Grant admits: a live backup and a standby home",
        may_become_home: true,
    },
];

/// Machine's keys: the level and the home pick at the place "a machine", and the vault's switch
/// for the removal of the last full copy. The two that guard a loss that cannot be undone are
/// declared risky (changed only by the Owner, or under a Grant of his that names the key): handing
/// the home over and removing a machine can each end with data that has no other copy.
///
/// Both are declared with no order (ARCH-0086 1.5 `none`): the narrowest row decides, so the
/// machine's own row is read as it is ("full copy" reads as full copy) and a machine with no row
/// reads the accepted default (shallow). It is the owner's choice at that machine, not a narrowing
/// of the default ("Sync-all stays a per-machine choice beside the shallow default",
/// CROSS-ARCH-0024 `#my-network`). The dial has no lawful order (machine-9), and "A key with no
/// order has no safe moves. Only its holders move it" (ARCH-0086 1.5): a change is the owner's or a
/// holder's, and two different values made apart conflict until a later act settles them. The cap
/// by the Grant is Machine's check ([`residence_within_grant`], [`residence_in_force`]): Setting
/// sits below Grant and cannot see it. NOTES.md, "Second pass", item 2.
// CHOICE[T25]: the trial's reading is kept: both keys are declared with no order, so a machine's own row is read as it is and every change is its holder's; what each of the six levels holds and whether the dial has an order is not decided.
// TRIAL[machine-13]: "the home pick is a Setting" and "the pick is a signed act of Machine's kind" (step 3 1.13) cannot both carry it: a Setting has no rule that one machine only is true, so the pick is carried by `machine.home_picked` and this key is its read side, written on each machine from its own fold (`sync: install`).
pub fn setting_keys() -> Vec<KeyDecl> {
    vec![
        KeyDecl::new(KEY_RESIDENCE, ResidenceLevel::DEFAULT.value(), ResidenceLevel::Thin.value(), CompareRule::NotComparable)
            .at(&[PlaceKind::Machine]),
        // Risky: the home is the machine that keeps everything, and a pick of a copy that is not
        // full (RP-8 is a default) leaves rows behind on a machine that may never come back. The
        // level above is normal: a lower level drops copies of rows that the home still holds.
        KeyDecl::new(KEY_HOME_PICK, Value::Bool(false), Value::Bool(false), CompareRule::NotComparable)
            .at(&[PlaceKind::Machine])
            .sync(Sync::Install)
            .risky(),
        // Risky: with it on, a removal may leave the vault with no machine that keeps everything.
        KeyDecl::new(KEY_REMOVE_LAST_FULL_COPY, Value::Bool(false), Value::Bool(false), CompareRule::NotComparable)
            .at(&[PlaceKind::Vault])
            .risky(),
        // Risky: it decides whether an agent's writes on a machine not named for it run or wait for a holder's tap.
        // No order: each change is the Owner's, or under a Grant of his that names the key. Machine supplies the check
        // that refuses any other word; a row that does not read stands as `named_only`, the narrower reach.
        KeyDecl::new(
            KEY_AGENT_REACH_DEFAULT,
            Value::Text(AgentReachDefault::AnyAdmittedMachine.setting().into()),
            Value::Text(AgentReachDefault::NamedOnly.setting().into()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault])
        .risky()
        .supplied_rule(KEY_AGENT_REACH_DEFAULT),
        // Door stop wait: absent (no deadline cutting live work) by default; any explicit ms cap is stricter.
        KeyDecl::new(KEY_DOOR_STOP_WAIT_MS, Value::Absent, Value::Int(0), CompareRule::SmallerIsStricter)
            .absent(AbsentEnd::Loosest, ValueType::Int)
            .at(&[PlaceKind::Machine]),
        // First-answer wait for the GPU card tool: knob starting at 4,000 ms (unordered so the machine row may raise or lower it, or set 0 for no deadline).
        KeyDecl::new(
            KEY_CARD_TOOL_WAIT_MS,
            Value::Int(CARD_TOOL_WAIT_DEFAULT_MS),
            Value::Int(CARD_TOOL_WAIT_DEFAULT_MS),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Machine]),
        // Inline preview length of a start: knob starting at 2,000 chars (unordered so the machine row may raise or lower it, or set 0 for the whole start).
        KeyDecl::new(
            KEY_START_SHOWN_CHARS,
            Value::Int(START_SHOWN_DEFAULT_CHARS),
            Value::Int(START_SHOWN_DEFAULT_CHARS),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Machine]),
        // Fuel of one step of a guest's program: knob starting at 2,000,000,000 units (unordered so the machine row may raise or lower it, or set 0 for no cap).
        KeyDecl::new(
            KEY_CODE_GUEST_BUDGET,
            Value::Int(CODE_GUEST_BUDGET_DEFAULT),
            Value::Int(CODE_GUEST_BUDGET_DEFAULT),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Machine]),
        // Risky: setting a network address exposes plain-TCP frames on that network, so only the
        // Owner (or a Grant of the Owner's that names the key) may change it. Install-local: a
        // machine's bind address or local Unix socket path is about this machine alone.
        KeyDecl::new(
            KEY_WS_LISTEN,
            Value::Text(DEFAULT_WS_LISTEN.into()),
            Value::Text(DEFAULT_WS_LISTEN.into()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Machine])
        .sync(Sync::Install)
        .risky(),
        // Risky: naming the reachable outside-door address carried in invitation lines directs
        // invitees where to send their invitation secret, so only the Owner (or a Grant of the
        // Owner's that names the key) may change it. Install-local: a machine's reachable address
        // belongs to this machine alone. Empty (`""`) by default (none known).
        KeyDecl::new(
            KEY_WS_ADDRESS,
            Value::Text(String::new()),
            Value::Text(String::new()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Machine])
        .sync(Sync::Install)
        .risky(),
        // Risky: allowing plain (unsealed) TCP connections beyond loopback exposes calls and
        // invitation secrets on that route, so only the Owner (or a Grant of the Owner's that
        // names the key) may enable it (for a route that seals by itself). Install-local: belongs
        // to this machine alone. False by default (sealed only beyond loopback).
        KeyDecl::new(
            KEY_WS_PLAIN_BEYOND_LOOPBACK,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Machine])
        .sync(Sync::Install)
        .risky(),
        // Install-local redial pace for network peer links: unordered so the machine row may raise
        // or lower it freely with no fixed cap; defaults to 500 ms.
        KeyDecl::new(
            KEY_PEER_REDIAL_MS,
            Value::Int(PEER_REDIAL_DEFAULT_MS),
            Value::Int(PEER_REDIAL_DEFAULT_MS),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Machine])
        .sync(Sync::Install),
        // Risky: naming a loopback address starts this machine's HTTP MCP door. Unset (`""`) by
        // default (not served). Non-loopback addresses are refused before commit and before bind.
        KeyDecl::new(
            KEY_MCP_HTTP_LISTEN,
            Value::Text(String::new()),
            Value::Text(String::new()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Machine])
        .sync(Sync::Install)
        .risky(),
        // The step profile: about this machine's own host alone, and it refuses nothing.
        KeyDecl::new(
            KEY_STEP_PROFILE,
            Value::Text(STEP_PROFILE_OFF.into()),
            Value::Text(STEP_PROFILE_OFF.into()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Machine])
        .sync(Sync::Install),
        // Risky: switches which compiled-in ML-DSA-87 provider serves on this machine. Defaults to
        // the second provider (`fastpq`); an unreadable or conflicted row reads as the first
        // provider (`ml-dsa`).
        KeyDecl::new(
            KEY_MLDSA87_PROVIDER,
            Value::Text(MLDSA87_PROVIDER_FASTPQ.into()),
            Value::Text(MLDSA87_PROVIDER_ML_DSA.into()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Machine])
        .sync(Sync::Install)
        .risky(),
        // Risky: naming a host path widens what every job unit of every orderer on this machine
        // may read (read-only), so only the Owner (or a Grant of the Owner's that names the key)
        // may change it. Install-local: host paths belong to this machine alone. Unordered
        // (`NotComparable`) because a risky ordered key at Machine alone would meet against the
        // empty default and always read empty; default and strictest are both empty (nothing more).
        KeyDecl::new(
            KEY_UNIT_READABLE_PATHS,
            Value::List(Vec::new()),
            Value::List(Vec::new()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Machine])
        .sync(Sync::Install)
        .risky(),
    ]
}

/// The slot of a machine's residence level in Setting.
pub fn residence_slot(machine: &MachineId) -> SlotId {
    SlotId { key: KEY_RESIDENCE, place: SettingPlace::Machine(machine.0) }
}

/// The rule Machine supplies for [`KEY_AGENT_REACH_DEFAULT`]: the key has no order, and a change that writes any word
/// but `any_admitted_machine` or `named_only` is refused ([`words::AGENT_REACH_DEFAULT_UNKNOWN`]). A clear passes: the
/// slot then reads the default.
pub fn agent_reach_default_rule() -> SuppliedRule {
    SuppliedRule {
        no_wider: |a, b| a == b,
        check: |_, value, _| {
            if value.is_some_and(|v| v.as_text().and_then(AgentReachDefault::from_setting).is_none()) {
                return Err(Refusal::new(
                    words::AGENT_REACH_DEFAULT_UNKNOWN,
                    "machine.agent_reach_default must be any_admitted_machine or named_only",
                ));
            }
            Ok(())
        },
        check_signed: None,
    }
}

/// The rules Machine supplies for its keys, each handed in as `owner`'s: the Gate declares Machine's keys in the core's
/// declaration and hands them under the core's name; Machine's own table ([`key_table`]) under `machine`.
pub fn supplied_rules(owner: Name) -> Vec<(Name, Name, SuppliedRule)> {
    vec![(owner, KEY_AGENT_REACH_DEFAULT, agent_reach_default_rule())]
}

/// Machine's keys as a table of keys, with the rules Machine supplies, under the notion's name `machine`.
pub fn key_table() -> KeyTable {
    let machine = Name::new("machine");
    KeyTable::build_with(setting_keys().into_iter().map(|k| (machine.clone(), k)), supplied_rules(machine.clone()))
        .expect("Machine's keys are declared once and hold together (tested)")
}

/// [`key_table`], made once for the readers of Setting's part below.
fn machine_keys() -> &'static KeyTable {
    static KEYS: std::sync::LazyLock<KeyTable> = std::sync::LazyLock::new(key_table);
    &KEYS
}

/// True when Setting's part says the vault lets its last full copy be removed
/// ([`KEY_REMOVE_LAST_FULL_COPY`]). No act on the slot, or a value that does not read: false, the
/// strictest (SG-2).
pub fn allows_removing_last_full_copy(setting: &SettingPart) -> bool {
    let slot = SlotId { key: KEY_REMOVE_LAST_FULL_COPY, place: SettingPlace::Vault };
    matches!(setting.read(&slot, machine_keys(), &SlotRead::NoRow), Some((SlotRead::Value(v), _)) if v.as_bool() == Some(true))
}

/// The vault's [`KEY_AGENT_REACH_DEFAULT`], as Setting's part says it. No act on the slot, or a clear that stands:
/// [`AgentReachDefault::AnyAdmittedMachine`], the key's default. Fails closed to [`AgentReachDefault::NamedOnly`], as
/// the Gate's other readers of a risky word fail closed (`scope.wake_stranger_mode`): a slot that does not stand
/// settled (a change that waits, is held, or conflicts), a row that does not read, and a word that is not one of the
/// two.
pub fn agent_reach_default(setting: &SettingPart) -> AgentReachDefault {
    let slot = SlotId { key: KEY_AGENT_REACH_DEFAULT, place: SettingPlace::Vault };
    match setting.read(&slot, machine_keys(), &SlotRead::NoRow) {
        None => AgentReachDefault::NamedOnly,
        Some((_, standing)) if !matches!(standing, SlotStanding::Empty | SlotStanding::Settled) => AgentReachDefault::NamedOnly,
        Some((SlotRead::NoRow, _)) => AgentReachDefault::default(),
        Some((SlotRead::Value(v), _)) => v.as_text().and_then(AgentReachDefault::from_setting).unwrap_or(AgentReachDefault::NamedOnly),
        Some((SlotRead::Unreadable, _)) => AgentReachDefault::NamedOnly,
    }
}

/// The home keeps everything (RP-8; CROSS-ARCH-0024 `#my-network`): a lower level there would drop
/// rows no other machine is known to hold. The home is Machine's one effective-home verdict
/// ([`MachinePart::effective_home`]): the pick that is in; with none, the machine that made the
/// vault (card T26: "at first ... until the Owner picks another"); with no root, the one machine.
/// The verdict for every path that changes a machine's level: the verb ([`residence_draft`]) and a
/// generic set or clear of [`KEY_RESIDENCE`] at the machine's place. The way through is the risky
/// Setting [`KEY_HOME_PICK`]: move the home, then lower the level.
pub fn home_keeps_everything(part: &MachinePart, machine: &MachineId, level: ResidenceLevel) -> Result<(), Refusal> {
    if level != ResidenceLevel::FullCopy && part.effective_home() == Some(*machine) {
        return Err(Refusal::new(
            words::HOME_KEEPS_EVERYTHING,
            "this machine is the home and keeps everything: move the home with the Setting machine.home_pick, then lower its level",
        ));
    }
    Ok(())
}

/// The level Setting's part says for a machine: the read of its slot by Setting's own rule (an
/// Owner's act counts in full; a proposal, or the machine's own act on a key with no order, counts
/// for what it replaced). No act on the slot: the key's default, shallow. A value that does not
/// read: thin, the strictest (SG-2). A lost accepted default is not seen here (it is a row, not
/// part of the fold); where that matters the reader takes Setting's `value_in_force`.
pub fn residence_from_setting(setting: &SettingPart, machine: &MachineId) -> ResidenceLevel {
    match setting.read(&residence_slot(machine), machine_keys(), &SlotRead::NoRow) {
        None | Some((SlotRead::NoRow, _)) => ResidenceLevel::DEFAULT,
        Some((SlotRead::Value(v), _)) => ResidenceLevel::of_value(&v).unwrap_or(ResidenceLevel::Thin),
        Some((SlotRead::Unreadable, _)) => ResidenceLevel::Thin,
    }
}

/// The draft of the signed Setting act that sets a machine's level: `setting.set` at the
/// machine's slot, naming the slot's heads as seen. Checked first: the machine is in, and the level
/// is within what its Grant admits. The Gate signs it with an Owner's key (a key with no order has
/// no safe move) and folds it as Setting's act; [`MachinePart::follow_setting`] then writes the
/// record. In a rooted vault this is how a paired machine gets its level (gate-j3-4).
pub fn residence_draft(
    part: &MachinePart,
    setting: &SettingPart,
    grants: &GrantPart,
    machine: MachineId,
    level: ResidenceLevel,
    now: Moment,
) -> Result<ActDraft, Refusal> {
    crate::acts::live_machine(part, &machine)?;
    residence_within_grant(level, grants, &machine, now)?;
    home_keeps_everything(part, &machine, level)?;
    let slot = residence_slot(&machine);
    let write = SlotWrite::set(KEY_RESIDENCE, slot.place, &level.value(), setting.heads(&slot));
    Ok(ActDraft { kind: ACT_SET, payload: SettingActPayload { writes: vec![write] }.encode() })
}

fn machine_holds_at(grants: &GrantPart, machine: &MachineId, at: &Reach, now: Moment) -> bool {
    let no_table = Refusal::new(words::HOLDS_NOTHING, "a machine's role Grant is not read for what it may hold");
    let verdict = judge_with(
        &Holder::machine(machine.0),
        &powers::HOLD,
        at,
        grants,
        Err(&no_table),
        &PeoplePart::default(),
        &ParentChain::default(),
        now,
    );
    matches!(verdict, Verdict::Yes(_))
}

/// True when the machine holds a standing Grant that gives [`powers::HOLD`] on the whole vault, now.
/// Only such a machine can ever hold a full copy ("A machine holds only the worlds its grant
/// admits"), so only such a machine can be picked as the home machine.
pub fn grant_reaches_vault(grants: &GrantPart, machine: &MachineId, now: Moment) -> bool {
    machine_holds_at(grants, machine, &Reach::Vault, now)
}

fn holds_somewhere(grants: &GrantPart, machine: &MachineId, now: Moment) -> bool {
    grants.standing_of(&Holder::machine(machine.0)).iter().any(|g| machine_holds_at(grants, machine, &g.reach, now))
}

/// The highest residence level the machine's Grant admits now: a full copy only with a Grant on
/// the whole vault; any other level with a Grant to hold anything; none with no such Grant.
// TRIAL[machine-19]: the page caps the worlds, not the level ("A machine holds only the worlds its grant admits"), and the levels are no one order (machine-9): a full copy under a Grant on one world is every row of that world, yet this ceiling reads it as predicted (number 5); kept, since it sends less, never more.
pub fn residence_ceiling(grants: &GrantPart, machine: &MachineId, now: Moment) -> Option<ResidenceLevel> {
    if grant_reaches_vault(grants, machine, now) {
        Some(ResidenceLevel::FullCopy)
    } else if holds_somewhere(grants, machine, now) {
        Some(ResidenceLevel::Predicted)
    } else {
        None
    }
}

/// The pure check "this residence level is within what the machine's Grant admits" ("Grants cap
/// every level", CROSS-ARCH-0024 `#my-network`, item 03). Which worlds the machine is then sent is
/// Replica's (RP-6).
pub fn residence_within_grant(level: ResidenceLevel, grants: &GrantPart, machine: &MachineId, now: Moment) -> Result<(), Refusal> {
    match residence_ceiling(grants, machine, now) {
        None => Err(Refusal::new(words::HOLDS_NOTHING, "the machine holds no standing Grant to hold anything")),
        Some(ceiling) if level > ceiling => Err(Refusal::new(
            words::GRANT_NOT_WHOLE_VAULT,
            "a full copy needs a Grant on the whole vault; this machine's Grant reaches less",
        )),
        Some(_) => Ok(()),
    }
}

/// The level in force: the Setting's value, capped by the Grant. A value that cannot be read reads
/// as the strictest (SG-2).
pub fn residence_in_force(value: &Value, grants: &GrantPart, machine: &MachineId, now: Moment) -> Option<ResidenceLevel> {
    let set = ResidenceLevel::of_value(value).unwrap_or(ResidenceLevel::Thin);
    residence_ceiling(grants, machine, now).map(|ceiling| set.min(ceiling))
}

/// What Replica needs to judge the hand-over of the home machine (step 3, 1.13): the pick, the act
/// that made it, and what Machine knows of the machine. Whether it holds a full copy is Replica's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomeCandidate {
    pub machine: MachineId,
    pub picked_by: Option<ActId>,
    /// In, with a class (not paired only, held, or two profiles at one revision).
    pub trusted: bool,
    /// Its Grant reaches the whole vault now.
    pub grant_reaches_vault: bool,
}

/// The candidate for the home machine: the owner's pick, if one is made.
pub fn home_candidate(part: &MachinePart, grants: &GrantPart, now: Moment) -> Option<HomeCandidate> {
    let (machine, picked_by) = part.home_pick()?;
    Some(HomeCandidate {
        machine,
        picked_by,
        trusted: part.state(&machine) == MachineState::Answered,
        grant_reaches_vault: grant_reaches_vault(grants, &machine, now),
    })
}
