//! ComfyUI's shapes: upload, submit and fetch. PORT, values in and out, of `crates/oneiron-gen/src/comfyui.rs` (420):
//! `InputField`, `ComfyWorkflow`, `ComfyOptions`, `set_input`, `validate_workflow`, `check_status`. Its own HTTP
//! client, the bearer and the vendor key, and the loop of 60 reads at 1 s are not carried: each read is its own
//! request (the Settings `wire_image_comfyui.polls_max` and `.poll_every_secs`).
#![allow(unused_variables, dead_code)] // The bodies are `todo!()` until the codec builder fills them; this line goes then.

use crate::forms::{Failure, Part, WireReply, WireRequest, WireResult};
use serde_json::Value;

/// Where a value goes in the workflow's graph (old `InputField`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputField {
    pub node: String,
    pub input: String,
}

/// A workflow and the fields it takes (old `ComfyWorkflow`).
#[derive(Clone, Debug, PartialEq)]
pub struct ComfyWorkflow {
    pub graph: Value,
    pub prompt: InputField,
    pub reference: Option<InputField>,
    pub output_node: String,
}

/// Old `validate_workflow`.
pub fn validate_workflow(workflow: &ComfyWorkflow) -> WireResult<()> {
    todo!("from crates/oneiron-gen/src/comfyui.rs")
}

/// Old `set_input`.
pub fn set_input(graph: &mut Value, field: &InputField, value: Value) -> WireResult<()> {
    todo!("from crates/oneiron-gen/src/comfyui.rs")
}

/// The upload of a reference image (multipart `/upload/image`).
pub fn upload_request(file_name: &str, media_type: &str, bytes: &[u8]) -> WireResult<WireRequest> {
    todo!("from crates/oneiron-gen/src/comfyui.rs")
}

/// The submit of a prompt (`/prompt`), with the client id made from the act.
pub fn submit_request(workflow: &ComfyWorkflow, prompt: &str, reference: Option<&str>, client_id: &str) -> WireResult<WireRequest> {
    todo!("from crates/oneiron-gen/src/comfyui.rs")
}

/// The id of the submitted prompt.
pub fn submitted_id(body: &Value) -> WireResult<String> {
    todo!("from crates/oneiron-gen/src/comfyui.rs")
}

/// One read of a job's state (`/history/<id>`).
pub fn history_request(prompt_id: &str) -> WireRequest {
    todo!("from crates/oneiron-gen/src/comfyui.rs")
}

/// The images a finished job names, or none while it runs.
pub fn finished_images(body: &Value, prompt_id: &str, output_node: &str) -> WireResult<Option<Vec<(String, String, String)>>> {
    todo!("from crates/oneiron-gen/src/comfyui.rs")
}

/// The fetch of one image (`/view`).
pub fn view_request(file_name: &str, subfolder: &str, kind: &str) -> WireRequest {
    todo!("from crates/oneiron-gen/src/comfyui.rs")
}

/// The fetched image as one `Part::Image`; refused past `image_max_bytes` (the Setting
/// `wire_image_comfyui.image_max_bytes`).
pub fn image_part(reply: WireReply<'_>, image_max_bytes: usize) -> WireResult<Part> {
    todo!("from crates/oneiron-gen/src/comfyui.rs")
}

/// Old `check_status`.
pub fn classify_status(reply: WireReply<'_>) -> Failure {
    todo!("from crates/oneiron-gen/src/comfyui.rs")
}
