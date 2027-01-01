// SPDX-License-Identifier: Apache-2.0
use neon_decode_room_turn::digest::{hex, ids_sha256, sha256, Anchor};

fn anchor(ids: &[u32]) -> Anchor {
    let mut result = Anchor::default();
    for &id in ids {
        result.push(id);
    }
    result
}

#[test]
fn byte_vectors_and_padding_boundaries() {
    assert_eq!(hex(&[]), "");
    assert_eq!(hex(&[0x00, 0xff, 0xab, 0x10]), "00ffab10");
    assert_eq!(hex(b"abc"), "616263");
    // Python hashlib.sha256 on the original fixture bytes.
    let repeated = (0u8..=255).cycle().take(1024).collect::<Vec<_>>();
    for n in 0..=1000 {
        let got = sha256(&[b'a'; 1000][..n]);
        if n % 4 == 0 {
            assert_eq!(got, ids_sha256(&vec![u32::from_le_bytes([b'a'; 4]); n / 4]));
        }
        let expected = match n {
            0 => "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            55 => "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318",
            56 => "b35439a4ac6f0948b6d6f9e3c6af0f5f590ce20f1bde7090ef7970686ec6738a",
            63 => "7d3e74a05d7db15bce4ad9ec0658ea98e3f06eeecf16b4c6fff2da457ddc2f34",
            64 => "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb",
            65 => "635361c48bb9eab14198e76ea8ab7f1a41685d6ad62aa9146d301d4f17eb0ae0",
            119 => "31eba51c313a5c08226adf18d4a359cfdfd8d2e816b13f4af952f7ea6584dcfb",
            120 => "2f3d335432c70b580af0e8e1b3674a7c020d683aa5f73aaaedfdc55af904c21c",
            128 => "6836cf13bac400e9105071cd6af47084dfacad4e5e302c94bfed24e013afb73e",
            1000 => "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3",
            _ => continue,
        };
        assert_eq!(hex(&got), expected, "{n} bytes");
    }
    assert_eq!(
        hex(&sha256(b"abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        hex(&sha256(&repeated)),
        "785b0751fc2c53dc14a4ce3d800e69ef9ce1009eb327ccf458afe09c242c26c9"
    );
}

#[test]
fn published_id_vectors_use_u32_for_snapshots_and_i64_for_anchors() {
    let many: Vec<u32> = (0..200).collect();
    // SHA-256 over u32 LE, then hashlib.blake2b over i64 LE with
    // digest_size=32 and person=b"oneiron.ckpt.v1".
    for (ids, snapshot, token_digest) in [
        (
            &[1, 2][..],
            "34fb5c825de7ca4aea6e712f19d439c1da0c92c37b423936c5f618545ca4fa1f",
            "c2b44383cec699edd28c386513d5bc168aa31dbeaf51a256a8d0d8134e3d7ed7",
        ),
        (
            &[],
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "8be2241aec25dc7ef20e86fadd36146d604ead6d64c0adf536e88f7b29fc58f5",
        ),
        (
            &[0],
            "df3f619804a92fdb4057192dc43dd748ea778adc52bc498ce80524c014b81119",
            "fbfd84edb8c36affc76843c5d1254cebd1bb581c283552cc4f127b0383c04dc7",
        ),
        (
            &[u32::MAX],
            "ad95131bc0b799c0b1af477fb14fcf26a6a9f76079e48bf090acb7e8367bfd0e",
            "6495f03f72584178234840bb0566de0bd02e6a61d575844fbd2b5a683c27fd14",
        ),
        (
            &[0, 1, 2, 3],
            "baed642339816affb3fe8719792d0e4ce82f12db72b7373d244eaa65445800fe",
            "ec05813f41014769e6f3de51450374070f7274c2422035ac6ad35e645814ec32",
        ),
        (
            many.as_slice(),
            "3af471c03dff127d174614d36973ceed011db852df0bcf5efa3e137c47c94ab1",
            "154e50419a23adb7349ccc915f180e561a01828964b4f3f9c0cda04fbd354180",
        ),
    ] {
        let raw: Vec<_> = ids.iter().flat_map(|id| id.to_le_bytes()).collect();
        assert_eq!(ids_sha256(ids), sha256(&raw));
        assert_eq!(hex(&ids_sha256(ids)), snapshot);
        assert_eq!(hex(&anchor(ids).digest()), token_digest);
        assert_ne!(ids_sha256(ids), anchor(ids).digest());
    }
    let rare = [49_151, 49_152, 70_000, u32::MAX, 42];
    let check = |ids: &[u32], expected: &str| assert_eq!(hex(&anchor(ids).digest()), expected);
    check(
        &[1],
        "ad128707d95f6200f7f0952a41cb63b04c93ad53fcdb4dcfbc172fdaa17311ee",
    );
    check(
        &[2, 1],
        "cf7b85ecd0ab1a261a8cb2231882b9c793c0c06b1e2d4691c205faf2d1e300df",
    );
    check(
        &rare,
        "425b373019a2a09cbe9fd7511a8a975292249c43c9015e4e4031217457a3f6e2",
    );
    assert_ne!(anchor(&[1, 2]).digest(), anchor(&[2, 1]).digest());
}

#[test]
fn checkpoint_boundaries_and_non_consuming_forks() {
    for n in 0..=200 {
        let prefix = (0..n).collect::<Vec<_>>();
        let parent = anchor(&prefix);
        let before = parent.digest();
        let fork = |suffix: &[u32]| {
            let mut child = parent.clone();
            let mut tokens = prefix.clone();
            for &id in suffix {
                child.push(id);
                tokens.push(id);
                let digest = child.digest();
                assert_eq!(digest, child.digest());
                assert_eq!(digest, anchor(&tokens).digest());
            }
            child.digest()
        };
        assert_ne!(fork(&[1000, 2000]), fork(&[9, 8, 7, 6]));
        assert_eq!(parent.digest(), before);
        assert_eq!(parent.digest(), anchor(&prefix).digest());
        assert_ne!(before, fork(&[1, 2]));
        let expected = match n {
            3 => "30b1ebd2434d2e9ea51b2c2f7070f4ff61dbf673d8510d989acf4cddc025c553",
            15 => "6faced2fda2e9341405fa104f00a476aa0410a70c6196d555b74fffd96d918aa",
            16 => "79e18dc139f796c942838d242b69dc2091f6481b1abd754d51df2eef04cd5876",
            17 => "df2ec231e9be657fb3f010f7a15f7fe2196a87ab8df393c61acda63687bfdb57",
            31 => "f249c9db3197bff3f408b1f6ad9f78eb8ec96ba2b2f67a46cf7c54bf6f3f28df",
            32 => "25865a61f18c8d557288d563b3e2044294684c04c62ceae4f17604236b23a9e7",
            33 => "60f4cb6072febb0fddb618ee0150d8b4b2a086f01c9be1935e31159941ff2691",
            _ => continue,
        };
        let ids = (100..100 + n).collect::<Vec<_>>();
        assert_eq!(hex(&anchor(&ids).digest()), expected, "{n} ids");
    }
}
