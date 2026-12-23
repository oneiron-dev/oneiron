#!/usr/bin/env python3
"""Build the QuickJS component of Code Mode from source. Installs nothing; fetches one hash-pinned archive.

Needs WASI_SDK_PATH (wasi-sdk 27), wit-bindgen 0.46.0, wasm-tools 1.239.0 and cargo.
Writes quickjs-first-party.wasm, manifest.json, code-run.wit and LICENSE to --out.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import urllib.request

HERE = Path(__file__).resolve().parent
URL = "https://bellard.org/quickjs/quickjs-2025-09-13-2.tar.xz"
SOURCE_SHA256 = "996c6b5018fc955ad4d06426d0e9cb713685a00c825aa5c0418bd53f7df8b0b4"
WIT = HERE / "artifacts/code-run.wit"
DENIED = ["fd_write", "fd_read", "fd_close", "fd_seek", "fd_fdstat_get", "environ_sizes_get", "environ_get",
          "args_sizes_get", "args_get", "clock_time_get", "random_get", "proc_exit"]


def run(args, **kwargs):
    return subprocess.run([str(v) for v in args], check=True, **kwargs)


def said(args):
    return run(args, capture_output=True, text=True).stdout


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def c_string(name, data):
    """A numeric C initializer: independent of encoding and quoting."""
    return f"static const char {name}[] = {{{','.join(str(v) for v in data)},0}};\n"


def patch_source(source):
    """No ambient clock or zone is left in the interpreter, not even in JS_NewContext."""
    quickjs = (source / "quickjs.c").read_text()
    zone = "static int getTimezoneOffset(int64_t time)"
    start = quickjs.index("{", quickjs.index(zone))
    end, depth = start + 1, 1
    while depth:
        depth += (quickjs[end] == "{") - (quickjs[end] == "}")
        end += 1
    quickjs = quickjs[:start] + "{\n    (void)time; return 0; /* host clock, UTC only */\n}" + quickjs[end:]
    quickjs = quickjs.replace("gettimeofday(", "oneiron_gettimeofday(")
    quickjs = quickjs.replace('#include "quickjs.h"', '#include "quickjs.h"\nextern int oneiron_gettimeofday(struct timeval *, void *);')
    (source / "quickjs.c").write_text(quickjs)
    # This dtoa release includes setjmp.h and never uses it; WASI rejects the header.
    dtoa = (source / "dtoa.c").read_text()
    left = dtoa.replace("#include <setjmp.h>", "")
    if dtoa.count("#include <setjmp.h>") != 1 or re.search(r"\b(?:setjmp|longjmp|jmp_buf)\b", left):
        raise SystemExit("unexpected dtoa setjmp dependency")
    (source / "dtoa.c").write_text(left)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=HERE.parent.parent / "target/code-run-quickjs")
    parser.add_argument("--source", type=Path, help="the pinned source archive; without it, it is fetched")
    args = parser.parse_args()
    sdk = Path(os.environ.get("WASI_SDK_PATH", ""))
    if not (sdk / "bin/clang").is_file():
        parser.error("missing WASI_SDK_PATH/bin/clang (wasi-sdk 27)")
    versions = {"clang": said([sdk / "bin/clang", "--version"]).partition("\n")[0]}
    for tool, version in [("wit-bindgen", "0.46.0"), ("wasm-tools", "1.239.0")]:
        versions[tool] = said([tool, "--version"]).strip()
        if versions[tool].split()[1] != version:
            parser.error(f"expected {tool} {version}, got {versions[tool]}")
    out = args.out.resolve()
    stage = out / "stage"
    stage.mkdir(parents=True, exist_ok=True)
    archive = args.source or stage / "quickjs.tar.xz"
    if not archive.exists():
        with urllib.request.urlopen(URL) as response:
            archive.write_bytes(response.read())
    if sha(archive) != SOURCE_SHA256:
        parser.error("QuickJS source SHA-256 mismatch")
    with tarfile.open(archive, "r:xz") as tar:
        tar.extractall(stage, filter="data")
    source = stage / "quickjs-2025-09-13"
    patch_source(source)

    # The first-party guest streams no proposals, and the catalog's `ask` row owns the `ask` global. The one export
    # beside run-step is the build's: the snapshot below boots the guest through it. The host never calls it.
    wit = re.sub(r"    // @js (?:oneiron\.propose\.[^\n]*|ask)\n    import [^;]+;\n", "", WIT.read_text())
    wit = wit.replace("    export run-step:", "    export wizer-initialize: func();\n    export run-step:")
    (stage / "code-run.wit").write_text(wit)
    run(["wit-bindgen", "c", "--world", "guest", "--out-dir", stage, stage / "code-run.wit"])
    run(["python3", HERE / "generate_bridge.py", HERE / "host-sdk.mjs", stage / "bridge.h"])
    # The bundled helpers are plain JS inside the same closure, before the bootstrap that installs them.
    sdk_js = (HERE / "host-sdk.mjs").read_text().replace("export function createHostSdk", "function createHostSdk")
    helpers = "".join("\n" + (HERE / name).read_text() for name in ["reader_forks.js", "diff.js"])
    bootstrap = "(() => {\n" + sdk_js + helpers + "\nreturn " + (HERE / "bootstrap.js").read_text() + "\n})();"
    (stage / "bootstrap.h").write_text(c_string("bootstrap", bootstrap.encode()))
    (stage / "loader.h").write_text(c_string("loader", (HERE / "loader.js").read_bytes()))

    core, plain, booted = stage / "guest.core.wasm", stage / "guest.wasm", stage / "booted.wasm"
    run([sdk / "bin/clang", f"--sysroot={sdk / 'share/wasi-sysroot'}", "-O2", "-DNDEBUG", "-DEMSCRIPTEN",
         '-DCONFIG_VERSION="2025-09-13"', "-fwrapv", "-ffunction-sections", "-fdata-sections", "-mexec-model=reactor",
         "-nostartfiles", "-Wl,--no-entry", "-Wl,--gc-sections", "-Wl,-z,stack-size=524288",
         "-Wl,--initial-memory=2097152", "-Wl,--max-memory=33554432", f"-I{source}", f"-I{stage}",
         *[f"-Wl,--wrap=__wasi_{name}" for name in DENIED],
         HERE / "guest.c", HERE / "libc_denials.c", stage / "guest.c", stage / "guest_component_type.o",
         *[source / name for name in ["quickjs.c", "dtoa.c", "libregexp.c", "libunicode.c", "cutils.c"]],
         "-lm", "-o", core])
    # No WASI adapter is used: any ambient import is a build failure.
    ambient = set(re.findall(r'\(import "([^"]+)"', said(["wasm-tools", "print", core]))) - {"$root"}
    if ambient:
        raise SystemExit(f"refusing ambient core imports: {ambient}")
    run(["wasm-tools", "component", "new", core, "-o", plain])
    run(["cargo", "run", "--release", "--locked", "--manifest-path", HERE / "snapshot/Cargo.toml", "--", plain, booted],
        env={**os.environ, "CARGO_TARGET_DIR": str(stage / "cargo")})
    component = out / "quickjs-first-party.wasm"
    run(["wasm-tools", "strip", "--all", booted, "-o", component])
    run(["wasm-tools", "validate", component])

    shutil.copyfile(source / "LICENSE", out / "LICENSE")
    shutil.copyfile(WIT, out / "code-run.wit")
    names = ["guest.c", "libc_denials.c", "bootstrap.js", "reader_forks.js", "diff.js", "loader.js", "loader-verbs.txt", "host-sdk.mjs",
             "generate_bridge.py", "build.py", "snapshot/Cargo.toml", "snapshot/Cargo.lock", "snapshot/src/main.rs"]
    manifest = {
        "schema_version": 2, "component_name": "oneiron.plain-js.quickjs-component",
        "world": "oneiron:code-run/guest@1.0.0", "engine": "quickjs-2025-09-13-2", "upstream_url": URL,
        "upstream_sha256": SOURCE_SHA256, "toolchain": versions, "patched_quickjs_sha256": sha(source / "quickjs.c"),
        "patched_dtoa_sha256": sha(source / "dtoa.c"), "wit_sha256": sha(WIT),
        "sources": {name: sha(HERE / name) for name in names},
        "artifacts": {"first-party": {"file": component.name, "sha256": sha(component), "bytes": component.stat().st_size}},
    }
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    print(out / "manifest.json")


if __name__ == "__main__":
    main()
