// PORTED FROM crates/oneiron-gen/src/comfyui.rs @ fc850abbb26
//! ComfyUI's workflow and the checks of a render. PORT, values in and out, of a part of
//! `crates/oneiron-gen/src/comfyui.rs` (420): `InputField`, `ComfyWorkflow`, `validate_workflow` and the checks of
//! `render`. The upload, submit, poll and fetch are in `body/servers.rs`. A workflow names its
//! prompt, width and height fields, the named params it takes and its reference slots, as the old one did; a render
//! is checked whole against them before the first upload.

use crate::wire_common::fail;
use crate::forms::{FailureClass, WireResult};
use serde_json::Value;
use std::collections::BTreeMap;

/// Where a value goes in the workflow's graph (old `InputField`).
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct InputField {
    pub node: String,
    pub input: String,
}

/// A workflow and the fields it takes (old `ComfyWorkflow`).
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub struct ComfyWorkflow {
    pub graph: Value,
    pub prompt: InputField,
    pub width: InputField,
    pub height: InputField,
    /// The named params the workflow takes, each with its field: a param it does not name is refused.
    #[serde(default)]
    pub params: BTreeMap<String, InputField>,
    /// The reference slots, in order: a render brings one reference for each. A generate workflow has none.
    #[serde(default)]
    pub references: Vec<InputField>,
    pub output_node: String,
}

/// What one render sets in the graph (the old `ImageIntent` as this wire reads it).
#[derive(Clone, Debug, PartialEq)]
pub struct ComfyRender {
    pub prompt: String,
    pub width: u32,
    pub height: u32,
    pub params: BTreeMap<String, Value>,
}

/// The image types ComfyUI takes and gives (old `upload` and `fetch`), with the extension of each.
pub(crate) fn image_extension(media_type: &str) -> Option<&'static str> {
    match media_type {
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "image/webp" => Some("webp"),
        _ => None,
    }
}

/// Old `validate_workflow`: the graph an object, its output node an object, every field it names present. Read in
/// place: the old copy of the whole graph is not made.
pub fn validate_workflow(workflow: &ComfyWorkflow) -> WireResult<()> {
    let graph = &workflow.graph;
    let present = |field: &InputField| graph.get(&field.node).and_then(|node| node.get("inputs")).and_then(|inputs| inputs.get(&field.input)).is_some();
    let fields = [&workflow.prompt, &workflow.width, &workflow.height].into_iter().chain(workflow.params.values()).chain(&workflow.references);
    if !graph.is_object() || !graph.get(&workflow.output_node).is_some_and(Value::is_object) || !fields.into_iter().all(present) {
        return Err(fail(FailureClass::InvalidRequest, "workflow"));
    }
    Ok(())
}

/// Old `render`'s checks of the render's own fields: a prompt of words, a width and a height, no param the
/// workflow does not name.
fn check_fields(workflow: &ComfyWorkflow, render: &ComfyRender) -> WireResult<()> {
    validate_workflow(workflow)?;
    if render.prompt.trim().is_empty() || render.width == 0 || render.height == 0 {
        return Err(fail(FailureClass::InvalidRequest, "prompt"));
    }
    match render.params.keys().find(|name| !workflow.params.contains_key(*name)) {
        Some(unknown) => Err(fail(FailureClass::InvalidRequest, unknown)),
        None => Ok(()),
    }
}

/// Old `render`'s checks, made WHOLE before the first upload or submit: the render's fields, and one reference
/// for EACH slot of the workflow, each an image ComfyUI takes, with bytes, of at most `image_max_bytes`. The old
/// wire chose a generate workflow (no reference) or an edit workflow and refused an edit with no reference: the
/// kind of render is the workflow's (a generate workflow has no slot), so a count other than its slots is
/// refused, none included. `references` holds each one's type and bytes.
pub fn check_render(workflow: &ComfyWorkflow, render: &ComfyRender, references: &[(&str, &[u8])], image_max_bytes: usize) -> WireResult<()> {
    check_fields(workflow, render)?;
    let invalid = |detail: &str| Err(fail(FailureClass::InvalidRequest, detail));
    if references.len() != workflow.references.len() {
        return invalid("reference count");
    }
    if references.iter().any(|(media_type, bytes)| image_extension(media_type).is_none() || bytes.is_empty()) {
        return invalid("reference");
    }
    if references.iter().any(|(_, bytes)| bytes.len() > image_max_bytes) {
        return invalid("wire_image_comfyui.image_max_bytes");
    }
    Ok(())
}

