use core_pack_api::rows::scope::Moment;
use pack_gpu_jobs::fleet::admission::Generation;
use pack_gpu_jobs::fleet::snapshot::{Load, Probe, Sample, Stamp};
use proofs_host::Vault;

pub fn stamp(v: &mut Vault, Generation { membership, boot }: Generation, seq: u64) -> Stamp {
    Stamp {
        machine: v.this_machine().id,
        membership,
        boot,
        seq,
        at: Moment(v.now()),
    }
}

pub fn idle(stamp: Stamp, probes: Vec<Probe>) -> Sample {
    Sample {
        stamp,
        load: Load {
            threads: None,
            ram: None,
            unheld_mib: None,
            load_milli: None,
            pressure: None,
            cards: vec![],
            running: vec![],
            strengths: vec![],
        },
        probes,
    }
}
