//! Native launch protocol. A worker cannot pass its start gate until the supervisor
//! has registered it for revocation.

use super::*;
use std::ffi::OsStr;

fn write_strict_config(run_dir: &Path, json_bytes: &[u8]) -> std::io::Result<PathBuf> {
    use std::os::unix::fs::OpenOptionsExt;

    let path = run_dir.join("config.json");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    file.write_all(json_bytes)?;
    file.flush()?;
    Ok(path)
}

struct RunDirGuard {
    path: Option<PathBuf>,
}

impl RunDirGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn path(&self) -> &Path {
        self.path.as_deref().expect("run dir guard still armed")
    }

    fn disarm(&mut self) -> PathBuf {
        self.path.take().expect("run dir guard already disarmed")
    }
}

impl Drop for RunDirGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

#[derive(Clone, Copy)]
enum Mode {
    Observe,
    Serve,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Observe => "observe",
            Self::Serve => "serve",
        }
    }

    fn too_large(self, budget: &ChildBudget) -> Refusal {
        let subject = match self {
            Self::Observe => "observe output",
            Self::Serve => "ready line",
        };
        Refusal::new(
            CHILD_OUT_OF_BUDGET,
            format!(
                "{}: native {subject} exceeded {} bytes",
                budget.setting, budget.answer_bytes
            ),
        )
    }

    fn read_error(self, err: platform::IoError, budget: &ChildBudget) -> Refusal {
        use platform::IoError::*;
        match (self, err) {
            (_, Revoked) => revoked(),
            (_, TooLarge) => self.too_large(budget),
            (_, Timeout) => {
                let action = match self {
                    Self::Observe => "observe exceeded",
                    Self::Serve => "child did not signal ready within",
                };
                Refusal::new(
                    CHILD_OUT_OF_BUDGET,
                    format!(
                        "{}: native {action} {} ms",
                        budget.setting,
                        budget.step.as_millis()
                    ),
                )
            }
            (Self::Observe, Eof | ControlTruncated) => Refusal::new(
                CHILD_ENDED,
                "native observe child closed stdout unexpectedly",
            ),
            (Self::Serve, Eof | ControlTruncated) => Refusal::new(
                CHILD_NOT_STARTED,
                "native child closed stdout before printing ready",
            ),
            (Self::Observe, Os(why)) => Refusal::new(
                CHILD_ENDED,
                format!("native observe stdout read failed: {why}"),
            ),
            (Self::Serve, Os(why)) => Refusal::new(
                CHILD_NOT_STARTED,
                format!("reading native child ready line failed: {why}"),
            ),
        }
    }
}

struct Started {
    running: Arc<NativeRunning>,
    fence_record: FenceRecord,
    deadline: Instant,
    output: Vec<u8>,
}

impl NativeSupervisor {
    fn lookup_build(&self, hash: ContentHash) -> Result<&PinnedBuild, Refusal> {
        let declared = self.builds.get(&hash).ok_or_else(|| {
            Refusal::new(
                CHILD_BUILD_NOT_DECLARED,
                format!("this host declared no native build {}", hash.short()),
            )
        })?;
        declared.as_ref().ok_or_else(|| {
            Refusal::new(
                CHILD_BUILD_NOT_DECLARED,
                format!(
                    "this host declared native pin {} twice with conflicting program or arguments",
                    hash.short()
                ),
            )
        })
    }

    fn seal_and_verify(&self, build: &PinnedBuild) -> Result<platform::SealedExecutable, Refusal> {
        let not_started = |why: std::io::Error| {
            Refusal::new(
                CHILD_NOT_STARTED,
                format!(
                    "native build {} could not be read or sealed: {why}",
                    build.hash.short()
                ),
            )
        };
        let bytes = std::fs::read(&build.program).map_err(not_started)?;
        let mut copy = platform::seal_executable(&bytes).map_err(not_started)?;
        let verified = platform::read_sealed_executable(&mut copy).map_err(not_started)?;
        if ContentHash::of(&verified) != build.hash {
            return Err(Refusal::new(
                CHILD_BUILD_NOT_PINNED,
                format!(
                    "sealed program bytes of native build {} do not match declared pin",
                    build.hash.short()
                ),
            ));
        }
        Ok(copy)
    }

