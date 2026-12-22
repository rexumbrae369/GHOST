# Audit chain broken

`ghost audit verify` exits 1, `ghost trace` says the log is tampered, or `ghost serve` won't start
because it can't open the log.

## Confirm

```sh
ghost audit verify
```

The output names the first bad sequence number and the reason: `expected seq N` (a record is
missing, duplicated or out of order), `prev_hash does not match` (the link to the record before it
is broken) or `record hash does not match contents` (the record itself was edited). Everything
before that record verified.

## Decide what happened

- **`record hash does not match contents` at N:** record N was edited. Compare with a
  backup or the copy your log shipper holds.
- **`expected seq` or `prev_hash` at N:** records were deleted, reordered or spliced in.
- **Parse error on the last line:** a crash during an append. Check the disk and the host's logs
  before assuming anything else; with `fsync = true` a torn write is rare.

## Contain

1. Stop the service so nothing appends to a suspect file: `systemctl stop ghost-core` or scale the
   deployment to 0.
2. Copy the file aside, read-only: `cp -p audit.jsonl audit.jsonl.evidence && chmod 0400 audit.jsonl.evidence`.
3. Treat the host as potentially compromised until you know why the file changed. Who could write to
   `$GHOST_HOME`? Is the policy file intact?

## Recover

The core refuses to append to a log that doesn't verify. After the cause is understood, start a new
log: move the old file out of `$GHOST_HOME`, keep it with the evidence, and start the service. The
new chain starts at sequence 0. Record the old head hash in the incident notes.

## Prevent

Ship the log off the host as it's written, and record `head` from `ghost audit verify` somewhere the
service can't write; that's the only defense against truncation.