impl InputField {
    pub(crate) fn set(&self, graph: &mut Value, value: Value) {
        graph[&self.node]["inputs"][&self.input] = value;
    }
}

impl ComfyWorkflow {
    pub(crate) fn prepare(
        request: &crate::forms::SlotRequest,
        references: &[(&str, &[u8])],
        bound: usize,
    ) -> WireResult<Self> {
        let mut workflow: Self = request
            .provider_options
            .get(&request.route.provider)
            .and_then(|text| serde_json::from_str(text).ok())
            .ok_or_else(|| fail(FailureClass::InvalidRequest, "workflow"))?;
        let render = crate::image_request::comfy_render(request)?;
        check_render(&workflow, &render, references, bound)?;
        let graph = &mut workflow.graph;
        workflow.prompt.set(graph, render.prompt.into());
        workflow.width.set(graph, render.width.into());
        workflow.height.set(graph, render.height.into());
        for (key, value) in render.params {
            workflow.params[&key].set(graph, value);
        }
        Ok(workflow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn workflow() -> ComfyWorkflow {
        ComfyWorkflow {
            graph: json!({ "6": { "inputs": { "text": "" } }, "5": { "inputs": { "width": 0, "height": 0 } }, "3": { "inputs": { "steps": 20 } }, "10": { "inputs": { "image": "" } }, "11": { "inputs": { "image": "" } }, "9": { "inputs": {} } }),
            prompt: field("6", "text"),
            width: field("5", "width"),
            height: field("5", "height"),
            params: BTreeMap::from([("steps".to_string(), field("3", "steps"))]),
            references: vec![field("10", "image"), field("11", "image")],
            output_node: "9".into(),
        }
    }

    fn field(node: &str, input: &str) -> InputField {
        InputField { node: node.into(), input: input.into() }
    }

    fn render(prompt: &str, params: &[(&str, Value)]) -> ComfyRender {
        ComfyRender { prompt: prompt.into(), width: 768, height: 512, params: params.iter().map(|(name, value)| (name.to_string(), value.clone())).collect() }
    }

    /// Old `render` (`crates/oneiron-gen/src/comfyui.rs`): a param the workflow does not name, a width of 0, and
    /// a count of references other than the workflow's slots are refused BEFORE anything is uploaded,
    /// as a reference of a wrong type, with no bytes or past the bound is.
    #[test]
    fn a_render_is_checked_whole_before_the_first_upload() {
        let png: &[u8] = &[0x89, b'P', b'N', b'G'];
        let two = [("image/png", png), ("image/jpeg", png)];
        assert!(check_render(&workflow(), &render("a cat", &[("steps", json!(8))]), &two, 16).is_ok());
        let refused = |render: &ComfyRender, references: &[(&str, &[u8])], bound: usize| check_render(&workflow(), render, references, bound).unwrap_err().detail;
        assert_eq!(refused(&render("a cat", &[("sampler", json!("x"))]), &two, 16), "sampler");
        assert_eq!(refused(&ComfyRender { width: 0, ..render("a cat", &[]) }, &two, 16), "prompt");
        assert_eq!(refused(&render("a cat", &[]), &two[..1], 16), "reference count");
        assert_eq!(refused(&render("a cat", &[]), &[("image/png", png), ("image/gif", png)], 16), "reference");
        assert_eq!(refused(&render("a cat", &[]), &[("image/png", png), ("image/png", &[])], 16), "reference");
        assert_eq!(refused(&render("a cat", &[]), &two, 3), "wire_image_comfyui.image_max_bytes");
    }

    /// A workflow names fields its graph holds and an output node; a render of it has a prompt of words.
    #[test]
    fn a_workflow_is_checked_against_its_graph_and_a_blank_prompt_is_refused() {
        let mut missing = workflow();
        missing.output_node = "12".into();
        assert!(validate_workflow(&missing).is_err());
        let generate = ComfyWorkflow { references: Vec::new(), ..workflow() };
        let refused = check_render(&generate, &render(" ", &[]), &[], 16).unwrap_err();
        assert_eq!(refused.detail, "prompt");
    }
}
