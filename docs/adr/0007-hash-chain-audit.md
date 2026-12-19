# ADR 0007: Hash-chained audit records

Status: accepted, 2025-11-20.

Audit records are append-only JSONL entries. Each stores the preceding SHA-256 digest and its own digest over canonical fields.

We rejected ordinary application logs because operators need a way to detect a changed record after export or local storage compromise. A hash chain detects edits, deletion in the middle, and reordered records when an expected head is retained elsewhere. It does not prevent deletion of the whole file; deployments must ship audit heads to protected storage. This is integrity evidence, not a substitute for access control.
