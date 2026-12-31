# pdd

Promise Direction Detail (driven development).

PDD gives humans and agents a shared understanding of what they are building and
why. This repository is for developing:

- a specification for describing a project as a tree of promises, directions and
  details, written in MDX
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

`pdd lint` checks a PDD tree's names, structure and entities. The tree is `./pdd`, unless a
`.pdd.pkl` file in the repository's root directory says otherwise:

```pkl
baseDirectory = "docs/pdd"
```

The file can also change how severe each lint rule is, by id or glob. The last match
wins. Only `error` rules make lint fail:

```pkl
rules {
  ["*"] = "error"
  ["detail-*"] = "warn"
}
```

The [rule ids](bootstrap/cli/lint/01MB04HHFBYSP4SSR22S47V8E1-rule-ids.mdx) and
[levels](bootstrap/cli/lint/01MB04HHFQPS21N5SPFNDNHMS7-rule-levels.mdx) are listed in the
bootstrap. Use `--level <level>` to choose which rules to check.

Give a word a specific meaning with [`pdd.term`](bootstrap/specification/entities/01MB0AESCEW1FWPEBX2YQB5BJ5-term.mdx).
Define it where it is first used, and refer to it everywhere else:

```mdx
A <pdd.term id="node" definition="A directory in the tree.">node</pdd.term> has content.
The <pdd.term ref="#node" /> at the top has a promise.
```

In other files, the `ref` is the term's [ID](bootstrap/specification/ids/01MB5E7RE5Z5PTH6DXSXN4VHCE-id-format.mdx),
such as `pdd:term:cli/<ulid>-nodes.mdx#node`. Lint checks that every `ref` matches a term.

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

## Looking up an entity

`pdd entity` prints what an [ID](bootstrap/specification/ids/01MB5E7RE5Z5PTH6DXSXN4VHCE-id-format.mdx)
refers to, as [JSON](bootstrap/cli/entity/01MB5K7SHXT8SK2KD7RE5QJ25C-prints-json.mdx), with its current hash.
Put the ID in quotes:

```bash
cargo run -- entity 'pdd:term:specification/<ulid>-tree-of-mdx-files.mdx#node'
```

If the ID has a hash and the entity has changed since, the object also has
`"_changed": true`, and the exit status is 1.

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
