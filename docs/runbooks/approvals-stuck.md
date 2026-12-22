# Approvals stuck

Runs sit in "waiting for approval" and nothing moves.

## Look

```sh
ghost approvals --connect /run/ghost/ghost.sock
```

This lists run id, step id and tool for every step waiting on a human. No output and a hung run
means the approval isn't what's blocking it; look at the provider next.

## Resolve

```sh
ghost approve <run-id> <step-id>            # approve
ghost approve <run-id> <step-id> --reject   # reject
```

Run it as the same user as the service; the socket refuses other uids. In Kubernetes:
`kubectl exec deploy/ghost -c core -- ghost approvals --connect /run/ghost/ghost.sock`.

## If the approver is gone

A step waits for as long as its run's remaining wall-clock budget allows (30 s by default; raise
`limits.max_wall_ms` if humans need longer). When the time runs out the approval counts as a
rejection and the step doesn't run. Nothing proceeds without a decision. If `ghost approve` says nothing is waiting, the run already ended; `ghost trace <run-id>` shows how.

## Don't

Don't bypass approval by adding an `allow` rule for a high-risk tool. It's downgraded to
`require_approval` anyway, and the attempt shows up in review.
