//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-browser-automation` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_browser as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<Vec<forms::Act>, Vec<pack_browser_automation::forms::Act>>("Act, every case");
    kept.holds::<forms::ActArgs, pack_browser_automation::forms::ActArgs>("ActArgs");
    kept.holds::<forms::ActivityAddArgs, pack_browser_automation::forms::views::ActivityAddArgs>(
        "ActivityAddArgs",
    );
    kept.holds::<forms::ObserveArgs, pack_browser_automation::forms::ObserveArgs>("ObserveArgs");
    kept.holds::<forms::Observed, pack_browser_automation::forms::Observed>("Observed");
    kept.holds::<forms::ObservedRow, pack_browser_automation::forms::ObservedRow>("ObservedRow");
    kept.holds::<forms::Picture, pack_browser_automation::forms::Picture>("Picture");
    kept.holds::<forms::PressArgs, pack_browser_automation::forms::PressArgs>("PressArgs");
    kept.holds::<forms::PressStep, pack_browser_automation::forms::PressStep>("PressStep");
    kept.holds::<Vec<forms::RenderAnswer>, Vec<pack_browser_automation::forms::web::RenderAnswer>>(
        "RenderAnswer, every case",
    );
    kept.holds::<
        Vec<forms::RenderFailure>,
        Vec<pack_browser_automation::forms::web::RenderFailure>,
    >("RenderFailure, every case");
    kept.holds::<forms::RenderRequest, pack_browser_automation::forms::web::RenderRequest>(
        "RenderRequest",
    );
    kept.holds::<forms::Rendered, pack_browser_automation::forms::web::Rendered>("Rendered");
    kept.holds::<forms::RowQuote, pack_browser_automation::row::RowQuote>("RowQuote");
    kept.holds::<
        Vec<forms::ScrollDirection>,
        Vec<pack_browser_automation::forms::ScrollDirection>,
    >("ScrollDirection, every case");
    kept.holds::<Vec<forms::SeatHolder>, Vec<pack_browser_automation::forms::SeatHolder>>(
        "SeatHolder, every case",
    );
    kept.holds::<forms::SeatRef, pack_browser_automation::forms::SeatRef>("SeatRef");
    kept.holds::<forms::SeatSeen, pack_browser_automation::forms::SeatSeen>("SeatSeen");
    kept.holds::<forms::StepSeen, pack_browser_automation::forms::StepSeen>("StepSeen");
    kept.holds::<forms::StepStarted, pack_browser_automation::forms::StepStarted>("StepStarted");
    kept.holds::<forms::Steps, pack_browser_automation::forms::Steps>("Steps");
    kept.all_were_read();
}
