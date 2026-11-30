#!/bin/bash
cd <the trial core>/proofs/store-pilot/runs || exit 1
bash ./lmdb_after_pf_2.sh >> third_pass_runs.log 2>&1
bash ./mend_removed_checks.sh >> mend_removed_checks.log 2>&1
