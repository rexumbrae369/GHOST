#!/usr/bin/env python3
"""Renders the Homebrew formula for a release.

    scripts/render-formula.py <version> <amd64-sha256> <arm64-sha256>

Prints Ruby to stdout. The release workflow commits it to the tap. Linux only: Landlock and
seccomp are Linux features, so there is no macOS build to point a formula at.
"""

import re
import sys

TEMPLATE = '''class Ghost < Formula
  desc "Plans, policy and a sandbox for model-driven tool use, with a tamper-evident audit log"
  homepage "https://github.com/rexumbrae369/GHOST"
  version "{version}"
  license "Apache-2.0"

  depends_on :linux

  on_intel do
    url "https://github.com/ghost-tools/ghost/releases/download/v{version}/ghost-{version}-x86_64-unknown-linux-gnu.tar.gz"
    sha256 "{amd64}"
  end

  on_arm do
    url "https://github.com/ghost-tools/ghost/releases/download/v{version}/ghost-{version}-aarch64-unknown-linux-gnu.tar.gz"
    sha256 "{arm64}"
  end

  def install
    bin.install "ghost", "ghost-sandbox-exec", "ghost-sandbox-probe"
  end

  test do
    assert_match version.to_s, shell_output("#{{bin}}/ghost --version")
  end
end
'''


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        print(__doc__, file=sys.stderr)
        return 2
    version, amd64, arm64 = argv
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        print(f"version must look like 0.4.2, got {version!r}", file=sys.stderr)
        return 2
    for label, digest in (("amd64", amd64), ("arm64", arm64)):
        if not re.fullmatch(r"[0-9a-f]{64}", digest):
            print(f"{label} checksum isn't a SHA-256 hex digest: {digest!r}", file=sys.stderr)
            return 2
    print(TEMPLATE.format(version=version, amd64=amd64, arm64=arm64), end="")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
