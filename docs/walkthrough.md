# Walkthrough

The intended CLI workflow is shown below. The CLI currently supports version output only, so these commands aren't executable yet.

```sh
mkdir hello-ghost && cd hello-ghost
ghost init
ghost run "create hello.txt with hello" --provider mock
cat hello.txt
ghost trace --last
```

The intended run selects the mock provider locally, validates the plan, writes the file, and records the events. The trace command is part of that proposed workflow.
