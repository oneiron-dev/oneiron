//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-gpu-jobs` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_gpu as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::Ask, pack_gpu_jobs::forms::all_in::Ask>("Ask");
    kept.holds::<Vec<forms::AttemptPhase>, Vec<pack_gpu_jobs::forms::AttemptPhase>>(
        "AttemptPhase, every case",
    );
    kept.holds::<forms::AttemptRow, pack_gpu_jobs::forms::AttemptRow>("AttemptRow");
    kept.holds::<forms::Blocker, pack_gpu_jobs::forms::Blocker>("Blocker");
    kept.holds::<forms::CancelArgs, pack_gpu_jobs::forms::CancelArgs>("CancelArgs");
    kept.holds::<forms::CancelSeen, pack_gpu_jobs::forms::CancelSeen>("CancelSeen");
    kept.holds::<forms::CheckpointSeen, pack_gpu_jobs::forms::CheckpointSeen>("CheckpointSeen");
    kept.holds::<forms::Decision, pack_gpu_jobs::forms::Decision>("Decision");
    kept.holds::<forms::DeviceClaim, pack_gpu_jobs::forms::DeviceClaim>("DeviceClaim");
    kept.holds::<forms::DeviceFacts, pack_gpu_jobs::forms::DeviceFacts>("DeviceFacts");
    kept.holds::<forms::End, pack_gpu_jobs::forms::End>("End");
    kept.holds::<forms::Limits, pack_gpu_jobs::forms::Limits>("Limits");
    kept.holds::<forms::Offer, pack_gpu_jobs::forms::all_in::Offer>("Offer");
    kept.holds::<Vec<forms::OrderClass>, Vec<pack_gpu_jobs::forms::OrderClass>>(
        "OrderClass, every case",
    );
    kept.holds::<forms::OrderListed, pack_gpu_jobs::forms::OrderListed>("OrderListed");
    kept.holds::<forms::OrderOutcome, pack_gpu_jobs::forms::OrderOutcome>("OrderOutcome");
    kept.holds::<forms::OrderRef, pack_gpu_jobs::forms::OrderRef>("OrderRef");
    kept.holds::<forms::OrderRow, pack_gpu_jobs::forms::OrderRow>("OrderRow");
    kept.holds::<forms::OrderSeen, pack_gpu_jobs::forms::OrderSeen>("OrderSeen");
    kept.holds::<Vec<forms::OrderState>, Vec<pack_gpu_jobs::forms::OrderState>>(
        "OrderState, every case",
    );
    kept.holds::<forms::OrderStateRow, pack_gpu_jobs::forms::OrderStateRow>("OrderStateRow");
    kept.holds::<forms::OutputAsk, pack_gpu_jobs::forms::OutputAsk>("OutputAsk");
    kept.holds::<forms::OutputRow, pack_gpu_jobs::forms::OutputRow>("OutputRow");
    kept.holds::<forms::OutputsSeen, pack_gpu_jobs::forms::OutputsSeen>("OutputsSeen");
    kept.holds::<forms::PlaceArgs, pack_gpu_jobs::forms::PlaceArgs>("PlaceArgs");
    kept.holds::<forms::PlacementRow, pack_gpu_jobs::forms::PlacementRow>("PlacementRow");
    kept.holds::<forms::RentDown, pack_gpu_jobs::forms::RentDown>("RentDown");
    kept.holds::<forms::RentLookUp, pack_gpu_jobs::forms::RentLookUp>("RentLookUp");
    kept.holds::<forms::RentQuoteAsk, pack_gpu_jobs::forms::RentQuoteAsk>("RentQuoteAsk");
    kept.holds::<forms::RentReport, pack_gpu_jobs::forms::RentReport>("RentReport");
    kept.holds::<Vec<forms::RentState>, Vec<pack_gpu_jobs::forms::RentState>>(
        "RentState, every case",
    );
    kept.holds::<forms::RentTerms, pack_gpu_jobs::forms::RentTerms>("RentTerms");
    kept.holds::<forms::RentUp, pack_gpu_jobs::forms::RentUp>("RentUp");
    kept.holds::<forms::ReportedBox, pack_gpu_jobs::forms::ReportedBox>("ReportedBox");
    kept.holds::<forms::Request, pack_gpu_jobs::forms::Request>("Request");
    kept.holds::<forms::RunningHere, pack_gpu_jobs::forms::RunningHere>("RunningHere");
    kept.holds::<forms::ScopeFacts, pack_gpu_jobs::forms::ScopeFacts>("ScopeFacts");
    kept.holds::<forms::ScopeKey, pack_gpu_jobs::forms::ScopeKey>("ScopeKey");
    kept.holds::<forms::ScopeLaunch, pack_gpu_jobs::forms::ScopeLaunch>("ScopeLaunch");
    kept.holds::<forms::ScopeOutput, pack_gpu_jobs::forms::ScopeOutput>("ScopeOutput");
    kept.holds::<forms::ScopeOutputAsk, pack_gpu_jobs::forms::ScopeOutputAsk>("ScopeOutputAsk");
    kept.holds::<forms::ScopeSeen, pack_gpu_jobs::forms::ScopeSeen>("ScopeSeen");
    kept.holds::<forms::ScopeSignal, pack_gpu_jobs::forms::ScopeSignal>("ScopeSignal");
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
    kept.holds::<forms::WarmInput, pack_gpu_jobs::forms::WarmInput>("WarmInput");
    kept.holds::<forms::Wishes, pack_gpu_jobs::forms::Wishes>("Wishes");
    kept.holds::<forms::WorkloadPin, pack_gpu_jobs::forms::WorkloadPin>("WorkloadPin");
    kept.holds::<forms::WorkloadRef, pack_gpu_jobs::forms::WorkloadRef>("WorkloadRef");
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
