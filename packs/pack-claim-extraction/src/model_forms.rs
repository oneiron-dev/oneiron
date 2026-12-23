//! The forms of `model.generate` as this pack uses them: what one call carries in and out, from the crate of the forms
//! the pack `model-routing` publishes.

pub use forms_model_call::{
    Bind, CallAnswered, CallAsked, CooldownWhy, Failure, FailureClass, Finish, ImageContent,
    InputUsage, Locality, Message, OutputUsage, Part, PassedOver, ReasoningKind, Role, ServedBy,
    SpentKind, ToolSpec, Unable, Usage,
};
