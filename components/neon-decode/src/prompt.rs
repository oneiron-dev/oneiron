//! Chat pipeline and launch config. Test-only byte rendering/tokenization
//! makes the bare binary independently usable and keeps the size deltas fair.
use crate::{sha256, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs, path::PathBuf};

/// Default upper bound for Qwen3.5 CPU weight panel packing (64 MiB).
pub const DEFAULT_PACKED_BYTES_AT_MOST: usize = 64 << 20;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)] pub mode: Option<String>,
    #[serde(default)] pub pages: Option<usize>,
    #[serde(default)] pub gpu_budget_bytes: Option<u64>,
    #[serde(default)] pub packed_bytes_at_most: Option<u64>,
    #[serde(default, deserialize_with = "explicit_encoding")] pub input_encoding: Option<String>,
    #[serde(default)] pub model_fd: Option<i32>,
    #[serde(default)] pub drafting: bool,
    #[serde(default)] pub pins: Value,
    pub renderer: Option<String>,
    pub template_file: Option<PathBuf>,
    #[serde(default)] pub bos_token: String,
    pub tokenizer: Option<String>,
    pub tokenizer_file: Option<PathBuf>,
}

// Missing means chat. A present value must be a string (not JSON null).
fn explicit_encoding<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

impl Config {
    pub fn is_device_mode(&self) -> Result<bool> {
        match self.mode.as_deref() {
            None | Some("single") => Ok(false),
            Some("device") => {
                if self.pages == Some(0) { return Err("pages must be positive".into()); }
                if self.model_fd.is_some() || self.input_encoding.is_some()
                    || !self.pins.is_null() || self.drafting
                    || self.renderer.is_some() || self.template_file.is_some()
                    || self.tokenizer.is_some() || self.tokenizer_file.is_some()
                    || !self.bos_token.is_empty() {
                    return Err("device mode takes no model_fd, pins, or single-model options".into());
                }
                Ok(true)
            }
            Some(_) => Err("unsupported mode".into()),
        }
    }

    pub fn budget(&self) -> Result<std::sync::Arc<crate::backend::Budget>> {
        match self.pages {
            Some(0) => Err("pages must be positive".into()),
            Some(n) => Ok(crate::backend::Budget::new(n)),
            None => Ok(crate::backend::Budget::unbounded()),
        }
    }

    pub fn packed_bytes_at_most(&self) -> Result<usize> {
        match self.packed_bytes_at_most {
            None => Ok(DEFAULT_PACKED_BYTES_AT_MOST),
            Some(n) => usize::try_from(n).map_err(|_| "packed_bytes_at_most out of range".into()),
        }
    }

    pub fn encoding(&self) -> Result<&'static str> {
        if self.is_device_mode()? {
            return Err("device mode has no single input_encoding".into());
        }
        use crate::frame::{CHAT_JSON, TEXT_JSON};
        match self.input_encoding.as_deref().unwrap_or(CHAT_JSON) {
            CHAT_JSON if self.model_fd.is_none() => Ok(CHAT_JSON),
            #[cfg(feature = "qwen35")]
            CHAT_JSON if self.model_fd == Some(0) && !self.drafting
                && self.renderer.as_deref() == Some("mini") && self.tokenizer.as_deref() == Some("lean")
                && self.template_file.is_none() && self.tokenizer_file.is_none()
                && self.bos_token.is_empty() => Ok(CHAT_JSON),
            TEXT_JSON if cfg!(feature = "keepsake") && self.model_fd == Some(0)
                && self.renderer.is_none() && self.template_file.is_none()
                && self.tokenizer.is_none() && self.tokenizer_file.is_none()
                && self.bos_token.is_empty() && !self.drafting => Ok(TEXT_JSON),
            _ => Err("unsupported input_encoding or model configuration".into()),
        }
    }
}

pub fn source(bytes: &[u8]) -> Result<String> {
    let s = std::str::from_utf8(bytes).map_err(|_| "template UTF-8")?;
    if s.trim_start().starts_with("{\"") || s.trim_start().starts_with("{\n") {
        let config: Value = serde_json::from_str(s).map_err(|_| "tokenizer_config JSON")?;
        return Ok(config["chat_template"].as_str().ok_or("chat_template")?.into());
    }
    Ok(s.to_owned())
}

type Render = fn(&str, &Value) -> Result<String>;
enum Codec {
    Bytes,
    #[cfg(feature = "lean")]
    Lean(Box<crate::lean::Tokenizer>),
    /// The third field: every id of the file's added-token array, before any dedup (exact memory, B3).
    #[cfg(feature = "hf")]
    Hf(Box<tokenizers::Tokenizer>, HfStream, Vec<u32>),
}

