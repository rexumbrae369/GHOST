# Disk full

Runs fail with `audit: ...` errors, or `ghost serve` logs `audit append failed`.

## Why it stops

An audit append that fails stops the step before the tool runs. That's intentional: no action
without a record. A full disk therefore stops all work, including read-only steps.

## Look

```sh
df -h $GHOST_HOME
du -sh $GHOST_HOME/workspace $GHOST_HOME/audit.jsonl
```

## Free space

1. The workspace is usually the large part. Remove files a run no longer needs.
2. If `audit.jsonl` is large, rotate it: stop the service, move the file to long-term storage with
   its head hash noted, start the service. The new log starts a new chain; keep the old one
   verifiable (`ghost audit verify --file <path>`).
3. Don't truncate or edit the log in place. That breaks the chain, and the core will refuse to
   append to it.

## Prevent

Alert at 80% disk usage on the state volume, set `persistence.size` with room for growth, and ship
the log off-host so old segments can be removed locally.
