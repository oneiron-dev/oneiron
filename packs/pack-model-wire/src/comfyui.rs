// PORTED FROM crates/oneiron-gen/src/comfyui.rs @ fc850abbb26
//! ComfyUI's shapes: upload, submit and fetch. PORT, values in and out, of `crates/oneiron-gen/src/comfyui.rs` (420):
//! `InputField`, `ComfyWorkflow`, `set_input`, `validate_workflow`, `check_status`, and the requests and answers of
//! `upload`, `submit`, `poll` and `fetch`. Its own HTTP client, the bearer and the vendor key, and the loop of 60
//! reads at 1 s are not carried: each read is its own request (the Settings `wire_image_comfyui.polls_max` and
//! `.poll_every_secs`). The signature's workflow has one prompt field and at most one reference field: the old
//! width, height and named params fields and its list of reference slots are not carried.

use crate::wire_common::fail;
use crate::forms::{Failure, FailureClass, ImageContent, Part, WireReply, WireRequest, WireResult};
use crate::multipart::{self, Field};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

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

/// The image types ComfyUI takes and gives (old `upload` and `fetch`), with the extension of each.
fn image_extension(media_type: &str) -> Option<&'static str> {
    match media_type {
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "image/webp" => Some("webp"),
        _ => None,
    }
}

/// The input `field` names in `graph`, if it is there.
fn input<'g>(graph: &'g mut Value, field: &InputField) -> Option<&'g mut Value> {
    graph.get_mut(&field.node).and_then(|node| node.get_mut("inputs")).and_then(|inputs| inputs.get_mut(&field.input))
}

/// Old `validate_workflow`: the graph an object, its output node an object, every field it names present. Read in
/// place: the old copy of the whole graph is not made.
pub fn validate_workflow(workflow: &ComfyWorkflow) -> WireResult<()> {
    let graph = &workflow.graph;
    let present = |field: &InputField| graph.get(&field.node).and_then(|node| node.get("inputs")).and_then(|inputs| inputs.get(&field.input)).is_some();
    if !graph.is_object() || !graph.get(&workflow.output_node).is_some_and(Value::is_object) || !present(&workflow.prompt) || workflow.reference.as_ref().is_some_and(|field| !present(field)) {
        return Err(fail(FailureClass::InvalidRequest, "workflow"));
    }
    Ok(())
}

/// Old `set_input`.
pub fn set_input(graph: &mut Value, field: &InputField, value: Value) -> WireResult<()> {
    *input(graph, field).ok_or_else(|| fail(FailureClass::InvalidRequest, "workflow field"))? = value;
    Ok(())
}

/// The upload of a reference image (multipart `/upload/image`, old `upload`): an image of a type ComfyUI takes,
/// with bytes and at most `image_max_bytes` of them (the Setting `wire_image_comfyui.image_max_bytes`, old
/// `max_image_bytes`), as the form's `image` part beside `type=input`. The file name is plain bytes only.
pub fn upload_request(file_name: &str, media_type: &str, bytes: &[u8], image_max_bytes: usize) -> WireResult<WireRequest> {
    if image_extension(media_type).is_none() || bytes.is_empty() {
        return Err(fail(FailureClass::InvalidRequest, "reference"));
    }
    if bytes.len() > image_max_bytes {
        return Err(fail(FailureClass::InvalidRequest, "wire_image_comfyui.image_max_bytes"));
    }
    if file_name.is_empty() || !file_name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')) {
        return Err(fail(FailureClass::InvalidRequest, "file name"));
    }
    let form = multipart::write(&[Field::File { name: "image", file_name, media_type, bytes }, Field::Text { name: "type", value: "input" }])?;
    Ok(WireRequest { method: "POST".into(), path: "/upload/image".into(), query: Vec::new(), headers: vec![("content-type".into(), form.content_type)], body: form.body })
}

/// The most bytes of a JSON answer of ComfyUI's that are read (old `json_response`: 1 MiB).
pub const JSON_ANSWER_MAX_BYTES: usize = 1024 * 1024;

/// Old `json_response`: an answer of a status of success as JSON, refused past [`JSON_ANSWER_MAX_BYTES`].
pub fn json_answer(reply: WireReply<'_>) -> WireResult<Value> {
    if !(200..300).contains(&reply.status) {
        return Err(classify_status(reply));
    }
    if reply.body.len() > JSON_ANSWER_MAX_BYTES {
        return Err(fail(FailureClass::InvalidRequest, "comfyui json answer: 1 MiB"));
    }
    serde_json::from_slice(reply.body).map_err(|_| fail(FailureClass::Empty, "comfyui json answer"))
}

/// The name an upload answered (old `upload`'s answer): a name, of type `input`, in no subfolder. Added beside the
/// signatures: the old upload read its answer, and no signature reads it.
pub fn uploaded_name(body: &Value) -> WireResult<String> {
    let name = body.get("name").and_then(Value::as_str).filter(|name| !name.is_empty()).ok_or_else(|| fail(FailureClass::Empty, "upload name"))?;
    if body.get("type").and_then(Value::as_str) != Some("input") || !body.get("subfolder").and_then(Value::as_str).unwrap_or("").is_empty() {
        return Err(fail(FailureClass::InvalidRequest, "upload"));
    }
    Ok(name.to_owned())
}

