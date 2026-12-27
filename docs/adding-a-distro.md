# Adding a distro

EnviroMentat knows a distro through two things: a **platform manifest** (`platforms/<id>.xml`), which says
which files each reader reads, in what order and format, and how to recognise the distro; and **fixtures**
(`fixtures/<id>/`), the distro's own stock startup files, which the tests read in place of a real machine.
Nothing else changes: no code, no parsers, no UI (spec §3). A pull request with both is welcome.

This is the procedure as first done for Ubuntu 24.04, then followed for Linux Mint 22.3. It is written for a
person, and plain enough for an AI agent helping one to follow; the privacy rules apply to both.

## Before you start: privacy

You'll be looking at a real machine, and a machine's startup files and environment can hold secrets
(tokens, passwords, private addresses). So:

- **The inventory reads names, never contents.** It prints file names, sizes, links, package names and
  versions, and whether a file differs from its package's copy. Its one exception is the `/etc/pam.d` lines
  that mention `pam_env`: system configuration, no values.
- **The machine's owner runs it, into a file, and reads that file first**, before showing it to anyone or to
  any tool. If an AI agent is helping, the agent reads the file only after the owner has; reading is sending,
  since an agent runs on its provider's servers.
- **Nothing from the machine becomes a fixture.** Fixtures come from the distro's published packages
  (below). What only the machine has (its locale, its accounts) is made up.
- **Trying the app uses the fixtures** (`--root fixtures/<id>/tree --home /home/u`), never the real
  environment, while you work.

## 1. The inventory

On a machine running the distro, as its owner:

```sh
sh fixtures/inventory.sh > inventory.out                    # this machine
ssh <host> sh -s < fixtures/inventory.sh > inventory.out    # another one
```

Read `inventory.out`. It tells you:

- **The system**: `/etc/os-release`'s `ID` and `VERSION_ID` (detection, and the release you check), the init
  system, the login shell, the display manager.
- **Which startup files exist**, with their sizes and links: the readers' files today (spec §7.1).
- **Which package each comes from**, at which version and from which archive. A derivative may pin its own
  build of a base package (Mint pins its own `base-files`): fetch that one, not the base distro's.
- **Whether any differs from its package's copy** (`dpkg -V`): the fixtures stand for the stock distro, so a
  changed file means the package's copy is the one to use, and the change is the machine owner's, not the
  distro's.
- Which files come from **no package**: made by an installer or by hand. Those are made, not copied (step 3).

A distro without `dpkg` needs the same facts from its own tools (`rpm -qf` and `rpm -V`, `pacman -Qo` and
`pacman -Qkk`); the script is Debian-family only for now.

## 2. Fetch the packages: `fixtures/<id>/fetch.sh`

Copy `fixtures/ubuntu/fetch.sh` and change its lists:

