# AGENTS.md — How to work on Talecraft

These rules apply to **every contributor: humans and AI coding agents**. Read
[`docs/SPEC.md`](docs/SPEC.md) before changing behaviour. Pick work from
[`TODO.md`](TODO.md).

---

## 1. Golden rules

1. **`main` is always releasable.** Never push to `main` directly. Everything goes
   through a PR.
2. **One PR = one TODO item** (or one bug). Small and reviewable: under about 400 changed
   lines, excluding generated files and snapshots.
3. **The core owns the truth.** No game logic in the TUI or Godot. If a frontend needs
   something, add it to the protocol first.
4. **Every change runs the gauntlet** (§3) until it is fully green before you ask for a
   review.
5. **Spec, code and TODO move together.** If behaviour changes, update `docs/SPEC.md`
   in the same PR. Check off the TODO item in the PR that finishes it.
6. **Secrets never enter the repo**: no API keys in code, tests, fixtures, scenarios,
   saves or logs. Use env vars and the mock provider.

## 2. GitHub flow

```
main ──●────────────●──────────●──►
        \          / (squash)  /
         feat/inventory-mechanic
```

1. **Sync:** `git switch main && git pull --ff-only`
2. **Branch** from `main` with a typed, kebab-case name:
   - `feat/<thing>`, `fix/<thing>`, `refactor/<thing>`, `docs/<thing>`,
     `test/<thing>`, `chore/<thing>`
