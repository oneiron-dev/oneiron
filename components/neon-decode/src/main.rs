// SPDX-License-Identifier: Apache-2.0
use neon_decode::{backend::DecodeBackend, client::Client, identity, exact_memory_wire, index_wire::{self, IndexSettings},
                  prompt::{Config, Prompt}, reference::Reference, server::Server, Result};
use std::{env, fs, path::Path, process::ExitCode};

#[cfg(feature = "room-turn")]
mod checks;

const USAGE: &str = "neon-decode [--packed-bytes-at-most BYTES] [--execution] observe CONFIG | serve CONFIG SOCKET | qualify CONFIG SOCKET | self-check-room-turn | self-check-metal (--packed-bytes-at-most: observe and serve; --execution: observe only)";

#[derive(Debug, PartialEq, Eq)]
struct Cli {
    op: String,
    positional: Vec<String>,
    packed_bytes_at_most: Option<usize>,
    /// `observe --execution`: print `{"identity": pins, "execution": {...}}`
    /// instead of the pins alone.
    execution: bool,
}

/// The stdout of `observe`: the pins alone, exactly as before, unless
/// `--execution` asks for them beside the `execution` object.
fn observe_output(identity: serde_json::Value, execution: serde_json::Value, with_execution: bool) -> serde_json::Value {
    if with_execution {
        serde_json::json!({"identity": identity, "execution": execution})
    } else {
        identity
    }
}

/// `observe --execution` also gives `capabilities.index` and `capabilities.exact_memory`, the objects a
/// device-mode `hello` carries: the index operations, the descriptors one frame carries, the packed text
/// codecs this build reads (wire v3.4), and the exact memory's modes and the keys of their params.
fn with_capabilities(mut output: serde_json::Value, with_execution: bool) -> serde_json::Value {
    if with_execution {
        output["capabilities"] = serde_json::json!({
            "index": index_wire::capability(),
            "exact_memory": exact_memory_wire::capability(),
        });
    }
    output
}

/// The configuration file: the worker's `Config`, and the exact index's settings when the file has an
/// `index` object. A file without one is read exactly as before.
fn read_config(bytes: &[u8]) -> Result<(Config, Option<IndexSettings>)> {
    if let Ok(serde_json::Value::Object(mut object)) = serde_json::from_slice::<serde_json::Value>(bytes) {
        if let Some(index) = object.remove("index") {
            let settings = IndexSettings::from_config(&index)?;
            let config = serde_json::from_value(serde_json::Value::Object(object)).map_err(|e| e.to_string())?;
            return Ok((config, Some(settings)));
        }
    }
    Ok((serde_json::from_slice(bytes).map_err(|e| e.to_string())?, None))
}

fn parse_bytes(raw: &str) -> Result<usize> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("invalid --packed-bytes-at-most value: {raw:?} (expected non-negative integer bytes)"));
    }
    raw.parse::<usize>()
        .map_err(|_| format!("invalid --packed-bytes-at-most value: {raw:?} (out of range)"))
}

fn parse_cli(args: &[String]) -> Result<Cli> {
    let mut positional: Vec<String> = Vec::new();
    let mut packed_bytes_at_most: Option<usize> = None;
    let mut execution = false;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "--execution" {
            if execution {
                return Err("duplicate --execution option".into());
            }
            execution = true;
            i += 1;
        } else if let Some(raw) = arg.strip_prefix("--packed-bytes-at-most=") {
            if packed_bytes_at_most.is_some() {
                return Err("duplicate --packed-bytes-at-most option".into());
            }
            packed_bytes_at_most = Some(parse_bytes(raw)?);
            i += 1;
        } else if arg == "--packed-bytes-at-most" {
            if packed_bytes_at_most.is_some() {
                return Err("duplicate --packed-bytes-at-most option".into());
            }
            let raw = args
                .get(i + 1)
                .ok_or_else(|| "missing value for --packed-bytes-at-most".to_string())?;
            packed_bytes_at_most = Some(parse_bytes(raw)?);
            i += 2;
        } else if arg.starts_with("--") {
            return Err(format!("unknown option: {arg}\nusage: {USAGE}"));
        } else {
            positional.push(args[i].clone());
            i += 1;
        }
    }
    let op = positional.first().cloned().ok_or_else(|| USAGE.to_string())?;
    let rest = positional[1..].to_vec();
    match (op.as_str(), rest.len()) {
        #[cfg(feature = "room-turn")]
        ("self-check-room-turn", 0) => {
            if packed_bytes_at_most.is_some() {
                return Err("--packed-bytes-at-most is only valid for observe and serve".into());
            }
        }
        #[cfg(feature = "metal")]
        ("self-check-metal", 0) => {
            if packed_bytes_at_most.is_some() {
                return Err("--packed-bytes-at-most is only valid for observe and serve".into());
            }
        }
        ("qualify", 2) => {
            if packed_bytes_at_most.is_some() {
                return Err("--packed-bytes-at-most is only valid for observe and serve".into());
            }
        }
        ("observe", 1) | ("serve", 2) => (),
        _ => return Err(USAGE.into()),
    }
    if execution && op != "observe" {
        return Err("--execution is only valid for observe".into());
    }
    Ok(Cli { op, positional: rest, packed_bytes_at_most, execution })
}

