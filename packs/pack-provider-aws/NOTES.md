# pack-provider-aws: notes

State: the declaration, the names and the table of requests are pinned; every body answers `provider.aws.not_built`.

- No row of a box is kept here. What was asked and not told yet has a row, so that the word on it finds what it was
  about.
- The reads and the deletes of an account leave under a login that is not marked as paid: a paid one refuses every
  request that no hold stands for, and a box that cannot be deleted costs.
- NOT PASSED, `every_request_is_signed`: need G5. The pack must not be enabled for a real account.
- NOT PASSED, one class for each request: every action of EC2 is `POST /` or `GET /` with its name in the query or
  the body, and a row of the request table knows the host, the method and the path. The deletes go to the second
  host of a region (`ec2.<region>.api.aws`) so that the two classes never share a row (need COMPUTE-N3).
- No end goes with a create, so the termination is the armed end alone until a hard one is proved.
