"""Storage format and ownership invariants. Does not open or change any vault."""
from pathlib import Path
import re
import unittest

def body(p, marker):
    t = '\n'.join(l for l in Path(p).read_text().splitlines() if not l.lstrip().startswith('//'))
    return t.split(marker,1)[1].split('\n}',1)[0]

class StorageContracts(unittest.TestCase):
    def test_erase_reach_is_verified_relative_to_the_row(self):
        c = body('core/core-memory/src/marks.rs', 'pub fn erase_case(')
        self.assertFalse('detail.reach.retain(|reached| crate::shapes::is_taken_by_key(&reached.table));' in c and
                         'Some((stage, detail))' in c, 'case validation checks table kind, not relationship to erase target')

    def test_catalogue_identity_belongs_to_its_slot(self):
        by_name = body('core/core-pack/src/catalogue.rs', 'pub fn read_row(')
        listing = body('core/core-pack/src/catalogue.rs', 'pub fn read_catalogue(')
        self.assertFalse('Ok(Some((row, body)))' in by_name and 'body.name()' not in by_name and
                         'Some(r) => rows.push(r)' in listing,
                         'decoded catalogue name is not checked against storage key on point or list read')

    def test_home_residence_check_uses_the_effective_home(self):
        c = body('core/core-machine/src/settings.rs', 'pub fn home_keeps_everything(')
        self.assertFalse('part.home_pick()' in c and 'effective_home' not in c,
                         'guard tests only an explicit pick; initial home is also an effective home')

    def test_unstated_restore_custody_is_not_counted_as_present(self):
        k = body('core/core-gate/src/tables.rs','fn secret_kind(')
        # The implementation can be inline or behind a helper; check the two selections actually used in this build.
        src = Path('core/core-replica/src/copies/image.rs').read_text()
        self.assertFalse('decl.over_live = OverLive::Live' in k and
                         'OverLive::Live => count(&mut report.stood, &kind)' in src and
                         'key.table == TABLE_CUSTODY && !custody_allows' in src and 'restore' in src,
                         'image-only custody rows count as stood without checking for a live row')

    def test_checkpoint_of_the_join_is_pinned(self):
        c = body('core/core-gate-bodies/src/core_body/machine.rs','fn pin_of(')
        self.assertNotIn('checkpoint: None',c, 'host pairing never supplies the checkpoint to pin')

if __name__=='__main__':
    unittest.main()
