"""Cross-check the data actually supplied to each production rule. Source only, no vault input."""
from pathlib import Path
import re
import unittest


def code(path):
    return '\n'.join(line for line in Path(path).read_text().splitlines() if not line.lstrip().startswith('//'))

def between(path, start, end):
    return code(path).split(start, 1)[1].split(end, 1)[0]

class PolicyConnections(unittest.TestCase):
    def test_rows_keep_the_served_reader_floor(self):
        path = 'core/core-rows/src/store/mod.rs'
        for ty in ('Stamp', 'Row'):
            fields = between(path, f'pub struct {ty} {{', '\n}')
            if re.search(r'\b(?:readers|reader_class|served|read_class)\b', fields): return
        self.fail('neither stored row nor stamp has the milestone’s readers field')

    def test_grant_sight_represents_read_exclusions(self):
        scope = between('core/core-gate-read/src/judge.rs', 'pub fn scope_of', 'pub fn reader_at')
        self.assertFalse('judge(holder, &powers::READ, &g.reach' in scope and
                         'Reach::At(place) => sights.push(Sight { place, window: Window::ALWAYS' in scope and
                         'narrowings' not in scope, 'sub-place exclusions do not survive projection into reader sights')

    def test_private_thread_sight_keeps_thread_identity(self):
        scope = between('core/core-gate-read/src/judge.rs', 'pub fn scope_of', 'pub fn reader_at')
        thin = between('core/core-scope/src/thread.rs', 'pub fn sights_of(', 'pub fn merge(')
        self.assertFalse('thread.sights_of(' in scope and '.map(|s| s.sight)' in thin,
                         'reader construction discards the thread part of ThreadSight')

    def test_replica_receives_authoritative_catalogue_pins(self):
        handed = between('core/core-gate/src/receive/handed.rs', 'pub(crate) fn of(', 'pub(crate) fn handed')
        self.assertNotIn('pins: BTreeMap::new()', handed, 'authoritative pin mapping is always empty')

    def test_replica_receives_current_row_holds(self):
        handed = between('core/core-gate/src/receive/handed.rs', 'pub(crate) fn of(', 'pub(crate) fn handed')
        self.assertNotIn('under_hold: BTreeSet::new()', handed, 'purge check is handed zero holds on every receive')

    def test_first_owner_account_checked_like_other_bound_accounts(self):
        auth = between('core/core-people/src/proof.rs', 'fn signed_in(', '\n}')
        self.assertNotIn('None if first => {}', auth, 'first-person branch does not check the bound signup account')

    def test_key_saves_propagate_directory_sync_errors(self):
        for path, method in [('core/core-secret/src/keystore.rs', 'fn write_replace('),
                             ('core/core-secret/src/keystore/file_keys.rs', 'fn write_name(')]:
            with self.subTest(method=method):
                body = between(path, method, '\n}')
                self.assertFalse('let _ = dir.sync_all();' in body and 'Ok(())' in body,
                                 'directory sync failure is reported as successful key persistence')

    def test_open_checks_existing_key_directory_protection(self):
        src = between('core/core-secret/src/keystore.rs', 'pub fn open(folder:', 'pub fn is_on_disk')
        self.assertFalse('let _ = fs::set_permissions' in src and 'permissions().mode()' not in src,
                         'failure to establish the promised private directory is ignored')

    def test_owner_archive_has_a_path_to_include_kept_values(self):
        export = between('core/core-gate/src/call/hands.rs', 'Step::Export => {', 'Step::Import =>')
        self.assertFalse('secrets: &[]' in export and 'Step::ExportWithSecrets => Err(not_built' in export,
                         'no export arm includes custody values')

    def test_open_repairs_absent_receipt_signing_pin(self):
        select = between('hosts/node/src/lib.rs', 'pub fn state_keys_once(', 'pub fn run(')
        check = between('core/core-gate/src/sealed_row.rs', 'pub fn states_its_receiving_key', '\n    }')
        self.assertFalse('states_its_receiving_key() ||' in select and 'receiving_key(' in check and 'signing' not in check,
                         'one existing receiving key suppresses repair of an absent receipt signing pin')

    def test_durable_not_just_queue_ack_for_replica_delivery(self):
        ack = between('hosts/node/src/outside/door_path.rs', 'pub fn give(&self,', '\n    }')
        sent = between('hosts/node/src/lib.rs', 'fn carry_out(', 'pub fn meet(')
        self.assertFalse('self.put(from, units);' in ack and '"taken": count' in ack and
                         'at_commit: Some(commit)' in sent and 'handed.at_commit == Some(commit)' in sent,
                         'sender progress advances on RAM-queue acceptance, not remote apply')

if __name__ == '__main__':
    unittest.main()
