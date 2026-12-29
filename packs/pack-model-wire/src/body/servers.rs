//! The two servers at a bound login. The broker, not the workflow, chooses the
//! destination. Only identifiers from the job just submitted go into the reads.

use super::{WireBody, answered, bounded, counted, failed, keys, parts, ports};
use crate::forms::{
    FailureClass, ImageContent, Part, SlotAnswer, SlotRequest, WireReply, WireRequest, WireResult,
};
use crate::wire_common::fail;
use crate::{chat, comfyui, image_request, multipart, system_one};
use base64::{Engine, engine::general_purpose::STANDARD};
use core_pack_api::base::register::Refusal;
use core_pack_api::{ActContext, Answer, CoreCalls, FarAnswer};
use serde_json::{Value, json};
use std::time::Duration;

impl WireBody {
    pub(super) fn tag_request(
        &self,
        cx: &ActContext,
        request: &SlotRequest,
    ) -> WireResult<WireRequest> {
        let mut input = parts(request);
        let (Some(Part::Text { text, .. }), None) = (input.next(), input.next()) else {
            return Err(fail(FailureClass::InvalidRequest, "tag request"));
        };
        let pack = system_one::read_request(text)?;
        let edge =
            u32::try_from(self.number(cx, &keys::SYSTEM_ONE_IMAGE_EDGE_MAX)).unwrap_or(u32::MAX);
        system_one::check_images(&pack, edge)?;
        let budget = request.deadline.map(|at| at.0.saturating_sub(cx.at.0));
        system_one::build_request(&pack, &request.model, budget, edge)
    }

    pub(super) fn tag_answer(
        &self,
        cx: &ActContext,
        request: &SlotRequest,
        far: &FarAnswer,
    ) -> SlotAnswer {
        if far.body.len() as u64 > self.cap(cx, &keys::SYSTEM_ONE_RESPONSE_MAX_BYTES) {
            return failed(FailureClass::Empty, "wire_system_one.response_max_bytes");
        }
        let Ok(Value::Object(json)) = serde_json::from_slice(&far.body) else {
            return failed(FailureClass::Empty, "tag answer");
        };
        if json.is_empty()
            || json
                .get("model")
                .is_some_and(|model| model != &request.model)
        {
            return failed(FailureClass::Empty, "tag model");
        }
        SlotAnswer::Served {
            parts: vec![Part::Text {
                text: Value::Object(json).to_string(),
                signature: None,
            }],
            terminal: counted(None),
        }
    }

    pub(super) fn render(
        &self,
        cx: &ActContext,
        request: &SlotRequest,
        host: &str,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let job = Job {
            wire: self,
            cx,
            request,
            host,
            core,
            bound: usize::try_from(self.cap(cx, &keys::COMFYUI_IMAGE_MAX_BYTES))
                .unwrap_or(usize::MAX),
        };
        match job.run() {
            Ok(parts) => Ok(answered(&SlotAnswer::Served {
                parts,
                terminal: counted(None),
            })),
            Err(end) => end,
        }
    }
}

struct Job<'a> {
    wire: &'a WireBody,
    cx: &'a ActContext,
    request: &'a SlotRequest,
    host: &'a str,
    core: &'a dyn CoreCalls,
    bound: usize,
}

type Step<T> = Result<T, Result<Answer, Refusal>>;

fn stop(class: FailureClass, detail: &str) -> Result<Answer, Refusal> {
    Ok(answered(&failed(class, detail)))
}

fn checked<T>(result: WireResult<T>) -> Step<T> {
    result.map_err(|failure| Ok(answered(&SlotAnswer::Failed(bounded(failure)))))
}

fn empty() -> Result<Answer, Refusal> {
    stop(FailureClass::Empty, "ComfyUI reply")
}

fn filename(value: &Value) -> Step<&str> {
    value
        .as_str()
        .filter(|name| !matches!(*name, "" | "." | "..") && !name.contains(['/', '\\', '\0']))
        .ok_or_else(empty)
}