- **`PACKAGES`**: `package=version sha256`, at the version the inventory showed, for each package that holds a
  file the readers read (or `/etc/skel`'s). Not every package the inventory names: leave out those whose only
  files are pam.d files for services the app doesn't model, and those the machine's owner installed, which a
  stock install lacks. The inventory can't tell the second kind
  apart: check against what a fresh install holds (Ubuntu publishes the list beside each ISO, as `.manifest`),
  or the distro's own documentation. Put `-` for the sum, run the script, and record the sum it prints (apt has
  checked the download against the archive's signatures). Exact versions and sums make the fixtures the same
  for everyone, and show in a diff when they change. For a derivative, the packages it shares with its base
  distro should have the sums the base's `fetch.sh` records: a cheap cross-check.
- **`FILES`**: which file of which package goes where in the tree. Take only the files the readers read,
  plus `/etc/skel`'s, copied again as the made-up account's home (`home/u/`).

The script downloads (`apt-get download`), checks each sum, unpacks (`dpkg-deb -x`; nothing is installed or
run), copies the files, and copies each package's copyright file to `licenses/<id>-fixtures/`. It refuses
if the tree or the licence folder already exists.

**Compare sizes**: every file in the tree should have the size the inventory showed for the machine's copy
(a file the machine changed is the exception, and the inventory said so). A mismatch means the wrong package,
version or path.

## 3. Files no package holds

Make each one the way its maker makes it, and say how in the fixtures' README:

- **Copied by a package's script**: take the source file from the package (Ubuntu's `/etc/profile` is
  `base-files`' `/usr/share/base-files/profile`).
- **Written by a package's script**: write what the script writes, and have `fetch.sh` check the script
  still writes it (Ubuntu's `/etc/environment`, from `libpam-modules`' install script).
- **Set by the installer or the owner**: made up, and plainly so (a `LANG=C.UTF-8` locale; one account `u`
  with bash as its login shell; `proc/1/comm` saying `systemd`).

Keep links as the distro ships them, absolute ones included: the app resolves them inside the fake root.

## 4. Licences and the README

Each fixture stays under its own package's licence; `fetch.sh` has copied the notices. Check that every
licence allows redistribution, and write `fixtures/<id>/README.md`: where the files come from, what is made
up and how, what is left out and why, and the licences in short. `fixtures/ubuntu/README.md` is the model.

## 5. A first test on the tree

`crates/collect-local/tests/<id>_fixtures.rs`: each reader finds the files you expect, in order, and the
status line detects the distro. `crates/collect-local/tests/ubuntu_fixtures.rs` is the model. Look at the
app's view of the tree too:

```sh
cargo run -p enviromentat-cli -- files --root fixtures/<id>/tree --home /home/u
```

and note anything surprising: a stock distro that looks broken is either a real problem in the distro worth
showing, or a gap in the app to fix (with a test) before going on.

## 6. The manifest: `platforms/<id>.xml`

Start from the closest manifest (`platforms/ubuntu.xml` for Debian-family distros) and change what the
distro does differently. Every rule should carry its reason as a comment, from the distro's documentation
or packaging, never only from one machine: a machine shows which files exist, not which are read, or in
what order.

- **`<platform id name format="1">`**: `id` as in the file name, `name` for people.
- **`<detect>`**: `os-release-id` (`ID` in `/etc/os-release`), `init`, `login-shell`. All must hold.
- **`<checked release how fixtures>`**: the release you checked (`VERSION_ID`), `how="real-machine"` if it
  was checked on a machine running it, `how="fixtures"` if against the fixtures only, and the fixtures'
  folder. Other releases are read with the same rules, labelled "not checked".
- **`<reader name format>`**, `login-shell`, `terminal-window`, `pam` or `environment-d`, each holding its rules in the order the
  reader reads:
  - `<file path format? via?>`: one file, read if it exists; `~/` is the user's home folder.
  - `<glob path order if-file-mentions?>`: `<folder>/*<suffix>`, sorted by `bytes` or `language`; read only
    if the file before it mentions the text given.
  - `<first-existing>`: only the first file that exists is read, the others shown as skipped.
  - `<sets-nothing path>`: a file that sets no variable and reads no other file, so not followed when a
    shell file reads it. The tests check this against the fixtures, so list only what passes.
  - `<merged-folders suffix>` with `<folder>` and `<config-home-folder>`: systemd's `environment.d` rules.
  - `<runs-programs>` with `<folder>` and `<reads-the-above>`: programs that add settings no file shows.

A derivative whose startup files come from its base distro's packages, read the same way, has the base's
readers under its own names (`platforms/linuxmint.xml` is Ubuntu's with four lines changed). Say so in the
manifest's opening comment, and add a test that holds the two manifests' readers equal, so that a later
change to either is a decision, not drift.

A distro that needs a rule this list lacks needs a new rule kind, written in Rust with tests: manifests
describe, they never compute. Say so in the pull request rather than bending a rule to fit.

Add the manifest to `BUILT_IN` in `crates/collect-local/src/platform.rs`. The test suite loads every built-in
manifest, checks it, and checks its claims against its fixtures: a broken manifest fails the build.
`enviromentat manifest check <file> [--fixtures <dir>]` does the same for one manifest, before it is
built in: it lists every problem, checks each claim against the fixtures, checks that the tree is detected as
this manifest with a release `<checked>` lists, and then shows what each reader reads from the tree (spec §3):

```sh
cargo run -p enviromentat-cli -- manifest check platforms/<id>.xml --fixtures fixtures/<id>
```

## 7. Updating

For a new release, or newer packages: run the inventory again, change the versions in `fetch.sh` (sums to `-`,
then recorded), and run it into a fresh tree. The fixtures' diff and the tests show what changed; the
manifest changes only if the distro changed how its files are read. Update `<checked>` when you have checked
the new release.
