//! The command line of a host program: the base host's (`host-node`, which links no pack) and that of a host crate
//! that links packs (`hosts/home`, the program `oneiron`). Its commands:
//!
//! - `<program> make <data> <keys> [--first-person <name>] [--recovery-kit <file>]... [--stock]`: makes the vault in the empty
//!   data folder (its Owner holds the key on this machine) and prints `made vault <id> on machine <id>, commit N`.
//!   The vault's recovery kit (the seed of the two keys of its first recovery root) is kept in no folder of the
//!   vault: each `--recovery-kit` names a new file the Owner wants it in (another disk, a stick), and with none named
//!   its text is printed once on the standard error. A vault that `run` or the turns command makes prints it too. With `--joining`, it
//!   makes an empty copy that joins a vault by a pairing (`pair answer`, which names its machine), and prints `made a
//!   copy to join a vault, commit N; ...`.
//! - `<program> run <data> <keys> [--seats <path>] [--peer <machine>=<door>]...`: opens the vault and serves its
//!   door, the socket `<keys>/door`, until `stop`; with `--seats`, also the seats' side of the door at that path,
//!   where a caller is proved by its own key alone. If the trusted host passes listening Unix
//!   sockets across exec, they must be those exact sides (in any order). It keeps copies and
//!   passes the same set to `host update --now` for a live swap. Each `--peer` names another machine of the vault and the socket
//!   its door is reached at on this machine (its own door, or the Owner's ssh forward of it): the path door to door.
//!   The network table is written from the request tables of the linked packs ([`network_of`]): each host they
//!   declare, resolved at port 443, over TLS. Each `--reach <name>=<address>` adds a server of the Owner's own under
//!   that name at that address (`host:port`), in the clear. `--deadline-secs <n>` and `--largest-answer <bytes>` are
//!   the two bounds of every request that leaves; with no `--largest-answer` an answer may be of any size. Each
//!   destination is printed as a line `reaches ...`.
//!   Each `--embedder <provider>=["<program>", "<argument>", ...]` gives the program that serves the provider of that
//!   name on this machine, when the role `retrieval_embedder` of the model routes leads to it: a server of
//!   `openai.embed` or `infinity.embed` that runs in the foreground and listens at the provider's address
//!   (`127.0.0.1:<port>`) alone, whose arguments may hold `{host}`, `{port}` and `{model}`
//!   ([`crate::outside::home_embedder`]). `ONEIRON_EMBEDDER` gives the same, one on each line.
//! - `<program> run --unit <data> <keys> [--seats <path>]`: serve an existing rooted vault
//!   only. Never make a vault, keys or a recovery kit on a service start.
//! - `<program> pair answer`: the offer `machine.show_link` gave on a machine of the vault, read from the standard
//!   input (that call's answer as printed, or the offer's JSON, or its hex), is answered by this joining host through
//!   its door; the answer is printed, to be redeemed there with `machine.redeem`.
//! - `<program> [--as <folder>] call <verb> [<arguments as JSON> | --args-stdin] [--place <json>] [--stdin <field>] [--args-raw <hex>] [--call <name>]`:
//!   one call through the door; the answer is printed as JSON. With `--args-stdin`, the whole arguments are read as
//!   JSON from the standard input, and no word of them is on the command line (which other processes may read, and
//!   which takes at most 128 KiB in one word): no JSON, `--stdin` or `--args-raw` beside it. They travel on one line,
//!   as the same JSON on the command line does. With `--as`, the call is proved by the key in that
//!   folder: it signs the Gate's challenge, and each act the Gate asks it to sign first, and the call is told again.
//!   With `--kit <file>` in its place, the call is proved by the vault's recovery kit that `make --recovery-kit` wrote
//!   there (its two keys, made from the seed in memory): the way back in, e.g. `people.enrol_key` of a fresh key.
//! - `<program> [--as <folder>] subscribe [--pace-secs <n>]`: holds one connection to the WebSocket door as the caller
//!   whose key is in that folder, sealed at a network address and plain on a Unix socket, until the standard input
//!   ends or the door is gone. Each line of the standard input opens or closes a live read there (`sub.open`,
//!   `sub.close`), and each answer is a JSON line on the standard output ([`subscribe`]). While nothing changes a line
//!   comes every `--pace-secs`, 10 when none is named. When the door is gone, silent or another machine's, a last line
//!   says which and the exit code is 3.
//! - `<program> --as <folder> prove <call>...`: for each call name, the key in that folder's proof over the challenge
//!   the door gives for that call now, as `call` and `acts_to_sign` take it in `as`; one JSON line each, in their
//!   order. A harness that speaks the door's lines itself (a readout of the frames waiting for a call) proves with it.
//! - `<program> [--as <folder>] import <harness> <folder>`: the Owner's whole history with a harness (`claude-code`,
//!   `codex`, `antigravity`, `cursor` or `copilot`), each session log under that folder sent through the door's
//!   `import.session`; prints `{"added":<new messages>,"sessions":[<ids>]}`, what the door confirmed
//!   ([`import_folder`]). Talk and the import pack are installed first when this host links them and they are not in
//!   force. A log to send again is named on the standard error, and one that was not confirmed makes the exit code 1.
//! - `<program> [--as <folder>] hook start|end ...`: a turn of an agent in its own harness starts with what the vault
//!   recalls for it and ends kept in its room ([`crate::hook`]); never blocks the harness.
//! - `<program> host init launchd render ...`: writes a per-user job plist without loading it.
//! - `<program> host init zsh [--to <engine-home>] [--no-shell-changes]`: puts
//!   `<engine-home>/bin` first on `PATH` in `$ZDOTDIR/.zshrc` (or `$HOME/.zshrc`)
//!   ([`crate::init_zsh_path`]), or prints the managed line with `--no-shell-changes`.
//! - `<program> host init fish [--to <engine-home>] [--no-shell-changes]`: writes
//!   `<engine-home>/bin` first on `PATH` in `fish/conf.d/oneiron.fish`
//!   ([`crate::init_fish_path`]), or prints the managed snippet with `--no-shell-changes`.
//! - `<program> host init --to <dest-dir> [--from <release-file>]`: installs one user copy.
//! - `oneiron host init [[--to <engine-home>] --path <vault-folder>] [--no-shell-changes]`: the whole setup in one
//!   foreground run ([`crate::host_install`]). It installs this program in the engine home, `$HOME/.oneiron`, puts it
//!   first on `PATH` in new shells, makes the vault `$HOME/.oneiron/default` (its `data` and `keys` folders) when there
//!   is none and tells its recovery kit once, as `make` does, to a terminal or a pipe alone, and leaves the vault's
//!   login job in `$HOME/Library/LaunchAgents`. What stands already is kept. The base host has no such form.
//! - `<program> host update --mode automatic|on-press | --pin | --unpin`: sets the update mode
//!   kept in `$HOME/.oneiron/update-mode.json` ([`crate::update`]); `--status [--json]` reads it
//!   and `--now` reports a waiting update when one is present.
//! - `<program> host update --offer <program file> --record <release record>`: offers that file as an update when it
//!   hashes to what the record names, and installs it or keeps it waiting as the update mode says. The record is
//!   JSON: `version`, `changes` (may be left out), and `executable_hash` (BLAKE3) or `sha256`. A file that does not
//!   match changes nothing. In mode `automatic`, on the listeners of an engine that serves, the offer goes on until no
//!   call is in hand and no run is in flight there, and then swaps the engine with no `--now`; `--status` says so.
//! - `<program> key new <folder> [--person <id>]`: makes a caller's own key in a sealed keystore in that folder and
//!   prints its public half; with `--person`, the arguments of `people.enrol_key` that bind it to that person in
//!   the vault behind the door (`args_raw`, for `call people.enrol_key --args-raw`).
//! - `<program> install <pack>`: the Owner's `pack.install` at the door, with the declaration of the linked pack of
//!   that name (the door's `linked`); the install comes into force at the host's next turn.
//! - `<program> [--as <folder>] install --stock`: the Owner's `pack.install` of every stock pack not in force, in
//!   order; a pack in force in another version is left and named with its `accept-upgrade` line, and a pack the Gate
//!   refuses is named with the Gate's word while the others go on.
//! - `<program> [--as <folder>] install --from <folder>`: loads and validates a local pack folder (`declaration.json`
//!   or canonical `PACK.md`), uploads its pinned sandboxed code and declared files via `artifacts.upload`, and installs
//!   its canonical declaration via `pack.install` idempotently.
//! - `<program> [--as <folder>] accept-upgrade <pack>`: `pack.accept_upgrade` at the door, with the declaration of the
//!   linked pack of that name: the ONE act that takes a linked pack's changed declaration, by any holder of
//!   `pack.power.accept_upgrade` (every Owner, or anyone an Owner gave it to; `--as` names the holder's key folder).
//!   `status` lists such packs as `packs_changed`, each with what the linked declaration asks beyond the one in force.
//! - `<program> seal <machine> <row's key as JSON>`: the row sealed at the door to the receiving key that machine of
//!   the vault states, under the crypto policy in force; the capsule is printed as JSON (`sealed`, in hex).
//! - `<program> open`: what `seal` printed on another machine, read from the standard input, opened at this machine's
//!   door with its own key; the row is printed, its body in its kind's open form.
//! - `<program> confine [--hide <folder>]... [--keep <path>]... -- <program> [<args>...]`: a seat's session run
//!   confined as a seat's program is (`run --hide <folder>` hides one more folder from them too): each hidden folder
//!   neither read nor written, no process or unit of the host signalled, each kept path (the seats' socket) reachable.
//! - `<program> status` and `<program> stop`: through the door.
//! - `<program> form-schema <form name>`: asks the door for the form's name and JSON Schema.
//! - `<program> id`: prints a new world's place as the JSON that `--place` takes.
//! - `<program> <data> <keys> <turns>`: opens the vault, runs that many turns of the loop, and closes.
//!
//! A client finds the door by `ONEIRON_DOOR`. A refusal is printed to the standard error with its word, and the exit
//! code is 1; a command line that does not read gives 2.

mod image;
mod import_folder;
#[path = "program/install_folder.rs"]
pub(crate) mod install_folder;
pub mod statement;
pub mod subscribe;
pub(crate) mod unit;

