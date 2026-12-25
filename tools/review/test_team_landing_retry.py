# Retry the same already-landed work after a lost caller reply. No git push is executed.
import importlib.util, os, subprocess, time, unittest
from pathlib import Path
spec=importlib.util.spec_from_file_location('teamlanding',Path(__file__).with_name('test_team_landing.py'))
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)

class Retry(m.Landing):
    def test_repeat_command_preserves_the_first_landed_commit(self):
        self.cli('stop');self.host.wait(timeout=15)
        tools=self.d/'test-transport';tools.mkdir();g=tools/'git';acks=self.d/'ack-count'
        g.write_text('#!/bin/sh\ncase "$1" in push) echo ack >> "$TEST_ACKS"; exit 0;; esac\nexec /usr/bin/git "$@"\n');g.chmod(0o700)
        service_env=dict(self.env,PATH=str(tools)+':/usr/bin:/bin',TEST_ACKS=str(acks),GIT_CONFIG_NOSYSTEM='1')
        self.host=subprocess.Popen([m.trees_program(),'run','data','keys'],cwd=self.d,env=service_env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        for _ in range(200):
            if self.cli('status',check=False).returncode==0:break
            time.sleep(.05)
        self.git('checkout','-q','-b','row/retry');(self.repo/'test.txt').write_text('A measured result\n');head=self.commit('measured result');wt=self.worktree('tested',head)
        run=self.run_under('retry-row',wt,'true','');self.assertTrue(run['passed']);self.handed_in('retry-row','row/retry',head)
        args=dict(work='retry-row',target='main',remote='fixture-no-transport',private='')
        self.call('program.land',args);landed=self.landing_reads('retry-row','landed');commit=landed['commit'];self.assertEqual(self.git('rev-parse','main'),commit);self.assertEqual(acks.read_text().splitlines(),['ack']);self.assertEqual(landed['receipt'],run['receipt'])
        # Separate CLI invocation as the same caller; the first effect and reply have already committed.
        self.call_raw('program.land',args)
        for _ in range(180):
            after=self.call('program.landing','retry-row')
            if after['reads']!='landing':break
            time.sleep(.1)
        print(f'local target still at first commit={self.git("rev-parse","main")==commit}; before={landed["reads"]}, after={after["reads"]}, after.commit={after.get("commit")}, transport acks={len(acks.read_text().splitlines())}')
        self.assertEqual((after['reads'],after['commit']),('landed',commit),'retry forgot the original landing while its local target still stood')

if __name__=='__main__':unittest.main()