    fn launch(
        &self,
        mode: Mode,
        spec: &NativeLaunchSpec,
        config: &impl Serialize,
        model_bytes: &[u8],
    ) -> Result<Started, Refusal> {
        validate_spec(spec)?;
        let build = self.lookup_build(spec.build)?;
        let copy = self.seal_and_verify(build)?;
        let name = mode.name();
        let not_started = |why: std::io::Error| {
            Refusal::new(
                CHILD_NOT_STARTED,
                format!("native {name} launch failed: {why}"),
            )
        };
        let mut dir_guard = RunDirGuard::new(
            platform::create_private_run_dir(spec.run_root.as_deref()).map_err(not_started)?,
        );
        let socket_path = match mode {
            Mode::Observe => None,
            Mode::Serve => Some(platform::socket_path_for(dir_guard.path()).map_err(not_started)?),
        };
        let config_json = serde_json::to_vec(config).map_err(|why| {
            Refusal::new(
                CHILD_NOT_STARTED,
                format!("could not serialize {name} config: {why}"),
            )
        })?;
        let config_path =
            write_strict_config(dir_guard.path(), &config_json).map_err(not_started)?;
        let fence = platform::prepare_fence(build, dir_guard.path(), self.sandbox_exec.as_deref())?;
        let fence_record = fence.record();
        let model_fd = platform::SealedReadOnlyFd::from_bytes(model_bytes).map_err(not_started)?;
        let mut mode_args = vec![OsStr::new(name), config_path.as_os_str()];
        if let Some(socket) = &socket_path {
            mode_args.push(socket.as_os_str());
        }
        let (mut command, gate) = platform::build_confined_command(
            build,
            &copy,
            &fence,
            &spec.budget,
            &mode_args,
            model_fd,
        )
        .map_err(not_started)?;

        let (running, stdout) = {
            let mut children = self.children.lock().unwrap_or_else(PoisonError::into_inner);
            if children.revoked.contains(&spec.grant) {
                return Err(revoked());
            }
            let mut child = command.spawn().map_err(not_started)?;
            drop(command);
            #[cfg(target_os = "macos")]
            let kept_copy = Some(copy);
            #[cfg(not(target_os = "macos"))]
            let kept_copy = {
                drop(copy);
                None
            };
            let stdout = child.stdout.take();
            let pid = child.id();
            let guest = platform::find_guest(pid);
            let Some(guest) = guest else {
                drop(gate);
                platform::kill_group(pid, SIGKILL);
                let _ = child.kill();
                let _ = child.wait();
                return Err(Refusal::new(
                    CHILD_NOT_STARTED,
                    format!("confined native {name} child was not found waiting at its start gate"),
                ));
            };
            let run_dir = dir_guard.disarm();
            let running = Arc::new(NativeRunning {
                child: Mutex::new(child),
                grant: spec.grant,
                gate: Mutex::new(gate),
                guest,
                run_dir,
                config_path,
                socket_path,
                revoked: AtomicBool::new(false),
                reaped: AtomicBool::new(false),
                cleaned: Mutex::new(false),
                _copy: Mutex::new(kept_copy),
            });
            let Some(stdout) = stdout else {
                running.kill_and_cleanup();
                return Err(Refusal::new(
                    CHILD_NOT_STARTED,
                    format!("native {name} child stdout pipe was not created"),
                ));
            };
            children.running.retain(|r| r.strong_count() > 0);
            children.running.push(Arc::downgrade(&running));
            (running, stdout)
        };

        let deadline = Instant::now() + limit_wait(spec.budget.step);
        running.open_gate();
        let output = platform::read_stdout(
            stdout.as_raw_fd(),
            matches!(mode, Mode::Serve),
            spec.budget.answer_bytes,
            deadline,
            || running.is_revoked(),
        );
        drop(stdout);
        let output = output.map_err(|err| running.fail(mode.read_error(err, &spec.budget)))?;
        running.check_grant()?;
        Ok(Started {
            running,
            fence_record,
            deadline,
            output,
        })
    }

    /// Returns the worker's single-line JSON identity together with its [`FenceRecord`].
    pub fn observe_recorded(
        &self,
        spec: &NativeLaunchSpec,
        model_bytes: &[u8],
    ) -> Result<(Vec<u8>, FenceRecord), Refusal> {
        let config = ObserveConfig {
            pages: spec.pages,
            input_encoding: &spec.input_encoding,
            model_fd: 0,
        };
        let Started {
            running,
            fence_record,
            deadline,
            output,
        } = self.launch(Mode::Observe, spec, &config, model_bytes)?;
        let status = running.wait_until(deadline, &spec.budget, "native observe")?;
        if !status.success() {
            return Err(running.fail(Refusal::new(
                CHILD_ENDED,
                format!("native observe child exited with status {status}"),
            )));
        }
        let line = strip_single_line(output).ok_or_else(|| {
            running.fail(Refusal::new(
                CHILD_ENDED,
                "native observe child did not produce a single-line JSON identity",
            ))
        })?;
        if line.len() as u64 > spec.budget.answer_bytes {
            return Err(running.fail(Mode::Observe.too_large(&spec.budget)));
        }
        running.check_grant()?;
        Ok((line, fence_record))
    }

    pub(super) fn serve_config(
        &self,
        spec: &NativeLaunchSpec,
        config: &impl Serialize,
        model_bytes: &[u8],
    ) -> Result<NativeChildLease, Refusal> {
        let Started {
            running,
            fence_record,
            output,
            ..
        } = self.launch(Mode::Serve, spec, config, model_bytes)?;
        let line = output.strip_suffix(b"\n").ok_or_else(|| {
            running.fail(Refusal::new(
                CHILD_NOT_STARTED,
                "native child exited before printing ready",
            ))
        })?;
        if line.len() as u64 > spec.budget.answer_bytes {
            return Err(running.fail(Mode::Serve.too_large(&spec.budget)));
        }
        if line != b"ready" {
            return Err(running.fail(Refusal::new(
                CHILD_NOT_STARTED,
                "native child stdout did not match exact ready line",
            )));
        }
        running.check_grant()?;
        let socket_path = running
            .socket_path
            .as_ref()
            .expect("serve allocates a socket path before launch");
        let stream = platform::verify_socket_and_connect(
            &running.run_dir,
            socket_path,
            running.guest.0,
            || !running.is_revoked() && running.still_alive(),
        )
        .map_err(|why| running.fail(Refusal::new(CHILD_NOT_STARTED, why)))?;
        if running.is_revoked() {
            drop(stream);
            return Err(running.fail(revoked()));
        }

        Ok(NativeChildLease {
            run_dir: running.run_dir.clone(),
            socket_path: socket_path.clone(),
            running,
            stream: Some(stream),
            budget: spec.budget.clone(),
            fence_record,
            ended: None,
        })
    }
}