use crate::door::{self, DOOR_VAR, OwnKey};
use crate::forms::{Forms, WalkForms};
use crate::native_serving::{Acts, NativeServing, QuoteFn, Tap};
use crate::outside::home_embedder;
use crate::outside::{Address, DoorPath, Network, ProcessPort, Reached, Resolver};
use crate::{Host, OpenMode, Opening};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_gate::open::Start;
use core_gate::tick::TickBudget;
use core_machine::MachineId;
use core_pack_api::{CompiledBody, Declaration};
use serde_json::{Map, Value, json};
use std::io::Read;
use std::net::{SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// The packs a program links: their declarations, their bodies and their forms. Linked is not installed: each is
/// handed to the Gate at every open, and its verbs come into force with the Owner's `pack.install` of it.
#[derive(Default)]
pub struct Linked {
    pub compiled: Vec<Declaration>,
    pub bodies: Vec<Arc<dyn CompiledBody + Send + Sync>>,
    pub forms: Vec<WalkForms>,
}

impl Linked {
    /// One more pack, with its body and its forms (the pack's `forms`): the door reads its verbs' arguments as JSON
    /// text through them.
    pub fn pack(
        mut self,
        declaration: Declaration,
        body: impl CompiledBody + Send + Sync + 'static,
        forms: WalkForms,
    ) -> Linked {
        self.compiled.push(declaration);
        self.bodies.push(Arc::new(body));
        self.forms.push(forms);
        self
    }

    /// One more pack that has no body: its declaration alone.
    pub fn declaration(mut self, declaration: Declaration) -> Linked {
        self.compiled.push(declaration);
        self
    }
}

/// The longest one request that leaves may take, when `--deadline-secs` does not say: a model's answer may take
/// minutes.
pub const DEADLINE: Duration = Duration::from_secs(600);

/// The most bytes of one answer that are read, when `--largest-answer` does not say: no bound. One the Owner names
/// with that flag binds.
pub const LARGEST_ANSWER: usize = usize::MAX;

/// The network table of a program that links `compiled`: every host their request tables name (a marker, which
/// starts with `@`, is no host) is resolved at port 443 when a request leaves, and reached over TLS alone; each of
/// `reach` is a server of the Owner's own, under the name the vault's rows give it, at a fixed address and in the
/// clear (beyond this machine too when the address is not this machine's loopback). `reach` wins over a declared
/// host of the same name.
pub fn network_of(
    compiled: &[Declaration],
    reach: &[(String, SocketAddr)],
    deadline: Duration,
    largest_answer: usize,
) -> Network {
    let declared = compiled
        .iter()
        .flat_map(|d| &d.requests.shapes)
        .filter(|shape| !shape.host.starts_with('@') && shape.host != "linux-scope.host")
        .map(|shape| {
            (
                shape.host.clone(),
                Reached {
                    address: Address::ResolvedAtPort(443),
                    look_up: None,
                    over_tls: true,
                    leaves_in_the_clear_beyond_this_machine: false,
                },
            )
        });
    let own = reach.iter().map(|(name, address)| {
        (
            name.clone(),
            Reached {
                address: Address::Fixed(*address),
                look_up: None,
                over_tls: false,
                leaves_in_the_clear_beyond_this_machine: !address.ip().is_loopback(),
            },
        )
    });
    Network {
        leads_to: declared.chain(own).collect(),
        deadline,
        largest_answer,
        more_trusted_roots: Vec::new(),
        resolver: Resolver::OfThisMachine,
    }
}

/// What a host program does with a vault that `make` or `host init` has just made and rooted, while
/// it is still open: it is handed the vault and the folder of its keys, and answers the line to
/// print below the vault's own.
pub type AfterMaking = Box<dyn Fn(&mut Host, &Path) -> String + Send + Sync>;

static AFTER_MAKING: OnceLock<AfterMaking> = OnceLock::new();

/// Installs the host program's step after the making, before its command line runs.
pub fn install_after_making(step: AfterMaking) {
    let installed = AFTER_MAKING.set(step).is_ok();
    assert!(installed, "one step after the making per host");
}

/// Host hook that configures auxiliary local-model ports once [`crate::local_models::LocalModelsConfig`]
/// (including CLI flags and `--local-scope` GPU leases) has been resolved.
pub type LocalModelsPorts = fn(&mut core_gate::Ports, &crate::local_models::LocalModelsConfig);

static LOCAL_MODELS_PORTS: OnceLock<LocalModelsPorts> = OnceLock::new();

/// Installs the host program's local-models port configurator idempotently.
pub fn install_local_models_ports(configure: LocalModelsPorts) {
    let _ = LOCAL_MODELS_PORTS.set(configure);
}

/// Installs `local_models` on `opening` and invokes any registered [`LocalModelsPorts`] hook so
/// ports such as `train.evaluator` receive the resolved config and GPU lease provider.
pub fn apply_local_models_on_opening(
    opening: &mut Opening,
    local_models: &crate::local_models::LocalModelsConfig,
) -> bool {
    let ready = crate::local_models::install_on_opening(opening, local_models);
    if let Some(configure) = LOCAL_MODELS_PORTS.get() {
        configure(&mut opening.ports, local_models);
    }
    ready
}

/// A host program: its name, its linked packs, and its port configurator.
struct Program {
    name: &'static str,
    linked: fn() -> Linked,
    configure_ports: fn(&mut core_gate::Ports),
    /// What a native builder's model send asks of a limit; none: this program runs no native builder.
    quote: Option<QuoteFn>,
    /// How a unit of the local scope runs, when not as this machine's systemd runs it.
    units: Option<Units>,
}

/// Another way to run the units of a local scope than this machine's systemd, and the program whose `sandbox-run` a
/// seat's fenced run goes through when the serving program is not one of this module's.
pub struct Units {
    pub backend: Arc<dyn host_job_unit::Backend + Send + Sync>,
    pub sandbox: PathBuf,
}

/// Serves a vault as `<name> run <data> <keys> ...` does, with `units` in place of this machine's systemd: for a host
/// that brings its own.
pub fn serve_with_units(
    name: &'static str,
    linked: fn() -> Linked,
    configure_ports: fn(&mut core_gate::Ports),
    quote: QuoteFn,
    units: Units,
    [data, keys]: [&str; 2],
    rest: &[&str],
) -> ExitCode {
    let program = Program {
        name,
        linked,
        configure_ports,
        quote: Some(quote),
        units: Some(units),
    };
    program.run(data, keys, rest, OpenMode::ExistingOnly)
}

/// Runs the program named `name` that links the packs `linked` gives, on the command line it was started with.
pub fn main(name: &'static str, linked: fn() -> Linked) -> ExitCode {
    main_with_ports(name, linked, |_| {})
}

/// Runs the program like [`main`], letting the host configure [`core_gate::Ports`]
/// on each opening.
pub fn main_with_ports(
    name: &'static str,
    linked: fn() -> Linked,
    configure_ports: fn(&mut core_gate::Ports),
) -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    main_on(name, linked, configure_ports, &words)
}

/// Runs the same program on command words supplied by its embedding host.
pub fn main_on(
    name: &'static str,
    linked: fn() -> Linked,
    configure_ports: fn(&mut core_gate::Ports),
    words: &[&str],
) -> ExitCode {
    let program = Program {
        name,
        linked,
        configure_ports,
        quote: crate::native_serving::installed(),
        units: None,
    };
    match words {
        ["make", data, keys, rest @ ..] => program.make(data, keys, rest),
        ["run", "--unit", rest @ ..] => unit::serve(&program, rest),
        ["run", data, keys, rest @ ..] => program.run(data, keys, rest, OpenMode::MakeOnEmpty),
        ["pair", "answer"] => pair_answer(),
        ["join", folder, rest @ ..] => join(folder, rest),
        ["machine", "join", data, keys, rest @ ..] => program.machine_join(data, keys, rest),
        ["machine", "approve", rest @ ..] => machine_approve(None, rest),
        ["--as", folder, "machine", "approve", rest @ ..] => machine_approve(Some(folder), rest),
        ["call", verb, rest @ ..] => call(None, verb, rest),
        ["--as", folder, "call", verb, rest @ ..] => call(Some(folder), verb, rest),
        ["subscribe", rest @ ..] => subscribe::main(None, rest),
        ["--as", folder, "subscribe", rest @ ..] => subscribe::main(Some(folder), rest),
        ["import", harness, dir] => import_folder::main(None, harness, dir),
        ["--as", folder, "import", harness, dir] => import_folder::main(Some(folder), harness, dir),
        ["--as", folder, "job", "authorize", rest @ ..] => job_authorize(Some(folder), rest),
        ["job", "authorize", rest @ ..] => job_authorize(None, rest),
        ["--kit", file, "call", verb, rest @ ..] => call_by(Some(By::Kit(file)), verb, rest),
        ["--as", folder, "prove", names @ ..] if !names.is_empty() => prove(folder, names),
        ["hook", event, rest @ ..] => crate::hook::main(None, event, rest),
        ["--as", folder, "hook", event, rest @ ..] => crate::hook::main(Some(folder), event, rest),
        ["host", "init", "launchd", rest @ ..] => crate::launchd::main(rest),
        ["host", "init", "zsh", rest @ ..] => crate::init_zsh_path::main(program.name, rest),
        ["host", "init", "fish", rest @ ..] => crate::init_fish_path::main(program.name, rest),
        ["host", "init", rest @ ..] => {
            crate::host_install::main(program.name, rest, |data, keys| {
                program.make_new(data, keys)
            })
        }
        #[cfg(target_os = "linux")]
        ["host", "clock", rest @ ..] => crate::clock::main(rest),
        #[cfg(not(target_os = "linux"))]
        ["host", "clock", ..] => {
            eprintln!("clock.unavailable");
            ExitCode::from(1)
        }
        ["host", "backup", rest @ ..] => image::backup(&program, rest),
        ["host", "restore", rest @ ..] => image::restore(&program, rest),
        ["host", "update", rest @ ..] => crate::update::main(rest),
        ["key", "new", folder] => key_new(folder, None),
        ["key", "new", folder, "--person", person] => key_new(folder, Some(person)),
        ["install", "--stock"] => program.install_stock(None),
        ["--as", folder, "install", "--stock"] => program.install_stock(Some(folder)),
        ["install", "--from", folder] => program.install_from_folder(None, folder),
        ["--as", key_folder, "install", "--from", folder] => {
            program.install_from_folder(Some(key_folder), folder)
        }
        ["install", pack] => program.install(pack),
        ["accept-upgrade", pack] => program.accept_upgrade(None, pack),
        ["--as", folder, "accept-upgrade", pack] => program.accept_upgrade(Some(folder), pack),
        ["seal", machine, row] => match serde_json::from_str::<Value>(row) {
            Ok(row) => through_door("seal_row", json!({"machine": machine, "row": row})),
            Err(e) => bad(&format!("the row's key is no JSON: {e}")),
        },
        ["open"] => open_sealed(),
        ["project-frame", request] => match serde_json::from_str::<Value>(request) {
            Ok(Value::Object(map)) => through_door("project_frame", Value::Object(map)),
            Ok(_) => bad("project-frame expects a JSON object"),
            Err(e) => bad(&format!("project-frame is no JSON: {e}")),
        },
        ["status"] => through_door("status", json!({})),
        ["form-schema", form] => through_door("form_schema", json!({"form": form})),
        ["stop"] => through_door("stop", json!({})),
        ["id"] => {
            println!("{}", door::new_world_place());
            ExitCode::SUCCESS
        }
        ["confine", rest @ ..] => confine(rest),
        ["sandbox-run", rest @ ..] => crate::sandbox_run::main(rest),
        ["sandbox-guest", run] => crate::sandbox_run::guest(run, false),
        ["sandbox-guest", run, "--sh"] => crate::sandbox_run::guest(run, true),
        [data, keys, turns] if *data != "form-schema" && turns.parse::<u32>().is_ok() => {
            program.turns_of(data, keys, turns.parse().unwrap_or(0))
        }
        _ => program.usage(),
    }
}

/// Code mode's independently admitted fences. Missing Landlock disables Python,
/// not in-process JavaScript. A missing fence never falls back to another one.
pub fn fenced_runner() -> Option<Box<dyn core_gate::types::LocalRunner>> {
    fenced_runner_with_forms(Arc::new(Forms::default()))
}

/// Code mode with the host's text forms for JavaScript and Wasm imports and answers.
pub fn fenced_runner_with_forms(
    forms: Arc<Forms>,
) -> Option<Box<dyn core_gate::types::LocalRunner>> {
    fenced_runner_admitting(forms, crate::outside::Speakers::default()).0
}

/// The runner of [`fenced_runner_with_forms`], and whether python3 was admitted behind
/// host.fence.linux_landlock_run beside QuickJS (the host's startup line says which).
fn fenced_runner_admitting(
    forms: Arc<Forms>,
    speakers: crate::outside::Speakers,
) -> (Option<Box<dyn core_gate::types::LocalRunner>>, bool) {
    use crate::runner::{BoundedRunner, InProgramFence, Runner, RunnerBudget};
    use core_pack_api::runner::{FENCE_IN_PROGRAM, FENCE_JS_IN_PROGRAM, FENCE_WASM_IN_PROGRAM};

    let wasm = crate::fenced_wasm::WasmComponentFence::fence(forms.clone());
    let mut fences: Vec<(Name, Arc<dyn InProgramFence>)> = vec![(
        FENCE_JS_IN_PROGRAM,
        crate::fenced_js::QuickJs::fence(
            forms.clone(),
            Arc::new(move |verb, bytes| forms.model_output(verb, bytes)),
        ),
    )];
    match wasm {
        Ok(fence) => fences.push((FENCE_WASM_IN_PROGRAM, fence)),
        Err(_) => eprintln!("Wasm fence unavailable; Wasm starts will be refused"),
    }
    let runs = std::env::temp_dir().join("oneiron-code-runs");
    let python = crate::fenced_code::FencedPython::admitted(runs, crate::sandbox_run::readable())
        .map(|p| p.with_speakers(speakers));
    let admitted = python.is_some();
    if let Some(python) = python {
        fences.push((FENCE_IN_PROGRAM, Arc::new(python)));
    }
    let budget = RunnerBudget {
        // The Setting's default, where no Gate hands the runner the value in force.
        fuel: core_machine::CODE_GUEST_BUDGET_DEFAULT as u64,
        // No time of its own for a step, for both fences: only a live program deadline bounds it.
        step: crate::fenced_code::GUEST_STEP,
        setting: crate::fenced_code::GUEST_BUDGET,
    };
    let runner = Runner::new(fences).ok().map(|runner| {
        Box::new(BoundedRunner { runner, budget }) as Box<dyn core_gate::types::LocalRunner>
    });
    (runner, admitted)
}

/// Verb `(name, input_form, output_form)` pairs for the core and every compiled pack declaration,
/// used to enrich Code Mode TypeScript declarations from the host's walked [`Forms`].
pub fn verb_forms_for(compiled: &[Declaration]) -> Vec<(Name, Name, Name)> {
    // A core declaration that does not hold refuses the open itself.
    let core = core_gate::tables::core_decl();
    let verbs = core.iter().chain(compiled).flat_map(|d| &d.verbs);
    verbs
        .map(|v| (v.name.clone(), v.input.clone(), v.output.clone()))
        .collect()
}

/// Installs code mode's runner and its type checker in `ports`, both over the host's `forms`: the
/// checker knows each verb of `verb_forms` ([`verb_forms_for`]) by the types of its forms. Answers
/// whether python3 was admitted, as [`fenced_runner_admitting`] does.
fn configure_code_fence(
    ports: &mut core_gate::Ports,
    forms: Arc<Forms>,
    verb_forms: Vec<(Name, Name, Name)>,
    speakers: crate::outside::Speakers,
) -> bool {
    let python;
    (ports.runner, python) = fenced_runner_admitting(forms.clone(), speakers.clone());
    ports.local.insert(
        Name::new("codemode.checker"),
        Arc::new(
            crate::typecheck::CodeModeChecker::native()
                .with_speakers(speakers)
                .with_forms(forms, verb_forms),
        ),
    );
    python
}

/// The host's startup line of code mode's runner: the fences it holds, or none.
fn runner_line(runner: bool, python: bool) -> &'static str {
    match (runner, python) {
        (false, _) => "none (every start is refused)",
        (true, true) => "python3 behind host.fence.linux_landlock_run; QuickJS in process",
        (true, false) => {
            "QuickJS in process (python3 unavailable without host.fence.linux_landlock_run)"
        }
    }
}

