//! The result of a run in ROW 3'S FORM, so that row 3's `evaluate.py`, unchanged, reads it: `config.json` (the
//! arguments of row 3's model), `vocabulary.json`, and `model.safetensors` with every tensor F32 under the names of
//! row 3's model, in the order of the names. Also the starting weights row 3's recipe writes, read back, and this
//! recipe's own checkpoints.

use std::io::Write;
use std::path::Path;

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::data::sha256_hex;
use crate::plan::Layout;
use crate::run::Fault;
use crate::settings::{Settings, Tokenizer};

/// A JSON value as row 3 writes one (`json.dumps(value, sort_keys=True)` and a line end): the names in order,
/// `, ` between items and `: ` after a name.
pub fn json_text(value: &Value) -> String {
    fn write(value: &Value, text: &mut String) {
        match value {
            Value::Array(items) => {
                text.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        text.push_str(", ");
                    }
                    write(item, text);
                }
                text.push(']');
            }
            Value::Object(named) => {
                text.push('{');
                for (index, (name, item)) in named.iter().enumerate() {
                    if index > 0 {
                        text.push_str(", ");
                    }
                    text.push_str(&Value::from(name.as_str()).to_string());
                    text.push_str(": ");
                    write(item, text);
                }
                text.push('}');
            }
            plain => text.push_str(&plain.to_string()),
        }
    }
    let mut text = String::new();
    write(value, &mut text);
    text.push('\n');
    text
}

/// Writes a file whole: under a new name first, then renamed, so that a reader finds all of it or none of it.
pub fn write_whole(path: &Path, data: &[u8]) -> Result<(), Fault> {
    let told = |why: std::io::Error| format!("{}: {why}", path.display());
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(told)?;
    }
    let mut name = path.as_os_str().to_owned();
    name.push(".new");
    let new = Path::new(&name);
    let mut file = std::fs::File::create(new).map_err(told)?;
    file.write_all(data).map_err(told)?;
    file.sync_all().map_err(told)?;
    std::fs::rename(new, path).map_err(told)?;
    Ok(())
}

/// A file's pin: its name, its length and its SHA-256.
pub fn pin_of(name: &str, data: &[u8]) -> Value {
    json!({"name": name, "bytes": data.len(), "sha256": sha256_hex(data)})
}

/// `config.json` of a result: the arguments of row 3's model (the vocabulary's size and the model's sizes as the
/// settings give them), and `predicts_next_token` as the settings have it.
pub fn config(settings: &Settings, vocabulary: usize) -> Value {
    let mut config = settings.model.clone();
    config.insert("vocabulary".into(), json!(vocabulary));
    config.insert(
        "predicts_next_token".into(),
        json!(settings.predicts_next_token),
    );
    Value::Object(config)
}

/// `vocabulary.json` of a result: how often the training part holds each token, with no merges (a token is a
/// byte) or with the bits of a token id (the files are token ids).
pub fn vocabulary(tokenizer: Tokenizer, counts: &[u64]) -> Value {
    match tokenizer {
        Tokenizer::Bytes => json!({"merges": [], "counts": counts}),
        Tokenizer::Ids { bits, .. } => json!({"bits": bits, "counts": counts}),
    }
}

