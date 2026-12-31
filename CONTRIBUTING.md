# Contributing to GM-STORM1

Thank you for contributing! Please keep all issues and pull requests **succinct, focused, and easy to scan** — brief, clear descriptions are strongly preferred over walls of text.

> **Privacy & Safety Note:** Never attach official firmware binaries (`GM1__V11.bin`), private camera dumps, personal photo metadata, or `build/` artifacts to public issues or pull requests.

---

## Picking Up Tasks

Please **do not duplicate active work listed in `notes/`** — those dated logs track items we are already actively implementing and testing. For tasks open to external contributors, check GitHub Issues labeled **[`good first issue`](https://github.com/JoshuaStorm/gm-storm1/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22)** (or comment on an issue first to coordinate).

---

## Reporting Issues

Label every issue as **`Bug Report`**, **`Feature Request`**, or **`Question`**.

### Questions
Label: `Question`

Simple questions do not need a template — just ask clearly and directly.

### Bug Reports
Label: `Bug Report`

Use this concise format:

```markdown
## What is the issue
One or two clear sentences describing expected vs. observed behavior (include simulator vs. physical GM1 context if applicable).

## To reproduce
1. Step one
2. Step two
3. Observed result
```

### Feature Requests
Label: `Feature Request`

Title your issue **`Feature Request for <short feature name>`** and use this format:

```markdown
## Motivation
Brief explanation of the problem or workflow this improves.

## Description of how it should work
Concise description of the expected user-facing behavior or controls.
```

---

## Opening Pull Requests

Before opening a PR, make sure the full CI gate passes locally:

```sh
./tools/ci.sh
```

### Performance Improvements
Performance improvements are welcome! When submitting an optimization, **establish and commit the baseline benchmark/budget assertions in a separate commit first**, followed by the optimization commit in the same PR. That makes it easy to verify passing tests and exact before/after numbers on both the original and new implementations.

Keep PR descriptions brief and structured using this template:

```markdown
## Change Description
1–3 sentences summarizing what changed and why.

## Testing Done
- Brief bullet list of tests, simulator journeys, or hardware checks run.

## Media
Images, GIFs, or short clips showing any visible UI or rendering changes (omit or note "N/A — backend/test only" if not applicable).
```