impl Program {
    fn usage(&self) -> ExitCode {
        let p = self.name;
        eprintln!("usage: {p} host clock PROFILE");
        eprintln!(
            "usage: {p} make <data> <keys> [--first-person <name>] [--recovery-kit <file>]... [--stock | --joining] | run <data> <keys> [--seats <path>] [--hide <folder>]... [--peer <machine>=<door>]... [--reach <name>=<host:port>]... [--embedder <provider>=<program as json>]... [--deadline-secs <n>] [--largest-answer <bytes>] [--code-fence none] | pair answer < offer | [--as <folder> | --kit <file>] call <verb> [<json> | --args-stdin] [--place <json>] [--stdin <field>] [--args-raw <hex>] [--call <name>] | --as <folder> prove <call>... | [--as <folder>] hook start [--query <words>] [--place <json>] [--room <id>] [--session <id>] | [--as <folder>] hook end [--place <json>] [--room <id>] [--session <id>] < turn | key new <folder> [--person <id>] | install <pack> | [--as <folder>] install --stock | [--as <folder>] install --from <folder> | [--as <folder>] accept-upgrade <pack> | seal <machine> <row json> | open < sealed | confine [--hide <folder>]... [--keep <path>]... -- <program> [<args>...] | status | form-schema <form name> | stop | id | <data folder> <keys folder> <turns>"
        );
        eprintln!("usage: {p} run --unit <data> <keys> [--seats <path>]");
        eprintln!(
            "usage: {p} [--as <folder>] import claude-code|codex|antigravity|cursor|copilot <folder>"
        );
        eprintln!(
            "usage: {p} host init launchd render --label <label> --executable <path> \
             --data <path> --keys <path> --seats <path> [--unit] [--no-run-at-load] [--to <file>]"
        );
        eprintln!("usage: {p} host init zsh [--to <engine-home>] [--no-shell-changes]");
        eprintln!("usage: {p} host init fish [--to <engine-home>] [--no-shell-changes]");
        eprintln!("usage: {p} host init --to <dest-dir> [--from <release-file>]");
        if p == crate::host_install::LINKED {
            eprintln!(
                "usage: {p} host init [[--to <engine-home>] --path <vault-folder>] [--no-shell-changes]"
            );
        }
        eprintln!("usage: {p} host backup <data> <keys> <image-file> [--force]");
        eprintln!("usage: {p} host restore <data> <keys> <image-file> [--over-live]");
        eprintln!("usage: {p} host update --mode automatic|on-press | --pin | --unpin");
        eprintln!("usage: {p} host update --status [--json] | --now");
        eprintln!("usage: {p} host update --offer <program file> --record <release record>");
        eprintln!(
            "usage: {p} join <keys> [<line> | --line <line> | --line-stdin] [--address <addr>]"
        );
        eprintln!(
            "usage: {p} machine join <data> <keys> [<line> | --line <line> | --line-stdin] [--address <addr>] [--seats <path>] [--code-fence none]"
        );
        eprintln!("usage: {p} [--as <folder>] machine approve [<link>]");
        eprintln!("usage: {p} project-frame <json>");
        eprintln!("usage: {p} [--as <folder>] subscribe [--pace-secs <n>] < frames");
        ExitCode::from(2)
    }

    /// The base host on this machine, with the packs this program links and the network their request tables name.
    fn opening(&self, data: &str, keys: &str) -> Opening {
        let Linked {
            compiled,
            bodies,
            forms,
        } = (self.linked)();
        let network = network_of(&compiled, &[], DEADLINE, LARGEST_ANSWER);
        let mut opening = Opening {
            compiled,
            bodies,
            forms,
            network,
            ..Opening::on_this_machine(data.into(), keys.into())
        };
        // A program may run for minutes and may ask this machine's own door: its port sends beside the host's loop.
        // A seat's program reaches neither of the vault's folders (`ProcessPort`, row seat-sandbox), and is carried
        // no key folder but its own (the host keeps `speakers` current: row carriage-carries-own-key-only).
        let port =
            ProcessPort::of_vault(data, keys, &[], &[]).with_speakers(opening.speakers.clone());
        let (port, name) = (Arc::new(port), Name::new("program.process"));
        opening.ports.local.insert(name.clone(), port.clone());
        opening.ports.outside.insert(name, port);
        opening.beside.push(Name::new("program.process"));
        (self.configure_ports)(&mut opening.ports);
        opening
    }

    fn make(&self, data: &str, keys: &str, rest: &[&str]) -> ExitCode {
        let (mut first_person, mut start, mut kits, mut stock) =
            (String::new(), Start::OwnersKey, Vec::new(), false);
        let mut words = rest.iter();
        while let Some(word) = words.next() {
            match (*word, words.clone().next()) {
                ("--first-person", Some(name)) => {
                    first_person = (*name).to_string();
                    words.next();
                }
                ("--recovery-kit", Some(at)) => {
                    kits.push(*at);
                    words.next();
                }
                ("--joining", _) => start = Start::Joining,
                ("--stock", _) => stock = true,
                _ => return self.usage(),
            }
        }
        let joining = matches!(start, Start::Joining);
        if joining && stock {
            return self.usage();
        }
        let full = std::fs::read_dir(data)
            .map(|mut entries| entries.next().is_some())
            .unwrap_or(false);
        if full {
            eprintln!(
                "host.not_empty: the folder {data} already holds a vault; `{} run {data} {keys}` opens it",
                self.name
            );
            return ExitCode::from(1);
        }
        let opening = Opening {
            first_person,
            start,
            recovery_kit: kits.iter().map(PathBuf::from).collect(),
            ..self.opening(data, keys)
        };
        let stock_decls = if stock {
            match stock_declarations(&opening.compiled) {
                Ok(decls) => decls,
                Err(code) => return code,
            }
        } else {
            Vec::new()
        };
        let mut host = match open(opening) {
            Ok(host) => host,
            Err(code) => return code,
        };
        if joining {
            // The machine's own key, and so its id, is made when it answers a pairing: `pair answer` names it.
            println!(
                "made a copy to join a vault, commit {}; its machine is named by `pair answer`",
                host.gate().seq()
            );
            host.close();
            return ExitCode::SUCCESS;
        }
        if !stock_decls.is_empty()
            && let Err(code) = install_stock_on_made(&mut host, &stock_decls)
        {
            hand_kit(&mut host, &kits);
            host.close();
            return code;
        }
        println!("{}", made_line(&host));
        hand_kit(&mut host, &kits);
        if let Some(step) = AFTER_MAKING.get() {
            println!("{}", step(&mut host, Path::new(keys)));
        }
        host.close();
        ExitCode::SUCCESS
    }

    /// `make` for `host init`, which has seen that both folders are empty: installs the program's
    /// stock packs by the first Owner's own signed `pack.install`, hands the kit to the standard
    /// error, runs any step after the making, and answers what `make` prints.
    fn make_new(&self, data: &str, keys: &str) -> Result<String, ExitCode> {
        let opening = self.opening(data, keys);
        let stock_decls = stock_declarations(&opening.compiled)?;
        let mut host = open(opening)?;
        if !stock_decls.is_empty()
            && let Err(code) = install_stock_on_made(&mut host, &stock_decls)
        {
            hand_kit(&mut host, &[]);
            host.close();
            return Err(code);
        }
        let mut made = made_line(&host);
        hand_kit(&mut host, &[]);
        if let Some(step) = AFTER_MAKING.get() {
            made = format!("{made}\n{}", step(&mut host, Path::new(keys)));
        }
        host.close();
        Ok(made)
    }

    fn run(&self, data: &str, keys: &str, rest: &[&str], mode: OpenMode) -> ExitCode {
        let listeners = match door::inherited::listeners() {
            Ok(listeners) => listeners,
            Err(e) => return bad(&format!("host.door: {e}")),
        };
        let path = DoorPath::new();
        let mut mesh = crate::outside::iroh::MeshWiring::new();
        let mut peers = Vec::new();
        let mut seats = None;
        let mut local_scope_file: Option<&str> = None;
        let mut local_models = crate::local_models::config_from_env();
        let mut embedders = match home_embedder::programs_from_env() {
            Ok(programs) => programs,
            Err(why) => return bad(&why),
        };
        let mut hidden = Vec::new();
        let (mut reach, mut deadline, mut largest_answer) = (Vec::new(), DEADLINE, LARGEST_ANSWER);
        let mut code_fence = true;
        let mut iter = rest.iter().copied();
        while let Some(flag) = iter.next() {
            let Some(val) = iter.next() else {
                return self.usage();
            };
            match (flag, val) {
                ("--seats", at) => seats = Some(at),
                ("--local-scope", file) => {
                    if local_scope_file.is_some() || file.starts_with("--") {
                        return self.usage();
                    }
                    local_scope_file = Some(file);
                }

                ("--code-fence", "none") => code_fence = false,
                ("--hide", folder) => hidden.push(folder.to_string()),
                ("--reach", named) => {
                    let Some((name, at)) = named.split_once('=') else {
                        return bad(&format!("--reach takes <name>=<host:port>: {named}"));
                    };
                    let Some(address) =
                        at.to_socket_addrs().ok().and_then(|mut found| found.next())
                    else {
                        return bad(&format!("--reach names no address (host:port): {at}"));
                    };
                    reach.push((name.to_string(), address));
                }
                ("--embedder", named) => match home_embedder::read_program(named) {
                    Ok((provider, program)) => {
                        embedders.insert(provider, program);
                    }
                    Err(why) => return bad(&why),
                },
                ("--deadline-secs", secs) => match secs.parse() {
                    Ok(secs) => deadline = Duration::from_secs(secs),
                    Err(_) => {
                        return bad(&format!(
                            "--deadline-secs takes a number of seconds: {secs}"
                        ));
                    }
                },
                ("--largest-answer", bytes) => match bytes.parse() {
                    Ok(bytes) => largest_answer = bytes,
                    Err(_) => {
                        return bad(&format!(
                            "--largest-answer takes a number of bytes: {bytes}"
                        ));
                    }
                },
                ("--peer", peer) => {
                    let Some((machine, at)) = peer.split_once('=') else {
                        return bad(&format!("--peer takes <machine>=<door>: {peer}"));
                    };
                    let Some(machine) = machine_of(machine) else {
                        return bad(&format!("--peer names no machine id: {machine}"));
                    };
                    if let Err(why) = path.peer_addr(machine, at) {
                        return bad(&format!("--peer has invalid door address ({why}): {peer}"));
                    }
                    peers.push(machine);
                }
                (flag, val) => {
                    if let Some(read) = mesh.read_flag(flag, val) {
                        if let Err(why) = read {
                            return bad(&why);
                        }
                        continue;
                    }
                    match crate::local_models::apply_cli_flag(&mut local_models, flag, val) {
                        Some(Ok(())) => {}
                        Some(Err(why)) => return bad(&why),
                        None => return self.usage(),
                    }
                }
            }
        }
        peers.extend(mesh.peer_machines());
        let mut opening = self.opening(data, keys);
        opening.embedders = embedders;
        let mut native = None;
        if let Some(file) = local_scope_file {
            let text = match std::fs::read_to_string(file) {
                Ok(text) => text,
                Err(e) => {
                    eprintln!("host.local_scope_invalid: cannot read {file}: {e}");
                    return ExitCode::from(1);
                }
            };
            let scope: crate::outside::local_scope::LocalScope = match serde_json::from_str(&text) {
                Ok(scope) => scope,
                Err(e) => {
                    eprintln!("host.local_scope_invalid: invalid local-scope JSON in {file}: {e}");
                    return ExitCode::from(1);
                }
            };
            native = self
                .quote
                .map(|quote| NativeServing::new(scope.clone(), quote));
            let state = scope.state.clone();
            let approved = Arc::new(crate::native_job::ApprovedOrders { state });
            let port = pack_gpu_jobs::ports::APPROVED;
            opening.ports.local.insert(port, approved);
            let units = self.units.as_ref().map_or_else(
                || Arc::new(host_job_unit::Linux::new()) as _,
                |units| units.backend.clone(),
            );
            match crate::outside::local_scope::install_measured_with_leases(
                &mut opening,
                scope,
                units,
                crate::outside::local_scope::measure::Node::proc(),
            ) {
                Ok(leases) => local_models.gpu_leases = Some(leases),
                Err(e) => {
                    eprintln!("host.local_scope_invalid: {e}");
                    return ExitCode::from(1);
                }
            }
        }
        apply_local_models_on_opening(&mut opening, &local_models);
        if let Some(native) = &native {
            // The Gate keeps no output of an off-the-record ask: the serving host keeps the routing pack's own
            // answer until its taker says that it holds it.
            let routing = pack_model_routing::declaration().name;
            for body in opening
                .bodies
                .iter_mut()
                .filter(|body| body.pin().name == routing)
            {
                *body = Arc::new(Tap {
                    body: body.clone(),
                    serving: native.clone(),
                });
            }
        }
        opening.native = native.clone();
        switch_step_profile(&mut opening.ports);
        let kept: Vec<&str> = seats.into_iter().collect();
        let sandbox = self.units.as_ref().map(|units| units.sandbox.clone());
        let port = ProcessPort::of_vault(data, keys, &hidden, &kept)
            .with_speakers(opening.speakers.clone());
        let port = Arc::new(port.with_native(native.clone()).with_program(sandbox));
        if let Some(native) = native {
            // A native builder's own program: what each act of it does next, and an edit's run.
            let acts = Name::new("program.builder");
            let ports = &mut opening.ports;
            ports.outside.insert(acts.clone(), Arc::new(Acts(native)));
            ports.local.insert(acts, port.clone());
        }
        let name = Name::new("program.process");
        opening.ports.local.insert(name.clone(), port.clone());
        opening.ports.outside.insert(name, port);
        let network = network_of(&opening.compiled, &reach, deadline, largest_answer);
        for (name, reached) in &network.leads_to {
            match reached.address {
                Address::Fixed(address) => {
                    println!("reaches {name} at {address}, in the clear")
                }
                Address::ResolvedAtPort(port) => {
                    println!("reaches {name}, resolved at port {port}, over TLS")
                }
            }
        }
        let code_speakers = opening.speakers.clone();
        let verb_forms = verb_forms_for(&opening.compiled);
        let configure = move |ports: &mut core_gate::Ports, forms| {
            let mut python = false;
            if code_fence {
                python = configure_code_fence(ports, forms, verb_forms, code_speakers);
            }
            println!(
                "code runner: {}",
                runner_line(ports.runner.is_some(), python)
            );
        };
        opening.ports.peer_fetch = Some(Arc::new(path.clone()));
        let opening = Opening {
            path: mesh.path_beside(&path, Path::new(keys)),
            network,
            ..opening
        };
        let mut host = match Host::open_with_forms(opening, mode, configure) {
            Ok(host) => host,
            Err(refusal) => return open_error(refusal),
        };
        eprintln!("host.crypto: {}", host.mldsa87_provider_status().summary());
        if mode == OpenMode::MakeOnEmpty {
            hand_kit(&mut host, &[]);
        }
        host.hear_at_door(path.given());
        host.use_door_path(path.clone());
        mesh.attach(&mut host, path.given());
        #[cfg(feature = "iroh")]
        if (!mesh.options.direct_paths
            || mesh.options.config.relay != host_iroh_transport::RelayChoice::Disabled)
            && let Some(fault) = mesh.path().and_then(|path| path.fault())
        {
            return bad(&format!("configured relay transport failed: {fault}"));
        }
        for machine in peers {
            host.meet(machine);
        }
        let at = door::door_in(&PathBuf::from(keys));
        println!(
            "serving at {} (export {DOOR_VAR}={})",
            at.display(),
            at.display()
        );
        if let Some(seats) = seats {
            println!("the seats' side at {seats}");
        }
        let seats = seats.map(std::path::Path::new);
        let served = if listeners.is_empty() {
            host.serve_with_seats(&at, seats)
        } else {
            let cwd = match std::env::current_dir() {
                Ok(cwd) => cwd,
                Err(e) => return bad(&format!("host.door: {e}")),
            };
            host.started_as = Some(door::inherited::Run {
                pid: std::process::id(),
                cwd,
                unit: mode == OpenMode::ExistingOnly,
                data: data.into(),
                keys: keys.into(),
                seats: seats.map(PathBuf::from),
                options: rest.iter().map(|s| s.to_string()).collect(),
            });
            host.serve_listeners(&at, seats, listeners)
        };
        if let Err(e) = served {
            eprintln!("host.door: {e}");
            return ExitCode::from(1);
        }
        closed(host)
    }

