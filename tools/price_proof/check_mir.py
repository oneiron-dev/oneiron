#!/usr/bin/env python3
"""Verify one crate's tests/*_mir target with the pinned Linux Anneal toolchain.

    python3 -I tools/price_proof/check_mir.py leaves/leaf-keystore/tests/presence_mir [--work DIR] [--out DIR] [--faults]

target.toml names a production module under the crate's src, the selected function,
shared Lean lemmas, and literal faults. Staging copies the entire Rust module unless
'item' pins the exact signature of one free function over primitive types.
"""
import argparse
from functools import partial
import json
from pathlib import Path
import re
import shutil
import sys
import tempfile
import tomllib

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent)]
from rust_workspace import mask_rust, matching_close
from wave7 import check as wave

check = wave.check


def select_item(text, signature):
    code = mask_rust(text)
    # Reject imports or declarations that could change a primitive's meaning.
    declarations = r"\b(?:use\s+[^;]*;|(?:type|mod|struct|enum|union|trait|fn|const|static)\s+\w+|macro_rules!\s*\w+)"
    for item in re.findall(declarations, code):
        if re.search(r"\*|macro_rules|\b(?:u\d+|i\d+|usize|isize|bool|Option|Result|Some|None|Ok|Err)\b", item):
            raise check.NotChecked(f"ambiguous standalone name in {item}")
    found = list(re.finditer(rf"^{re.escape(signature)}$", code, re.M))
    if len(found) != 1 or not re.fullmatch(r"(?:pub )?fn \w+\(.*\).* \{", signature):
        raise check.NotChecked(f"expected one top-level function: {signature}")
    start, end = found[0].span()
    if code[:start].rstrip().endswith("]") or code[:start].count("{") != code[:start].count("}"):
        raise check.NotChecked(f"attributed or nested item: {signature}")
    end = matching_close(code, end - 1)
    if code[end] != "}":
        raise check.NotChecked(f"unfinished item: {signature}")
    return text[start:end + 1] + "\n"


class Run(wave.Run):
    """Use Wave 7's receipt checks, including the distinction between a Lean refusal and a timeout."""

    def __init__(self, target, work, name, copied):
        self.name, self.work = name, work
        self.function, lemmas = check.PROOFS[name]
        module = check.module_of(self.function)
        self.folder = Path(tempfile.mkdtemp(prefix=f"{name}-", dir=work / "runs"))
        src, proof = self.folder / "src", self.folder / "proof"
        src.mkdir()
        proof.mkdir()
        (src / "lib.rs").write_text(f"pub mod {module};\n")
        self.source = src / f"{module}.rs"
        self.source.write_text(copied)
        sources = []
        for part in ["Spec", *lemmas, "Steps", "Proof"]:
            folder = HERE if part in lemmas else target
            shutil.copy(folder / f"{part}.lean", proof)
            role = "specification" if part == "Spec" else "proof"
            sources.append({"module": part, "path": f"{part}.lean", "role": role})
        request = {
            "schema_version": 1,
            "compilation": {"source_root": "src", "crate_root": "lib.rs", "crate_name": "crate_checks",
                            "edition": "2024", "source_files": ["lib.rs", self.source.name]},
            "scope": {"kind": "selected_unit", "roots": [self.function]},
            "proof": {"source_root": "proof", "sources": sources},
        }
        (self.folder / "request.json").write_text(json.dumps(request, indent=1))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("target", type=Path)
    args = parser.parse_args(sys.argv[1:2])
    target = args.target.resolve()
    if target.parent.name != "tests" or not re.fullmatch(r"\w+_mir", target.name):
        parser.error("expected tests/<name>_mir")
    config = tomllib.loads((target / "target.toml").read_text())
    src = target.parent.parent / "src"
    source = (src / config["source"]).resolve().relative_to(src)
    module = check.module_of(config["root"])
    if module != source.stem or not module.isidentifier() or source.suffix != ".rs":
        parser.error("root module must match the Rust filename")
    lemmas = config["lemmas"]
    if not all(name.isidentifier() and name not in {"Spec", "Steps", "Proof", "Captured", "Expected"} for name in lemmas):
        parser.error("expected only shared Lean module names")
    faults = [(target.name, fault["name"], fault["before"], fault["after"]) for fault in config["fault"]]
    if not faults or any(not before or before == after for _, _, before, after in faults):
        parser.error("expected at least one literal negative control")
    # check.py normalizes the labels when writing receipts to --out.
    labels = {re.sub("[^a-z0-9]+", "-", name.lower()) for _, name, _, _ in faults}
    if len(labels) != len(faults) or labels & {"", "-"}:
        parser.error("negative controls need distinct, nonempty receipt names")

    def copy_items(tree, _module):
        text = (tree / src.relative_to(HERE.parent.parent) / source).read_text()
        return select_item(text, config["item"]) if "item" in config else text

    del sys.argv[1]
    check.__doc__ = __doc__
    check.PROOFS = {target.name: (config["root"], lemmas)}
    check.FAULTS = faults
    check.Run, check.copy_items = partial(Run, target), copy_items
    return check.main()


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (check.NotChecked, KeyError, OSError, ValueError) as why:
        print(f"NOT CHECKED  {why}", file=sys.stderr)
        sys.exit(2)
