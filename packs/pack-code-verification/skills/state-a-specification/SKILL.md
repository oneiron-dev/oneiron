# State a specification (rung 2 to rung 3)
- Name the entry point, the bound of the inputs and every stand-in for code outside; the checker lists them back.
- Run the same harness with symbolic inputs; state the bound in the harness's header (for Kani, `#[kani::unwind(N)]`).
- Every `assume` you add is an assumption a person sees before the change lands; add none you can avoid.
- If the bound is too small the checker gives no verdict, never a pass: widen the bound or split the statement.