    /// The Owner's `pack.install` of the linked pack `pack`, through the door: its arguments are the declaration's
    /// canonical bytes, as the door's `linked` gives them.
    fn install(&self, pack: &str) -> ExitCode {
        let declaration = match linked_declaration(pack, true) {
            Ok(declaration) => declaration,
            Err(code) => return code,
        };
        use core_pack_api::declaration::{InstallConsent, InstallPreview, InstallScreen};
        use std::io::IsTerminal;
        let Some(bytes) = core_base::hex::decode_vec_any_case(&declaration) else {
            return bad("the linked declaration is not hex");
        };
        let Ok(decl) = Declaration::decode(&bytes) else {
            return bad("the linked declaration is not canonical");
        };
        // A scripted install of an ordinary linked pack is still an explicit selection.
        // A script can never silently opt into an override, even on EOF.
        if !std::io::stdin().is_terminal() && decl.overrides().next().is_none() {
            return through_door(
                "call",
                json!({"verb": core_pack::verbs::INSTALL.as_str(), "args_raw": declaration}),
            );
        }
        let preview = InstallPreview {
            declaration: bytes,
            package: None,
            rollback: None,
            receipt_requested: true,
        };
        let args = core_pack_api::rows::form::encode(&preview).expect("plain install preview");
        let params = json!({
            "verb": core_pack_api::AGENTS_BROUGHT.as_str(),
            "args_raw": core_base::hex::encode(&args)
        });
        let Some(at) = door::found_door() else {
            return no_door();
        };
        let answer = match door::ask(&at, "call", &params) {
            Ok(answer) => answer,
            Err(e) => return bad(&format!("host.door: {e}")),
        };
        let Some(output) = answer
            .pointer("/result/output_raw")
            .and_then(Value::as_str)
            .and_then(core_base::hex::decode_vec)
        else {
            return printed(&answer);
        };
        let Ok((screen, [])) = postcard::take_from_bytes::<InstallScreen>(&output) else {
            return bad("the install preview is unreadable");
        };
        if !screen
            .impact
            .as_ref()
            .is_some_and(|impact| impact.pin == decl.pin())
        {
            return bad("the linked pack changed; review it again");
        }
        eprintln!(
            "{}",
            serde_json::to_string_pretty(&screen).expect("plain install screen")
        );
        eprintln!("Approve [y], decline [n], or share this card for companion discussion [d]?");
        let mut choice = String::new();
        if let Err(e) = std::io::stdin().read_line(&mut choice) {
            return bad(&e.to_string());
        }
        match choice.trim() {
            "y" | "approve" => {
                let yes = InstallConsent {
                    preview,
                    approved: screen.approval(),
                };
                let bytes = core_pack_api::rows::form::encode(&yes).expect("plain consent");
                through_door(
                    "call",
                    json!({"verb":core_pack::verbs::INSTALL.as_str(), "args_raw":core_base::hex::encode(&bytes)}),
                )
            }
            "d" | "discuss" => {
                println!("{}", json!({"answer":"discuss", "card":screen}));
                ExitCode::SUCCESS
            }
            _ => {
                println!("{}", json!({"answer":"declined"}));
                ExitCode::from(1)
            }
        }
    }

    /// The Owner's `pack.install` of every stock pack not in force, through the door, in stock
    /// order. A pack in force in another version is left and named with its `accept-upgrade` line;
    /// a pack the Gate refuses is named with the Gate's word and the others go on. One line a
    /// pack; the same word again installs nothing.
    fn install_stock(&self, as_folder: Option<&str>) -> ExitCode {
        let key = match open_caller_key(as_folder) {
            Ok(key) => key,
            Err(code) => return code,
        };
        let Some(at) = door::found_door() else {
            return no_door();
        };
        let status = match ask_door_ok(&at, "status") {
            Ok(status) => status,
            Err(code) => return code,
        };
        let Some(stock_list) = stock_list_from(&status) else {
            eprintln!("host.no_stock: this host has no stock pack list");
            return ExitCode::from(1);
        };
        let linked = match ask_door_ok(&at, "linked") {
            Ok(linked) => linked,
            Err(code) => return code,
        };
        let declared = linked_declarations(&linked);
        let changed = changed_versions(&status);
        let not_in_force = missing_stock_set(&status);
        let mut refused_any = false;
        for pack in &stock_list {
            let pack = pack.as_str();
            if let Some((in_force, linked_ver)) = changed.get(pack) {
                println!(
                    "{pack}: in force in another version ({in_force}); `accept-upgrade {pack}` takes the one this host links ({linked_ver})"
                );
                continue;
            }
            if not_in_force
                .as_ref()
                .is_some_and(|missing| !missing.contains(pack))
            {
                continue;
            }
            match install_one_stock_pack(&at, key.as_ref(), pack, declared.get(pack).copied()) {
                Ok(true) => {}
                Ok(false) => refused_any = true,
                Err(code) => return code,
            }
        }
        ExitCode::from(u8::from(refused_any))
    }

    /// Loads and validates a local pack folder (`declaration.json` or canonical `PACK.md`), uploads
    /// its pinned sandboxed code and declared files via `artifacts.upload`, and installs its
    /// canonical declaration via `pack.install` idempotently.
    fn install_from_folder(&self, as_folder: Option<&str>, folder: &str) -> ExitCode {
        install_folder::install_from_folder(as_folder, Path::new(folder))
    }

    /// `pack.accept_upgrade` of the linked pack `pack`, through the door: the ONE act that takes the declaration this
    /// program links in place of the one in force in the vault, by a holder of `pack.power.accept_upgrade` (every Owner,
    /// or anyone an Owner gave it to). Its arguments are the linked declaration's
    /// canonical bytes, as the door's `linked` gives them. With `--as`, the call is proved by the key in that folder.
    fn accept_upgrade(&self, as_folder: Option<&str>, pack: &str) -> ExitCode {
        let declaration = match linked_declaration(pack, false) {
            Ok(declaration) => declaration,
            Err(code) => return code,
        };
        call(
            as_folder,
            core_pack::verbs::ACCEPT_UPGRADE.as_str(),
            &["--args-raw", &declaration],
        )
    }

    fn turns_of(&self, data: &str, keys: &str, turns: u32) -> ExitCode {
        let mut host = match open(self.opening(data, keys)) {
            Ok(host) => host,
            Err(code) => return code,
        };
        let mut left = turns;
        if turns > 0 {
            host.run(TickBudget::default(), Duration::from_millis(50), |_| {
                left -= 1;
                left > 0
            });
        }
        println!("closed at commit {} after {turns} turns", host.gate().seq());
        hand_kit(&mut host, &[]);
        host.close();
        ExitCode::SUCCESS
    }
}

fn open_caller_key(as_folder: Option<&str>) -> Result<Option<OwnKey>, ExitCode> {
    let folder = as_folder.map(str::to_string).or_else(|| {
        std::env::var(crate::hook::AS_VAR)
            .ok()
            .filter(|f| !f.trim().is_empty())
    });
    folder
        .map(|f| OwnKey::open(Path::new(&f)))
        .transpose()
        .map_err(|e| {
            eprintln!("{e}");
            ExitCode::from(1)
        })
}

fn ask_door_ok(at: &Path, method: &str) -> Result<Value, ExitCode> {
    let answer = door::ask(at, method, &json!({})).map_err(|e| {
        eprintln!("host.door: {e}");
        ExitCode::from(1)
    })?;
    if let Some(err) = answer.get("error") {
        let message = err["message"].as_str().unwrap_or(method);
        eprintln!("host.door: {message}");
        return Err(ExitCode::from(1));
    }
    Ok(answer)
}

fn stock_list_from(status: &Value) -> Option<Vec<String>> {
    if !door::stock_packs().is_empty() {
        return Some(
            door::stock_packs()
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        );
    }
    status
        .pointer("/result/stock_packs_not_in_force")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
}

fn linked_declaration(pack: &str, list_names: bool) -> Result<String, ExitCode> {
    let at = door::found_door().ok_or_else(no_door)?;
    let linked = door::ask(&at, "linked", &json!({})).map_err(|e| {
        eprintln!("host.door: {e}");
        ExitCode::from(1)
    })?;
    let packs = linked
        .pointer("/result/packs")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    if let Some(declaration) = packs
        .iter()
        .find(|p| p["name"] == pack)
        .and_then(|p| p["declaration_raw"].as_str())
    {
        return Ok(declaration.to_owned());
    }
    if list_names {
        let names: Vec<&str> = packs.iter().filter_map(|p| p["name"].as_str()).collect();
        let names = if names.is_empty() {
            "none".to_string()
        } else {
            names.join(", ")
        };
        eprintln!("host.not_linked: this host links no pack {pack} (it links: {names})");
    } else {
        eprintln!("host.not_linked: this host links no pack {pack}");
    }
    Err(ExitCode::from(1))
}

fn linked_declarations(linked: &Value) -> std::collections::BTreeMap<&str, &str> {
    linked
        .pointer("/result/packs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|p| Some((p["name"].as_str()?, p["declaration_raw"].as_str()?)))
        .collect()
}

fn changed_versions(status: &Value) -> std::collections::BTreeMap<&str, (&str, &str)> {
    status
        .pointer("/result/packs_changed")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            Some((
                entry["pack"].as_str()?,
                (
                    entry["in_force"].as_str().unwrap_or("?"),
                    entry["linked"].as_str().unwrap_or("?"),
                ),
            ))
        })
        .collect()
}

fn missing_stock_set(status: &Value) -> Option<std::collections::BTreeSet<&str>> {
    status
        .pointer("/result/stock_packs_not_in_force")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).collect())
}