#[cfg(feature = "hf")]
enum HfStream { ByteLevel, Fallback, Whole }

#[cfg(feature = "hf")]
impl HfStream {
    fn select(model: &tokenizers::Tokenizer) -> Result<Self> {
        let decoder = serde_json::to_value(model.get_decoder()).map_err(|e| e.to_string())?;
        if decoder["type"] == "ByteLevel" {
            Ok(Self::ByteLevel)
        } else if decoder == json!({"type":"Sequence", "decoders":[
            {"type":"Replace","pattern":{"String":"▁"},"content":" "},
            {"type":"ByteFallback"}, {"type":"Fuse"}
        ]}) || decoder["type"] == "ByteFallback" {
            Ok(Self::Fallback)
        } else {
            // An explicit hf exception may contain a context-sensitive decoder.
            // Don't commit a prefix without a known safe boundary.
            Ok(Self::Whole)
        }
    }
}

pub struct Prompt {
    render: Render, template: String, bos: String, codec: Codec,
    pub template_id: String, pub tokenizer_id: String,
}

/// The oracle uses stock decode, independently of the lean implementation.
/// Its pending IDs are flushed at a safe boundary or at end of generation.
pub enum StreamDecoder<'a> {
    #[cfg(feature = "lean")]
    Lean(crate::lean::StreamDecoder<'a>),
    Buffered { prompt: &'a Prompt, skip: bool, ids: Vec<u32> },
}

impl StreamDecoder<'_> {
    pub fn push(&mut self, id: u32) -> Result<String> {
        match self {
            #[cfg(feature = "lean")]
            Self::Lean(stream) => stream.push(id),
            Self::Buffered { prompt, skip, ids } => {
                #[cfg(feature = "hf")]
                if let Codec::Hf(model, mode, _) = &prompt.codec {
                    let token = model.id_to_token(id).ok_or_else(|| format!("unknown token ID {id}"))?;
                    match mode {
                        HfStream::Whole => { ids.push(id); return Ok(String::new()); }
                        HfStream::Fallback => {
                            if *skip && prompt.decode(&[id], true)?.is_empty() {
                                return Ok(String::new());
                            }
                            ids.push(id);
                            if token.len() == 6 && token.starts_with("<0x") && token.ends_with('>') {
                                return Ok(String::new());
                            }
                            let text = prompt.decode(ids, *skip)?;
                            ids.clear();
                            return Ok(text);
                        }
                        HfStream::ByteLevel => (),
                    }
                }
                ids.push(id);
                let text = prompt.decode(ids, *skip)?;
                // This may also delay a literal U+FFFD. Never discard it.
                if text.ends_with('\u{fffd}') { return Ok(String::new()); }
                ids.clear();
                Ok(text)
            }
        }
    }

    pub fn finish(&mut self) -> Result<String> {
        match self {
            #[cfg(feature = "lean")]
            Self::Lean(stream) => stream.finish(),
            Self::Buffered { prompt, skip, ids } => {
                let text = prompt.decode(ids, *skip)?;
                ids.clear();
                Ok(text)
            }
        }
    }
}

