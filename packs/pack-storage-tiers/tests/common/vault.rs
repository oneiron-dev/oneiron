use proofs_host::{Build, Vault};

pub fn storage(build: Build) -> Vault {
    let code = pack_code_mode::declaration();
    let tiers = pack_storage_tiers::declaration();
    let build = build
        .with_pack(code.clone(), pack_code_mode::body())
        .with_pack(tiers.clone(), pack_storage_tiers::body())
        .with_javascript(100_000_000);
    let mut v = Vault::open(build);
    v.install(&code);
    v.install(&tiers);
    v
}
