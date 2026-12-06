"""Static checks on boundary contracts; run from the source root. No vault or key I/O."""
from pathlib import Path
import re
import unittest


def text(p):
    return Path(p).read_text()


def section(p, begin, end):
    return text(p).split(begin, 1)[1].split(end, 1)[0]


class BoundaryContracts(unittest.TestCase):
    def test_socket_cleanup_checks_what_it_unlinks(self):
        bind = section("hosts/node/src/door.rs", "fn bind(at:", "/// The call's id")
        # Comparing two source paths is sufficient here: no regular file should ever be unlinked in the fixture.
        before, unlink, _ = bind.partition("std::fs::remove_file(at)")
        self.assertTrue(not unlink or "is_socket()" in before,
                        "unlink after a failed connect, without checking the file is a socket")

    def test_default_self_host_has_an_independently_supplied_recovery_root(self):
        default = section("core/core-gate/src/open.rs", "impl Default for OpenExtra", "/// [`OpenArgs`] with")
        root = section("core/core-gate/src/open/rooting.rs", "let recovery_keys = match", "let ks = &gate.keystore;")
        host = section("hosts/node/src/lib.rs", "let gate = OpenArgs::new", ".open()?")
        self.assertFalse("recovery_root: RecoveryRoot::MadeHere" in default and
                         re.search(r"RecoveryRoot::MadeHere\)\s*=>\s*Some\(\(ks.generate\(\), ks.generate\(\)", root) and
                         ".recovery_root(" not in host,
                         "both recovery factors are generated in the primary keystore; host supplies no independent kit")

    def test_open_ask_hook_reads_fields_the_gate_returns(self):
        ty = section("core/core-gate-bodies/src/core_body/checkin.rs", "pub struct OpenAskSeen {", "\n}")
        fields = set(re.findall(r"pub (\w+):", ty))
        printed = section("hosts/node/src/hook.rs", 'for ask in asks["output"]', 'Err(e)')
        used = set(re.findall(r'ask\["(\w+)"\]', printed))
        self.assertEqual(sorted(used - fields), [], "hook reads fields absent from every open ask")

    def test_legacy_archive_identity_has_a_success_path(self):
        body = section("import/old/src/identity.rs", "fn kept_genesis(", "\n}").split("{",1)[1].strip()
        self.assertFalse(body.startswith("Err(ImportRefusal::NotCheckedYet") and "Ok(" not in body,
                         "all otherwise matching archives stop at the not-implemented arm")

if __name__ == "__main__":
    unittest.main()
