# pdd

Use the devcontainer for development. Run commands from the repository root.
Check the `DEVCONTAINER` environment variable first. If it equals `true`, you are
already inside the devcontainer and can run commands directly. Otherwise, use
`devcontainer exec --workspace-folder . <command>` from the host.

## Source of truth

Read [bootstrap/](bootstrap/promise.mdx) from the root down before changing the
specification, CLI tool or skills. It holds the promises, directions and decisions
this repository is developed from. If work conflicts with it, raise the conflict
instead of silently diverging.

## Rust checks

- Run `make check quick` while editing. Use `cargo fmt --all` to apply formatting.
- Run `make check pre-commit` before committing. It checks formatting, runs Clippy with warnings denied, tests the workspace, builds it and runs `pdd lint` on `bootstrap/`.
- CI runs `make check review` on pull requests and `make check pre-merge` on pushes to `main`. If a merge queue is added, it should run `pre-merge` too. Each level includes the previous one.

The Makefile dispatches to Moon. Define shared check levels in
`.moon/tasks/all.yml` and workspace Cargo tasks in `moon.yml`.
Keep the Rust version and components in `rust-toolchain.toml`.

## Devcontainer

Read the [Rulesy workflow skill](agent/skills/rulesy-workflow/SKILL.md) before
changing provisioning. The skill and its references come from
[Rulesy](https://github.com/notwillk/rulesy/tree/4e4f3b10bc92fca553aebc2da94f4abc7fba3cd7/skills/rulesy-workflow).

The Rulesy feature runs checks and fixes on creation and startup. Include
tool-specific rule files from `.devcontainer/rulesy.yaml` in dependency order.
Keep checks read-only and fixes repeatable and non-interactive. Verify pinned
downloads on both x86_64 and arm64.

Inside the container, run `make devcontainer check` to inspect failures and
`make devcontainer fix` to apply repairs. Rebuild the container after changing
the base image or feature.

## Stacked pull requests

The devcontainer installs the `gh stack` extension and the matching gh-stack
skill for Codex and Claude Code at user scope inside the container. If GitHub
authentication was unavailable at startup, run `gh auth login --hostname github.com`
and then `make devcontainer fix`. Verify with `gh stack --help`.
