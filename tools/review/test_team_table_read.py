# Real lane functions with inert door replies; no vault or credentials.
import concurrent.futures as cf
import subprocess, tempfile, unittest
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
FIRST=(ROOT/'tools/m2/first_row.sh').read_text()

def run(code,directory,**variables):
    return subprocess.run(['bash','-c',code], cwd=ROOT, env=dict(PATH='/usr/bin:/bin', HOME=str(directory), T=str(directory), M1_CONFIG='/dev/null', **variables),text=True,capture_output=True,timeout=20)

class Table(unittest.TestCase):
    def test_legacy_builder_still_has_a_place_of_its_own(self):
        with tempfile.TemporaryDirectory() as temp:
            d=Path(temp); (d/'lead-first.made').write_text('place=first-workplace\nmade_at=2026-12-07 08:00:00\n')
            r=run('. tools/m2/lane.sh; FA=$T; oa() { echo separate-table-place; }; table_place && echo "$TABLE"',d)
            self.assertEqual(r.returncode,0,r.stderr)
            self.assertNotEqual(r.stdout.strip(),'first-workplace',"shared table and first builder's personal place are identical")

    def test_concurrent_first_attachments_receive_one_table(self):
        with tempfile.TemporaryDirectory() as temp:
            d=Path(temp); (d/'attachments').mkdir()
            def draw(i):
                (d/f'work{i}').mkdir(); other=3-i
                code='''. tools/m2/lane.sh
FA=$T/attachments; gate=$T; T=$T/work$i
oa() { touch "$gate/draw$i"; for ((j=0; j<150; j++)); do [ -e "$gate/draw$other" ] && break; sleep .01; done; echo "world-$i"; }
table_place && printf '%s' "$TABLE"'''
                r=run(code,d,i=str(i),other=str(other)); self.assertEqual(r.returncode,0,r.stderr); return r.stdout
            with cf.ThreadPoolExecutor(max_workers=2) as pool: reported=list(pool.map(draw,(1,2)))
            persisted=(d/'attachments/table').read_text().strip()
            self.assertEqual(reported,[persisted]*2,f'two attachments receive {reported}; durable table={persisted}')

    def check_first(self,personal,paged):
        # Actual selector, actual A/B argument construction. Only the literal `true` runs as the done command.
        with tempfile.TemporaryDirectory() as temp:
            d=Path(temp); (d/'table').write_text('table\n'); (d/'lead-seat.made').write_text('place='+personal+'\nperson=seat\nroom=room\ntable=table\n')
            setup='. tools/m2/lane.sh\n'+FIRST[FIRST.index('\nfld() {'):FIRST.index('\nunits_run()')]+FIRST[FIRST.index('\nthe_row() {'):FIRST.index('\nfirst_row()')]
            mock=r'''
ROOT=$T; FA=$T; TB=$T; attached seat; table_place
M2_LIST_TASKS='{"asked":null,"origin":null,"role":null,"live_only":false,"count":0,"after":null,"ready_only":false}'
lead_a() {
 local verb=$2 place=$4 args=$5 c=1111111111111111111111111111111111111111
 if [ "$place" != table ]; then echo '{"tasks":[],"more":false,"next":null}';return;fi
 case "$verb" in
 tasks.list) if [ "$paged" = yes ] && ! [[ "$args" = *'"next-task"'* ]]; then echo '{"tasks":[[0,{"state":"Open","task":"next-task"}]],"more":true,"next":"next-task"}'
             else echo '{"tasks":[[0,{"state":"Done","task":"mine"}]],"more":false,"next":null}';fi;;
 tasks.get) echo '{"state":"Done","line":"mine","brief":{"done_means":["true",""]}}';;
 program.landing) printf '{"reads":"landed","commit":"%s","handed_in_by":"seat","landed_by":"seat"}\n' "$c";;
 tasks.tries) echo '{"tries":[{"by":"seat"}]}';;
 program.read) echo '{"reads":"done command passed","command":"true","seconds":1,"expect":"","who":"seat"}';;
 *) return 3;; esac
}; lead_b() { lead_a "$@"; }
the_row || { echo "$WHY"; exit 1; }
'''
            return run(setup+mock,d,paged=paged)

    def test_first_row_reads_shared_table_not_turn_place(self):
        control=self.check_first('table','no'); self.assertEqual(control.returncode,0,control.stdout+control.stderr)
        sample=self.check_first('builder-office','no'); self.assertEqual(sample.returncode,0,sample.stdout+sample.stderr)

    def test_first_row_follows_next(self):
        control=self.check_first('table','no'); self.assertEqual(control.returncode,0,control.stdout+control.stderr)
        sample=self.check_first('table','yes'); self.assertEqual(sample.returncode,0,sample.stdout+sample.stderr)

if __name__=='__main__':unittest.main()