/// The ids of a `tokenizer.json`'s added-token array, every entry, before any dedup of contents. An entry
/// with no `id` takes the id the loaded model gives its content.
#[cfg(feature = "hf")]
fn hf_added_token_ids(bytes: &[u8], model: &tokenizers::Tokenizer) -> Result<Vec<u32>> {
    let root: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let mut ids = Vec::new();
    match &root["added_tokens"] {
        Value::Array(entries) => for entry in entries {
            let content = entry["content"].as_str().or_else(|| entry.as_str());
            let id = match entry["id"].as_u64() {
                Some(id) => u32::try_from(id).map_err(|_| "added token id")?,
                None => content.and_then(|c| model.token_to_id(c)).ok_or("added token without an id")?,
            };
            ids.push(id);
        },
        Value::Object(map) => for id in map.values() {
            ids.push(id.as_u64().and_then(|id| u32::try_from(id).ok()).ok_or("added token id")?);
        },
        _ => (),
    }
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

#[cfg(feature = "hf")]
fn hf_vocab(
    model: &tokenizers::Tokenizer, mode: &HfStream, added: &[u32], source: &str,
) -> std::result::Result<crate::exact_memory::Vocab, crate::exact_memory::ModeError> {
    use crate::exact_memory::{EntryKind, Vocab};
    let byte_level = match mode {
        HfStream::ByteLevel => true,
        HfStream::Fallback => false,
        HfStream::Whole => return Err(crate::exact_memory::ModeError::unsupported(format!(
            "{}: the hf decoder of this tokenizer cannot give a token's bytes in mid-sequence context",
            crate::exact_memory::MODE))),
    };
    // HfStream::Fallback is either the Sequence [Replace U+2581 by a space, ByteFallback, Fuse] or ByteFallback
    // alone; only the first replaces U+2581.
    let replace = serde_json::to_value(model.get_decoder()).map(|d| d["type"] == "Sequence").unwrap_or(false);
    let len = model.get_vocab_size(true);
    Vocab::build(len, added, source, |id, out| {
        let Some(piece) = model.id_to_token(id) else { return EntryKind::Absent };
        if byte_level {
            crate::exact_memory::byte_level_bytes(&piece, out);
        } else if let Some(b) = piece.strip_prefix("<0x").and_then(|h| h.strip_suffix('>'))
            .filter(|h| h.len() == 2).and_then(|h| u8::from_str_radix(h, 16).ok()) {
            out.push(b);
        } else if replace {
            out.extend_from_slice(piece.replace('\u{2581}', " ").as_bytes());
        } else {
            out.extend_from_slice(piece.as_bytes());
        }
        EntryKind::Exact
    })
}

fn fixture(_: &str, chat: &Value) -> Result<String> {
    let mut s = String::new();
    if !chat["tools"].is_null() { s.push_str(&format!("tools:{}\n", chat["tools"])); }
    for message in chat["messages"].as_array().ok_or("messages")? {
        s.push_str(message["role"].as_str().ok_or("message role")?);
        s.push(':');
        s.push_str(message["content"].as_str().ok_or("message content")?);
        s.push('\n');
    }
    if chat["add_generation_prompt"] == true {
        s.push_str("assistant:");
        if chat["enable_thinking"] == true { s.push_str("<think>"); }
    }
    Ok(s)
}

impl Prompt {
    #[cfg(feature = "qwen35")]
    pub(crate) fn gguf(model: &neon_decode_qwen35_gguf::Model, data: &[u8]) -> Result<Self> {
        use sha2::{Digest, Sha256};
        if model.template.is_empty() { return Err("missing GGUF chat template".into()); }
        // Match S7 MODEL.json: whole raw tokenizer records in file order,
        // excluding the template, which has its own UTF-8 digest.
        let mut h = Sha256::new();
        for span in &model.tokenizer_spans { h.update(&data[span.clone()]); }
        let codec = Codec::Lean(Box::new(crate::lean::Tokenizer::qwen35(model)?));
        Ok(Self {
            render: crate::mini::render_gguf, template: model.template.clone(),
            bos: String::new(), codec,
            template_id: format!("mini:{}:{}", sha256(model.template.as_bytes()), sha256(b"")),
            tokenizer_id: format!("lean:{:x}", h.finalize()),
        })
    }

    pub fn load(c: &Config) -> Result<Self> {
        if c.encoding()? != crate::frame::CHAT_JSON { return Err("chat configuration".into()); }
        let renderer = c.renderer.as_deref().unwrap_or("fixture");
        let tokenizer = c.tokenizer.as_deref().unwrap_or("bytes");
        let render: Render = match renderer {
            "fixture" => fixture,
            #[cfg(feature = "mini")]
            "mini" => crate::mini::render,
            _ => return Err("renderer not compiled in".into()),
        };
        let template = match (&c.template_file, renderer) {
            (None, "fixture") => "fixture-v1".to_string(),
            (Some(_), "fixture") | (None, _) => return Err("template_file".into()),
            (Some(path), _) => source(&fs::read(path).map_err(|_| "template_file")?)?,
        };
        let bytes = match (&c.tokenizer_file, tokenizer) {
            (None, "bytes") => b"fixture-bytes-v1".to_vec(),
            (Some(_), "bytes") | (None, _) => return Err("tokenizer_file".into()),
            (Some(path), _) => fs::read(path).map_err(|_| "tokenizer_file")?,
        };
        let codec = match tokenizer {
            "bytes" => Codec::Bytes,
            #[cfg(feature = "lean")]
            "lean" => Codec::Lean(Box::new(crate::lean::Tokenizer::load(&bytes)?)),
            #[cfg(feature = "hf")]
            "hf" => {
                let model = tokenizers::Tokenizer::from_bytes(&bytes).map_err(|e| e.to_string())?;
                let mode = HfStream::select(&model)?;
                let added = hf_added_token_ids(&bytes, &model)?;
                Codec::Hf(Box::new(model), mode, added)
            }
            _ => return Err("tokenizer not compiled in".into()),
        };
        let template_id = format!("{renderer}:{}:{}", sha256(template.as_bytes()), sha256(c.bos_token.as_bytes()));
        let tokenizer_id = format!("{tokenizer}:{}", sha256(&bytes));
        Ok(Self { render, template, bos: c.bos_token.clone(), codec, template_id, tokenizer_id })
    }

    pub(crate) fn fixture_bytes(&self) -> bool { matches!(&self.codec, Codec::Bytes) }

    /// `vocab_token_bytes` of the exact-memory mode for this prompt's own codec (answer 29 N3). The byte
    /// fixture: token id = byte. Lean: the decoder chain per token in mid-sequence context. The hf oracle: its
    /// two stream kinds with a per-token decoder (ByteLevel; Replace of U+2581, ByteFallback, Fuse); any other
    /// hf decoder refuses the mode.
    pub(crate) fn exact_memory_vocab(&self) -> std::result::Result<crate::exact_memory::Vocab, crate::exact_memory::ModeError> {
        use crate::exact_memory::Vocab;
        match &self.codec {
            Codec::Bytes => Ok(Vocab::bytes_codec()),
            #[cfg(feature = "lean")]
            Codec::Lean(model) => Vocab::from_lean(model, &self.tokenizer_id),
            #[cfg(feature = "hf")]
            Codec::Hf(model, mode, added) => hf_vocab(model, mode, added, &self.tokenizer_id),
        }
    }

    pub fn decode(&self, ids: &[u32], skip_special_tokens: bool) -> Result<String> {
        match &self.codec {
            Codec::Bytes => {
                let _ = skip_special_tokens; // the byte fixture has no special tokens
                let bytes = ids.iter().map(|&id| u8::try_from(id).map_err(|_| "invalid byte ID"))
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                Ok(String::from_utf8_lossy(&bytes).into_owned())
            }
            #[cfg(feature = "lean")]
            Codec::Lean(model) => model.decode(ids, skip_special_tokens),
            #[cfg(feature = "hf")]
            Codec::Hf(model, _, _) => {
                for &id in ids {
                    if model.id_to_token(id).is_none() { return Err(format!("unknown token ID {id}")); }
                }
                model.decode(ids, skip_special_tokens).map_err(|e| e.to_string())
            }
        }
    }

    pub fn stream_decoder(&self, skip_special_tokens: bool) -> StreamDecoder<'_> {
        #[cfg(feature = "lean")]
        if let Codec::Lean(model) = &self.codec {
            return StreamDecoder::Lean(model.stream_decoder(skip_special_tokens));
        }
        StreamDecoder::Buffered { prompt: self, skip: skip_special_tokens, ids: Vec::new() }
    }

    pub fn encode_text(&self, text: &str) -> Result<Vec<u32>> {
        match &self.codec {
            Codec::Bytes => Ok(text.bytes().map(u32::from).collect()),
            #[cfg(feature = "lean")]
            Codec::Lean(model) => model.encode(text),
            #[cfg(feature = "hf")]
            Codec::Hf(model, _, _) => Ok(model.encode(text, false)
                .map_err(|e| e.to_string())?.get_ids().to_vec()),
        }
    }

    /// `encode_text(text)`'s first id (exact-memory step A uses only that one); the lean codec gives it
    /// without encoding the rest of the text.
    pub fn first_token(&self, text: &str) -> Result<Option<u32>> {
        match &self.codec {
            Codec::Bytes => Ok(text.bytes().next().map(u32::from)),
            #[cfg(feature = "lean")]
            Codec::Lean(model) => model.encode_first(text),
            #[cfg(feature = "hf")]
            Codec::Hf(..) => Ok(self.encode_text(text)?.first().copied()),
        }
    }

    pub fn prepare(&self, chat: &Value, params: &Value, generation: bool) -> Result<(String, Vec<u32>)> {
        let mut context = chat.clone();
        let kwargs = &params["chat_template_kwargs"];
        if !kwargs.is_null() && !kwargs.is_object() { return Err("chat_template_kwargs".into()); }
        let thinking = match kwargs.get("enable_thinking") {
            None => false,
            Some(v) => v.as_bool().ok_or("enable_thinking")?,
        };
        context["enable_thinking"] = json!(thinking);
        if let Some(vision) = kwargs.get("add_vision_id") {
            context["add_vision_id"] = json!(vision.as_bool().ok_or("add_vision_id")?);
        }
        context["add_generation_prompt"] = json!(generation);
        context["bos_token"] = json!(self.bos);
        let text = (self.render)(&self.template, &context)?;
        let ids = self.encode_text(&text)?;
        Ok((text, ids))
    }
}
