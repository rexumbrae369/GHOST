#!/usr/bin/env python3
"""Style and link checks for the Markdown in this repo.

Enforces the written style guide: no filler words, no emoji in headings, sentence-case headings,
no em dashes, no placeholder phrases, and no dead relative links. Exit status 1 on any finding.

    python3 scripts/check-docs.py [paths...]
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# Verbatim third-party text. Checked for links only.
VERBATIM = {"CODE_OF_CONDUCT.md"}

FORBIDDEN = [
    r"cutting-edge", r"state-of-the-art", r"seamless(ly)?", r"powerful", r"robust", r"elevate", r"empower",
    r"unleash", r"revolutionary", r"game-changing", r"next-generation", r"blazing-fast", r"lightning-fast",
    r"world-class", r"best-in-class", r"industry-leading", r"welcome to", r"introducing", r"say hello to",
    r"in this guide", r"let's explore", r"let's dive", r"let's get started", r"without further ado",
    r"it's worth noting", r"notably,", r"indeed,", r"furthermore,", r"additionally,", r"in conclusion",
    r"overall,", r"that said,", r"that being said,", r"simply", r"just", r"easily", r"effortlessly",
    r"happy coding", r"built with love", r"made with", r"coming soon", r"in today's",
]
FORBIDDEN_RE = re.compile(r"(?<![\w-])(" + "|".join(FORBIDDEN) + r")(?![\w-])", re.IGNORECASE)

EMOJI_RE = re.compile("[\U0001F300-\U0001FAFF\u2600-\u27BF\u2B50\u2B06\uFE0F]")
FENCE_RE = re.compile(r"^(```|~~~)")
LINK_RE = re.compile(r"(?<!\!)\[[^\]]*\]\(([^)\s]+)(?:\s+\"[^\"]*\")?\)|\!\[[^\]]*\]\(([^)\s]+)\)")
HTML_REF_RE = re.compile(r"""(?:href|src)=["']([^"']+)["']""")

# Words that are capitalized in a sentence-case heading because they are names.
PROPER = {
    "ghost", "rust", "go", "landlock", "seccomp", "wasmtime", "wasm", "kubernetes", "helm", "terraform", "docker",
    "nats", "jetstream", "postgres", "postgresql", "sqlite", "grpc", "otlp", "prometheus", "tempo", "ollama",
    "openai", "linux", "systemd", "nomad", "kustomize", "cosign", "sigstore", "slsa", "stride", "zig", "gvisor",
    "kafka", "wasmer", "github", "criterion", "benchstat", "k6", "adr", "rfc", "sbom", "api", "cli", "tls",
    "http", "sse", "json", "yaml", "toml", "wit", "ffi", "cve", "dco", "eks", "gke", "aks", "ci", "mermaid",
    "homebrew", "cargo", "buf", "protobuf", "sha-256", "uds", "unix", "ptrace", "bpf", "abi", "i", "rlimits",
    "kind", "vhs", "asciinema", "langchain", "python", "node", "typescript", "astro", "vitepress", "apache-2.0",
}


def strip_code(line: str) -> str:
    return re.sub(r"`[^`]*`", "", line)


def heading_findings(text: str) -> list[str]:
    out = []
    if EMOJI_RE.search(text):
        out.append("emoji in heading")
    words = re.findall(r"[A-Za-z][A-Za-z0-9'+.-]*", strip_code(text))
    tail = [w for w in words[1:] if len(w) > 3 and w.lower().strip(".") not in PROPER and not w.isupper()]
    if len(tail) >= 2 and all(w[0].isupper() for w in tail):
        out.append(f"heading isn't sentence case: {text!r}")
    return out


def check_file(path: Path) -> list[str]:
    rel = path.relative_to(ROOT)
    findings: list[str] = []
    in_fence = False
    in_comment = False
    for n, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if FENCE_RE.match(raw.strip()):
            in_fence = not in_fence
            continue
        if in_fence:
            continue
        if "<!--" in raw:
            in_comment = "-->" not in raw
            continue
        if in_comment:
            in_comment = "-->" not in raw
            continue
        line = strip_code(raw)

        # Links first: a link target is allowed to contain anything.
        for m in list(LINK_RE.finditer(raw)) + list(HTML_REF_RE.finditer(raw)):
            target = next((g for g in m.groups() if g), "")
            if re.match(r"^(https?:|mailto:|#|data:)", target):
                continue
            file_part = target.split("#", 1)[0]
            if file_part and not (path.parent / file_part).exists():
                findings.append(f"{rel}:{n}: dead link {target}")

        if rel.name in VERBATIM:
            continue

        if "\u2014" in raw:
            findings.append(f"{rel}:{n}: em dash; use a comma, colon, semicolon or parentheses")
        prose = re.sub(r"\]\([^)]*\)", "]", line)
        prose = re.sub(r"https?://\S+", "", prose)
        prose = re.sub(r"""(href|src)=["'][^"']*["']""", "", prose)
        for m in FORBIDDEN_RE.finditer(prose):
            findings.append(f"{rel}:{n}: forbidden word {m.group(1)!r}")
        if re.match(r"^#{1,6}\s", raw):
            for f in heading_findings(raw.lstrip("#").strip()):
                findings.append(f"{rel}:{n}: {f}")
        if re.search(r"\b(TODO|FIXME|your-api-key|example\.com)\b", raw):
            findings.append(f"{rel}:{n}: placeholder text")
    return findings


def main(argv: list[str]) -> int:
    if argv:
        files = [Path(a).resolve() for a in argv]
    else:
        files = sorted(
            p
            for p in ROOT.rglob("*.md")
            if not any(part in {"target", ".git", "node_modules", "corpus", "artifacts"} for part in p.parts)
        )
    findings = [f for p in files for f in check_file(p)]
    for f in findings:
        print(f)
    print(f"checked {len(files)} files, {len(findings)} findings")
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
