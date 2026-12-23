//! The forms of `gpu-jobs` this pack writes and reads (`shared/names/gpu-jobs.md`, "The three verbs other packs call"),
//! from the crate of the forms that pack publishes.
// NAMES[gpu-jobs]

pub use forms_gpu::{
    Blocker, DeviceClaim, Limits, OrderClass, OrderOutcome, OrderRef, OrderRow, OrderSeen,
    OrderState, OrderStateRow, OutputAsk, OutputRow, OutputsSeen, PlaceArgs, Request, Sharing,
    Tool, Wait, WarmInput, Wishes,
};

/// The name of the output a trainer's workload must list for the adapter (`WorkloadPin.outputs`).
pub const ADAPTER_OUTPUT: &str = "adapter";