/// Sends `pack.install` for one stock pack through the door and prints its one-line outcome.
/// Returns `Ok(true)` when installed or left in another version, `Ok(false)` when refused or held,
/// and `Err` when the door connection failed.
fn install_one_stock_pack(
    at: &Path,
    key: Option<&OwnKey>,
    pack: &str,
    declaration: Option<&str>,
) -> Result<bool, ExitCode> {
    let Some(declaration) = declaration else {
        println!("{pack}: refused (host.not_linked)");
        return Ok(false);
    };
    let params = json!({
        "verb": core_pack::verbs::INSTALL.as_str(),
        "args_raw": declaration,
    })
    .to_string();
    let answer = match key {
        Some(key) => door::call_as(at, key, &params).map(|(answer, _)| answer),
        None => door::ask_raw(at, "call", &params),
    }
    .map_err(|e| {
        eprintln!("host.door: {e}");
        ExitCode::from(1)
    })?;
    match answer.pointer("/result/answer").and_then(Value::as_str) {
        Some("done") => {
            println!("{pack}: installed");
            Ok(true)
        }
        Some("held") => {
            println!("{pack}: held");
            Ok(false)
        }
        _ => {
            let word = answer
                .pointer("/error/data/word")
                .and_then(Value::as_str)
                .or_else(|| answer.pointer("/error/message").and_then(Value::as_str))
                .unwrap_or("unknown");
            if word == core_pack::words::ALREADY_INSTALLED.as_str() {
                println!(
                    "{pack}: in force in another version; `accept-upgrade {pack}` takes the one this host links"
                );
                Ok(true)
            } else {
                println!("{pack}: refused ({word})");
                Ok(false)
            }
        }
    }
}

/// Resolves the program's ordered stock pack declarations from the linked set.
fn stock_declarations(compiled: &[Declaration]) -> Result<Vec<Declaration>, ExitCode> {
    let mut decls = Vec::with_capacity(door::stock_packs().len());
    for &pack in door::stock_packs() {
        let Some(decl) = compiled.iter().find(|d| d.name.as_str() == pack) else {
            eprintln!("host.not_linked: this host links no stock pack {pack}");
            return Err(ExitCode::from(1));
        };
        decls.push(decl.clone());
    }
    Ok(decls)
}

/// Installs each declaration in `decls` into a freshly made, rooted vault by the first Owner's own
/// signed `pack.install` (the same act `install <pack>` makes at the door).
fn install_stock_on_made(host: &mut Host, decls: &[Declaration]) -> Result<(), ExitCode> {
    if !host.gate().standing().rooted {
        eprintln!("host.stock: a vault that is not rooted installs no stock pack");
        return Err(ExitCode::from(1));
    }
    let place = core_vault::log::log_place();
    for decl in decls {
        let call =
            core_gate::types::CallId::of(&[b"host.stock.install/", decl.name.as_str().as_bytes()]);
        let input = core_pack_api::ActInput {
            args: decl.encode(),
            ..core_pack_api::ActInput::default()
        }
        .encode();
        match host.call_with_this_machines_key(call, core_pack::verbs::INSTALL, input, place) {
            Some(core_gate::types::CallAnswer::Done { .. }) => {}
            Some(core_gate::types::CallAnswer::Held { .. }) => {
                eprintln!(
                    "host.stock: installing {} was held for an approval",
                    decl.name
                );
                return Err(ExitCode::from(1));
            }
            Some(core_gate::types::CallAnswer::Refused { refusal, .. }) => {
                eprintln!(
                    "host.stock: installing {} was refused: {refusal}",
                    decl.name
                );
                return Err(ExitCode::from(1));
            }
            None => {
                eprintln!(
                    "host.stock: this machine keeps no Owner key to install {}",
                    decl.name
                );
                return Err(ExitCode::from(1));
            }
        }
    }
    Ok(())
}

/// The line of the vault that this open of `host` made.
fn made_line(host: &Host) -> String {
    let vault = host
        .gate()
        .open_report()
        .ok()
        .and_then(|report| report.vault)
        .map_or_else(|| "-".to_string(), |v| v.0.to_hex());
    format!(
        "made vault {vault} on machine {}, commit {}",
        host.gate().machine().to_hex(),
        host.gate().seq()
    )
}

/// Hands the Owner the recovery kit of a vault this command just made. The files he named hold it already
/// (`written`); with none named its text is printed here, once, on the standard error (the standard output keeps
/// the command's own line): this program keeps it in no file.
fn hand_kit(host: &mut Host, written: &[&str]) {
    let Some(kit) = host.take_recovery_kit() else {
        return;
    };
    for at in written {
        eprintln!("recovery kit written to {at}");
    }
    if written.is_empty() {
        eprintln!(
            "recovery kit of this vault, printed once and kept in no file by this program (the way back in when this machine's keys are lost; `make <data> <keys> --recovery-kit <file>` writes it to a file instead):"
        );
        eprint!("{}", kit.as_str());
    }
}

/// THE STEP PROFILE ([`door::STEP_PROFILE_VAR`]) on from the first instant of a start: the Gate is handed an observer
/// over the host's steady clock (`core_gate::Ports::observe_steps_and_heap`) that is on, and the time from the
/// process's start to here is told as the phase `process`. Without the variable the host makes one that is off.
fn switch_step_profile(ports: &mut core_gate::Ports) {
    if std::env::var_os(door::STEP_PROFILE_VAR).is_some() {
        ports
            .steady
            .get_or_insert_with(|| Arc::new(crate::outside::SteadyStd::started_now()));
        ports.observe_steps_and_heap(Some(crate::heap_live));
        if let Some(steps) = &ports.steps {
            steps.phase_before("process", crate::heap::since_process_start().unwrap_or(0));
            steps.phase("host_open");
        }
    }
}

/// The close of a host that served its door, which can say it failed: the commits of the plain reads that wait are
/// written first ([`Host::close_durably`]); a write that fails is said, and the program ends with 1.
fn closed(host: Host) -> ExitCode {
    let commit = host.gate().seq();
    match host.close_durably() {
        Ok(()) => {
            println!("closed at commit {commit}");
            ExitCode::SUCCESS
        }
        Err(refusal) => {
            eprintln!("host.close: {refusal}");
            ExitCode::from(1)
        }
    }
}

fn open(opening: Opening) -> Result<Host, ExitCode> {
    Host::open(opening).map_err(open_error)
}

fn open_error(refusal: core_base::register::Refusal) -> ExitCode {
    eprintln!("{refusal}");
    ExitCode::from(1)
}

/// A machine as its id is printed (66 hex characters).
fn machine_of(text: &str) -> Option<MachineId> {
    core_base::hex::decode_vec_any_case(text)
        .and_then(|bytes| Id::from_stored(&bytes))
        .map(MachineId)
}

/// `confine [--hide <folder>]... [--keep <path>]... -- <program> [<args>...]`: a seat's session (its harness and all
/// it starts) run confined as a seat's program is ([`crate::outside::Confine`]): each hidden folder (the vault's data
/// and keys) neither read nor written, no process or unit of the host signalled; each kept path inside a hidden
/// folder (the seats' side of the door) reachable. This process becomes `bwrap`.
fn confine(rest: &[&str]) -> ExitCode {
    use std::os::unix::process::CommandExt;
    let (mut hidden, mut kept) = (Vec::new(), Vec::new());
    let mut words = rest.iter();
    let program = loop {
        match (words.next(), words.clone().next()) {
            (Some(&"--hide"), Some(folder)) => hidden.push(*folder),
            (Some(&"--keep"), Some(path)) => kept.push(*path),
            (Some(&"--"), Some(program)) => break *program,
            _ => {
                return bad(
                    "usage: confine [--hide <folder>]... [--keep <path>]... -- <program> [<args>...]",
                );
            }
        }
        words.next();
    };
    words.next();
    let args: Vec<&str> = words.copied().collect();
    let e = crate::outside::Confine::new(&hidden, &kept)
        .command(program, &args, None)
        .exec();
    eprintln!(
        "host.not_confined: {} was not started confined by {}: {e}",
        program,
        crate::outside::confine::BWRAP
    );
    ExitCode::from(1)
}

