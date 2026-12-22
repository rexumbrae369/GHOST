# Security policy

## Reporting a vulnerability

Email pruthvirajsabale2024.ainds@mmcoe.edu.in, or use GitHub's private vulnerability reporting on this repository
(Security tab, "Report a vulnerability"). Don't open a public issue or pull request for something
exploitable.

Include the version (`ghost --version`), the kernel (`uname -r`), the output of `ghost doctor`, and
the smallest reproduction you can build. For a sandbox escape, the probe or plan that does it is
the most useful thing you can send.

PGP: the project's key hasn't been generated yet, so there's no fingerprint to publish. Until it
is (#402), use GitHub's private reporting, which encrypts in transit and at rest on GitHub's side.
This file will carry the fingerprint when the key exists; don't trust one that appears anywhere else.

## What happens next

| Step | Target |
|---|---|
| Acknowledge your report | 3 business days |
| First assessment (accepted, needs more, or not a vulnerability) | 10 business days |
| Fix released, or a dated plan if it needs longer | 90 days from the report |
| Advisory published, with credit unless you ask otherwise | When the fix ships |

If a fix needs longer than 90 days we'll say so and agree a date with you. If you plan to publish
before the fix ships, tell us the date so we can coordinate; we'd rather ship the fix first.

## Scope

In scope: anything that lets a plan, tool or local process exceed what the policy and sandbox
promise. Examples: reading or writing outside the allowlist from a sandboxed tool, network access
from a tool that has none, running `shell` without approval, forging or silently removing audit
records short of tail truncation (documented as a limit), bypassing the peer check on the socket,
leaking a credential into a log or audit record.

Out of scope: a kernel bug that defeats Landlock or seccomp (report it upstream, then tell us so we
can add a probe), attacks needing root on the host, and findings against a configuration that turned
off a documented safeguard.

## Supported versions

Security fixes go to the latest minor release. The project is pre-1.0, so older minors don't get
backports.

## How the sandbox is checked

See [docs/security.md](docs/security.md) for the threat model and the tests behind each layer. No
third-party audit has been done.
