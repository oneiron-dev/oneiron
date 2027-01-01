//! Validate both startup files before publishing a release. Re-resolve them before
//! writing because installation can create directories beneath HOME.

mod edit;
mod fish;
mod zsh;

use super::paths::{Home, check_no_line_breaks, resolve_engine_home};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const MARKER: &[u8] = b"# oneiron PATH";

#[derive(Clone, Copy)]
pub(super) enum Shell {
    Zsh,
    Fish,
}
use Shell::{Fish, Zsh};

struct Startup {
    path: PathBuf,
    // Missing fish directories still reserve their path against conflicting installs.
    display: Option<PathBuf>,
}

impl Startup {
    fn check_display(&self) -> Result<(), String> {
        if let Some(path) = &self.display {
            let text = path
                .to_str()
                .ok_or("startup target path is not valid UTF-8")?;
            check_no_line_breaks(text, "startup target path")?;
        }
        Ok(())
    }
}

impl Shell {
    pub(super) fn init(self, program: &str, args: &[&str]) -> ExitCode {
        let (engine, preview) = match args {
            [] => (None, false),
            ["--no-shell-changes"] => (None, true),
            ["--to", value]
            | ["--to", value, "--no-shell-changes"]
            | ["--no-shell-changes", "--to", value]
                if !matches!(*value, "--to" | "--no-shell-changes") =>
            {
                (Some(*value), args.len() == 3)
            }
            _ => {
                let name = match self {
                    Zsh => "zsh",
                    Fish => "fish",
                };
                eprintln!(
                    "usage: {program} host init {name} [--to <engine-home>] [--no-shell-changes]"
                );
                return ExitCode::from(2);
            }
        };
        apply_shells(&[self], engine, preview)
    }

    fn apply(
        self,
        engine: Option<&str>,
        preview: bool,
        path: Option<&std::ffi::OsStr>,
    ) -> Result<(), String> {
        let home = Home::read(std::env::var_os("HOME"))?;
        let target = match self {
            Zsh => zsh::target(&home, std::env::var_os("ZDOTDIR"))?,
            Fish => fish::target(&home, std::env::var_os("XDG_CONFIG_HOME"))?,
        };
        let engine = home.engine(engine)?;
        if matches!(self, Zsh) {
            target.check_display()?;
        }
        let shadowed = path.and_then(|path| engine.shadowed(path));
        let snippet = match self {
            Zsh => {
                let line = zsh::line(&engine.bin);
                if !preview {
                    edit::apply(&target.path, |bytes| zsh::updated(bytes, &line))?;
                }
                line
            }
            Fish => {
                let snippet = fish::snippet(&engine.bin);
                if !preview && target.display.is_some() {
                    let file = fish::writable_target(&home, &target.path)?;
                    edit::apply(&file, |bytes| fish::updated(bytes, &snippet))?;
                }
                snippet
            }
        };
        if let Some(other) = shadowed {
            eprintln!(
                "warning: another oneiron is first on PATH: {}",
                other.display()
            );
        }
        if preview {
            match self {
                Zsh => println!("{snippet}"),
                Fish => io::stdout()
                    .write_all(snippet.as_bytes())
                    .map_err(|err| format!("cannot write preview: {err}"))?,
            }
        } else if let Some(path) = target.display {
            println!("{}", path.display());
        }
        Ok(())
    }
}

fn apply_shells(shells: &[Shell], engine: Option<&str>, preview: bool) -> ExitCode {
    let mut path = std::env::var_os("PATH");
    for &shell in shells {
        // Report an earlier oneiron once per invocation.
        if let Err(message) = shell.apply(engine, preview, path.take().as_deref()) {
            eprintln!("{message}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

pub(super) fn run(to: &str, from: Option<&str>, no_shell_changes: bool) -> ExitCode {
    match install(to, from, no_shell_changes) {
        Ok((engine, shells)) => apply_shells(shells, Some(&engine), no_shell_changes),
        Err(message) => {
            eprintln!("host init: {message}");
            ExitCode::FAILURE
        }
    }
}

fn install(
    to: &str,
    from: Option<&str>,
    no_shell_changes: bool,
) -> Result<(String, &'static [Shell]), String> {
    let engine = resolve_engine_home(to)?;
    let shells = preflight(&engine, no_shell_changes)?;
    let installed = super::install(Path::new(to), from).map_err(|error| format!("{error:#}"))?;
    if !no_shell_changes {
        println!("{}", installed.display());
    }
    Ok((engine, shells))
}

fn preflight(engine_home: &str, preview: bool) -> Result<&'static [Shell], String> {
    let home = Home::read(std::env::var_os("HOME"))?;
    let engine = home.engine(Some(engine_home))?;
    let zsh = zsh::target(&home, std::env::var_os("ZDOTDIR"))?;
    zsh.check_display()?;
    if !preview && let Some(existing) = edit::read(&zsh.path)? {
        zsh::managed_span(&existing.bytes)?;
    }
    let fish = fish::target(&home, std::env::var_os("XDG_CONFIG_HOME"))?;
    if !preview
        && fish.display.is_some()
        && let Some(existing) = edit::read(&fish.path)?
    {
        fish::check_marked(&existing.bytes)?;
    }
    for target in [&zsh.path, &fish.path] {
        if engine.real.starts_with(target) || Path::new(engine_home).starts_with(target) {
            return Err(format!(
                "destination conflicts with startup file {}",
                target.display()
            ));
        }
    }

    // Installing into the fish directory can create it, but that must not opt in to fish setup.
    Ok(if preview || fish.display.is_some() {
        &[Zsh, Fish]
    } else {
        &[Zsh]
    })
}
