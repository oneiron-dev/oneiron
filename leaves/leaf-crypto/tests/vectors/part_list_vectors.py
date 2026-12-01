"""Independent generator for tests/vectors/part_list_vectors.json: one fixed-randomness
vector per list of the encryption switch's drill.

  A   X25519, ML-KEM-1024, written as exchange 0x0101 (its own combiner)
  F   A with FrodoKEM-1344-AES    H   A with HQC-5    FH   A with both
      (written as exchange 0x0110, the list form, with the combiner for any number of
      parts: the adaptive switch, version 2, part 4)

It shares no code with the crate. It is written from the crate's documented format
and uses other implementations: OpenSSL through `cryptography` for X25519, for
ML-KEM-1024 (the key from its seed, and the decapsulation), for AES-256-GCM and for
ChaCha20-Poly1305; hashlib for SHA3-256, SHA-256 and SHAKE256; HKDF and HChaCha20 are
written out below; FrodoKEM-1344-AES is frodokem_1344_aes.py beside this file,
written from the specification.

WHAT IT WORKS OUT ITSELF: every fixed draw; the recipient's X25519, ML-KEM-1024 and
FrodoKEM-1344-AES keys; the X25519 and the FrodoKEM encapsulation and secret; the
ML-KEM-1024 secret (by decapsulating); the canonical header of both forms; both
combiners; the key schedule; the payload cipher.

WHAT IT IS HANDED (part_list_inputs.json, printed by the crate's own providers under
the same fixed draws), because no second implementation was at hand: the ML-KEM-1024
encapsulation for the fixed `m` (checked here: OpenSSL must decapsulate it), and for
HQC-5 the public key, the encapsulation and the part's secret. So these vectors are
independent for everything the list form adds (the framing, the combiner, the loop's
order), for X25519 and for FrodoKEM, and they are NOT an independent check of HQC.

How it was run (Python 3.14, cryptography 50.0.2 over OpenSSL 3.6.5), in this folder:

    cargo test -p leaf-crypto --test capsule_parts -- --ignored --nocapture --exact \
        sealing::print_the_inputs_of_the_part_list_vectors | grep '^{' > part_list_inputs.json
    python3 part_list_vectors.py > part_list_vectors.json
"""

import hashlib
import hmac
import json
import os
import struct

from cryptography.hazmat.primitives.asymmetric import mlkem
from cryptography.hazmat.primitives.asymmetric.x25519 import X25519PrivateKey, X25519PublicKey
from cryptography.hazmat.primitives.ciphers.aead import AESGCM, ChaCha20Poly1305

import frodokem_1344_aes

PLAINTEXT = b"a 256-bit data key would go here"
KEY_ID, RECIPIENT, VAULT = b"recipient-key-1", b"escrow-e", b"vault-1"
PURPOSE, EPOCH, CLASS = 10, 5, 1  # escrow recipient; the object epoch; kept for years
XCHACHA20POLY1305, AES256GCM = 1, 2
X25519, ML_KEM_1024, FRODO_KEM_1344_AES, HQC_5 = 0x0301, 0x0302, 0x0303, 0x0304
NAMES = {X25519: "x25519", ML_KEM_1024: "ml-kem-1024",
         FRODO_KEM_1344_AES: "frodokem-1344-aes", HQC_5: "hqc-5"}

HERE = os.path.dirname(os.path.abspath(__file__))
with open(os.path.join(HERE, "part_list_inputs.json")) as handed_file:
    HANDED = {name: {field: bytes.fromhex(value) for field, value in row.items()}
              for name, row in json.load(handed_file).items()}


def draw(label, length):
    """The vectors' randomness: the first bytes of SHAKE256 over a label."""
    return hashlib.shake_256(b"leaf-crypto/tests/capsule_parts/fixed-draw" + label.encode()).digest(length)


def sha3(data):
    return hashlib.sha3_256(data).digest()


