//! Wire forms of the `feedback` pack.
//!
//! Write outputs ([`LocalFiled`], [`GlobalSent`]) carry only IDs, timestamps, and journal
//! queue metadata — never user-authored words.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::{FarAnswer, FormWalker, RequestFrame};
use serde::{Deserialize, Serialize};

/// Form names declared by `pack-feedback` and registered through [`forms`].
pub mod names {
    use core_pack_api::base::register::Name;

    pub const LOCAL_ARGS: Name = Name::new("feedback.form.local_args");
    pub const LOCAL_FILED: Name = Name::new("feedback.form.local_filed");
    pub const GLOBAL_ARGS: Name = Name::new("feedback.form.global_args");
    pub const GLOBAL_SENT: Name = Name::new("feedback.form.global_sent");
    pub const LIST_ARGS: Name = Name::new("feedback.form.list_args");
    pub const LIST_PAGE: Name = Name::new("feedback.form.list_page");
    pub const READ_ARGS: Name = Name::new("feedback.form.read_args");
    pub const FEEDBACK_DETAIL: Name = Name::new("feedback.form.detail");
    pub const REQUEST_FRAME: Name = Name::new("feedback.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("feedback.form.far_answer");
}

/// Input arguments for `feedback.local`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalArgs {
    pub category: String,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub context: Option<String>,
    #[serde(default)]
    pub origin: Option<String>,
}

/// Retained write answer for `feedback.local`. Never carries user-authored words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalFiled {
    pub item: Id,
    pub created_at: Moment,
}

/// Input arguments for `feedback.global`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlobalArgs {
    pub category: String,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub client_version: Option<String>,
}

/// Retained write answer for `feedback.global`. Never carries user-authored words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlobalSent {
    pub item: Id,
    pub queued: bool,
    pub request_number: u32,
}

/// Feedback scope filter and item classification.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FeedbackScope {
    Local,
    Global,
    #[default]
    All,
}

/// Input arguments for `feedback.list`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListArgs {
    #[serde(default)]
    pub scope: Option<FeedbackScope>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub after: Option<String>,
}

/// One summary entry returned by `feedback.list`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackSummary {
    pub item: Id,
    pub scope: FeedbackScope,
    pub category: String,
    pub title: String,
    pub tags: Vec<String>,
    pub created_at: Moment,
    pub place: Place,
    pub queued: Option<bool>,
    pub request_number: Option<u32>,
}

/// Paginated response returned by `feedback.list`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListPage {
    pub items: Vec<FeedbackSummary>,
    pub next: Option<String>,
}

/// Input arguments for `feedback.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadArgs {
    pub item: Id,
}

/// Detailed view of a local `feedback.item` or `feedback.global_sent` audit record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackDetail {
    pub item: Id,
    pub scope: FeedbackScope,
    pub category: String,
    pub title: String,
    pub body: Option<String>,
    pub tags: Vec<String>,
    pub context: Option<String>,
    pub origin: Option<String>,
    pub created_at: Moment,
    pub place: Place,
    pub host: Option<String>,
    pub queued: Option<bool>,
    pub request_number: Option<u32>,
    pub client_version: Option<String>,
}

/// Registers every form declared by `pack-feedback` with the host door's [`FormWalker`].
pub fn forms(walk: &mut impl FormWalker) {
    walk.form::<LocalArgs>(names::LOCAL_ARGS);
    walk.form::<LocalFiled>(names::LOCAL_FILED);
    walk.form::<GlobalArgs>(names::GLOBAL_ARGS);
    walk.form::<GlobalSent>(names::GLOBAL_SENT);
    walk.form::<ListArgs>(names::LIST_ARGS);
    walk.form::<ListPage>(names::LIST_PAGE);
    walk.form::<ReadArgs>(names::READ_ARGS);
    walk.form::<FeedbackDetail>(names::FEEDBACK_DETAIL);
    walk.form::<RequestFrame>(names::REQUEST_FRAME);
    walk.form::<FarAnswer>(names::FAR_ANSWER);
}
