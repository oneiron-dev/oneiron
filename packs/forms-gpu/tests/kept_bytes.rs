//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-gpu-jobs` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;
include!("../../test_form_pairs.rs");

use forms_gpu as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::Ask, pack_gpu_jobs::forms::all_in::Ask>("Ask");
    kept.holds::<Vec<forms::AttemptPhase>, Vec<pack_gpu_jobs::forms::AttemptPhase>>(
        "AttemptPhase, every case",
    );
    matching_forms! { kept, forms, pack_gpu_jobs::forms;
        AttemptRow, Blocker, CancelArgs, CancelSeen, CheckpointSeen, Decision, DeviceClaim,
        DeviceFacts, End, Limits,
    }
    kept.holds::<forms::Offer, pack_gpu_jobs::forms::all_in::Offer>("Offer");
    kept.holds::<Vec<forms::OrderClass>, Vec<pack_gpu_jobs::forms::OrderClass>>(
        "OrderClass, every case",
    );
    matching_forms! { kept, forms, pack_gpu_jobs::forms;
        OrderListed, OrderOutcome, OrderRef, OrderRow, OrderSeen,
    }
    kept.holds::<Vec<forms::OrderState>, Vec<pack_gpu_jobs::forms::OrderState>>(
        "OrderState, every case",
    );
    matching_forms! { kept, forms, pack_gpu_jobs::forms;
        OrderStateRow, OutputAsk, OutputRow, OutputsSeen, PlaceArgs, PlacementRow, RentDown,
        RentLookUp, RentQuoteAsk, RentReport,
    }
    kept.holds::<Vec<forms::RentState>, Vec<pack_gpu_jobs::forms::RentState>>(
        "RentState, every case",
    );
    matching_forms! { kept, forms, pack_gpu_jobs::forms;
        RentTerms, RentUp, ReportedBox, Request, RunningHere, ScopeFacts, ScopeKey, ScopeLaunch,
        ScopeOutput, ScopeOutputAsk, ScopeSeen, ScopeSignal,
    }
    kept.holds::<Vec<forms::ScopeState>, Vec<pack_gpu_jobs::forms::ScopeState>>(
        "ScopeState, every case",
    );
    kept.holds::<forms::ScopeStop, pack_gpu_jobs::forms::ScopeStop>("ScopeStop");
    kept.holds::<forms::ScopeTold, pack_gpu_jobs::forms::ScopeTold>("ScopeTold");
    kept.holds::<Vec<forms::Sharing>, Vec<pack_gpu_jobs::forms::Sharing>>("Sharing, every case");
    kept.holds::<Vec<forms::Signal>, Vec<pack_gpu_jobs::forms::Signal>>("Signal, every case");
    kept.holds::<Vec<forms::StopKind>, Vec<pack_gpu_jobs::forms::StopKind>>("StopKind, every case");
    kept.holds::<forms::TicketSeen, pack_gpu_jobs::forms::TicketSeen>("TicketSeen");
    kept.holds::<forms::Tool, pack_gpu_jobs::forms::Tool>("Tool");
    // `not_confirmed` is read as a byte: the `true` of this form's own text reads as `false`.
    kept.holds_from_its_bytes::<forms::UpTold, pack_gpu_jobs::forms::UpTold>("UpTold");
    kept.holds::<Vec<forms::Wait>, Vec<pack_gpu_jobs::forms::Wait>>("Wait, every case");
    matching_forms! { kept, forms, pack_gpu_jobs::forms;
        WarmInput, Wishes, WorkloadPin, WorkloadRef,
    }
    kept.holds::<Vec<forms::MachineText>, Vec<pack_gpu_jobs::forms::MachineText>>(
        "MachineText, every case",
    );
    kept.holds::<forms::GivenCard, pack_gpu_jobs::forms::GivenCard>("GivenCard");
    kept.holds::<forms::RanOn, pack_gpu_jobs::forms::RanOn>("RanOn");
    kept.holds::<forms::OutputsSeen, pack_gpu_jobs::forms::OutputsSeen>(
        "OutputsSeen, with `ran_on`",
    );
    kept.holds::<forms::OrderStands, pack_gpu_jobs::forms::OrderStands>("OrderStands");
    // Without `ran_on` its bytes are those of `ScopeSeen`; with it, `told` is written though it is absent.
    kept.holds::<forms::ScopeLookedUp, pack_gpu_jobs::forms::ScopeLookedUp>("ScopeSeen");
    kept.holds::<forms::ScopeLookedUp, pack_gpu_jobs::forms::ScopeLookedUp>("ScopeLookedUp");
    kept.holds::<forms::ScopeLookedUp, pack_gpu_jobs::forms::ScopeLookedUp>(
        "ScopeLookedUp, with `so_far`",
    );
    kept.still_reads::<forms::ScopeStop>("ScopeStop, before `kind`");
    kept.still_reads::<forms::ScopeSeen>("ScopeSeen, before `told`");
    kept.still_reads::<forms::ScopeLookedUp>("ScopeSeen, before `told`");
    kept.still_reads::<forms::RentUp>("RentUp, before `terms`");
    kept.still_reads::<forms::RentDown>("RentDown, before `up_told`");
    kept.still_reads::<forms::RentLookUp>("RentLookUp, before `up_told`");
    kept.still_reads::<forms::RentTerms>("RentTerms, before `kept_disk_rate`");
    kept.still_reads::<forms::UpTold>("UpTold, before `not_confirmed`");
    kept.still_reads::<forms::CancelArgs>("CancelArgs, before `key`");
    kept.all_were_read();
}