fn run() -> Result<()> {
    let raw_args: Vec<_> = env::args().skip(1).collect();
    let cli = parse_cli(&raw_args)?;
    let op = cli.op.as_str();
    match op {
        #[cfg(feature = "room-turn")]
        "self-check-room-turn" => return checks::room_turn(),
        #[cfg(feature = "metal")]
        "self-check-metal" => return checks::metal(),
        _ => (),
    }
    let (mut config, index_settings) = read_config(&fs::read(&cli.positional[0]).map_err(|e| e.to_string())?)?;
    if let Some(limit) = cli.packed_bytes_at_most {
        config.packed_bytes_at_most = Some(limit as u64);
    }
    let packed_bytes_at_most = config.packed_bytes_at_most()?;
    #[cfg(not(feature = "qwen35"))]
    let _ = packed_bytes_at_most;
    if config.is_device_mode()? {
        if op != "serve" {
            return Err("mode: device supports serve only (use model.load observe_only for pins)".into());
        }
        return neon_decode::device::DeviceServer::with_index_settings(&config, index_settings.unwrap_or_default())?
            .serve(Path::new(&cli.positional[1]));
    }
    if index_settings.is_some() {
        return Err("the index settings belong to mode: device, which serves the exact index".into());
    }
    let encoding = config.encoding()?;
    if op == "qualify" {
        let client = Client::connect(Path::new(&cli.positional[1]))?;
        if client.hello["capabilities"]["input_encodings"] != serde_json::json!([encoding]) {
            return Err("unsupported_encoding".into());
        }
        println!("{}",client.qualify(&config.pins)?);
        return Ok(());
    }
    #[cfg(feature = "keepsake")]
    if encoding == neon_decode::frame::TEXT_JSON {
        use std::os::fd::FromRawFd;
        // SAFETY: the launcher transfers descriptor 0 to this process. No
        // stdin reader is created, nor is the fd used after transfer to File.
        let file = unsafe { fs::File::from_raw_fd(0) };
        let model = neon_decode::keepsake::Keepsake::load(file,(op == "serve").then_some(&config.pins))?;
        if op == "observe" {
            println!("{}", with_capabilities(observe_output(model.observed()?, model.execution(), cli.execution),
                                                 cli.execution));
            return Ok(());
        }
        return Server::<Reference>::text(&config,model)?.serve(Path::new(&cli.positional[1]));
    }
    #[cfg(feature = "qwen35")]
    if config.model_fd == Some(0) && encoding == neon_decode::frame::CHAT_JSON {
        use std::os::fd::FromRawFd;
        // SAFETY: the launcher transfers the descriptor to this worker.
        let file = unsafe { fs::File::from_raw_fd(0) };
        let (device, prompt) =
            neon_decode::qwen35::Qwen35::load_with_options(file, "auto", packed_bytes_at_most)?;
        // A single-model launch has no reply that carries `execution`: say on
        // stderr why `auto` did not take the Metal device it tried.
        if let Some(reason) = device.fallback_reason() {
            eprintln!("neon-decode: backend auto runs this model on the exact CPU path: {reason}");
        }
        if op == "observe" {
            println!("{}", with_capabilities(
                observe_output(identity::observed(&device, &prompt)?, device.execution(), cli.execution),
                cli.execution));
            return Ok(());
        }
        return Server::with_prompt(&config, device, prompt)?.serve(Path::new(&cli.positional[1]));
    }
    let device = Reference { drafting:config.drafting };
    if op == "observe" {
        let pins = identity::observed(&device,&Prompt::load(&config)?)?;
        println!("{}", with_capabilities(observe_output(pins, device.execution(), cli.execution), cli.execution));
        Ok(())
    } else {
        Server::new(&config,device)?.serve(Path::new(&cli.positional[1]))
    }
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => { eprintln!("neon-decode: {message}"); ExitCode::FAILURE }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neon_decode::prompt::DEFAULT_PACKED_BYTES_AT_MOST;

    #[test]
    fn options_leave_operation_and_positionals_intact_in_every_slot() {
        assert_eq!(DEFAULT_PACKED_BYTES_AT_MOST, 64 * 1024 * 1024);
        #[cfg(feature = "qwen35")]
        assert_eq!(DEFAULT_PACKED_BYTES_AT_MOST, neon_decode_qwen35_gguf::PACKED_BYTES_AT_MOST);
        for (op, positional) in [("serve", vec!["c", "s"]), ("observe", vec!["c"])] {
            let base: Vec<_> = std::iter::once(op).chain(positional.iter().copied()).collect();
            for (packed, limit) in [
                ("", None),
                ("--packed-bytes-at-most 0", Some(0)),
                ("--packed-bytes-at-most=0", Some(0)),
                ("--packed-bytes-at-most 67108864", Some(67_108_864)),
                ("--packed-bytes-at-most=536870912", Some(536_870_912)),
            ] {
                for i in 0..=base.len() {
                    let mut args = base.clone();
                    args.insert(i, packed);
                    for slot in std::iter::once(None).chain((0..=args.len()).map(Some)) {
                        let mut form = args.clone();
                        let execution = slot.is_some();
                        if let Some(slot) = slot {
                            form.insert(slot, "--execution");
                        }
                        let words = form.join(" ");
                        let parsed = parse_cli(&words.split_whitespace().map(str::to_owned).collect::<Vec<_>>());
                        if execution && op == "serve" {
                            assert!(parsed.unwrap_err().contains("only valid for observe"), "{words}");
                            continue;
                        }
                        let parsed = parsed.unwrap();
                        assert_eq!(parsed.op, op, "{words}");
                        assert_eq!(parsed.positional, positional, "{words}");
                        assert_eq!((parsed.packed_bytes_at_most, parsed.execution), (limit, execution), "{words}");
                    }
                }
            }
        }
    }
}
