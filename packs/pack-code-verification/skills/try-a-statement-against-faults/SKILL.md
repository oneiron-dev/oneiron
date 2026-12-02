# Try a statement against faults
- Run the statement against the parent of each commit that fixed a bug under it, and against seeded faults.
- A proof's statement is tried one rung lower (`verification.bites.proof_rung`), so that a fault costs no proof attempt.
- The verdict file says `bites: k of n`. A statement that caught nothing says too little: write a second beside it.