/// The submit of a prompt (`/prompt`), with the client id made from the act (old `render` and `submit`): a prompt
/// of words; a reference only where the workflow has a field for it.
pub fn submit_request(workflow: &ComfyWorkflow, prompt: &str, reference: Option<&str>, client_id: &str) -> WireResult<WireRequest> {
    validate_workflow(workflow)?;
    if prompt.trim().is_empty() {
        return Err(fail(FailureClass::InvalidRequest, "prompt"));
    }
    let mut graph = workflow.graph.clone();
    set_input(&mut graph, &workflow.prompt, json!(prompt))?;
    match (&workflow.reference, reference) {
        (Some(field), Some(name)) => set_input(&mut graph, field, json!(name))?,
        (None, Some(_)) => return Err(fail(FailureClass::InvalidRequest, "reference")),
        _ => {}
    }
    let body = json!({ "prompt": graph, "client_id": client_id });
    Ok(WireRequest { method: "POST".into(), path: "/prompt".into(), query: Vec::new(), headers: vec![("content-type".into(), "application/json".into())], body: serde_json::to_vec(&body).expect("JSON values encode") })
}

/// The id of the submitted prompt (old `submit`): plain bytes only, as a path takes it.
pub fn submitted_id(body: &Value) -> WireResult<String> {
    body.get("prompt_id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
        .map(str::to_owned)
        .ok_or_else(|| fail(FailureClass::Empty, "prompt_id"))
}

/// One read of a job's state (`/history/<id>`), the id as [`submitted_id`] read it.
pub fn history_request(prompt_id: &str) -> WireRequest {
    WireRequest { method: "GET".into(), path: format!("/history/{prompt_id}"), query: Vec::new(), headers: Vec::new(), body: Vec::new() }
}

/// The images a finished job names, or none while it runs (old `poll` and the checks of `fetch`): a job that
/// errored or was interrupted is a server error; a completed job with no image is empty. The old code fetched the
/// first image only: the list holds that one, as `(file name, subfolder, type)`, its type `output`.
pub fn finished_images(body: &Value, prompt_id: &str, output_node: &str) -> WireResult<Option<Vec<(String, String, String)>>> {
    let Some(job) = body.get(prompt_id).filter(|job| !job.is_null()) else { return Ok(None) };
    let state = job.pointer("/status/status_str").and_then(Value::as_str);
    if matches!(state, Some("error" | "interrupted")) {
        return Err(fail(FailureClass::ServerError, "job"));
    }
    if let Some(image) = job.get("outputs").and_then(|outputs| outputs.get(output_node)).and_then(|node| node.get("images")).and_then(Value::as_array).and_then(|images| images.first()) {
        let file_name = image.get("filename").and_then(Value::as_str).filter(|name| !name.is_empty()).ok_or_else(|| fail(FailureClass::Empty, "filename"))?;
        if image.get("type").and_then(Value::as_str) != Some("output") {
            return Err(fail(FailureClass::InvalidRequest, "image type"));
        }
        let subfolder = image.get("subfolder").and_then(Value::as_str).unwrap_or("");
        return Ok(Some(vec![(file_name.to_owned(), subfolder.to_owned(), "output".to_owned())]));
    }
    if job.pointer("/status/completed") == Some(&Value::Bool(true)) {
        return Err(fail(FailureClass::Empty, "no image"));
    }
    Ok(None)
}

/// The fetch of one image (`/view`).
pub fn view_request(file_name: &str, subfolder: &str, kind: &str) -> WireRequest {
    let query = vec![("filename".into(), file_name.into()), ("subfolder".into(), subfolder.into()), ("type".into(), kind.into())];
    WireRequest { method: "GET".into(), path: "/view".into(), query, headers: Vec::new(), body: Vec::new() }
}

/// The fetched image as one `Part::Image`; refused past `image_max_bytes` (the Setting
/// `wire_image_comfyui.image_max_bytes`, old `max_image_bytes`): its content type one ComfyUI gives, its bytes some.
pub fn image_part(reply: WireReply<'_>, image_max_bytes: usize) -> WireResult<Part> {
    if !(200..300).contains(&reply.status) {
        return Err(classify_status(reply));
    }
    let media_type = reply.headers.iter().find(|(name, _)| name.eq_ignore_ascii_case("content-type")).map_or("", |(_, value)| value.split(';').next().unwrap_or("").trim());
    if image_extension(media_type).is_none() {
        return Err(fail(FailureClass::InvalidRequest, "image type"));
    }
    if reply.body.len() > image_max_bytes {
        return Err(fail(FailureClass::InvalidRequest, "image_max_bytes"));
    }
    if reply.body.is_empty() {
        return Err(fail(FailureClass::Empty, "image"));
    }
    Ok(Part::Image { media_type: media_type.to_owned(), image: ImageContent::Base64 { data: STANDARD.encode(reply.body) } })
}

/// Old `check_status`.
pub fn classify_status(reply: WireReply<'_>) -> Failure {
    Failure::of(match reply.status {
        401 | 403 => FailureClass::Auth,
        429 => FailureClass::RateLimited,
        500..=599 => FailureClass::ServerError,
        _ => FailureClass::InvalidRequest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workflow() -> ComfyWorkflow {
        ComfyWorkflow {
            graph: json!({ "6": { "inputs": { "text": "" } }, "10": { "inputs": { "image": "" } }, "9": { "inputs": {} } }),
            prompt: InputField { node: "6".into(), input: "text".into() },
            reference: Some(InputField { node: "10".into(), input: "image".into() }),
            output_node: "9".into(),
        }
    }

    /// A workflow names fields its graph holds and an output node; the submit sets the prompt and the reference.
    #[test]
    fn a_workflow_is_checked_and_its_fields_are_set() {
        let built = submit_request(&workflow(), "a cat", Some("reference-0.png"), "client-0001").expect("builds");
        let body: Value = serde_json::from_slice(&built.body).expect("JSON");
        assert_eq!((body["prompt"]["6"]["inputs"]["text"].clone(), body["prompt"]["10"]["inputs"]["image"].clone()), (json!("a cat"), json!("reference-0.png")));
        let mut missing = workflow();
        missing.output_node = "11".into();
        assert!(validate_workflow(&missing).is_err());
        let mut no_reference = workflow();
        no_reference.reference = None;
        assert!(submit_request(&no_reference, "a cat", Some("r.png"), "c").is_err());
        assert!(submit_request(&workflow(), " ", None, "c").is_err());
    }

    /// A job's state: running is none; errored is a server error; completed with no image is empty; an image
    /// must be of type `output`; an id must be plain bytes.
    #[test]
    fn a_job_is_read_as_the_old_poll_read_it() {
        assert_eq!(finished_images(&json!({}), "p1", "9").expect("reads"), None);
        assert_eq!(finished_images(&json!({ "p1": { "status": { "status_str": "error" } } }), "p1", "9").unwrap_err().class, FailureClass::ServerError);
        assert_eq!(finished_images(&json!({ "p1": { "status": { "completed": true }, "outputs": {} } }), "p1", "9").unwrap_err().class, FailureClass::Empty);
        let done = json!({ "p1": { "outputs": { "9": { "images": [{ "filename": "out.png", "subfolder": "", "type": "output" }] } } } });
        assert_eq!(finished_images(&done, "p1", "9").expect("reads"), Some(vec![("out.png".into(), String::new(), "output".into())]));
        assert!(finished_images(&json!({ "p1": { "outputs": { "9": { "images": [{ "filename": "out.png", "type": "temp" }] } } } }), "p1", "9").is_err());
        assert!(submitted_id(&json!({ "prompt_id": "../x" })).is_err());
        assert!(uploaded_name(&json!({ "name": "r.png", "type": "input", "subfolder": "sub" })).is_err());
    }

    /// The fetched image: refused past its bound, of a type ComfyUI does not give, or empty.
    #[test]
    fn a_fetched_image_is_bounded() {
        let headers = [("content-type".to_owned(), "image/png".to_owned())];
        assert!(image_part(WireReply { status: 200, headers: &headers, body: b"png" }, 3).is_ok());
        assert!(image_part(WireReply { status: 200, headers: &headers, body: b"png!" }, 3).is_err());
        assert!(image_part(WireReply { status: 200, headers: &[], body: b"png" }, 3).is_err());
        assert!(upload_request("a\".png", "image/png", b"x", 8).is_err());
        assert!(upload_request("r.png", "image/gif", b"x", 8).is_err());
        // A JSON answer is read to the old bound of 1 MiB and no further.
        assert_eq!(json_answer(WireReply { status: 200, headers: &[], body: br#"{"name":"r.png"}"# }).unwrap()["name"], "r.png");
        let long = format!("\"{}\"", "a".repeat(JSON_ANSWER_MAX_BYTES));
        assert_eq!(json_answer(WireReply { status: 200, headers: &[], body: long.as_bytes() }).unwrap_err().detail, "comfyui json answer: 1 MiB");
        assert_eq!(json_answer(WireReply { status: 200, headers: &[], body: b"not json" }).unwrap_err().class, FailureClass::Empty);
        assert_eq!(json_answer(WireReply { status: 403, headers: &[], body: b"{}" }).unwrap_err().class, FailureClass::Auth);
        // The upload keeps the old bound on a reference (`max_image_bytes`): the Setting's bytes, named in the refusal.
        assert!(upload_request("r.png", "image/png", &[1; 8], 8).is_ok());
        assert_eq!(upload_request("r.png", "image/png", &[1; 9], 8).unwrap_err().detail, "wire_image_comfyui.image_max_bytes");
    }
}