impl Job<'_> {
    fn run(&self) -> Step<Vec<Part>> {
        let mut images = Vec::new();
        for part in parts(self.request) {
            match part {
                Part::Text { .. } => {}
                Part::Image {
                    media_type,
                    image: ImageContent::Base64 { data },
                } => {
                    let bytes = STANDARD
                        .decode(data)
                        .map_err(|_| stop(FailureClass::InvalidRequest, "reference"))?;
                    images.push((media_type.as_str(), bytes));
                }
                _ => return Err(stop(FailureClass::Unsupported, "image part")),
            }
        }
        let refs: Vec<_> = images
            .iter()
            .map(|(media, bytes)| (*media, bytes.as_slice()))
            .collect();
        let mut workflow = checked(comfyui::ComfyWorkflow::prepare(
            self.request,
            &refs,
            self.bound,
        ))?;
        if self.wire.cap(self.cx, &keys::COMFYUI_POLLS_MAX) == 0 {
            return Err(stop(FailureClass::Timeout, "wire_image_comfyui.polls_max"));
        }
        for (i, (media, bytes)) in refs.into_iter().enumerate() {
            let ext = comfyui::image_extension(media).ok_or_else(empty)?;
            let form = checked(multipart::write(&[multipart::Field::File {
                name: "image",
                file_name: &format!("reference-{i}.{ext}"),
                media_type: media,
                bytes,
            }]))?;
            let uploaded = self.json(WireRequest {
                method: "POST".into(),
                path: "/upload/image".into(),
                headers: vec![("content-type".into(), form.content_type)],
                body: form.body,
                ..Default::default()
            })?;
            workflow.references[i].set(&mut workflow.graph, filename(&uploaded["name"])?.into());
        }
        let submitted = self.json(WireRequest {
            method: "POST".into(),
            path: "/prompt".into(),
            headers: vec![("content-type".into(), "application/json".into())],
            body: json!({"prompt": workflow.graph}).to_string().into_bytes(),
            ..Default::default()
        })?;
        let id = submitted["prompt_id"]
            .as_str()
            .filter(|id| {
                !id.is_empty()
                    && id
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
            })
            .ok_or_else(empty)?;
        self.poll(id, &workflow.output_node)
    }

    fn exchange(&self, built: WireRequest) -> Step<FarAnswer> {
        let far = if built.method == "GET" {
            self.wire.request_out(
                &self.request.route,
                self.host,
                ports::OP_READ,
                built,
                self.core,
            )?
        } else if built.path == "/upload/image" {
            self.wire
                .send_step(self.request, self.host, built, self.core)?
        } else {
            self.wire.send(self.request, self.host, built, self.core)?
        };
        if !(200..300).contains(&far.status) {
            return checked(Err(chat::classify_status(WireReply {
                status: far.status,
                headers: &far.headers,
                body: &far.body,
            })));
        }
        Ok(far)
    }

    fn json(&self, built: WireRequest) -> Step<Value> {
        let far = self.exchange(built)?;
        // The native ComfyUI codec's 1 MiB JSON limit, separate from the image limit.
        if far.body.len() > 1024 * 1024 {
            return Err(empty());
        }
        serde_json::from_slice(&far.body)
            .ok()
            .filter(Value::is_object)
            .ok_or_else(empty)
    }

    fn poll(&self, id: &str, node: &str) -> Step<Vec<Part>> {
        let interval = self.wire.number(self.cx, &keys::COMFYUI_POLL_EVERY_SECS);
        for poll in 0..self.wire.cap(self.cx, &keys::COMFYUI_POLLS_MAX) {
            let delay = if poll == 0 { 0 } else { interval };
            if let Some(deadline) = self.request.deadline {
                let spent = self.core.act_spent_micros().unwrap_or_default() / 1000;
                let left = deadline
                    .0
                    .saturating_sub(self.cx.at.0)
                    .saturating_sub(spent);
                if left <= delay.saturating_mul(1000) {
                    return Err(stop(FailureClass::Timeout, "deadline"));
                }
            }
            if delay != 0 {
                std::thread::sleep(Duration::from_secs(delay));
            }
            let history = self.json(WireRequest {
                method: "GET".into(),
                path: format!("/history/{id}"),
                ..Default::default()
            })?;
            let Some(job) = history.get(id) else {
                if history.as_object().is_some_and(|map| map.is_empty()) {
                    continue;
                }
                return Err(empty());
            };
            if job["status"]["status_str"] == "error" {
                return Err(stop(FailureClass::ServerError, "render"));
            }
            if job["status"]["completed"] == false {
                continue;
            }
            let images = job["outputs"][node]["images"]
                .as_array()
                .filter(|v| !v.is_empty())
                .ok_or_else(empty)?;
            return images.iter().map(|image| self.fetch(image)).collect();
        }
        Err(stop(FailureClass::Timeout, "wire_image_comfyui.polls_max"))
    }

    fn fetch(&self, image: &Value) -> Step<Part> {
        let file = filename(&image["filename"])?;
        let folder = image["subfolder"].as_str().unwrap_or("");
        if folder.split(['/', '\\']).any(|p| p == "..")
            || folder.starts_with(['/', '\\'])
            || image.get("type").is_some_and(|value| value != "output")
        {
            return Err(empty());
        }
        let far = self.exchange(WireRequest {
            method: "GET".into(),
            path: "/view".into(),
            query: vec![
                ("filename".into(), file.into()),
                ("subfolder".into(), folder.into()),
                ("type".into(), "output".into()),
            ],
            ..Default::default()
        })?;
        if far.body.len() > self.bound {
            return Err(stop(
                FailureClass::Empty,
                "wire_image_comfyui.image_max_bytes",
            ));
        }
        let media = image_request::sniff_media_type(&far.body)
            .filter(|media| comfyui::image_extension(media).is_some())
            .ok_or_else(empty)?;
        Ok(Part::Image {
            media_type: media.into(),
            image: ImageContent::Base64 {
                data: STANDARD.encode(far.body),
            },
        })
    }
}
