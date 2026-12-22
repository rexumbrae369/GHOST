# Contributing

Bug reports, fixes and docs are welcome. For anything that changes the policy language, the tool
ABI, the audit record format or the wire protocol, open an RFC first
([template](docs/rfc/0001-template.md)).

## Set up

You need Rust 1.88 or newer (the toolchain file pins it), [`just`](https://just.systems), and a
Linux kernel with Landlock if you want the sandbox tests to run (`ghost doctor` tells you). Go 1.24
is needed once the gateway lands (#231).

```sh
just test        # build, then run every test
just lint        # fmt, clippy with -D warnings, buf, golangci-lint
just bench       # criterion; see docs/benchmarks.md before comparing numbers
just audit       # cargo-deny, cargo-audit, gitleaks
```

`just` is the only entry point. There's no Makefile.

## Changing code

- Add a test that fails without your change. Sandbox, policy, audit and IPC changes need an escape
  or tamper test that attacks the layer, not only a test of the happy path.
- Parsers of untrusted input get a fuzz target (`just fuzz <target>`); add your failing input to
  `fuzz/seeds/<target>/` when you fix a crash.
- `unwrap` and `expect` are warnings outside tests. Prefer returning an error.
- `unsafe` needs a `// SAFETY:` comment and a reviewer from the security team (see CODEOWNERS).
- User-visible changes get a line under Unreleased in `CHANGELOG.md`. The release commit renames
  that section to the new version and date; `just release` refuses to tag without it.

## Docs and commit messages

`just docs` checks Markdown for dead links and the style rules below. Write in American English,
use contractions, put headings in sentence case, and give numbers with units. Leave out filler and
marketing words; the checker keeps a list. If a claim can't be backed by a link or a measurement,
cut it.

Commit messages: an imperative summary under 72 characters, a blank line, then why. Reference the
issue (`Fixes #142`).

## Sign your work (DCO)

We use the [Developer Certificate of Origin](https://developercertificate.org), not a CLA. Add
`Signed-off-by: Your Name <you@example.org>` to each commit with `git commit -s`. The check runs on
every pull request; to fix a missing sign-off, run `git rebase --signoff main` and force-push.

## Pull requests

Keep them small enough to review in one sitting. CI runs formatting, clippy, tests on the pinned
and the current stable toolchain, the sandbox tests, `cargo-deny`, `buf`, and the deploy manifests.
A maintainer from CODEOWNERS approves each area you touched.

## Conduct

Participation is covered by the [Code of Conduct](CODE_OF_CONDUCT.md).
