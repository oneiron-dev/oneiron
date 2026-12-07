"""THE INSIDE LANDING'S MERGED-TREE CHECK IS NOT AN INDEPENDENT BUILD (after t2-12).
The outside landing builds the merged tree (`cargo build --workspace --all-targets`, land_row.sh:47-52) and runs
DIRECTION's guard before the push. The inside landing runs only the incoming row's receipt command on the merged tree
(packs/pack-program/src/land.sh:166-183). Two heads that each build, plus a row whose own smoke command is green on both,
can merge into a workspace that does not build, and the inside landing publishes it (the fault of PAGE 14:09/14:55).
This test uses the real program.run receipt and the real program.land in a scratch vault and a scratch repository whose
`mini/` is a tiny cargo workspace: the target renamed `corex::value` to `corex::amount`, the row adds a workspace member
`uses` that calls `corex::value`, and the row's smoke command checks only `corex`; every tree passes the smoke, the merged
workspace does not build. The test landing is expected to be refused for a tree that fails the independent build; on this
head it lands, and the test then fails naming the compiler's line. No vault, remote (a bare file repository) or key is
the lane's; the cargo target dirs live under the test's scratch folder.
"""
import importlib.util, json, os, shutil, subprocess, time, unittest
from pathlib import Path

def landing_module():
    here = Path(__file__).resolve()
    for parent in here.parents:
        f = parent / 'tools' / 'review' / 'test_team_landing.py'
        if f.exists():
            spec = importlib.util.spec_from_file_location('teamlanding', f)
            m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m); return m
    tree = os.environ.get('ONEIRON_TREE')
    if tree:
        f = Path(tree) / 'tools' / 'review' / 'test_team_landing.py'
        spec = importlib.util.spec_from_file_location('teamlanding', f)
        m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m); return m
    raise SystemExit('no tools/review/test_team_landing.py: set ONEIRON_TREE to the tree')

m = landing_module()