def hkdf_sha256(salt, ikm, info, length=32):
    prk = hmac.new(salt, ikm, hashlib.sha256).digest()
    out, block, i = b"", b"", 1
    while len(out) < length:
        block = hmac.new(prk, block + info + bytes([i]), hashlib.sha256).digest()
        out += block
        i += 1
    return out[:length]


def hchacha20(key, nonce16):
    x = list(struct.unpack("<16I", b"expand 32-byte k" + key + nonce16))

    def rotl(v, n):
        return ((v << n) & 0xFFFFFFFF) | (v >> (32 - n))

    def quarter(a, b, c, d):
        x[a] = (x[a] + x[b]) & 0xFFFFFFFF; x[d] = rotl(x[d] ^ x[a], 16)
        x[c] = (x[c] + x[d]) & 0xFFFFFFFF; x[b] = rotl(x[b] ^ x[c], 12)
        x[a] = (x[a] + x[b]) & 0xFFFFFFFF; x[d] = rotl(x[d] ^ x[a], 8)
        x[c] = (x[c] + x[d]) & 0xFFFFFFFF; x[b] = rotl(x[b] ^ x[c], 7)

    for _ in range(10):
        quarter(0, 4, 8, 12); quarter(1, 5, 9, 13); quarter(2, 6, 10, 14); quarter(3, 7, 11, 15)
        quarter(0, 5, 10, 15); quarter(1, 6, 11, 12); quarter(2, 7, 8, 13); quarter(3, 4, 9, 14)
    return struct.pack("<8I", *(x[0:4] + x[12:16]))


def aead(suite, key, nonce, plaintext, aad):
    if suite == AES256GCM:
        return AESGCM(key).encrypt(nonce, plaintext, aad)
    subkey = hchacha20(key, nonce[:16])
    return ChaCha20Poly1305(subkey).encrypt(b"\x00" * 4 + nonce[16:], plaintext, aad)


def lp8(data):
    return bytes([len(data)]) + data


# The recipient: one key per algorithm, each from the fixed draw of its name.
x25519_secret = X25519PrivateKey.from_private_bytes(draw("vector key x25519", 32))
ml_kem_secret = mlkem.MLKEM1024PrivateKey.from_seed_bytes(draw("vector key ml-kem-1024", 64))
PUBLIC = {
    X25519: x25519_secret.public_key().public_bytes_raw(),
    ML_KEM_1024: ml_kem_secret.public_key().public_bytes_raw(),
    FRODO_KEM_1344_AES: frodokem_1344_aes.generate_key(draw("vector key frodokem-1344-aes", 112))[0],
    HQC_5: HANDED["hqc-5"]["public_key"],
}

# Each part's encapsulation and secret under the fixed draw of its name.
ephemeral = X25519PrivateKey.from_private_bytes(draw("vector encapsulation x25519", 32))
ml_kem_encapsulation = HANDED["ml-kem-1024"]["encapsulation"]
frodo_draw = draw("vector encapsulation frodokem-1344-aes", 96)  # the message, then the salt
SEALED = {
    X25519: (ephemeral.public_key().public_bytes_raw(),
             ephemeral.exchange(X25519PublicKey.from_public_bytes(PUBLIC[X25519]))),
    ML_KEM_1024: (ml_kem_encapsulation, ml_kem_secret.decapsulate(ml_kem_encapsulation)),
    FRODO_KEM_1344_AES: frodokem_1344_aes.encapsulate(PUBLIC[FRODO_KEM_1344_AES], frodo_draw[:32], frodo_draw[32:]),
    HQC_5: (HANDED["hqc-5"]["encapsulation"], HANDED["hqc-5"]["shared_secret"]),
}
assert x25519_secret.exchange(X25519PublicKey.from_public_bytes(SEALED[X25519][0])) == SEALED[X25519][1]


def field(data):
    """A field of the list form's transcript: its length as a big-endian u64, then it."""
    return struct.pack(">Q", len(data)) + data


