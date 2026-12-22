#!/usr/bin/env bash
# Builds one release archive: scripts/package.sh <target-triple> <version> <bin-dir> <out-dir>
#
# The archive holds the three binaries that have to travel together (the CLI looks for the sandbox
# helper and probe next to itself), the license, the README and the changelog. Given the same
# binaries and SOURCE_DATE_EPOCH, the output is byte-identical: sorted names, fixed owner and
# mtime, no gzip timestamp.
set -euo pipefail

if [[ $# -ne 4 ]]; then
  echo "usage: $0 <target-triple> <version> <bin-dir> <out-dir>" >&2
  exit 2
fi
target=$1 version=$2 bindir=$3 out=$4
name="ghost-${version}-${target}"
root=$(cd "$(dirname "$0")/.." && pwd)

for b in ghost ghost-sandbox-exec ghost-sandbox-probe; do
  [[ -x "$bindir/$b" ]] || { echo "missing binary: $bindir/$b" >&2; exit 1; }
done

epoch=${SOURCE_DATE_EPOCH:-$(git -C "$root" log -1 --format=%ct 2>/dev/null || true)}
epoch=${epoch:-0}

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/$name" "$out"
install -m 0755 "$bindir/ghost" "$bindir/ghost-sandbox-exec" "$bindir/ghost-sandbox-probe" "$stage/$name/"
install -m 0644 "$root/LICENSE" "$root/README.md" "$root/CHANGELOG.md" "$stage/$name/"

tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@${epoch}" -C "$stage" -cf - "$name" \
  | gzip -n -9 > "$out/$name.tar.gz"
(cd "$out" && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
echo "$out/$name.tar.gz"
