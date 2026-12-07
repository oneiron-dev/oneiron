"""Run the shipped shell functions with an inert transport; no ssh, vault, credential or user unit."""
import json, os, shlex, subprocess, tempfile, unittest
from pathlib import Path
ROOT = Path(__file__).resolve().parents[2]
KIT = ROOT/'tools/m2'

def lines(file): return (KIT/file).read_text()
def fn(file,name): return name+'() {'+lines(file).split('\n'+name+'() {',1)[1].split('\n}',1)[0]+'\n}\n'
def shell(code, path):
    return subprocess.run(['bash','-c',code],text=True,capture_output=True,cwd=ROOT,
                          env=dict(PATH='/usr/bin:/bin',HOME=str(path),T=str(path),M1_CONFIG='/dev/null'),timeout=20)

class Kit(unittest.TestCase):
    def setUp(self):
        t=tempfile.TemporaryDirectory();self.addCleanup(t.cleanup);self.t=Path(t.name)

    def test_standing_vault_keeps_a_route_to_the_first_recovery_kit(self):
        # Stand in for make. Its only extra output is a harmless marker, never a real kit.
        script=lines('trial.sh'); make=fn('trial.sh','make_vault')
        cmd=". tools/m1/lib.sh\n"+make+'''
b_there() { :; }; commit_of_tree() { :; }; build() { :; }; put() { :; }
unit_text() { :; }; put_unit() { false; } # do not install or start anything
DA=$HOME/durable; mkdir -p "$DA"; M2_VAULT=fixture
T=$HOME/scratch; mkdir -p "$T"
oa() {
  local where=''; while [ "$#" -gt 0 ]; do if [ "$1" = --recovery-kit ]; then where=$2; break; fi; shift; done
  if [ -n "$where" ]; then echo fixture-recovery-marker > "$where"; else echo fixture-recovery-marker >&2; fi
  echo 'made vault vault-fixture on machine machine-fixture, commit 4'
}
'''+next(l for l in script.splitlines() if l.startswith('trap '))+"\nmake_vault || :\n"
        r=shell(cmd,self.t); self.assertEqual(r.returncode,0,r.stderr)
        self.assertFalse((self.t/'scratch').exists())
        visible='fixture-recovery-marker' in (r.stderr+r.stdout) or any(p.is_file() and 'fixture-recovery-marker' in p.read_text() for p in (self.t/'durable').rglob('*'))
        self.assertTrue(visible, 'the only recovery marker disappeared on EXIT')

    def imported(self, batches, interrupt_revise=False, previous_note=True):
        cmd='. tools/m1/lib.sh\n'+fn('lane.sh','lane_import')+'''
FA=$T; COMPANY=fixture-place; A_VAULT=fixture; M2_ORDER='{"task":"@TASK@","priority":@ORDER@}'
trial_vault() { :; }; attached() { :; }
oa() {
  case "$2" in
    tasks.create) printf '%s\n' "$5" >> "$T/creates"; printf '{"task":"task-%s"}\n' "$(wc -l < "$T/creates")" ;;
    tasks.revise) if [ -e "$T/refuse-once" ]; then rm "$T/refuse-once"; return 1; fi; echo '{}';;
    *) return 2;;
  esac
}
'''
        if previous_note: (self.t/'imported').write_text('note old-title 123\n')
        if interrupt_revise: (self.t/'refuse-once').touch()
        for i,rows in enumerate(batches):
            path=self.t/f'rows{i}.json';path.write_text(json.dumps(rows));cmd+='lane_import seat '+shlex.quote(str(path))+(' || :\n' if i==0 and interrupt_revise else ' || { echo "$WHY" >&2; exit 19; }\n')
        r=shell(cmd,self.t);self.assertEqual(r.returncode,0,r.stderr)
        return [json.loads(l) for l in (self.t/'creates').read_text().splitlines()]

    @staticmethod
    def row(i,dep=''): return dict(id=i,piece=i,done='true',expect='',steps='',depends_on=dep,waits_outside=[])

    def test_import_keeps_dependency_when_prerequisite_is_later_in_board_order(self):
        rows=self.imported([[self.row('build','prepare'), self.row('prepare')]])
        self.assertTrue(not rows[0]['open_to_take'] or rows[0]['waits_on'], 'dependent was offered with waits_on=[]')

    def test_reimport_after_interrupted_priority_write_does_not_duplicate_task(self):
        r=[self.row('one')];rows=self.imported([r,r],interrupt_revise=True)
        self.assertEqual([x['line'] for x in rows],['one'])

    def test_upgrade_compares_saved_text_not_just_row_ids(self):
        # Compare what `holds` sees before and after. The fixture changes note/turn bodies, not IDs.
        cmd='. tools/m1/lib.sh\n'+fn('trial.sh','holds')+'''
DA=$T; M2_LIST=null
printf 'place\n' > "$DA/places"; printf 'r place\n' > "$DA/rooms"
call_on() {
  case "$2" in
    notes.list) printf '{"output":[{"note":"n","title":"%s"}]}\n' "$value";;
    talk.read.room) printf '{"output":{"turns":[{"turn":"t","messages":[{"text":"%s"}]}],"next_after":null}}\n' "$value";;
    *) return 1;;
  esac
}
value='twelve'; holds a "$T/before" || exit 9
value='other'; holds a "$T/after" || exit 9
comm -23 "$T/before" "$T/after"
'''
        r=shell(cmd,self.t);self.assertEqual(r.returncode,0,r.stderr)
        self.assertTrue(r.stdout.strip(), 'same IDs with changed contents yielded no difference to the upgrade check')

    def test_step7_uses_the_company_trial_not_an_inherited_lane_vault(self):
        # Stop on host-name mismatch, BEFORE ssh; create neither company vault nor key.
        d=self.t/'.local/share/oneiron/other-fixture'; d.mkdir(parents=True)
        (d/'made').write_text('host_b=other-fixture-host\n')
        r=shell('M2_VAULT=other-fixture M1_HOST_B=deliberately-different bash tools/m2/step7.sh',self.t)
        self.assertNotIn('other-fixture-host',r.stdout,'step 7 read its machine identity from a different named vault')

    def test_step7_distinguishes_changed_turn_content_between_machines(self):
        # Exactly the comparison used by turn_kept. No running room, key, or machine.
        opened="turn started with the vault's recall";t={'turn':'u', 'end':'Complete', 'row':{'author':'s','at':1},'messages':[{'text':opened},{'text':'A: measured 12\nwrote: result n'}]}
        (self.t/'a').write_text(json.dumps([t]));t['messages'][1]['text']='B: measured 34\nwrote: result n';(self.t/'b').write_text(json.dumps([t]))
        (self.t/'notes').write_text(json.dumps([dict(note='n',kind='result',writer='s',written=2)]))
        cmd='. tools/m2/attach.sh\nLEAD=s; a=$(real_turn "$T/a" "$T/notes"); b=$(real_turn "$T/b" "$T/notes" u); test -n "$a" && test "$a" = "$b"'
        r=shell(cmd,self.t);self.assertNotEqual(r.returncode,0,'the two different kept answers compare the same')

    def test_first_row_finds_this_builders_row_beside_another_landing(self):
        doc=lines('first_row.sh');fld=doc[doc.index('\nfld() {'):doc.index('\n# as_builder')];cmd='. tools/m1/lib.sh\n'+fld+'\n'+fn('first_row.sh','the_row')+'''
LEAD=second; ROOT=$T; M2_LIST_TASKS='{}'
as_builder() {
  local side=$1 f=$2 verb=$3 args=$4 by=second id=b
  if [[ "$args" = *'"a"'* ]]; then by=first; id=a; fi
  case "$verb" in
    tasks.list) echo "$page";;
    tasks.get) echo '{"state":"Done","line":"fixture","brief":{"done_means":["true",""]}}';;
    program.landing) printf '{"reads":"landed","commit":"1111111111111111111111111111111111111111","handed_in_by":"%s","landed_by":"%s"}\n' "$by" "$by";;
    tasks.tries) printf '{"tries":[{"by":"%s"}]}\n' "$by";;
    program.read) printf '{"reads":"done command passed","who":"%s","command":"true","expect":"","seconds":1}\n' "$by";;
    *) return 2;;
  esac > "$f"
}
page='{"tasks":[[0,{"state":"Done","task":"b"}]]}'; the_row || exit 9
page='{"tasks":[[0,{"state":"Done","task":"a"}],[0,{"state":"Done","task":"b"}]]}'
the_row || { echo "$WHY"; exit 1; }
'''
        res=shell(cmd,self.t);self.assertNotEqual(res.returncode,9,'one-row control failed')
        self.assertEqual(res.returncode,0,res.stdout[:250])

    def test_step6_requires_agent_message_not_just_its_id_and_envelope(self):
        # An agent reply exists, but did NOT say done. The other message is the Owner's task.
        (self.t/'th').write_text(json.dumps({'answer':'done','output':{'turns':[{'messages':[{'text':'write the note, then say done','author':'owner'}]},{'messages':[{'text':'still working','author':'agent-fixture'}]}]}}))
        pred=next(l for l in lines('step6.sh').splitlines() if 'turned=yes' in l)
        r=shell('agent=agent-fixture; turned=no\n'+pred+'\necho "$turned"',self.t)
        self.assertEqual(r.stdout.strip(),'no')

    def test_first_rows_only_import_reports_success(self):
        self.imported([[self.row('first')]],previous_note=False)

    def test_first_row_requires_command_to_exit_successfully_in_landed_tree(self):
        # Run the whole final verification block of the_row, using a literal test command only.
        body=fn('first_row.sh','the_row'); block=body[body.index('  # what landed inside'):]
        cmd='check() {\n'+block+"ROOT=$T; done='echo yes; exit 13'; expect=yes\ncheck\n"
        r=shell(cmd,self.t);self.assertNotEqual(r.returncode,0,'first_row accepted exit 13')

    def test_builder_rehearsals_use_same_keyed_door_as_the_documented_builder(self):
        wrong=[f for f in ('run.sh','row_run.sh','run_beside.sh','land_inside.sh') if '.keys/door' in (fn(f,'as_a')+fn(f,'as_b')).split('actor()')[0]]
        self.assertEqual(wrong, [], 'builder commands are still exercised on owner-side sockets')

if __name__=='__main__': unittest.main()
