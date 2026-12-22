---
name: Bug report
about: Something behaves differently from the docs
labels: bug
---

**What happened**

**What you expected**

**Reproduce**
The smallest `ghost` invocation or policy file that shows it.

**Environment**
Output of `ghost --version` and `ghost doctor`, kernel (`uname -r`), install method.

**Audit log**
If a run is involved, the output of `ghost trace <run-id>`. Redact anything private first; the log is already
redacted for tokens and `Authorization` headers.
