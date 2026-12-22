# RFC-0001: Template

Copy this file to `docs/rfc/NNNN-short-title.md`, set the number to the next free one, and open a
pull request. An RFC is required for changes to the policy language, the tool ABI, the audit record
format, or the wire protocol. Everything else can go straight to a pull request or an ADR.

- Status: draft | in review | accepted | rejected | withdrawn
- Author:
- Created:
- Discussion: link to the pull request or issue
- Supersedes / superseded by:

## Summary

Two or three sentences. What changes, for whom.

## Motivation

The problem, with a concrete failure or a measurement. If you can't point at something that breaks
or costs too much today, say so; that is useful information too.

## Design

What the change looks like on disk, on the wire, or in the API. Include the compatibility story:
what happens to an old client, an old tool, an old log.

## Security considerations

What new input is trusted, what new capability a tool or plan gains, and which test would fail if
the change weakened a layer in [security.md](../security.md).

## Alternatives

At least one, and why it lost.

## Rollout

Feature flag or version gate, migration steps, and how to roll back.

## Open questions

Things the author doesn't know. Reviewers should answer these before the status moves to accepted.