/// The model's tensors as the bytes of a safetensors file, as row 3's `weights` writes them: each F32, in the order
/// of their names; the header has no space in it and is padded with spaces to a multiple of 8 bytes.
pub fn weights(layout: &Layout, parameters: &[f32]) -> Vec<u8> {
    let mut tensors: Vec<_> = layout.tensors.iter().collect();
    tensors.sort_by(|a, b| a.name.cmp(&b.name));
    let mut header = String::from("{");
    let mut end = 0;
    for (index, tensor) in tensors.iter().enumerate() {
        let shape: Vec<String> = tensor.shape.iter().map(usize::to_string).collect();
        header.push_str(&format!(
            "{}{}:{{\"dtype\":\"F32\",\"shape\":[{}],\"data_offsets\":[{},{}]}}",
            if index > 0 { "," } else { "" },
            Value::from(tensor.name.as_str()),
            shape.join(","),
            end,
            end + 4 * tensor.len()
        ));
        end += 4 * tensor.len();
    }
    header.push('}');
    while header.len() % 8 != 0 {
        header.push(' ');
    }
    let mut bytes = Vec::with_capacity(8 + header.len() + end);
    bytes.extend_from_slice(&(header.len() as u64).to_le_bytes());
    bytes.extend_from_slice(header.as_bytes());
    for tensor in tensors {
        for value in &parameters[tensor.first..tensor.first + tensor.len()] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    bytes
}

/// The tensors of a safetensors file by their names: every one F32, with its shape.
pub fn tensors_of(data: &[u8]) -> Result<Vec<(String, Vec<usize>, Vec<f32>)>, String> {
    let not = |why: &str| format!("not the weights row 3's recipe writes: {why}");
    let head = data
        .get(..8)
        .map(|length| u64::from_le_bytes(length.try_into().expect("eight bytes")) as usize)
        .and_then(|length| length.checked_add(8))
        .filter(|start| *start <= data.len())
        .ok_or_else(|| not("no header"))?;
    let header: Map<String, Value> =
        serde_json::from_slice(&data[8..head]).map_err(|why| not(&why.to_string()))?;
    let mut tensors = Vec::new();
    for (name, entry) in &header {
        if name == "__metadata__" {
            continue;
        }
        if entry["dtype"] != "F32" {
            return Err(not("a tensor that is not F32"));
        }
        let shape: Option<Vec<usize>> = entry["shape"].as_array().and_then(|shape| {
            shape
                .iter()
                .map(|size| size.as_u64().map(|size| size as usize))
                .collect()
        });
        let offsets = (
            entry["data_offsets"][0].as_u64(),
            entry["data_offsets"][1].as_u64(),
        );
        let (Some(shape), (Some(first), Some(end))) = (shape, offsets) else {
            return Err(not("a tensor without its shape or its place"));
        };
        let bytes = data
            .get(head + first as usize..head + end as usize)
            .filter(|bytes| bytes.len() == 4 * shape.iter().product::<usize>())
            .ok_or_else(|| not("a tensor whose bytes are not its shape"))?;
        let values = bytes
            .chunks_exact(4)
            .map(|value| f32::from_le_bytes(value.try_into().expect("four bytes")))
            .collect();
        tensors.push((name.clone(), shape, values));
    }
    Ok(tensors)
}

/// The parameters of a model of that layout, read from the bytes of a safetensors file: every tensor of the layout
/// must be there under its name with its shape, and no other.
pub fn read_weights(layout: &Layout, data: &[u8]) -> Result<Vec<f32>, String> {
    let tensors = tensors_of(data)?;
    if tensors.len() != layout.tensors.len() {
        return Err(format!(
            "the file holds {} tensors, the model has {}",
            tensors.len(),
            layout.tensors.len()
        ));
    }
    let mut parameters = vec![0.0; layout.elements];
    for (name, shape, values) in tensors {
        let tensor = layout
            .tensor(&name)
            .filter(|tensor| tensor.shape == shape)
            .ok_or_else(|| format!("the model has no tensor {name} of shape {shape:?}"))?;
        parameters[tensor.first..tensor.first + tensor.len()].copy_from_slice(&values);
    }
    Ok(parameters)
}

/// Only a complete, verified state can be handed to the stepper. A broken newest
/// checkpoint is an error, not permission to silently roll the run back.
pub struct Checkpoint {
    pub step: usize,
    pub loss: f64,
    pub parameters: Vec<f32>,
    pub first: Vec<f32>,
    pub second: Vec<f32>,
}

fn checkpoints(folder: &Path) -> Result<Vec<usize>, Fault> {
    let mut steps = Vec::new();
    for name in checkpoints_in(folder)? {
        let number = &name["step-".len()..name.len() - ".checkpoint".len()];
        let step = number.parse::<usize>()?;
        if step == 0 || name != format!("step-{step:08}.checkpoint") {
            return Err(format!("invalid checkpoint name: {name}").into());
        }
        steps.push(step);
    }
    steps.sort_unstable();
    Ok(steps)
}

pub fn latest(
    folder: &Path,
    run: &str,
    elements: usize,
    last: usize,
) -> Result<Option<Checkpoint>, Fault> {
    let Some(step) = checkpoints(folder)?.pop() else {
        return Ok(None);
    };
    let path = folder.join(format!("step-{step:08}.checkpoint"));
    let data = std::fs::read(&path)?;
    let invalid = || format!("{}: corrupt or incompatible checkpoint", path.display());
    let (body, checksum) = data.split_last_chunk::<32>().ok_or_else(invalid)?;
    if Sha256::digest(body)[..] != checksum[..] {
        return Err(invalid().into());
    }
    let (len, rest) = body.split_first_chunk::<8>().ok_or_else(invalid)?;
    let len = usize::try_from(u64::from_le_bytes(*len))?;
    let (header, parts) = rest.split_at_checked(len).ok_or_else(invalid)?;
    let header: Value = serde_json::from_slice(header)?;
    let loss = header["loss"].as_f64().ok_or_else(invalid)?;
    if header["run"] != run
        || header["step"].as_u64() != Some(step as u64)
        || step > last
        || header["elements"].as_u64() != Some(elements as u64)
        || elements.checked_mul(12) != Some(parts.len())
        || !loss.is_finite()
    {
        return Err(invalid().into());
    }
    let mut values = parts.chunks_exact(4).map(|word| {
        let value = f32::from_le_bytes(word.try_into().expect("four bytes"));
        value.is_finite().then_some(value).ok_or_else(invalid)
    });
    let mut part = || {
        values
            .by_ref()
            .take(elements)
            .collect::<Result<Vec<_>, _>>()
    };
    Ok(Some(Checkpoint {
        step,
        loss,
        parameters: part()?,
        first: part()?,
        second: part()?,
    }))
}

/// One checkpoint of this recipe, written whole: a header (8 bytes of its length, then JSON: the run, the step, the
/// loss, how many numbers each part holds), the parameters and the optimizer's two moments as F32, then the SHA-256
/// of all that. The newest `keep` stay. It is this recipe's own form, not row 3's (`torch.save` bytes).
pub fn write_checkpoint(
    folder: &Path,
    run: &str,
    step: usize,
    loss: f64,
    parts: [&[f32]; 3],
    keep: usize,
) -> Result<(), Fault> {
    let header =
        json!({"run": run, "step": step, "loss": loss, "elements": parts[0].len()}).to_string();
    let mut data = Vec::with_capacity(8 + header.len() + 12 * parts[0].len() + 32);
    data.extend_from_slice(&(header.len() as u64).to_le_bytes());
    data.extend_from_slice(header.as_bytes());
    for value in parts.iter().flat_map(|part| part.iter()) {
        data.extend_from_slice(&value.to_le_bytes());
    }
    let digest = Sha256::digest(&data);
    data.extend_from_slice(&digest);
    write_whole(&folder.join(format!("step-{step:08}.checkpoint")), &data)?;
    for old in checkpoints(folder)?.iter().rev().skip(keep) {
        std::fs::remove_file(folder.join(format!("step-{old:08}.checkpoint")))?;
    }
    Ok(())
}

/// The names of the checkpoints a folder holds (none when the folder is absent).
pub fn checkpoints_in(folder: &Path) -> Result<Vec<String>, Fault> {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(absent) if absent.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(why) => return Err(format!("{}: {why}", folder.display()).into()),
    };
    let mut names = Vec::new();
    for entry in entries {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name.starts_with("step-") && name.ends_with(".checkpoint") {
            names.push(name);
        }
    }
    Ok(names)
}