def combine_list(parts):
    transcript = field(b"oneiron-crypto/kem-part-list-v1") + field(bytes([len(parts)]))
    for algorithm in parts:
        encapsulation, secret = SEALED[algorithm]
        transcript += field(struct.pack(">H", algorithm)) + field(secret)
        transcript += field(encapsulation) + field(PUBLIC[algorithm])
    transcript += field(bytes([CLASS])) + field(struct.pack(">H", PURPOSE))
    transcript += field(VAULT) + field(RECIPIENT) + field(struct.pack(">Q", EPOCH))
    return sha3(transcript)


def combine_pair():
    (ct_x, ss_x), (ct_m, ss_m) = SEALED[X25519], SEALED[ML_KEM_1024]
    return sha3(ss_m + ss_x + ct_m + ct_x + PUBLIC[ML_KEM_1024] + PUBLIC[X25519]
                + b"oneiron-crypto/kem-x25519-mlkem1024-v1")


def capsule_list(parts):
    body = b""
    for algorithm in parts:
        encapsulation = SEALED[algorithm][0]
        reference = sha3(PUBLIC[algorithm])[:16]  # a stand-in for a key record's reference
        body += struct.pack(">H", algorithm) + reference + struct.pack(">I", len(encapsulation)) + encapsulation
    return struct.pack(">HBBI", 0x0110, CLASS, len(parts), len(body)) + body


def vector(name, suite, parts):
    salt = draw("vector salt " + name, 32)
    nonce = draw("vector nonce " + name, 24 if suite == XCHACHA20POLY1305 else 12)
    if parts is None:  # exchange 0x0101: the pair's own bytes and combiner
        capsule = struct.pack(">H", 0x0101) + SEALED[X25519][0] + SEALED[ML_KEM_1024][0]
        wrap_secret = combine_pair()
    else:
        capsule, wrap_secret = capsule_list(parts), combine_list(parts)
    header = b"ONEV" + struct.pack(">HHBHQ", 1, suite, 6, PURPOSE, EPOCH)
    header += lp8(KEY_ID) + lp8(RECIPIENT) + lp8(VAULT) + b"\x01" + salt
    header += capsule + nonce + struct.pack(">I", len(PLAINTEXT) + 16)
    key = hkdf_sha256(salt, wrap_secret, b"oneiron-crypto/v1/aead-key" + header)
    ciphertext = aead(suite, key, nonce, PLAINTEXT, header)
    return {
        "suite": suite,
        "parts": [NAMES[p] for p in (parts or [X25519, ML_KEM_1024])],
        "wrap_secret": wrap_secret.hex(),
        "payload_key": key.hex(),
        "header_sha3_256": sha3(header).hex(),
        "ciphertext": ciphertext.hex(),
        "envelope_len": len(header) + len(ciphertext),
        "envelope_sha3_256": sha3(header + ciphertext).hex(),
    }


print(json.dumps({
    "made_by": "part_list_vectors.py in this folder; the secrets here are test data",
    "recipient": {
        "x25519_public_key": PUBLIC[X25519].hex(),
        "ml_kem_1024_public_key_sha3_256": sha3(PUBLIC[ML_KEM_1024]).hex(),
        "frodokem_1344_aes_public_key_sha3_256": sha3(PUBLIC[FRODO_KEM_1344_AES]).hex(),
    },
    "vectors": {
        "A": vector("A", XCHACHA20POLY1305, None),
        "F": vector("F", AES256GCM, [X25519, ML_KEM_1024, FRODO_KEM_1344_AES]),
        "H": vector("H", AES256GCM, [X25519, ML_KEM_1024, HQC_5]),
        "FH": vector("FH", XCHACHA20POLY1305, [X25519, ML_KEM_1024, FRODO_KEM_1344_AES, HQC_5]),
    },
}, indent=1))
