# pack-provider-aws: notes

State: every entry is built and proved against loopback stand-ins, which check no signature. It cannot be used live.

- NOT PASSED, `every_request_is_signed`: need G5. The test stands in `src/tests.rs`, ignored with that reason, and fails when
  it is run. Until it passes `guard::stand_in_alone` refuses every account whose number is not `acct-` and four digits, at the
  connect and at each use: a real number is twelve digits, so no login of a real account leaves by this pack.
- NOT PASSED, one class for each request: every action of EC2 is `POST /` or `GET /` with its name in the query or the body,
  and a row of the request table knows the host, the method and the path (need COMPUTE-N3). What makes is a POST to
  `ec2.<region>.amazonaws.com`; what deletes is a POST to the service's second host, `ec2.<region>.api.aws`; what asks is a
  GET. `wire::ec2_request` is the one place where an action meets its host, and
  `no_frame_pairs_a_read_host_with_a_paying_action` tries it with any text in every field. This holds for what the pack
  builds; the table itself could not tell a wrong frame.
- The question what became of an end goes to the host of the end (a look-up has no host of its own), so that host has a GET
  in the table too.
- No row of a box is kept here. A request that left has a row, so that the word on it finds what it was about.
- The reads and the deletes of an account leave under a login that is not marked as paid: a paid one refuses every
  request that no hold stands for, and a box that cannot be deleted costs.
- No end goes with a create, so the termination is the armed end alone. `wire::end_schedule` and `wire::delete_schedule` are
  written and tried, and no entry sends them: one act leaves one request, and a box whose schedule failed would stand with no
  end while the offer said that it had one.
- EC2's codes (`InsufficientInstanceCapacity`, `SpotMaxPriceTooLow`, `MaxSpotInstanceCountExceeded`,
  `IdempotentParameterMismatch`) never reach the pack: a 4xx comes as `gate.send_failed` (RP-1), which is `NotConfirmed`. EC2's
  own list settles it: nothing under the key's tag ten minutes after the act is `NeverCreated`. An hour after the act it is
  `Gone` with no time billed, because EC2 shows an instance that ended for about an hour and then forgets it.
- `ClientToken` is made from the create's key. It is a second guard: a create is never sent again here on the strength of it.
- A stop is refused (`compute.unsupported`): a Spot instance asked for once cannot be stopped.
- The Spot rate is the Owner's and not read from `DescribeSpotPriceHistory`: its parameters were not checked against Amazon's
  pages. An instance whose `MaxPrice` is too low is not made, which costs nothing.
- The listing of instances is not filtered, so the scheduler sees what stands beside ours. Volumes are asked for only when no
  instance holds them (`status=available`).
- To check before any live use: the lengths and letters EC2 takes in a tag; the device name of the image's first disk
  (`/dev/sda1`); `MaxPrice` with six places; what Budgets answers when there are more budgets than one page holds.
