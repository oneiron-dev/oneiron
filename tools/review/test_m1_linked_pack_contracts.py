"""Read the linked pack contracts, not their vaults."""
from pathlib import Path
import unittest

def text(p): return Path(p).read_text()
class LinkedPacks(unittest.TestCase):
    def test_writer_only_survives_storage_as_a_memory_entity(self):
        write = text('packs/pack-notes/src/body/writes.rs')
        note = text('packs/pack-notes/NOTES.md')
        self.assertFalse('level: level::PRIVATE, document: Some(text)' in write and
                         'NOT PASSED beyond this pack\'s reads' in note,
                         'the persisted Memory level is not the note’s writer-only reader rule')

    def test_regeneration_requests_do_not_leave_uncloseable_open_asks(self):
        plan = text('packs/pack-talk/src/turn_plan.rs').split('pub fn ask_again(',1)[1].split('\n}',1)[0]
        reads = text('packs/pack-talk/src/body/kept.rs').split('pub(crate) fn open_asks(',1)[1].split('\n}',1)[0]
        self.assertFalse('parts: Vec::new()' in plan and 'addressed: vec!' in plan and
                         'if turn.addressed_to.contains(&me) {' in reads and 'if held.iter().any(' in reads and
                         'held.is_empty()' not in reads and 'asks_again' not in reads,
                         'message-less addressed request is open, but closure requires its own message')

    def test_start_does_not_return_an_unmarked_partial_room(self):
        body = text('hosts/node/src/hook.rs').split('fn room_turns(',1)[1].split('fn start(',1)[0]
        self.assertFalse('for _ in 0..ROOM_PAGES' in body and 'Ok((turns, head))' in body and
                         'next => after = next.clone()' in body,
                         'start can finish with a continuation token and no partial-result indication')

    def test_model_manifest_tells_the_agent_that_the_pass_runs(self):
        declaration = text('packs/pack-dreamer/src/declaration.rs')
        pack = text('packs/pack-dreamer/PACK.md')
        self.assertFalse('BodyForm::Compiled' in declaration and 'verbs::PASS' in declaration and 'nothing in it runs' in pack,
                         'PACK.md denies the coded pass exists')
if __name__=='__main__': unittest.main()