3. **Commit** often with [Conventional Commits](https://www.conventionalcommits.org):
   - `feat(core): add inventory capacity validation`
   - `fix(tui): keep input focus after minigame exit`
   - Scopes: `core`, `protocol`, `ai`, `agents`, `script`, `mcp`, `net`, `mechanics`,
     `tui`, `godot`, `scenarios`, `docs`, `ci`
   - Breaking protocol or pack-format changes: `feat(protocol)!:` plus a `BREAKING
     CHANGE:` footer
4. **Run the gauntlet loop** (§3) until it is green.
5. **Push and open a PR** early as a **draft** if you want feedback. Mark it ready once
   the gauntlet passes:
   - Title is a conventional-commit line. Body: *what*, *why*, *how tested*, linked
     TODO item or issue, and screenshots or snapshots for UI changes.
6. **CI** must pass (it runs the same gauntlet).
7. **Review:** at least one approval. An AI agent never approves its own PR. It
   **merges only when the repository owner explicitly asks it to** in the conversation,
   and then only PRs whose CI passes. Otherwise, a human merges.
8. **Squash-merge** and delete the branch.
9. **Rebase, don't merge**, to update a branch: `git fetch && git rebase origin/main`.

Large features: split them into stacked PRs, or land them behind a config flag. Never
let a branch live longer than a few days.

**Nightly:** `main` is built and tested every night on Linux and Windows
(`.github/workflows/nightly.yml`), and on macOS an hour later in a workflow of its own
(`macos.yml`), so that pull requests never wait for one of GitHub's scarce macOS machines.
All is published as the rolling `nightly` pre-release. A
red nightly is a bug with top priority: it usually means something only breaks on
another OS. Fix it before starting new work.

## 3. The gauntlet loop

The gauntlet is a fixed series of checks that a change must survive. The **loop** means
you repeat *change, gauntlet, fix* until every stage passes, **without skipping or
weakening a check to make it pass**.

### 3.1 Stages (`scripts/gauntlet.sh`)

Run in order. Stop at the first failure.

| # | Stage | Command (planned) | Catches |
|---|---|---|---|
| 1 | Format | `cargo fmt --all --check` | Style drift |
| 2 | Lint | `cargo clippy --workspace --all-targets --locked -- -D warnings` | Bugs, smells |
| 3 | Build | `cargo build --workspace --all-targets --locked` | Compile errors, GDExtension build |
| 4 | Tests | `cargo test --workspace --locked` (unit, integration, doc and snapshot tests, with `INSTA_UPDATE=no`) · `packaging/appimage/test-apprun.sh` · `scripts/test-install.sh` | Logic bugs, broken start menu integration, broken installer |
| 5 | Protocol | `talecraft schema --check protocol/schema.json` (the generated schema is up to date) | Frontend/core drift |
| 6 | Scenario walkthroughs | `talecraft test scenarios` (`*.walk` files, mock provider) | Puzzles and mechanics regress |
| 7 | TUI snapshots | No unreviewed `*.snap.new` / `*.pending-snap` files (the tests run in stage 4) | Blindly accepted layout changes |
| 8 | Godot headless | Every `*.gd` through `godot --check-only` (parse and type errors), then `godot --headless --path godot -s tests/run.gd` | Godot client breakage |
| 9 | Supply chain | `cargo deny check` | Bad licenses, vulnerable crates |
| 10 | Secrets scan | `gitleaks git` (history) + `gitleaks dir` (working tree, minus ignored files) | Leaked keys |

`scripts/gauntlet.sh --fast` runs stages 1–4 for quick inner loops. The full gauntlet is
required before you mark a PR ready. `--list` lists the stages.

A stage is **n/a** only when what it checks does not exist yet (no `godot/` project, no
`*.walk` files). A **missing tool is a failure**, with an install hint. Tools needed
locally: Rust stable (with rustfmt and clippy), `cargo-deny`, `gitleaks`, and, once
`godot/` exists, Godot 4.7+ and `desktop-file-validate` (desktop-file-utils). GDScript
is checked with Godot's own parser, so no extra Python tools are needed. CI (`.github/workflows/gauntlet.yml`) runs the
same script.

### 3.2 The loop

```
┌─► 1. PLAN    Restate the TODO item. List acceptance checks with expected results.
│   2. TEST    Write or extend the failing test(s) that encode those checks.
│   3. BUILD   Make the smallest change that passes them.
│   4. RUN     scripts/gauntlet.sh   (use --fast while iterating, full at the end)
│   5. READ    On failure, find the root cause from the first failing stage. One line.
└── 6. FIX     Fix the cause, not the symptom. Go back to 4.
    7. REVIEW  Green? Self-review the diff (§4), then open or ready the PR.
```

Loop rules:
- **Never** delete, `#[ignore]`, `#[allow(...)]`, or loosen a test or lint rule to get green,
  unless the PR description explains why the check itself was wrong.
- **Never** update snapshots blindly. Look at the diff and say in the PR why it changed.
- If the same stage fails **3 loops in a row** with no progress, stop. Write down what
  you tried, and ask a human (or open a draft PR with the findings).
- A flaky test is a bug. Fix it or file an issue; do not rerun until it passes.

## 4. Self-review checklist (before marking ready)

- [ ] The diff only contains the PR's purpose (no drive-by refactors)
- [ ] Public items have `///` docs; no `unwrap()`/`expect()` outside tests without a
      comment saying why it cannot fail; no new `unsafe` without a `// SAFETY:` note
- [ ] New mechanics or tools are documented in the SPEC
- [ ] New AI tools have a JSON schema, validation, a mode permission, an undo path and a test
- [ ] The protocol changed? `protocol/schema.json` is regenerated, both frontends handle it
      (or the PR says which follow-up does)
- [ ] UI changed? It works at 80×24 (TUI) and has a text fallback for every visual
- [ ] No secrets, no real API calls or real MCP servers in tests (use mocks)
- [ ] Multiplayer-visible change? Hidden info (whispers, `ai` docs, keys) cannot leak to other players; a test proves it
- [ ] `TODO.md` is checked off; `docs/SPEC.md` is updated if behaviour changed

## 5. Project layout (target)

```
Cargo.toml              workspace (shared deps, [workspace.lints])
crates/
  talecraft-core/        state, events, scenario loader, mechanics, command parser, modes
  talecraft-protocol/    serde message types, transports (in-process, WebSocket)
  talecraft-ai/          Provider trait, providers, context builder, tool registry, orchestrator
  talecraft-script/      sandboxed Lua runtime: scripts, mixins
  talecraft-mcp/         MCP client + server (rmcp)
  talecraft-session/     library, saves, narrator turns: a game for any frontend
  talecraft-tui/         ratatui renderer only
  talecraft-godot/       gdext GDExtension (cdylib) embedding the core
  talecraft-cli/         `talecraft` binary: play | host | join | serve | mcp | new | test
godot/                  Godot 4 project (layout + input only)
protocol/               schema.json, generated from talecraft-protocol
scenarios/              example packs, one per complexity level
scripts/                gauntlet.sh and dev helpers
docs/                   SPEC.md, adr/, NAMES.md
```

## 6. Notes for AI agents specifically

- Read `docs/SPEC.md` and the relevant source before editing. Don't guess APIs.
- Prefer the mock provider. Make real model calls only if the human asks, and never
  commit their output as fixtures without review.
- Say what you will change before changing it. Report gauntlet results honestly,
  including failures.
- Stay inside the TODO item's scope. Note other issues you find in the PR description
  or as new TODO lines instead of fixing them on the side.
- Do not merge unless the repository owner explicitly asks you to (§2.7). Never
  force-push to `main`, change branch protection, or edit CI to bypass a stage.