fn key_new(folder: &str, person: Option<&str>) -> ExitCode {
    // Everything that can fail on an argument or at the door is found first: the folder's key is made only once the
    // command can finish, so a corrected command run again finds the folder still new.
    let enrol = match person {
        None => None,
        Some(person) => {
            let Ok(person) = serde_json::from_value::<core_people::PersonId>(json!(person)) else {
                return bad(&format!("the person is no id: {person}"));
            };
            let Some(at) = door::found_door() else {
                eprintln!("host.no_door: the vault's id is read at the door; set {DOOR_VAR} to it");
                return ExitCode::from(2);
            };
            let vault = match door::ask(&at, "status", &json!({})) {
                Ok(answer) => answer
                    .pointer("/result/vault")
                    .cloned()
                    .unwrap_or(Value::Null),
                Err(e) => {
                    eprintln!("host.door: {e}");
                    return ExitCode::from(4);
                }
            };
            let vault = match serde_json::from_value::<Option<core_vault::VaultId>>(vault) {
                Ok(vault) => vault,
                Err(e) => return bad(&format!("the door's vault does not read: {e}")),
            };
            Some((vault, person))
        }
    };
    let key = match OwnKey::make(std::path::Path::new(folder)) {
        Ok(key) => key,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    let mut made = json!({"key": key.public(), "folder": folder});
    if let Some((vault, person)) = enrol {
        let args = key.enrol_args(vault, person);
        made["enrol_key"] = serde_json::to_value(&args).unwrap_or(Value::Null);
        made["args_raw"] = json!(core_base::hex::encode(
            &postcard::to_allocvec(&args).expect("plain data")
        ));
    }
    println!("{made}");
    ExitCode::SUCCESS
}

fn join(folder: &str, rest: &[&str]) -> ExitCode {
    let mut line: Option<zeroize::Zeroizing<String>> = None;
    let mut line_stdin = false;
    let mut address: Option<&str> = None;
    let mut i = 0;
    while i < rest.len() {
        match (rest[i], rest.get(i + 1)) {
            ("--line-stdin", _) if !line_stdin => {
                line_stdin = true;
                i += 1;
                continue;
            }
            ("--line", Some(value)) if line.is_none() => {
                line = Some(zeroize::Zeroizing::new((*value).to_owned()));
                i += 2;
                continue;
            }
            ("--address", Some(addr)) if address.is_none() => {
                address = Some(*addr);
                i += 2;
                continue;
            }
            (text, _) if line.is_none() && !text.starts_with("--") => {
                line = Some(zeroize::Zeroizing::new((*text).to_owned()));
                i += 1;
                continue;
            }
            _ => {
                return bad(
                    "join takes <keys> [<line> | --line <line> | --line-stdin] [--address <addr>]",
                );
            }
        }
    }
    if line_stdin && line.is_some() {
        return bad("--line-stdin cannot be combined with a line argument");
    }
    let line = match line {
        Some(text) => text,
        None => {
            let mut text = zeroize::Zeroizing::new(String::new());
            if let Err(e) = std::io::stdin().read_to_string(&mut text) {
                return bad(&format!("the standard input does not read: {e}"));
            }
            text
        }
    };
    match door::join_by_invite_line(&line, std::path::Path::new(folder), address) {
        Ok(joined) => {
            println!(
                "{}",
                json!({
                    "person": joined.person,
                    "key": joined.key,
                    "invitation": joined.invitation,
                    "vault": joined.vault,
                    "machine": joined.machine,
                    "folder": folder,
                    "created_key": joined.created_key,
                })
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::from(1)
        }
    }
}

/// Summary of a machine that joined a vault through the outside door.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinedMachine {
    pub machine: MachineId,
    pub vault: core_vault::VaultId,
    pub admitted_on: MachineId,
    pub peer_door: Option<String>,
    pub already_paired: bool,
}

/// Outcome of [`join_machine_with_opening`].
pub enum MachineJoinOutcome {
    /// The joining box was admitted (or confirmed already paired on this link) and holds its
    /// opened [`Host`] and pre-bound Owner Unix door listener, ready for
    /// [`Host::serve_with_prebound_door`].
    Joined {
        host: Box<Host>,
        owner_door: PathBuf,
        listener: std::os::unix::net::UnixListener,
        joined: JoinedMachine,
    },
    /// The showing machine keeps no Owner key in its keystore and recorded the pairing answer to
    /// wait for one press of the Owner (`oneiron [--as <keys>] machine approve`). The box's
    /// `<data>` and `<keys>` are kept on disk so running the same command again after approval
    /// lands as this same machine.
    Waiting {
        word: String,
        why: String,
        link: core_machine::pairing::PairingLinkId,
        machine: MachineId,
        vault: core_vault::VaultId,
        admitted_on: MachineId,
    },
}

fn inspect_join_dir(path: &Path) -> Result<(bool, bool), door::MachineJoinError> {
    match path.try_exists() {
        Ok(false) => Ok((false, false)),
        Ok(true) => {
            if !path.is_dir() {
                return Err(door::MachineJoinError::refused(
                    "host.folder",
                    format!("{} is not a directory", path.display()),
                ));
            }
            let mut entries = std::fs::read_dir(path).map_err(|e| {
                door::MachineJoinError::refused(
                    "host.folder",
                    format!("cannot read {}: {e}", path.display()),
                )
            })?;
            Ok((true, entries.next().is_some()))
        }
        Err(e) => Err(door::MachineJoinError::refused(
            "host.folder",
            format!("cannot inspect {}: {e}", path.display()),
        )),
    }
}

fn cleanup_fresh_dir(path: &Path, existed_before: bool) {
    if !existed_before {
        let _ = std::fs::remove_dir_all(path);
        return;
    }
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let _ = std::fs::remove_dir_all(p);
            } else {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

#[cfg(feature = "iroh")]
mod direct_join;

const MAX_JOIN_LINE: usize = 64 * 1024;

enum JoinWire {
    Door(
        door::ws_client::Wire<door::MachineStream>,
        core_machine::pairing::PairingAnswer,
    ),
    #[cfg(feature = "iroh")]
    Direct(host_iroh_transport::join::Client),
}

/// Core one-line machine-join workflow shared by `oneiron machine join` and in-process tests:
///
/// 1. Parses `line_text` and resolves the outside door target without touching disk.
/// 2. Inspects `data` and `keys` without creating or modifying files; generates an in-memory key
///    for fresh folders or opens the existing `OwnKey` on retries/resumes (never overwrites).
/// 3. Connects and upgrades on the showing machine's outside WebSocket door BEFORE persisting
///    anything on fresh folders (so refused links write zero files).
/// 4. Persists the key (if fresh), opens `Host` with `open_host` (`Start::Joining`), answers the
///    pairing link with that exact key if not already answered, pre-binds `<keys>/door`, and
///    submits `machine.redeem`.
/// 5. On explicit refusal on a fresh folder, removes what was created; on transport error (lost
///    answer) or `Waiting`, keeps `data` and `keys` intact so the next attempt uses the same key.
pub fn join_machine_with_opening(
    data: &Path,
    keys: &Path,
    line_text: &str,
    address_override: Option<&str>,
    device: core_machine::DeviceClass,
    open_host: impl FnOnce(PathBuf, PathBuf, DoorPath) -> Result<Host, core_base::register::Refusal>,
) -> Result<MachineJoinOutcome, door::MachineJoinError> {
    // Legacy embedders supply a DoorPath only. Never downgrade an Iroh line.
    join_with_mesh(
        data,
        keys,
        line_text,
        address_override,
        device,
        None,
        |data, keys, path, _| open_host(data, keys, path),
    )
}

fn join_with_mesh(
    data: &Path,
    keys: &Path,
    line_text: &str,
    address_override: Option<&str>,
    device: core_machine::DeviceClass,
    mut mesh: Option<&mut crate::outside::iroh::MeshWiring>,
    open_host: impl FnOnce(
        PathBuf,
        PathBuf,
        DoorPath,
        Option<&mut crate::outside::iroh::MeshWiring>,
    ) -> Result<Host, core_base::register::Refusal>,
) -> Result<MachineJoinOutcome, door::MachineJoinError> {
    if line_text.len() > MAX_JOIN_LINE {
        return Err(door::MachineJoinError::refused(
            door::MACHINE_LINE_UNREADABLE,
            "machine line too long",
        ));
    }
    let parsed = door::MachineLine::parse(line_text)?;
    let target = if parsed
        .address()
        .is_some_and(|s| s.starts_with("oneiron-peer1:"))
    {
        if address_override.is_some() || mesh.is_none() || !cfg!(feature = "iroh") {
            return Err(door::MachineJoinError::refused(
                "path.join_target",
                "an iroh machine line needs the iroh program and cannot take --address",
            ));
        }
        None
    } else {
        Some(door::resolve_machine_door_target(
            &parsed,
            address_override,
        )?)
    };

    let (data_existed, data_nonempty) = inspect_join_dir(data)?;
    let (keys_existed, keys_nonempty) = inspect_join_dir(keys)?;
    let has_own_key = keys.join(door::OWN_KEY_FILE).try_exists().unwrap_or(false);

    let (mut own_key, fresh_join) = if !keys_nonempty && !data_nonempty {
        (OwnKey::in_memory(), true)
    } else if has_own_key {
        (
            OwnKey::open(keys).map_err(door::MachineJoinError::key)?,
            false,
        )
    } else if keys_nonempty {
        return Err(door::MachineJoinError::refused(
            "host.key_folder",
            format!(
                "{} is not empty and holds no machine join key; refusing to overwrite",
                keys.display()
            ),
        ));
    } else {
        return Err(door::MachineJoinError::refused(
            "host.data_folder",
            format!(
                "{} is not empty while {} is empty; refusing to overwrite",
                data.display(),
                keys.display()
            ),
        ));
    };

    // Prove the invite BEFORE touching disk on fresh folders.
    let wire = match target {
        Some(target) => {
            let (wire, answer) = door::connect_machine_join(&target, &own_key, &parsed, device)?;
            JoinWire::Door(wire, answer)
        }
        #[cfg(feature = "iroh")]
        None => JoinWire::Direct(direct_join::admit(
            mesh.as_deref_mut().expect("checked above"),
            &parsed,
            &own_key,
            device,
        )?),
        #[cfg(not(feature = "iroh"))]
        None => unreachable!("iroh lines refused above"),
    };

    let rollback = || {
        if fresh_join {
            cleanup_fresh_dir(data, data_existed);
            cleanup_fresh_dir(keys, keys_existed);
        }
    };

    if fresh_join && let Err(e) = own_key.persist_to_fresh(keys) {
        rollback();
        return Err(door::MachineJoinError::key(e));
    }

    let path = DoorPath::new();
    let mut host = match open_host(
        data.to_path_buf(),
        keys.to_path_buf(),
        path,
        mesh.as_deref_mut(),
    ) {
        Ok(host) => host,
        Err(refusal) => {
            rollback();
            return Err(door::MachineJoinError::refused(
                refusal.word.as_str(),
                refusal.why,
            ));
        }
    };

    if let Some(existing_vault) = host.gate().standing().vault
        && existing_vault != parsed.vault()
    {
        drop(host);
        rollback();
        return Err(door::MachineJoinError::refused(
            door::MACHINE_WRONG_DOOR,
            "this folder already belongs to another vault",
        ));
    }

    if !host.gate().standing().joined {
        match host.gate().answered_pairing_link() {
            None => {
                if let Err(refusal) =
                    host.answer_pairing_with_key(parsed.offer(), own_key.handle(), device)
                {
                    drop(host);
                    rollback();
                    return Err(door::MachineJoinError::refused(
                        refusal.word.as_str(),
                        refusal.why,
                    ));
                }
            }
            Some(prev) if prev == parsed.link() => {
                host.meet(parsed.shown_on());
            }
            Some(_) => {
                drop(host);
                return Err(door::MachineJoinError::refused(
                    core_machine::words::LINK_USED.as_str(),
                    "this folder already answered a different pairing link",
                ));
            }
        }
    } else {
        if MachineId(host.gate().machine()) != MachineId::of_key(&own_key.public()) {
            drop(host);
            return Err(door::MachineJoinError::refused(
                core_machine::words::KNOWN_KEY.as_str(),
                "this folder holds a different machine",
            ));
        }
        host.meet(parsed.shown_on());
    }

    let abs_keys = std::fs::canonicalize(keys).unwrap_or_else(|_| {
        if keys.is_absolute() {
            keys.to_path_buf()
        } else {
            std::env::current_dir()
                .map(|cwd| cwd.join(keys))
                .unwrap_or_else(|_| keys.to_path_buf())
        }
    });
    let owner_door = door::door_in(&abs_keys);
    let listener = match door::bind_door(&owner_door) {
        Ok(l) => l,
        Err(e) => {
            drop(host);
            rollback();
            return Err(door::MachineJoinError::transport(format!(
                "failed to bind local door {}: {e}",
                owner_door.display()
            )));
        }
    };
    let peer_door_str = owner_door.to_str().map(str::to_owned);

    let result = match wire {
        JoinWire::Door(wire, answer) => {
            door::submit_machine_redeem(wire, &own_key, &answer, peer_door_str.as_deref())
        }
        #[cfg(feature = "iroh")]
        JoinWire::Direct(client) => {
            host.follow_rosters();
            if mesh
                .as_ref()
                .and_then(|m| m.path())
                .is_some_and(|p| p.started() && p.routes_to(parsed.shown_on()))
            {
                direct_join::confirm(client, &parsed, &own_key)
            } else {
                Err(door::MachineJoinError::refused(
                    "path.join_route",
                    "iroh replica route did not start",
                ))
            }
        }
    };
    match result {
        Ok(door::MachineJoinRedeemResult::Done {
            machine,
            vault,
            admitted_on,
            peer_door,
            already_paired,
        }) => {
            if let Some(a_door) = &peer_door {
                host.register_peer_door(admitted_on, PathBuf::from(a_door));
            } else {
                host.meet(admitted_on);
            }
            Ok(MachineJoinOutcome::Joined {
                host: Box::new(host),
                owner_door,
                listener,
                joined: JoinedMachine {
                    machine,
                    vault,
                    admitted_on,
                    peer_door,
                    already_paired,
                },
            })
        }
        Ok(door::MachineJoinRedeemResult::Waiting {
            word,
            why,
            link,
            machine,
            vault,
            admitted_on,
        }) => {
            drop(listener);
            let _ = std::fs::remove_file(&owner_door);
            drop(host);
            Ok(MachineJoinOutcome::Waiting {
                word,
                why,
                link,
                machine,
                vault,
                admitted_on,
            })
        }
        Err(err) => {
            drop(listener);
            let _ = std::fs::remove_file(&owner_door);
            drop(host);
            // Keep <data> and <keys> on transport errors (lost answer) so repeating the same
            // folder uses the same key and hits A's AlreadyPaired mapping.
            if !err.is_transport() {
                rollback();
            }
            Err(err)
        }
    }
}

impl Program {
    fn machine_join(&self, data: &str, keys: &str, rest: &[&str]) -> ExitCode {
        let mut mesh = crate::outside::iroh::MeshWiring::new();
        let mut line: Option<String> = None;
        let mut line_stdin = false;
        let mut address: Option<&str> = None;
        let mut seats: Option<&str> = None;
        let mut code_fence = true;
        let mut i = 0;
        while i < rest.len() {
            match (rest[i], rest.get(i + 1)) {
                ("--line-stdin", _) if !line_stdin => {
                    line_stdin = true;
                    i += 1;
                    continue;
                }
                ("--line", Some(value)) if line.is_none() => {
                    line = Some((*value).to_owned());
                    i += 2;
                    continue;
                }
                ("--address", Some(addr)) if address.is_none() => {
                    address = Some(*addr);
                    i += 2;
                    continue;
                }
                ("--seats", Some(at)) if seats.is_none() => {
                    seats = Some(*at);
                    i += 2;
                    continue;
                }
                ("--code-fence", Some(&"none")) => {
                    code_fence = false;
                    i += 2;
                    continue;
                }
                (flag, Some(value)) if flag.starts_with("--iroh") => {
                    match mesh.read_flag(flag, value) {
                        Some(Ok(())) => {}
                        Some(Err(why)) => return bad(&why),
                        None => return bad(&format!("machine join does not take {flag}")),
                    }
                    i += 2;
                    continue;
                }
                (text, _) if line.is_none() && !text.starts_with("--") => {
                    line = Some((*text).to_owned());
                    i += 1;
                    continue;
                }
                _ => {
                    return bad(
                        "machine join takes <data> <keys> [<line> | --line <line> | --line-stdin] [--address <addr>] [--seats <path>] [--code-fence none]",
                    );
                }
            }
        }
        if line_stdin && line.is_some() {
            return bad("--line-stdin cannot be combined with a line argument");
        }
        let line = match line {
            Some(text) => text,
            None => {
                let mut text = String::new();
                if let Err(e) = std::io::stdin()
                    .take(MAX_JOIN_LINE as u64 + 1)
                    .read_to_string(&mut text)
                {
                    return bad(&format!("the standard input does not read: {e}"));
                }
                text
            }
        };
        let embedders = match home_embedder::programs_from_env() {
            Ok(programs) => programs,
            Err(why) => return bad(&why),
        };
        let local_models = crate::local_models::config_from_env();
        let outcome = join_with_mesh(
            Path::new(data),
            Path::new(keys),
            &line,
            address,
            core_machine::DeviceClass::Computer,
            Some(&mut mesh),
            |data_dir, keys_dir, path, wiring| {
                let mesh = wiring.expect("the program supplies its mesh wiring");
                let mut opening =
                    self.opening(&data_dir.to_string_lossy(), &keys_dir.to_string_lossy());
                opening.start = Start::Joining;
                opening.embedders = embedders;
                opening.ports.peer_fetch = Some(Arc::new(path.clone()));
                opening.path = mesh.path_beside(&path, &keys_dir);
                let _local_models_ready =
                    apply_local_models_on_opening(&mut opening, &local_models);
                let code_speakers = opening.speakers.clone();
                let verb_forms = verb_forms_for(&opening.compiled);
                let configure = move |ports: &mut core_gate::Ports, forms| {
                    if code_fence {
                        configure_code_fence(ports, forms, verb_forms, code_speakers);
                    }
                };
                let mut host = Host::open_with_forms(opening, OpenMode::MakeOnEmpty, configure)?;
                host.hear_at_door(path.given());
                mesh.attach(&mut host, path.given());
                for machine in mesh.peer_machines() {
                    host.meet(machine);
                }
                host.use_door_path(path);
                Ok(host)
            },
        );
        match outcome {
            Ok(MachineJoinOutcome::Joined {
                mut host,
                owner_door,
                listener,
                joined,
            }) => {
                println!(
                    "{}",
                    json!({
                        "answer": "done",
                        "machine": joined.machine,
                        "vault": joined.vault,
                        "admitted_on": joined.admitted_on,
                        "peer_door": joined.peer_door,
                        "already_paired": joined.already_paired,
                        "door": owner_door,
                    })
                );
                println!(
                    "serving at {} (export {DOOR_VAR}={})",
                    owner_door.display(),
                    owner_door.display()
                );
                if let Some(seats) = seats {
                    println!("the seats' side at {seats}");
                }
                let _ = std::io::Write::flush(&mut std::io::stdout());
                if let Err(e) =
                    host.serve_with_prebound_door(&owner_door, listener, seats.map(Path::new))
                {
                    eprintln!("host.door: {e}");
                    return ExitCode::from(1);
                }
                ExitCode::SUCCESS
            }
            Ok(MachineJoinOutcome::Waiting {
                word,
                why,
                link,
                machine,
                vault,
                admitted_on,
            }) => {
                println!(
                    "{}",
                    json!({
                        "answer": "waiting",
                        "word": word,
                        "why": why,
                        "link": link,
                        "machine": machine,
                        "vault": vault,
                        "admitted_on": admitted_on,
                    })
                );
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("{err}");
                ExitCode::from(1)
            }
        }
    }
}

fn machine_approve(as_folder: Option<&str>, rest: &[&str]) -> ExitCode {
    let target_link = match rest {
        [] => None,
        [link] if !link.starts_with("--") => Some(*link),
        _ => return bad("usage: [--as <folder>] machine approve [<link>]"),
    };
    let Some(at) = door::found_door() else {
        eprintln!("host.no_door: set {DOOR_VAR} to the door of the showing machine");
        return ExitCode::from(2);
    };
    let answer = match door::ask(&at, "waiting_pairings", &json!({})) {
        Ok(ans) => ans,
        Err(e) => {
            eprintln!("host.door: {e}");
            return ExitCode::from(4);
        }
    };
    if let Some(err) = answer.get("error") {
        eprintln!("{err}");
        return ExitCode::from(1);
    }
    let waiting: Vec<door::ws_machine::WaitingPairing> = match answer
        .pointer("/result/waiting")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
    {
        Ok(Some(list)) => list,
        Ok(None) => Vec::new(),
        Err(e) => return bad(&format!("waiting_pairings answer does not read: {e}")),
    };
    let chosen = match target_link {
        Some(link_str) => match waiting.iter().find(|entry| {
            serde_json::to_value(entry.link)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .as_deref()
                == Some(link_str)
        }) {
            Some(entry) => entry,
            None => return bad(&format!("no waiting machine pairing for link {link_str}")),
        },
        None => match waiting.as_slice() {
            [] => return bad("no waiting machine pairing on this machine"),
            [only] => only,
            many => {
                return bad(&format!(
                    "{} waiting machine pairings on this machine; name the link id to approve",
                    many.len()
                ));
            }
        },
    };
    call(
        as_folder,
        "machine.redeem",
        &["--args-raw", &chosen.answer_raw],
    )
}

fn pair_answer() -> ExitCode {
    let mut text = String::new();
    if let Err(e) = std::io::stdin().read_to_string(&mut text) {
        return bad(&format!("the standard input does not read: {e}"));
    }
    let text = text.trim();
    let params = match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(answer)) if answer.contains_key("output_raw") => {
            json!({"offer_raw": answer["output_raw"]})
        }
        Ok(Value::Object(answer)) if answer.contains_key("output") => {
            json!({"offer": answer["output"]})
        }
        Ok(Value::String(hex)) => json!({"offer_raw": hex}),
        Ok(offer) => json!({"offer": offer}),
        Err(_) => json!({"offer_raw": text}),
    };
    through_door("answer_pairing", params)
}

