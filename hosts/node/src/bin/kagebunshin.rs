//! `kagebunshin`: the native fork supervisor of a Being (no Python, no `sol`).
//!
//! - `kagebunshin serve`: seat-attach supervision of Wood and Shadow Clones (retires `nyx_seatattach_worker.py` and
//!   `seatattach_cli_adapter.py`).
//! - `kagebunshin room-seat`: the room seat (retires `nyx_seat_runner.py`).
//! - `kagebunshin probe`: every driver's harness, as this host sees it.
//! - `kagebunshin --print-systemd-units` / `--print-cutover`: the units and the checklist that replace the Python.
//!
//! Its Settings come from the environment the unit names (`retire::units`); a missing door, key, vault or state
//! folder is refused at start.

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod run {
    use host_node::kagebunshin::door::HostDoor;
    use host_node::kagebunshin::drivers::antigravity::{AccountPool, AntigravityDriver};
    use host_node::kagebunshin::drivers::claude_code::ClaudeCodeDriver;
    use host_node::kagebunshin::drivers::codex::CodexDriver;
    use host_node::kagebunshin::drivers::raw_api::{ApiFlavor, DoorShadowSpawner, Endpoint, RawApiDriver};
    use host_node::kagebunshin::drivers::{DriverFactory, DriverRegistry, HarnessDriver};
    use host_node::kagebunshin::room_seat::{DebounceConfig, RoomSeat, RoomSeatConfig, SeatView};
    use host_node::kagebunshin::supervisor::{Supervisor, SupervisorConfig, now_ms};
    use host_node::kagebunshin::{HarnessKind, retire};
    use serde_json::Value;
    use std::env;
    use std::path::PathBuf;
    use std::process::ExitCode;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    static STOP: AtomicBool = AtomicBool::new(false);

    extern "C" fn on_stop(_: libc::c_int) {
        STOP.store(true, Ordering::SeqCst);
    }

    fn var(k: &str) -> Option<String> {
        env::var(k).ok().filter(|v| !v.is_empty())
    }

    fn door() -> Result<Arc<HostDoor>, String> {
        let seats = var("ONEIRON_DOOR").ok_or("ONEIRON_DOOR is not set")?;
        let key = var("ONEIRON_AS").ok_or("ONEIRON_AS is not set")?;
        let place = var("ONEIRON_PLACE")
            .and_then(|p| serde_json::from_str(&p).ok())
            .unwrap_or(Value::Null);
        Ok(Arc::new(HostDoor::new(PathBuf::from(seats), PathBuf::from(key), place)))
    }

    /// The drivers this host carries, from the environment: every one native.
    fn factory(door: Arc<HostDoor>) -> Arc<DriverFactory> {
        let home = var("HOME").unwrap_or_else(|| "/home/lexi".into());
        let claude = var("KAGEBUNSHIN_CLAUDE_BIN").unwrap_or_else(|| format!("{home}/.local/bin/claude-pool"));
        let codex = var("KAGEBUNSHIN_CODEX_BIN").unwrap_or_else(|| "codex".into());
        let agy = var("KAGEBUNSHIN_AGY_BIN").unwrap_or_else(|| format!("{home}/.local/bin/agy"));
        let cpa = var("KAGEBUNSHIN_CPA_URL").unwrap_or_else(|| "http://127.0.0.1:8317/v1".into());
        let cpa_key = var("KAGEBUNSHIN_CPA_KEY");
        let state = PathBuf::from(var("KAGEBUNSHIN_STATE").unwrap_or_else(|| format!("{home}/.local/state/kagebunshin")));
        // The Antigravity accounts: `name=home` pairs, comma-separated.
        let accounts: Vec<(String, PathBuf)> = var("KAGEBUNSHIN_AGY_ACCOUNTS")
            .unwrap_or_else(|| format!("default={home}"))
            .split(',')
            .filter_map(|pair| pair.split_once('=').map(|(n, h)| (n.trim().to_owned(), PathBuf::from(h.trim()))))
            .collect();
        Arc::new(move |kind: HarnessKind| -> Option<Box<dyn HarnessDriver>> {
            match kind {
                HarnessKind::OneironNative | HarnessKind::RawApiCpa => {
                    let endpoint = Endpoint::parse(&cpa).ok()?;
                    let mut d = RawApiDriver::new(kind, endpoint, ApiFlavor::OpenAiChat);
                    d.api_key = cpa_key.clone();
                    d.stream = true;
                    d.spawner = Some(Arc::new(DoorShadowSpawner::new(Arc::clone(&door))));
                    Some(Box::new(d))
                }
                HarnessKind::ClaudeCode => Some(Box::new(ClaudeCodeDriver::new(&claude))),
                HarnessKind::Codex => Some(Box::new(CodexDriver::new(&codex))),
                HarnessKind::AntigravityCli | HarnessKind::AntigravityAcp => {
                    let pool = AccountPool::load_or(&state.join("agy-pool.json"), AccountPool::new(accounts.clone())).ok()?;
                    Some(Box::new(if kind == HarnessKind::AntigravityAcp {
                        AntigravityDriver::acp(&agy, pool)
                    } else {
                        AntigravityDriver::cli(&agy, pool)
                    }))
                }
            }
        })
    }

    fn stop_on_signals() {
        // SAFETY: the handler only stores into an atomic.
        unsafe {
            libc::signal(libc::SIGTERM, on_stop as *const () as libc::sighandler_t);
            libc::signal(libc::SIGINT, on_stop as *const () as libc::sighandler_t);
        }
    }

    fn serve() -> Result<(), String> {
        let cfg = SupervisorConfig::from_env(var)?;
        let door = door()?;
        let mut sup = Supervisor::open(cfg, Arc::clone(&door), factory(door)).map_err(|e| e.to_string())?;
        stop_on_signals();
        sup.serve(&STOP);
        Ok(())
    }

    fn room_seat() -> Result<(), String> {
        let cfg = SupervisorConfig::from_env(var)?;
        let door = door()?;
        let rooms: Vec<String> = var("KAGEBUNSHIN_ROOMS")
            .ok_or("KAGEBUNSHIN_ROOMS is not set")?
            .split(',')
            .map(|r| r.trim().to_owned())
            .filter(|r| !r.is_empty())
            .collect();
        let view = SeatView {
            me: var("KAGEBUNSHIN_ME").ok_or("KAGEBUNSHIN_ME is not set")?,
            owner: var("KAGEBUNSHIN_OWNER").ok_or("KAGEBUNSHIN_OWNER is not set")?,
            handles: var("KAGEBUNSHIN_HANDLES")
                .map(|h| h.split(',').map(|s| s.trim().to_owned()).collect())
                .unwrap_or_else(|| vec![cfg.resident.to_lowercase()]),
            direct: var("KAGEBUNSHIN_DIRECT").is_some_and(|v| v == "1" || v == "true"),
            horizon_ms: now_ms(),
            my_threads: vec![],
        };
        let seat_cfg = RoomSeatConfig {
            rooms,
            view,
            tuple: cfg.default_tuple.clone(),
            debounce: DebounceConfig::default(),
            stop_poll: Duration::from_secs(1),
            page_rows: 30,
            cancel_grace: Duration::from_millis(2500),
            state_path: cfg.state_dir.join("room-seat.json"),
            workdir: cfg.state_dir.join("room-work"),
            fork_env: cfg.fork_env.clone(),
        };
        host_node::kagebunshin::persist::private_dir(&seat_cfg.workdir).map_err(|e| e.to_string())?;
        let mut seat = RoomSeat::open(seat_cfg, Arc::clone(&door), factory(door)).map_err(|e| e.to_string())?;
        stop_on_signals();
        let mut failures = 0usize;
        while !STOP.load(Ordering::SeqCst) {
            let wait = match seat.pass(now_ms()) {
                Ok(true) => Duration::ZERO,
                Ok(false) => Duration::from_secs(1),
                Err(e) => {
                    eprintln!("kagebunshin room seat: {e}");
                    failures += 1;
                    Duration::from_secs([1, 2, 5, 10, 20, 30][failures.min(5)])
                }
            };
            std::thread::sleep(wait);
        }
        Ok(())
    }

    fn probe() -> Result<(), String> {
        let door = door()?;
        let make = factory(door);
        let mut registry = DriverRegistry::default();
        for kind in HarnessKind::ALL {
            if let Some(d) = make(kind) {
                registry.register(d);
            }
        }
        for report in registry.probe_all() {
            match report {
                Ok(r) => println!("{:<16} {:<5} {} ({})", r.harness.wire(), r.ready, r.instance, r.detail),
                Err(e) => println!("error: {e}"),
            }
        }
        Ok(())
    }

    pub fn main() -> ExitCode {
        let args: Vec<String> = env::args().skip(1).collect();
        if let Some(text) = retire::print_args(&args) {
            print!("{text}");
            return ExitCode::SUCCESS;
        }
        let done = match args.first().map(String::as_str) {
            Some("serve") => serve(),
            Some("room-seat") => room_seat(),
            Some("probe") => probe(),
            _ => {
                eprintln!("usage: kagebunshin serve | room-seat | probe | --print-systemd-units | --print-cutover");
                return ExitCode::from(2);
            }
        };
        match done {
            Ok(()) => ExitCode::SUCCESS,
            Err(why) => {
                eprintln!("kagebunshin: {why}");
                ExitCode::FAILURE
            }
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() -> std::process::ExitCode {
    run::main()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() {
    eprintln!("kagebunshin runs on Linux and macOS");
}