class GuardBuild(m.Landing):
    def test_the_inside_landing_does_not_publish_a_merged_tree_that_fails_the_workspace_build(self):
        (self.d / 'push-refuse').unlink()  # the bare file remote accepts the landing's push (the shim only forwards it)
        cargo = os.environ.get('CARGO') or shutil.which('cargo') or str(Path.home() / '.cargo' / 'bin' / 'cargo')
        self.assertTrue(os.access(cargo, os.X_OK), 'no cargo at %r: the booking names one' % cargo)
        cbin = str(Path(cargo).resolve().parent)
        home = str(Path.home())
        rustup = Path(os.environ.get('RUSTUP_HOME') or (home + '/.rustup'))
        cargo_home = Path(os.environ.get('CARGO_HOME') or (home + '/.cargo'))
        tool = {'RUSTUP_HOME': str(rustup), 'CARGO_HOME': str(cargo_home)} if rustup.is_dir() else {}
        def toolenv(path=None):
            e = dict(tool, CARGO_BUILD_JOBS='5', RUST_TEST_THREADS='2'); e['PATH'] = (path + ':/usr/bin:/bin') if path else '/usr/bin:/bin'; return e
        mini = self.repo / 'mini'
        def write(rel, text):
            p = mini / rel; p.parent.mkdir(parents=True, exist_ok=True); p.write_text(text)
        write('.gitignore', '/Cargo.lock\n/target/\n')
        write('Cargo.toml', '[workspace]\nresolver = "2"\nmembers = ["corex", "app"]\n')
        write('corex/Cargo.toml', '[package]\nname = "corex"\nversion = "0.1.0"\nedition = "2021"\n')
        write('corex/src/lib.rs', 'pub fn value() -> u32 { 1 }\n')
        write('app/Cargo.toml', '[package]\nname = "app"\nversion = "0.1.0"\nedition = "2021"\n\n[dependencies]\ncorex = { path = "../corex" }\n')
        write('app/src/main.rs', 'fn main() { println!("{}", corex::value()); }\n')
        write('smoke.sh', '#!/bin/sh\nset -e\ncd mini\n"$CARGO" check -q --offline -p corex\necho \'smoke passed\'\n')
        (mini / 'smoke.sh').chmod(0o755)
        base = self.commit('the tiny workspace')
        self.git('push', '-q', str(self.remote), 'main')
        env = dict(toolenv(cbin), HOME=str(self.d), CARGO_NET_OFFLINE='true')
        def build(wt, label):
            e = dict(env); e['CARGO_TARGET_DIR'] = str(self.d / ('cargo-' + label))
            return subprocess.run([cargo, 'build', '--workspace', '--all-targets', '--manifest-path', 'mini/Cargo.toml'],
                                  cwd=wt, env=e, capture_output=True, text=True, timeout=600)
        # the target: corex::value renamed to amount, its one caller updated; the target builds
        self.git('checkout', '-q', 'main')
        (mini / 'corex/src/lib.rs').write_text('pub fn amount() -> u32 { 2 }\n')
        (mini / 'app/src/main.rs').write_text('fn main() { println!("{}", corex::amount()); }\n')
        target = self.commit('the target renames value to amount')
        self.git('push', '-q', str(self.remote), 'main')
        # the row: a new workspace member calls corex::value; the row's head builds
        self.git('checkout', '-q', '-b', 'row/guard', base)
        (mini / 'Cargo.toml').write_text('[workspace]\nresolver = "2"\nmembers = ["corex", "app", "uses"]\n')
        write('uses/Cargo.toml', '[package]\nname = "uses"\nversion = "0.1.0"\nedition = "2021"\n\n[dependencies]\ncorex = { path = "../corex" }\n')
        write('uses/src/lib.rs', 'pub fn plus_one() -> u32 { corex::value() + 1 }\n')
        head = self.commit('the row adds uses, which calls value')
        wt = self.worktree('guard', head)
        b1 = build(wt, 'branch'); self.assertEqual(b1.returncode, 0, 'the row head does not build (control): %s' % b1.stderr[-500:])
        twt = self.worktree('target', target)
        b2 = build(twt, 'target'); self.assertEqual(b2.returncode, 0, 'the target head does not build (control): %s' % b2.stderr[-500:])
        envpairs = [['CARGO_BUILD_JOBS', '5'], ['RUST_TEST_THREADS', '2'], ['CARGO', cargo], ['PATH', cbin + ':/usr/bin:/bin'], ['CARGO_TARGET_DIR', str(self.d / 'cargo-run')]] + [[k, v] for k, v in tool.items()]
        self.call('program.run', dict(work='w-guard', worktree=wt, command='sh mini/smoke.sh', expect='smoke passed', env=envpairs))
        run = None
        for _ in range(300):
            run = self.call('program.read', 'w-guard')
            if run['state'] != 'Running': break
            time.sleep(.1)
        self.assertEqual([run['reads'], run['commit'], run['changed']], ['done command passed', head, False], 'the row smoke receipt: %r' % run)
        self.handed_in('w-guard', 'row/guard', head)
        rc, out, err = self.call_raw('program.land', dict(work='w-guard', target='main', remote=str(self.remote), private=''))
        self.assertEqual(rc, 0, 'the landing was refused before its program: %s' % (out[:300] + err[:300]))
        last = self.landing_done('w-guard')
        main = self.git('--git-dir', str(self.remote), 'rev-parse', 'main')
        main_wt = self.worktree('merged', main)
        merged = build(main_wt, 'merged')
        uses_on_main = subprocess.run(['/usr/bin/git', '-C', str(self.repo), 'show', 'main:mini/uses/src/lib.rs'], capture_output=True, text=True)
        print('guard-build control: row head build=%d, target head build=%d, smoke=%r; landing reads=%r commit=%r; '
              'merged build exit=%d' % (b1.returncode, b2.returncode, run['reads'], last['reads'], last.get('commit'), merged.returncode))
        if last['reads'] == 'landed':
            self.assertEqual(last.get('commit'), main, 'the record names %r, not the target %s' % (last.get('commit'), main[:12]))
            self.assertEqual(uses_on_main.returncode, 0, 'the landed target does not carry the row\'s change: %r' % last)
            self.assertEqual(merged.returncode, 0,
                             'the inside landing published %s though cargo build --workspace --all-targets fails on the '
                             'merged tree (%s); land.sh ran only the row\'s smoke command (packs/pack-program/src/'
                             'land.sh:166-183), not the outside gate\'s build and guard (land_row.sh:47-52): %s'
                             % (main[:12], (merged.stderr.strip().splitlines() or ['no error line'])[-1][:300], last))
        else:
            self.assertNotEqual(uses_on_main.returncode, 0,
                                'the landing was refused (%r) but the target already carries the row\'s uses crate: %s'
                                % (last, main[:12]))

# the base harness has its own cases; this module runs exactly one method (see the command in landing-notes.md)
for _n in [n for n in dir(m.Landing) if n.startswith('test_')]:
    setattr(GuardBuild, _n, None)

if __name__ == '__main__':
    unittest.main()