/// `open`: what `seal` printed on another machine, from the standard input, opened at this machine's door.
fn open_sealed() -> ExitCode {
    let mut text = String::new();
    if let Err(e) = std::io::stdin().read_to_string(&mut text) {
        return bad(&format!("the standard input does not read: {e}"));
    }
    match serde_json::from_str::<Value>(text.trim()) {
        Ok(Value::Object(sealed))
            if sealed.contains_key("row") && sealed.contains_key("sealed") =>
        {
            through_door(
                "open_sealed_row",
                json!({"row": sealed["row"], "sealed": sealed["sealed"]}),
            )
        }
        _ => {
            bad("the standard input is not what `seal` printed (an object with `row` and `sealed`)")
        }
    }
}

/// Who proves a call made at the door: a caller's own key in a folder, or the vault's recovery kit in a file.
enum By<'a> {
    Folder(&'a str),
    Kit(&'a str),
}

/// `call`, by the key folder `--as` names, else the one `ONEIRON_AS` names (docs/ops/attach.md: the two are
/// alternatives, as for the hooks and the MCP server); with neither, the call is carried unproved.
fn call(as_folder: Option<&str>, verb: &str, rest: &[&str]) -> ExitCode {
    let folder = as_folder.map(str::to_string).or_else(|| {
        std::env::var(crate::hook::AS_VAR)
            .ok()
            .filter(|f| !f.trim().is_empty())
    });
    call_by(folder.as_deref().map(By::Folder), verb, rest)
}

fn call_by(by: Option<By<'_>>, verb: &str, rest: &[&str]) -> ExitCode {
    let mut params = Map::new();
    params.insert("verb".into(), json!(verb));
    let mut args: Option<String> = None;
    let mut stdin_field: Option<&str> = None;
    let mut args_stdin = false;
    let mut i = 0;
    while i < rest.len() {
        match (rest[i], rest.get(i + 1)) {
            // A flag with no value; a second one does not read.
            ("--args-stdin", _) if !args_stdin => {
                args_stdin = true;
                i += 1;
                continue;
            }
            ("--place", Some(place)) => match serde_json::from_str::<Value>(place) {
                Ok(place) => drop(params.insert("place".into(), place)),
                Err(e) => return bad(&format!("the place is no JSON: {e}")),
            },
            ("--stdin", Some(field)) => stdin_field = Some(field),
            ("--args-raw" | "--raw", Some(hex)) => {
                drop(params.insert("args_raw".into(), json!(hex)))
            }
            ("--call", Some(name)) => drop(params.insert("call".into(), json!(name))),
            (text, _) if args.is_none() && !text.starts_with("--") => {
                if let Err(e) = serde_json::from_str::<&serde_json::value::RawValue>(text) {
                    return bad(&format!("the arguments are no JSON: {e}"));
                }
                args = Some(text.to_string());
                i += 1;
                continue;
            }
            _ => return bad("a flag of call does not read: see the usage"),
        }
        i += 2;
    }
    if args_stdin {
        // The standard input holds the whole arguments: none of them is on the line too.
        if args.is_some() || stdin_field.is_some() || params.contains_key("args_raw") {
            return bad("--args-stdin takes all the arguments: no JSON, --stdin or --args-raw");
        }
        match args_of_stdin() {
            Ok(text) => args = Some(text),
            Err(refused) => return refused,
        }
    }
    if let Some(field) = stdin_field {
        let mut text = String::new();
        if let Err(e) = std::io::stdin().read_to_string(&mut text) {
            return bad(&format!("the standard input does not read: {e}"));
        }
        args = match with_field(args.as_deref(), field, &text) {
            Some(args) => Some(args),
            None => return bad("--stdin adds its field to arguments that are a JSON object"),
        };
        params.insert("stdin".into(), json!(field));
    }
    // The arguments travel as the text they were written in, so the order of their fields is kept.
    let mut request = Value::Object(params).to_string();
    let written = args.clone();
    if let Some(args) = args {
        request.pop();
        request.push_str(",\"args\":");
        request.push_str(&args);
        request.push('}');
    }
    match by {
        None => through_door_raw("call", &request),
        Some(by) => {
            let key = match by {
                By::Folder(folder) => OwnKey::open(std::path::Path::new(folder)),
                By::Kit(file) => OwnKey::of_kit(std::path::Path::new(file)),
            };
            let key = match key {
                Ok(key) => key,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(1);
                }
            };
            let Some(at) = door::found_door() else {
                eprintln!("host.no_door: set {DOOR_VAR} to the socket of the door");
                return ExitCode::from(2);
            };
            match door::call_as(&at, &key, &request) {
                Ok((answer, signed)) => {
                    if signed > 0 {
                        eprintln!(
                            "host.door: signed {signed} act(s) the Gate asked of this key first, and told the call again"
                        );
                    }
                    // In a harness session, the note the call wrote is noted as that session's (`hook end` books it
                    // to that session's turn alone).
                    if let By::Folder(folder) = by {
                        crate::hook::note_session_write(
                            std::path::Path::new(folder),
                            verb,
                            written.as_deref(),
                            &answer,
                        );
                    }
                    printed(&answer)
                }
                Err(e) => {
                    eprintln!("host.door: {e}");
                    ExitCode::from(1)
                }
            }
        }
    }
}

