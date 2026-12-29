# pdd

Promise Direction Decision (driven development).

PDD gives humans and agents a shared understanding of what they are building and
why. This repository is for developing:

- a specification for describing a project as a tree of promises, directions and
  decisions, written in MDX
- a CLI tool
- a set of agent skills

The project is at an early stage. The specification is being written. The CLI tool
starts with `pdd lint`, and the skills are not defined yet. The source of truth is
the [bootstrap directory](bootstrap/promise.mdx), which describes PDD in its own
form.

## Getting started

Development happens in the [devcontainer](.devcontainer/devcontainer.json). Open
the repository in an editor that supports devcontainers, or use the
[Dev Container CLI](https://github.com/devcontainers/cli):

```bash
devcontainer up --workspace-folder .
devcontainer exec --workspace-folder . make check pre-commit
```

[Rulesy](https://github.com/notwillk/rulesy) installs the pinned tools when the
container is created and repairs them when it starts. Inside the container:

```bash
make devcontainer check   # report problems, change nothing
make devcontainer fix     # repair them
```

## Linting a tree

`pdd lint` checks a PDD tree's names and structure. The tree is `./pdd`, unless a
`.pdd.pkl` file in the repository's root directory says otherwise:

```pkl
baseDirectory = "docs/pdd"
```

The file can also change how severe each lint rule is, by id or glob. The last match
wins. Only `error` rules make lint fail:

```pkl
rules {
  ["*"] = "error"
  ["decision-*"] = "warn"
}
```

The [rule ids](bootstrap/cli/lint/01MB04HHFBYSP4SSR22S47V8E1-rule-ids.mdx) and
[levels](bootstrap/cli/lint/01MB04HHFQPS21N5SPFNDNHMS7-rule-levels.mdx) are listed in the
bootstrap. Use `--level <level>` to choose which rules to check.

To keep other files in the tree, such as images, list them in a `.pddignore` file. It has
the same syntax as `.gitignore`, and [works in any directory](bootstrap/structure/01MB062X6QGGNZ7BNQGEAYT6KF-pddignore.mdx)
from the one containing `.pdd.pkl` down.

Use `--jsonl` to get each violation as a JSON object on its own line, for programs
and agents.

The command finds the config file from any directory below it. Use `--config <path>` for
a file somewhere else. This repository's [.pdd.pkl](.pdd.pkl) points to
`bootstrap`, so this checks its own tree:

```bash
cargo run -- lint
```

## Checks

Run `make check <level>` from the repository root. Each level includes the ones
above it.

| Level | When | Adds |
| --- | --- | --- |
| `quick` | While editing | Formatting check |
| `pre-commit` | Before committing | Clippy with warnings denied, tests, build, `pdd lint` on `bootstrap/` |
| `review` | On pull requests | Nothing yet |
| `pre-merge` | On pushes to `main` | Nothing yet |

[GitHub Actions](.github/workflows/checks.yml) runs the last two. Use
`cargo fmt --all` to apply formatting.

The levels are [Moon](https://moonrepo.dev/moon) tasks defined in
[.moon/tasks/all.yml](.moon/tasks/all.yml), and the Cargo tasks they run are in
[moon.yml](moon.yml).

## Contributing

See [AGENTS.md](AGENTS.md) for the development workflow.

## License

[MIT](LICENSE)
