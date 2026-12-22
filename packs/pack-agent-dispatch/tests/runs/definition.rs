//! Client contract check for `pack-agent-definitions` (dev-dependency only):
//! verifies saved resident selection (newest vs explicit version, no older fallback when newest
//! is unadmitted, off -> `agentdef.off`, retired -> refusal, default seat via `agentdef.seat_of`,
//! and `Bound.verbs` mapped as Grant powers rather than widened by later Grants).