/// `prove`: the key in `folder` proves each call of `names` over the challenge the door gives for it now
/// ([`door::proofs_as`]), printed one JSON line each, in their order.
fn prove(folder: &str, names: &[&str]) -> ExitCode {
    let key = match OwnKey::open(std::path::Path::new(folder)) {
        Ok(key) => key,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    let Some(at) = door::found_door() else {
        eprintln!("host.no_door: set {DOOR_VAR} to the socket of the door");
        return ExitCode::from(2);
    };
    let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
    match door::proofs_as(&at, &key, &names) {
        Ok(proofs) => {
            for proof in proofs {
                println!("{proof}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("host.door: {e}");
            ExitCode::from(1)
        }
    }
}

/// The arguments `--args-stdin` reads: the whole standard input, JSON, as the door's one-line frame carries it.
/// JSON that reads holds a line break only between its tokens, where a space reads the same, so the order of its
/// fields and every string in it are kept; one line as the command line gives it travels byte for byte the same.
fn args_of_stdin() -> Result<String, ExitCode> {
    let mut text = String::new();
    if let Err(e) = std::io::stdin().read_to_string(&mut text) {
        return Err(bad(&format!("the standard input does not read: {e}")));
    }
    if let Err(e) = serde_json::from_str::<&serde_json::value::RawValue>(&text) {
        return Err(bad(&format!("the arguments are no JSON: {e}")));
    }
    Ok(text.trim().replace(['\r', '\n'], " "))
}

/// The arguments, a JSON object, with one more text field, set to `text`, written last; `None` when they are no
/// object. Only the object's own closing brace is moved: a nested object that ends it keeps its own.
fn with_field(args: Option<&str>, field: &str, text: &str) -> Option<String> {
    let added = format!("{}:{}", json!(field), json!(text));
    let Some(args) = args else {
        return Some(format!("{{{added}}}"));
    };
    let fields = serde_json::from_str::<Map<String, Value>>(args).ok()?;
    let body = args.trim_end().strip_suffix('}')?;
    Some(if fields.is_empty() {
        format!("{{{added}}}")
    } else {
        format!("{body},{added}}}")
    })
}

fn no_door() -> ExitCode {
    eprintln!(
        "host.no_door: set {DOOR_VAR} to the socket that `run <data> <keys>` serves (<keys>/door)"
    );
    ExitCode::from(2)
}

fn bad(message: &str) -> ExitCode {
    eprintln!("{message}");
    ExitCode::from(2)
}

fn through_door(method: &str, params: Value) -> ExitCode {
    through_door_raw(method, &params.to_string())
}

fn through_door_raw(method: &str, params_text: &str) -> ExitCode {
    let Some(at) = door::found_door() else {
        return no_door();
    };
    match door::ask_raw(&at, method, params_text) {
        Ok(answer) => printed(&answer),
        Err(e) => {
            eprintln!("host.door: {e}");
            ExitCode::from(1)
        }
    }
}

/// Prints the door's answer: its result on the standard output, or its error there and its message on the standard
/// error, with exit code 1.
fn printed(answer: &Value) -> ExitCode {
    if let Some(result) = answer.get("result") {
        println!("{result}");
        ExitCode::SUCCESS
    } else {
        let error = answer.get("error").cloned().unwrap_or(Value::Null);
        println!("{error}");
        let word = error.pointer("/data/word").and_then(Value::as_str);
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("the door gave no answer");
        match word {
            Some(_) => eprintln!("{message}"),
            None => eprintln!("host.door: {message}"),
        }
        ExitCode::from(1)
    }
}

fn emit_detached_error(err: crate::detached::Error) -> ExitCode {
    println!("{}", serde_json::to_string(&err).expect("plain error"));
    ExitCode::from(1)
}

fn job_authorize(as_folder: Option<&str>, rest: &[&str]) -> ExitCode {
    use crate::detached::{
        Dispatch, Error as DetachedError, difficulty_str, dispatch_matches_ticket, prepare,
        validate_dispatch_shape,
    };
    use core_pack_api::decls::setting::Value as SettingValue;
    use core_rows::scope::{Moment, Place};
    use pack_gpu_jobs::forms::JobTicket;
    use pack_model_routing::forms::{OffersAsked, OffersShownOnRoutes};
    use pack_model_routing::job_offer::{
        AccountTime, Catalogue, LiveFacts, OfferFacts, PlanRefusal,
    };
    use serde::Deserialize;
    use std::collections::BTreeMap;

    let mut place_text: Option<&str> = None;
    let mut args_stdin = false;
    let mut i = 0;
    while i < rest.len() {
        match (rest[i], rest.get(i + 1)) {
            ("--args-stdin", _) if !args_stdin => {
                args_stdin = true;
                i += 1;
            }
            ("--place", Some(val)) if place_text.is_none() => {
                place_text = Some(*val);
                i += 2;
            }
            _ => {
                return bad("usage: --as <folder> job authorize --place <place-json> --args-stdin");
            }
        }
    }
    if !args_stdin {
        return bad("job authorize requires --args-stdin");
    }
    let Some(place_text) = place_text else {
        return bad("job authorize requires --place <place-json>");
    };

    let place: Place = {
        let mut de = serde_json::Deserializer::from_str(place_text);
        match Place::deserialize(&mut de).and_then(|v| de.end().map(|()| v)) {
            Ok(p) => p,
            Err(e) => return bad(&format!("the place is no valid Place JSON: {e}")),
        }
    };

    let mut stdin_text = String::new();
    if let Err(e) = std::io::stdin().read_to_string(&mut stdin_text) {
        return bad(&format!("the standard input does not read: {e}"));
    }
    let dispatch: Dispatch = {
        let mut de = serde_json::Deserializer::from_str(&stdin_text);
        match Dispatch::deserialize(&mut de).and_then(|v| de.end().map(|()| v)) {
            Ok(d) => d,
            Err(e) => return bad(&format!("stdin is not one valid Dispatch JSON: {e}")),
        }
    };

    let folder = as_folder.map(str::to_string).or_else(|| {
        std::env::var(crate::hook::AS_VAR)
            .ok()
            .filter(|f| !f.trim().is_empty())
    });
    let key = match folder {
        Some(f) => match OwnKey::open(std::path::Path::new(&f)) {
            Ok(k) => Some(k),
            Err(e) => return bad(&format!("key folder could not be opened: {e}")),
        },
        None => None,
    };

    let Some(door_path) = door::found_door() else {
        return no_door();
    };

    // Exact call place must equal dispatch.target.place; still fail with exit 2 if door is down.
    if place != dispatch.target.place {
        if let Err(e) = door::ask_raw(&door_path, "status", "{}") {
            eprintln!("host.door: {e}");
            return ExitCode::from(2);
        }
        return emit_detached_error(DetachedError::Denied);
    }

    let shape = validate_dispatch_shape(&dispatch);
    let existing_only = shape.is_err();
    let proof_count = if existing_only { 1 } else { 3 };
    let calls_json: Vec<Value> = match &key {
        Some(k) => match door::fresh_proofs_as(&door_path, k, proof_count) {
            Ok(proofs) => proofs
                .into_iter()
                .map(|(call, as_)| json!({"call": call, "as": as_}))
                .collect(),
            Err(e) => {
                eprintln!("host.door: {e}");
                return ExitCode::from(2);
            }
        },
        None => Vec::new(),
    };

    let query_args = match &shape {
        Ok((max_ms, _, _)) => json!({
            "ticket": dispatch.ticket,
            "lead": dispatch.target.lead,
            "role": dispatch.role,
            "difficulty": difficulty_str(&dispatch.difficulty),
            "need": dispatch.need,
            "max_ms": max_ms,
            "existing_only": false,
        }),
        Err(_) => json!({
            "ticket": dispatch.ticket,
            "lead": dispatch.target.lead,
            "role": null,
            "difficulty": null,
            "need": null,
            "max_ms": null,
            "existing_only": true,
        }),
    };
    let req_params = json!({
        "place": place,
        "args": query_args,
        "calls": calls_json,
    });
    let facts_reply = match door::ask_raw(&door_path, "detached_facts", &req_params.to_string()) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("host.door: {e}");
            return ExitCode::from(2);
        }
    };
    if facts_reply.get("error").is_some() {
        let word = facts_reply
            .pointer("/error/data/word")
            .and_then(Value::as_str)
            .unwrap_or("");
        if word.starts_with("host.door_not_the_owners_side")
            || word.starts_with("grant.")
            || word.starts_with("scope.")
            || word.starts_with("people.")
        {
            return emit_detached_error(DetachedError::Denied);
        }
        return emit_detached_error(DetachedError::NoAnswer);
    }
    let Some(res) = facts_reply.get("result") else {
        return emit_detached_error(DetachedError::NoAnswer);
    };
    match res.get("status").and_then(Value::as_str) {
        Some("existing") => {
            let Ok(stored_ticket) = serde_json::from_value::<JobTicket>(
                res.get("ticket").cloned().unwrap_or(Value::Null),
            ) else {
                return emit_detached_error(DetachedError::NoAnswer);
            };
            if !dispatch_matches_ticket(&dispatch, &stored_ticket) {
                return emit_detached_error(DetachedError::Conflict);
            }
            submit_job_authorize(&door_path, key.as_ref(), place, &stored_ticket)
        }
        Some("none") => match shape {
            Err(err) => emit_detached_error(err),
            Ok(_) => emit_detached_error(DetachedError::NoAnswer),
        },
        Some("held") | Some("no_answer") => emit_detached_error(DetachedError::NoAnswer),
        Some("denied") => emit_detached_error(DetachedError::Denied),
        Some("facts") => {
            let decode_hex = |field: &str| -> Option<Vec<u8>> {
                res.get(field)
                    .and_then(Value::as_str)
                    .and_then(core_base::hex::decode_vec)
            };
            let decode_id = |field: &str| -> Option<Id> {
                let bytes = decode_hex(field)?;
                Id::from_stored(&bytes)
            };
            let (
                Some(at_ms),
                Some(person),
                Some(rule_revision),
                Some(roles_bytes),
                Some(shown_bytes),
                Some(offers_bytes),
            ) = (
                res.get("at").and_then(Value::as_u64),
                decode_id("person"),
                decode_id("rule_revision"),
                decode_hex("roles_raw"),
                decode_hex("shown_raw"),
                decode_hex("offers_raw"),
            )
            else {
                return emit_detached_error(DetachedError::NoAnswer);
            };
            let Ok((roles, [])) = postcard::take_from_bytes::<SettingValue>(&roles_bytes) else {
                return emit_detached_error(DetachedError::NoAnswer);
            };
            let Ok((shown, [])) = postcard::take_from_bytes::<OffersShownOnRoutes>(&shown_bytes)
            else {
                return emit_detached_error(DetachedError::NoAnswer);
            };
            type OfferWire = (
                String,
                String,
                Id,
                bool,
                Vec<String>,
                u64,
                u32,
                String,
                Option<String>,
                Option<(u64, u32, u32)>,
                u64,
            );
            let Ok((offers_wire, [])) = postcard::take_from_bytes::<Vec<OfferWire>>(&offers_bytes)
            else {
                return emit_detached_error(DetachedError::NoAnswer);
            };
            let offers: BTreeMap<String, OfferFacts> = offers_wire
                .into_iter()
                .map(
                    |(
                        k,
                        account,
                        revision,
                        gate_open,
                        allowed_needs,
                        quota_left,
                        model_room,
                        family,
                        reviewer,
                        sub,
                        cost_micro_usd,
                    )| {
                        (
                            k,
                            OfferFacts {
                                account,
                                revision,
                                gate_open,
                                allowed_needs,
                                quota_left,
                                model_room,
                                family,
                                reviewer,
                                subscription: sub.map(|(seconds_left, in_use, concurrent_cap)| {
                                    AccountTime {
                                        seconds_left,
                                        in_use,
                                        concurrent_cap,
                                    }
                                }),
                                cost_micro_usd,
                            },
                        )
                    },
                )
                .collect();

            struct DoorCatalogue {
                facts: LiveFacts,
                shown: OffersShownOnRoutes,
            }
            impl Catalogue for DoorCatalogue {
                fn facts(&self) -> Result<LiveFacts, PlanRefusal> {
                    Ok(self.facts.clone())
                }
                fn offers(&self, asked: &OffersAsked) -> Result<OffersShownOnRoutes, PlanRefusal> {
                    match &asked.bind {
                        pack_model_routing::forms::Bind::Role(r)
                            if *r == self.shown.offers.role =>
                        {
                            Ok(self.shown.clone())
                        }
                        _ => Err(PlanRefusal::NoAnswer),
                    }
                }
            }

            let live = DoorCatalogue {
                facts: LiveFacts {
                    at: Moment(at_ms),
                    person,
                    roles,
                    rule_revision,
                    total_room: 16,
                    reviewers: BTreeMap::new(),
                    offers,
                },
                shown,
            };
            let ticket = match prepare(&dispatch, &live) {
                Ok(t) => t,
                Err(err) => return emit_detached_error(err),
            };
            submit_job_authorize(&door_path, key.as_ref(), place, &ticket)
        }
        _ => emit_detached_error(DetachedError::NoAnswer),
    }
}

fn submit_job_authorize(
    door_path: &std::path::Path,
    key: Option<&OwnKey>,
    place: core_rows::scope::Place,
    ticket: &pack_gpu_jobs::forms::JobTicket,
) -> ExitCode {
    use crate::detached::Error as DetachedError;

    let call_name = format!("job-authorize/{}", ticket.ticket.to_hex());
    let Ok(ticket_bytes) = postcard::to_allocvec(ticket) else {
        return emit_detached_error(DetachedError::Invalid);
    };
    let request = json!({
        "verb": pack_gpu_jobs::verbs::ORDER_AUTHORIZE.as_str(),
        "place": place,
        "args_raw": core_base::hex::encode(&ticket_bytes),
        "call": call_name,
    })
    .to_string();

    let answer = match key {
        Some(k) => door::call_as(door_path, k, &request).map(|(ans, _)| ans),
        None => door::ask_raw(door_path, "call", &request),
    };
    let reply = match answer {
        Ok(v) => v,
        Err(e) => {
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound
                    | std::io::ErrorKind::ConnectionRefused
                    | std::io::ErrorKind::PermissionDenied
            ) {
                eprintln!("host.door: {e}");
                return ExitCode::from(2);
            }
            return emit_detached_error(DetachedError::NoAnswer);
        }
    };
    if let Some(result) = reply.get("result") {
        match result.get("answer").and_then(Value::as_str) {
            Some("done") => {
                let confirmed = result
                    .get("output_raw")
                    .and_then(Value::as_str)
                    .and_then(core_base::hex::decode_vec)
                    .is_some_and(|bytes| {
                        matches!(postcard::take_from_bytes::<Id>(&bytes), Ok((id, [])) if id == ticket.ticket)
                    });
                if confirmed {
                    println!(
                        "{}",
                        serde_json::to_string(ticket).expect("JobTicket serializes to JSON")
                    );
                    ExitCode::SUCCESS
                } else {
                    emit_detached_error(DetachedError::Denied)
                }
            }
            Some("held") => emit_detached_error(DetachedError::NoAnswer),
            _ => emit_detached_error(DetachedError::NoAnswer),
        }
    } else if let Some(error) = reply.get("error") {
        match error.pointer("/data/word").and_then(Value::as_str) {
            Some("gpu.key_of_another_order" | "gate.call_id_reused") => {
                emit_detached_error(DetachedError::Conflict)
            }
            Some("model.no_offer") => emit_detached_error(DetachedError::NoAnswer),
            Some(w)
                if w == "gpu.invalid_binding"
                    || w.starts_with("grant.")
                    || w.starts_with("scope.")
                    || w.starts_with("people.")
                    || w.starts_with("gate.")
                    || w.starts_with("host.door_not_the_owners_side") =>
            {
                emit_detached_error(DetachedError::Denied)
            }
            _ => emit_detached_error(DetachedError::NoAnswer),
        }
    } else {
        emit_detached_error(DetachedError::NoAnswer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each verb of the core and of the linked packs goes with the forms it declares, and code mode's checker is
    /// handed them beside its runner.
    #[test]
    fn seam_checker_forms_wired_in_configure_code_fence() {
        let verb_forms = verb_forms_for(&[pack_notes::declaration()]);
        for (verb, input, output) in [
            ("setting.read", "setting.key", "setting.in_force"),
            ("memory.read_row", "memory.row_key", "memory.seen_row"),
            ("notes.find", "notes.form.find_args", "notes.form.found"),
            (
                "notes.pad.line",
                "notes.form.pad_line_args",
                "notes.form.pad_state",
            ),
        ] {
            let declared = (Name::new(verb), Name::new(input), Name::new(output));
            assert!(verb_forms.contains(&declared), "{verb}");
        }

        let mut ports = core_gate::Ports::default();
        let forms = Arc::new(Forms::walked(&[pack_notes::forms]));
        configure_code_fence(&mut ports, forms, verb_forms, Default::default());
        assert!(ports.runner.is_some());
        let checker = &ports.local[&Name::new("codemode.checker")];
        // As many bytes as the checker takes at most. With the types of `notes.find` written in they are more, which it
        // says (6, `TypecheckStatus::Oversize`) before it looks for its binary: a scratch home has none.
        let declarations =
            "declare namespace notes { function find(input: unknown): Promise<unknown>; }";
        let program = " ".repeat(crate::typecheck::MAX_TYPECHECK_BYTES - declarations.len());
        let request = postcard::to_allocvec(&(declarations, program)).unwrap();
        let told = checker.call(&Name::new("codemode.checker.check"), &request);
        assert_eq!(told.unwrap()[0], 6);
    }
}
