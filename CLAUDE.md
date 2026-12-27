# EnviroMentat

An environment variable viewer for Linux that can also add folders to your `PATH`. It shows what your settings are, on this computer or on a server over SSH, and why they have those values.

It is read-only, with one exception: the window can add folders to the user's own `PATH`, and change or remove only the ones it added (spec §2.1, §10). The CLI never writes.

**The spec is `docs/SPEC.md`. Read it before changing anything**; its principles (§2), scope (§3) and conventions
for Claude Code (§15) are the rules for this project. When the spec and reality disagree, stop and flag it, and
propose a spec update, rather than working around it.

## Layout

A Cargo workspace (spec §4). Packages are named `enviromentat-<folder>`:

| Folder | Kind | What |
|---|---|---|
| `crates/core` | lib | Model, resolution, parsers, diff, masking. Pure: no filesystem, network or processes |
| `crates/collect-local` | lib | Gathers a snapshot from this machine |
| `crates/collect-remote` | lib | Asks the CLI on a server for its views, over the system `ssh` (spec §7.4) |
| `crates/path-folders` | lib | Writes the folders the window adds to the user's own `PATH` (spec §10). The only crate that writes; only `gui` uses it |
| `crates/helper` | bin | The privileged helper: named read-only operations, one per launch (after version 1) |
| `crates/words` | lib | Facts into words (skip reasons, notes, doubts, later problems), in Fluent files |
| `crates/view` | lib | The views: what each screen shows, as data and JSON; the boundary front ends present (spec §4) |
| `crates/cli` | bin | A front end: the views as text for people, `--json` for scripts |
| `crates/gui` | bin | The Tauri front end: a few commands in Rust, its page (HTML, CSS) in `ui/`, its script in TypeScript in `ts/` |
| `fixtures/` | | Sample snapshots and startup files for tests; `ubuntu/` and `linuxmint/` hold Ubuntu 24.04's and Mint 22.3's stock files (each built by its `fetch.sh`); `inventory.sh` lists a machine's startup files, read-only, for a new distro |
| `platforms/` | | One XML manifest per distro: which startup files are read, in what order, and how to recognise it (spec §3) |
| `packaging/` | | The menu entry, and the script that lists the licences of the code built in; `package-deb.sh` at the root builds the `.deb` |
| `licenses/` | | Third-party licence texts: the fixtures' packages' copyright files (`ubuntu-fixtures/`, `linuxmint-fixtures/`), and the texts of crates that come without theirs (`crates/`) |
| `docs/` | | The spec; how to add a distro (`adding-a-distro.md`, from the first manifests) |

## Commands

```sh
cargo build --workspace
cargo test --workspace
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
(cd crates/gui && npm test)
```

All five pass before every commit. The GUI's build compiles and type-checks its TypeScript, so it needs Node
(the version in `crates/gui/.nvmrc`) and the page's tools: run `npm ci` in `crates/gui` once, and again when its
`package-lock.json` changes. Never `npm install` or `npm update` without asking: new versions follow the
dependency rules (spec §4, §15).

## Rules in short (the spec has the reasons)

- Build milestone by milestone (§14), each leaving `main` working; small commits, tests alongside code.
- `unsafe` is forbidden workspace-wide (`[workspace.lints]`); ask before lifting it anywhere.
- Ask before adding any dependency not in §15's starting list.
- Never run `sudo` or `pkexec`, or change files outside the workspace, without asking first.
- Never read, print or commit real secrets from this machine's environment: tests use fixtures only.
- The project is also a way to learn Rust: clear, idiomatic code over clever code; short comments on non-obvious ownership and
  lifetime choices; new concepts explained briefly in the commit message.
