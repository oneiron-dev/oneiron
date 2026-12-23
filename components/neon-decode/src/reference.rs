//! Deterministic integer test kernel. NOT weights or simulated GPU telemetry.
//! Key/value history and the recurrent accumulator both influence every pick.
use crate::{backend::DecodeBackend, sha256, snapshot::Tensor, Result};

#[derive(Clone, Default, PartialEq)]
pub struct State { kv: Vec<[u32; 2]>, recurrent: u32 }
pub struct Reference { pub drafting: bool }

impl State {
    fn step(&mut self, token: u32) {
        let [k,v] = self.kv.last().copied().unwrap_or([11, 37]);
        let key = k.wrapping_mul(16777619) ^ token;
        let value = v.rotate_left(9).wrapping_add(key ^ self.recurrent);
        self.kv.push([key, value]);
        self.recurrent = self.recurrent.wrapping_mul(31).wrapping_add(value ^ token);
    }
    fn target(&self) -> u32 {
        let [k,v] = self.kv.last().copied().unwrap_or_default();
        (k ^ v.rotate_left(7) ^ self.recurrent) % 26
    }
}

impl DecodeBackend for Reference {
    type Cache = State;
    fn model_id(&self) -> &str { "neon-reference" }
    fn model_digest(&self) -> String { sha256(b"neon-reference-model/v1") }
    fn backend(&self) -> &'static str { "ref-stub" }
    fn library_version(&self) -> &'static str { "ref-kernel/1" }
    fn kernel_sha256(&self, executable_sha256: &str) -> Result<String> {
        Ok(executable_sha256.to_owned()) // test kernel is statically linked
    }
    fn state_bytes_per_token(&self) -> usize { 8 } // two u32 words; one fixed recurrent word
    fn state_kinds(&self) -> &'static [&'static str] { &["ref-kv", "ref-recurrent"] }
    fn gpu_bytes(&self) -> u64 { 0 }
    fn vocab_size(&self) -> usize { 26 }
    fn max_prompt_id(&self) -> usize { usize::MAX }
    fn draft_identity(&self) -> Option<(&'static str, String)> {
        // Embedded fixture manifest, not a claim to have loaded real MTP weights.
        self.drafting.then(|| ("mtp", format!("manifest-sha256:{}",
            sha256(br#"{"fixture":"ref-mtp","revision":1}"#))))
    }
    fn ingest(&self, cache: &mut State, ids: &[u32]) -> Result<()> {
        for &id in ids { cache.step(id); }
        Ok(())
    }
    fn logits(&self, cache: &State, _width: usize) -> Result<Vec<f32>> {
        let mut row = vec![0.; 26];
        let win = cache.target() as usize;
        row[win] = 1.;
        if cache.kv.len() % 7 == 0 && win < 25 { row[win+1] = 1.; }
        Ok(row)
    }
    fn draft(&self, cache: &State, limit: usize) -> Result<Vec<u32>> {
        if !self.drafting { return Ok(vec![]); }
        let mut state = State { kv: cache.kv.last().copied().into_iter().collect(),
                                recurrent: cache.recurrent };
        let mut proposals = vec![];
        for i in 0..limit {
            let id = (state.target() + u32::from((cache.kv.len() + i) % 3 == 2)) % 26;
            proposals.push(id);
            state.step(id);
        }
        Ok(proposals)
    }
    fn piece(&self, id: u32) -> (&'static str, String) {
        ("content", char::from(b'a' + id as u8).to_string())
    }
    fn tensors(&self, state: &State) -> Vec<Tensor> {
        vec![Tensor { name: "kv".into(), dtype: "int32".into(), shape: vec![state.kv.len(), 2],
                      data: state.kv.iter().flatten().flat_map(|n| n.to_le_bytes()).collect() },
             Tensor { name: "recurrent".into(), dtype: "int32".into(), shape: vec![1],
                      data: state.recurrent.to_le_bytes().to_vec() }]
    }
    fn restore(&self, ids: &[u32], tensors: &[Tensor]) -> Result<State> {
        let [kv, rec] = tensors else { return Err("wrong state count".into()) };
        if kv.name != "kv" || kv.dtype != "int32" || kv.shape != [ids.len(), 2]
            || kv.data.len() != 8*ids.len() || rec.name != "recurrent" || rec.dtype != "int32"
            || rec.shape != [1] || rec.data.len() != 4 { return Err("wrong state layout".into()); }
        let word = |s: &[u8]| u32::from_le_bytes(s.try_into().unwrap());
        let state = State { recurrent: word(&rec.data),
            kv: kv.data.chunks_exact(8).map(|b| [word(&b[..4]), word(&b[4..])]).collect() };
        // The fixture can check integrity even when the sender rehashes bad state.
        let mut check = State::default();
        self.ingest(&mut check, ids)?;
        if state != check { return Err("corrupt state".into()); }
        Ok(state)
    }
}
