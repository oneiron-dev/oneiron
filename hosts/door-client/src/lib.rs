//! Client for the host's Unix door. Each request and answer is one line of JSON-RPC.
//!
//! The client API is also available through `host_node::door`, with the kit header at
//! `host_node::RECOVERY_KIT_HEAD`. In particular, `host_node::door::OwnKey` re-exports
//! [`keys::OwnKey`], whose [`OwnKey::enrol_args`] returns [`core_people::acts::EnrolKeyArgs`].

pub mod answers;
pub mod arrivals;
pub mod clock;
pub mod connection;
pub mod invite;
mod join;
pub mod keys;
pub mod machine;
pub mod ws;

pub use answers::{
    ROUNDS, call_as, fresh_proofs_as, fresh_proofs_as_with_moments, proofs_as, sign_asked,
};
pub use arrivals::{arrived, calls_with_arrivals};
pub use clock::ManualClock;
pub use connection::{
    AnswerWait, BEAT, DOOR_VAR, Deadline, PATH_SILENT, SIGN_THIS_FIRST, SILENT_AFTER, ask,
    ask_batch, ask_batch_raw, ask_calls, ask_calls_with, ask_calls_with_moments, ask_raw,
    ask_waiting, door_in, found_door, fresh_bytes, fresh_name, mcp_books_in, mcp_http_door_in,
    plain_bytes, read_mcp_http_door, read_ws_door, ws_door_in,
};
pub use invite::{
    INVITE_ADDRESS_MISSING, INVITE_LINE_PREFIX, INVITE_LINE_UNREADABLE, INVITE_PROOF_HEADER,
    INVITE_TLS_UNSUPPORTED, INVITE_WRONG_DOOR, InviteError, InviteLine, InviteeProof, JoinedByLine,
    REFUSAL_HEADER, join_by_invite_line,
};
pub use keys::{Caller, OWN_KEY_FILE, OwnKey, RECOVERY_KIT_HEAD};
pub use machine::{
    MACHINE_ADDRESS_MISSING, MACHINE_JOIN_PROOF_HEADER, MACHINE_JOIN_WAITING, MACHINE_LINE_PREFIX,
    MACHINE_LINE_UNREADABLE, MACHINE_TLS_UNSUPPORTED, MACHINE_WRONG_DOOR, MachineDoorTarget,
    MachineJoinError, MachineJoinProof, MachineJoinRedeemResult, MachineLine, MachineStream,
    PURPOSE_MACHINE_JOIN_PROOF, connect_machine_join, machine_join_challenge_message,
    parse_machine_door_address, resolve_machine_door_target, submit_machine_redeem,
};
pub use ws::{
    WS_DOOR_CANNOT_PROVE, WS_DOOR_MACHINE_MISMATCH, WS_PLAIN_BEYOND_LOOPBACK_REFUSED, WsRefusal,
    refusal_word,
};
