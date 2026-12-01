"""FrodoKEM-1344-AES key generation and encapsulation, written from the specification
(the FrodoKEM standard proposal: the salted, non-ephemeral kind), for the vectors of
part_list_vectors.py. It shares no code with the crate or with the provider crate it
checks: AES-128 is OpenSSL's (through `cryptography`), SHAKE256 is hashlib's, and the
matrices are plain Python lists. Slow and not constant-time: for test vectors only.

    python3 frodokem_1344_aes.py <the key's 112 drawn bytes, hex> <the encapsulation's 96, hex>

prints the digests of the public key and of the encapsulation, and the shared secret:
the form of the provider's known answer in the crate's catalogue.
"""

import hashlib
import struct
from operator import mul

from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

N, NBAR = 1344, 8                    # the matrix dimensions; q = 2^16, B = 4 bits an entry
CDF = (9142, 23462, 30338, 32361, 32725, 32765, 32767)   # the error distribution's table
LEN_S, LEN_SEED_SE, LEN_Z, LEN_SEED_A, LEN_K, LEN_MU, LEN_SALT = 32, 64, 16, 16, 32, 32, 64


def shake(data, length):
    return hashlib.shake_256(data).digest(length)


def gen_a(seed_a):
    """The public matrix: row i, columns j..j+7 are AES-128(seed_a, i || j || 0...)."""
    blocks = b"".join(struct.pack("<HH12x", i, j) for i in range(N) for j in range(0, N, 8))
    aes = Cipher(algorithms.AES(seed_a), modes.ECB()).encryptor()
    words = struct.unpack("<%dH" % (N * N), aes.update(blocks) + aes.finalize())
    return [words[i * N:(i + 1) * N] for i in range(N)]


def sample_matrix(r, rows, cols):
    """One entry from each 16 bits: the low bit is the sign, the rest picks the size."""
    def entry(word):
        size = sum((word >> 1) > bound for bound in CDF)
        return (-size if word & 1 else size) & 0xFFFF
    words = struct.unpack("<%dH" % (rows * cols), r)
    return [[entry(words[i * cols + j]) for j in range(cols)] for i in range(rows)]


def pack(matrix):
    return b"".join(struct.pack(">%dH" % len(row), *row) for row in matrix)


def unpack(data, rows, cols):
    words = struct.unpack(">%dH" % (rows * cols), data)
    return [words[i * cols:(i + 1) * cols] for i in range(rows)]


def generate_key(randomness):
    """(public key, private key) from s || seedSE || z."""
    s, seed_se, z = randomness[:32], randomness[32:96], randomness[96:112]
    seed_a = shake(z, LEN_SEED_A)
    a = gen_a(seed_a)
    r = shake(b"\x5f" + seed_se, 2 * N * NBAR * 2)
    s_t = sample_matrix(r[:N * NBAR * 2], NBAR, N)
    e = sample_matrix(r[N * NBAR * 2:], N, NBAR)
    b = pack([[(sum(map(mul, a[i], s_t[j])) + e[i][j]) & 0xFFFF for j in range(NBAR)] for i in range(N)])
    public_key = seed_a + b
    s_bytes = b"".join(struct.pack("<%dH" % N, *row) for row in s_t)
    return public_key, s + public_key + s_bytes + shake(public_key, 32)


def encapsulate(public_key, mu, salt):
    """(encapsulation, shared secret) for the message `mu` and the salt."""
    seed_a, b = public_key[:LEN_SEED_A], public_key[LEN_SEED_A:]
    seeds = shake(shake(public_key, 32) + mu + salt, LEN_SEED_SE + LEN_K)
    seed_se, k = seeds[:LEN_SEED_SE], seeds[LEN_SEED_SE:]
    r = shake(b"\x96" + seed_se, (2 * NBAR * N + NBAR * NBAR) * 2)
    s_p = sample_matrix(r[:NBAR * N * 2], NBAR, N)
    e_p = sample_matrix(r[NBAR * N * 2:2 * NBAR * N * 2], NBAR, N)
    e_pp = sample_matrix(r[2 * NBAR * N * 2:], NBAR, NBAR)
    a_columns = list(zip(*gen_a(seed_a)))
    c1 = pack([[(sum(map(mul, s_p[i], a_columns[j])) + e_p[i][j]) & 0xFFFF for j in range(N)]
               for i in range(NBAR)])
    b_columns = list(zip(*unpack(b, N, NBAR)))
    bits = int.from_bytes(mu, "little")   # 4 bits of the message an entry, low bits first
    c2 = pack([[(sum(map(mul, s_p[i], b_columns[j])) + e_pp[i][j]
                 + (((bits >> ((i * NBAR + j) * 4)) & 0xF) << 12)) & 0xFFFF for j in range(NBAR)]
               for i in range(NBAR)])
    return c1 + c2 + salt, shake(c1 + c2 + salt + k, 32)


if __name__ == "__main__":
    import sys

    key_draw, encapsulation_draw = (bytes.fromhex(arg) for arg in sys.argv[1:3])
    made_key, _ = generate_key(key_draw)
    made_encapsulation, made_secret = encapsulate(made_key, encapsulation_draw[:32], encapsulation_draw[32:])
    print("public key, SHA3-256:   ", hashlib.sha3_256(made_key).hexdigest())
    print("encapsulation, SHA3-256:", hashlib.sha3_256(made_encapsulation).hexdigest())
    print("shared secret:          ", made_secret.hex())
