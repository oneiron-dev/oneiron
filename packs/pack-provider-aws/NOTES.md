# pack-provider-aws: notes

State: every entry is built and proved against loopback stand-ins, which check no signature. It cannot be used live.

- NOT PASSED, `every_request_is_signed`: need G5. The test stands in `src/tests.rs`, ignored with that reason, and fails when
  it is run. Until it passes `guard::stand_in_alone` refuses every account whose number is not `acct-` and four digits, at the
  connect and at each use: a real number is twelve digits, so no login of a real account leaves by this pack. Where a host's
  name leads is the host's own network table, and a pack cannot hold it to loopback (COMPUTE-N6). So the answer on the budgets,
  which comes before each offer and each create, must say `OneironStandIn`, which nothing of Amazon's does.
- NOT PASSED, one class for each request: every action of EC2 is `POST /` or `GET /` with its name in the query or the body,
  and a row of the request table knows the host, the method and the path (need COMPUTE-N3). What makes is a POST to
  `ec2.<region>.amazonaws.com`; what deletes is a POST to the service's second host, `ec2.<region>.api.aws`; what asks is a
  GET to that one. `wire::ec2_request` is the one place where an action meets its host, and
  `no_frame_pairs_a_read_host_with_a_paying_action` tries it with any text in every field, against a list of its
  own. This holds for what the pack builds; the table itself could not tell a wrong frame.
- The question what became of a create goes to the host of the create (a look-up has no host of its own), so that host has a
  GET in the table too. It asks for the key's tag, the vault's tag and the account (`owner-id`), so EC2 compares all three; the
  reader takes a whole listing of exactly one and nothing else for a proof.
- No row of a box is kept here. A request that left has a row, so that the word on it finds what it was about.
- The reads and the deletes of an account leave under a login that is not marked as paid: a paid one refuses every
  request that no hold stands for, and a box that cannot be deleted costs.
- No end goes with a create, so the termination is the armed end alone. `wire::end_schedule` and `wire::delete_schedule` are
  written and tried, and no entry sends them: one act leaves one request, and a box whose schedule failed would stand with no
  end while the offer said that it had one.
- EC2's codes (`InsufficientInstanceCapacity`, `SpotMaxPriceTooLow`, `MaxSpotInstanceCountExceeded`,
  `IdempotentParameterMismatch`) never reach the pack: a 4xx comes as `gate.send_failed` (RP-1), which is `NotConfirmed`. A list
  without it proves nothing, however late: `NeverCreated` is said only when the core says that the request never left.
- EC2 may not know a new instance yet, by its own id neither, and shows one that ended for about an hour. So
  `InvalidInstanceID.NotFound` is `Gone` only from an hour after AWS named the instance; until then `terminated` alone is.
- NOT PASSED, a create that leaves in time or never (COMPUTE-N4, with G103). The last moment of a create
  (`min(offer.expires, offer.latest_accept)`) and of an end (`not_after`) is checked before anything is journalled and
  stands on the request's row. The core does not know it: an intent that was queued may leave later, and this pack cannot
  stop it. So past that moment an untold request is `compute.in_doubt`, and never "not sent".
- A pairing link in an ask is refused: the row of a journalled request would keep it, and EC2's user data only writes it in
  another alphabet. It can go once the host places it from a handle of the custody, as it does a login.
- The cursor of a page names the account, the period and what the budgets said when the reading began. When that changed, the
  page tells what holds now, is not whole, and none follows: the next reading begins anew.
- `ClientToken` is made from the create's key. It is a second guard: a create is never sent again here on the strength of it.
- A stop is refused (`compute.unsupported`): a Spot instance asked for once cannot be stopped.
- The Spot rate is the Owner's and not read from `DescribeSpotPriceHistory`: its parameters were not checked against Amazon's
  pages. An instance whose `MaxPrice` is too low is not made, which costs nothing.
- The listing of instances is not filtered, so the scheduler sees what stands beside ours. Volumes are asked for only when no
  instance holds them (`status=available`).
- To check before any live use: the lengths and letters EC2 takes in a tag; the device name of the image's first disk
  (`/dev/sda1`); `MaxPrice` with six places; what Budgets answers when there are more budgets than one page holds.
