//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-model-routing` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_model_call as forms;
use pack_model_routing::forms as published;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::AttemptAnswered, published::AttemptAnswered>("AttemptAnswered");
    kept.holds::<forms::AttemptAnsweredWithHost, published::AttemptAnsweredWithHost>(
        "AttemptAnsweredWithHost",
    );
    kept.holds::<forms::AttemptAsked, published::AttemptAsked>("AttemptAsked");
    kept.still_reads::<Vec<forms::Bind>>("Bind, every case");
    kept.holds::<Vec<forms::Bind>, Vec<published::Bind>>("Bind, with OnDevice");
    kept.holds::<forms::Bound, published::Bound>("Bound");
    kept.still_reads::<forms::BoundFirst>("BoundFirst");
    kept.still_reads::<forms::BoundHead>("BoundHead");
    kept.holds::<forms::CallAnswered, published::CallAnswered>("CallAnswered");
    kept.holds::<forms::CallAnsweredWithHost, published::CallAnsweredWithHost>(
        "CallAnsweredWithHost",
    );
    kept.holds::<forms::CallAsked, published::CallAsked>("CallAsked");
    kept.holds::<Vec<forms::CallKind>, Vec<published::CallKind>>("CallKind, every case");
    kept.holds::<Vec<forms::CooldownWhy>, Vec<published::CooldownWhy>>("CooldownWhy, every case");
    kept.holds::<forms::Failure, published::Failure>("Failure");
    kept.holds::<Vec<forms::FailureClass>, Vec<published::FailureClass>>(
        "FailureClass, every case",
    );
    kept.holds::<Vec<forms::Finish>, Vec<published::Finish>>("Finish, every case");
    kept.holds::<forms::HealReport, published::HealReport>("HealReport");
    kept.holds::<Vec<forms::ImageContent>, Vec<published::ImageContent>>(
        "ImageContent, every case",
    );
    kept.holds::<forms::InputUsage, published::InputUsage>("InputUsage");
    kept.holds::<Vec<forms::Locality>, Vec<published::Locality>>("Locality, every case");
    kept.holds::<forms::Message, published::Message>("Message");
    kept.holds::<forms::Model, published::Model>("Model");
    kept.holds::<Vec<forms::ModelAbility>, Vec<published::ModelAbility>>(
        "ModelAbility, every case",
    );
    kept.holds::<forms::Offer, published::Offer>("Offer");
    kept.holds::<forms::OfferAble, published::OfferAble>("OfferAble");
    kept.holds::<forms::OfferRoute, published::OfferRoute>("OfferRoute");
    kept.holds::<forms::OffersAsked, published::OffersAsked>("OffersAsked");
    kept.holds::<forms::OffersShown, published::OffersShown>("OffersShown");
    kept.holds::<forms::OffersShownOnRoutes, published::OffersShownOnRoutes>("OffersShownOnRoutes");
    kept.holds::<forms::OffersWithContexts, published::OffersWithContexts>("OffersWithContexts");
    kept.holds::<forms::OutputUsage, published::OutputUsage>("OutputUsage");
    kept.holds::<Vec<forms::PaidBy>, Vec<published::PaidBy>>("PaidBy, every case");
    kept.holds::<Vec<forms::Part>, Vec<published::Part>>("Part, every case");
    kept.holds::<forms::PassedOver, published::PassedOver>("PassedOver");
    kept.holds::<forms::Prices, published::Prices>("Prices");
    kept.holds::<Vec<forms::ReasoningKind>, Vec<published::ReasoningKind>>(
        "ReasoningKind, every case",
    );
    kept.holds::<Vec<forms::Role>, Vec<published::Role>>("Role, every case");
    kept.holds::<forms::Scored, published::Scored>("Scored");
    kept.holds::<forms::ServedBy, published::ServedBy>("ServedBy");
    kept.holds::<Vec<forms::SlotAnswer>, Vec<published::SlotAnswer>>("SlotAnswer, every case");
    kept.holds::<Vec<forms::SpentKind>, Vec<published::SpentKind>>("SpentKind, every case");
    kept.holds::<forms::Terminal, published::Terminal>("Terminal");
    kept.holds::<forms::ToolSpec, published::ToolSpec>("ToolSpec");
    kept.holds::<Vec<forms::Unable>, Vec<published::Unable>>("Unable, every case");
    kept.holds::<forms::Usage, published::Usage>("Usage");
    kept.begins_with::<forms::CallAnswered>("CallAnsweredWithHost", "CallAnswered");
    kept.begins_with::<forms::AttemptAnswered>("AttemptAnsweredWithHost", "AttemptAnswered");
    kept.begins_with::<forms::OffersShown>("OffersShownOnRoutes", "OffersShown");
    kept.begins_with::<forms::OffersShownOnRoutes>("OffersWithContexts", "OffersShownOnRoutes");
    kept.begins_with::<forms::BoundFirst>("Bound", "BoundFirst");
    kept.begins_with::<forms::BoundHead>("Bound", "BoundHead");
    kept.all_were_read();
}
