# AGENTS.md

This file is the only binding document. Do not create or edit other markdown files.

## Build

- Rust edition 2024, resolver 3, toolchain pinned in `rust-toolchain.toml`.
- Dependency versions: only in `[workspace.dependencies]`.
- `monk install` installs hooks from `monk.yaml` (fmt, clippy); run `cargo nextest run --workspace --locked --no-tests=pass`
  before handover.
- No hosted CI: do not create `.github/workflows/`.

## Project kind

Reveal is an application, not a library. No doc comments, no rustdoc.

## Code

- No comments. `///` and `//!` are forbidden. `//` only for facts the code cannot
  express, `unsafe` safety justification, or ported-code license headers.
- `unsafe` is allowed where it avoids a measurable cost (zero-init, copies, bounds checks in
  hot paths) or at an FFI boundary; keep the block minimal and justify its invariants with a
  `// SAFETY` comment.
- No dead code, commented-out code, or `TODO`.
- Modules are domains, never kinds of code: no `utils`, `helpers`, `common`, `types`.
- Crates live in `crates/`; volatile crates depend on stable crates.
- One source of truth for every value, list, and rule.
- No mutable globals. Read env and files once in `main`, parse into types, pass down.
- Logic is pure; I/O at the edges.
- No trait, generic, flag, or parameter with fewer than two current uses.
- Public API returns the smallest type that answers the caller; hashes, internal ids, and
  cursors stay private.
- Replace a special case (`if` for one value, swallowed error, retry, sleep) with the
  general rule; do not add it.
- Names: units in suffix (`timeout_ms`), booleans are predicates (`is_pending`).

## Tests

- Do not commit tests unless the user asks.
- Committed tests: snapshot or fuzz only, through public interfaces, and must be able to
  fail.
- Verify with scratch tests; delete them before handover.

## Commits

- One logical change per commit. Subject like `Add feature`. No scope prefix, no body.
- Never edit, revert, reformat, or absorb uncommitted worktree changes you did not make.
  If they overlap your task, stop and ask.
