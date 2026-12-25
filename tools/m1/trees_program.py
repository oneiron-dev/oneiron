"""trees_program.py: the program `oneiron` of this tree, for a Python tool.

It asks the one place that answers this, the shell function of tools/m1/trees_program.sh, and holds no rule of its own: a
program named in M1_PROGRAM is taken as named and told in one line on the standard error, else cargo builds this tree's.
"""
import functools
from pathlib import Path
import subprocess


@functools.cache
def trees_program():
    asked = '. "$0" && if trees_program M1_PROGRAM oneiron; then echo "$M1_PROGRAM"; else echo "$WHY" >&2; exit 1; fi'
    return subprocess.run(["bash", "-c", asked, Path(__file__).with_suffix(".sh")], stdin=subprocess.DEVNULL,
                          stdout=subprocess.PIPE, text=True, check=True).stdout.strip()
