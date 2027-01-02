//! The same pinned two-file job, submitted over the keyed seat door or directly through the Gate.
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::{Id, file_hash};
use core_pack_api::base::hex;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::Moment;
use host_node::outside::local_scope::{LocalScope, UNIT, UnitSpec};
use pack_gpu_jobs::forms::*;
use pack_notes::forms::CreateArgs;
use std::fs;
use std::os::unix::fs::PermissionsExt;

const ENTRY: &str = "bin/run";
const INPUT: &str = "data/in.bin";
const RESULT: &str = "out/result.txt";
const SCRIPT: &[u8] = b"#!/bin/sh\nexit 0\n";
const DATA: &[u8] = b"pinned-local-input-bytes";

pub fn prepare(scope: &LocalScope) {
    for folder in [
        &scope.state,
        &scope.scratch,
        &scope.mirror.join("bin"),
        &scope.mirror.join("data"),
    ] {
        fs::create_dir_all(folder).unwrap();
        fs::set_permissions(folder, fs::Permissions::from_mode(0o700)).unwrap();
    }
    fs::write(scope.mirror.join(ENTRY), SCRIPT).unwrap();
    fs::write(scope.mirror.join(INPUT), DATA).unwrap();
}

pub fn pin() -> WorkloadPin {
    let spec = UnitSpec {
        entry: ENTRY.into(),
        pin: ContentHash::of(SCRIPT),
        inputs: vec![(INPUT.into(), ContentHash::of(DATA))],
        tasks: 16,
        grace_ms: 1_000,
    };
    WorkloadPin {
        scope_form: UNIT,
        spec: postcard::to_allocvec(&spec).unwrap(),
        args: vec![
            ENTRY.into(),
            "local-unit".into(),
            "1".into(),
            "exact".into(),
            INPUT.into(),
            hex::encode(&file_hash(DATA)),
        ],
        outputs: vec![RESULT.into()],
        network: NETWORK_NONE,
        require: vec![],
        request: Request {
            threads: 2,
            memory_mib: 64,
            disk_mib: 128,
            ..Default::default()
        },
        retry_safe: false,
        resumable: false,
    }
}

pub struct Job<'a> {
    pub scope: &'a LocalScope,
    pub ticket: Id,
    pub grant: Id,
    pub carrier: Id,
    pub label: &'a str,
    pub cutoff_ms: u64,
    pub wait_until: Moment,
    pub deadline: Moment,
}

impl Job<'_> {
    pub fn note(&self) -> CreateArgs {
        let text = format!("ticket:{}", self.ticket.to_hex());
        CreateArgs {
            kind: "observation".into(),
            title: format!("request job: {text}"),
            text,
            tags: vec!["request".into(), "request-job".into()],
            about: vec![],
            overrides: Default::default(),
            source: Some(Source::Generated),
            written_from: vec![],
            origin: None,
        }
    }

    pub fn ticket_for(
        &self,
        assignment: DispatchSeen,
        request: Id,
        workload: WorkloadRef,
    ) -> JobTicket {
        JobTicket {
            ticket: self.ticket,
            target: ReturnPath {
                place: self.scope.place,
                lead: self.scope.lead,
                carrier: self.carrier,
                room: self.scope.room,
                request,
                task: assignment.task,
                dispatch: assignment.given,
                attempt: assignment.attempt,
                grant: self.grant,
            },
            assignment,
            need: self.label.into(),
            prompt: format!("run {}", self.label),
            difficulty: Difficulty::Easy,
            deliverable: RESULT.into(),
            budget: self.cutoff_ms.div_ceil(1_000),
            unit: "second".into(),
            deadline: self.deadline,
            entry: ENTRY.into(),
            inputs: vec![(INPUT.into(), file_hash(DATA))],
            model: "local-unit".into(),
            revision: "1".into(),
            rule: "exact".into(),
            verdict_file: RESULT.into(),
            recipient: self.scope.lead,
            order: PlaceArgs {
                workload: workload.workload,
                request: None,
                cutoff_ms: Some(self.cutoff_ms),
                limits: Limits {
                    machines: vec![self.scope.machine],
                    ..Default::default()
                },
                wishes: Wishes::default(),
                class: OrderClass::Normal,
                wait: Wait::Until(self.wait_until),
                retry_on: vec![],
                rent_from: None,
                after: None,
                output_to: Some(request),
            },
        }
    }
}
