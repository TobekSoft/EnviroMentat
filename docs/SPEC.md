# EnviroMentat — Specification (v1)

> "Your environment's personal Mentat."
> Written for whoever works on the app: people, and their AI agents (§15).

---

## 1. Purpose

EnviroMentat is an **environment variable viewer for Linux that can also add folders to your `PATH`** (put this way 2026-12-27, with most of it built). It shows what your settings are, on this computer or on a server you reach over SSH, and **why** they have those values. It changes one thing only: the folders it added to your own `PATH` on this computer (§2.1, §10).

Existing tools (`printenv`, `systemctl --user show-environment`, `/proc/<pid>/environ`) each show one slice. Nothing shows, in one place:

1. the **resolved value** (flat view),
2. the **layers behind it** with the winner highlighted (stack view), and
3. **who is looking** (you, here or on a server; after version 1, administrator via sudo and another user).

The target user is a competent Linux desktop user or developer who notices the mess (e.g. "why does Postman see something different from my terminal?") but does not enjoy shell archaeology. Design test: **would Pooh understand this screen?** If not, it needs a plain-language label or it doesn't belong in v1.

**For the rest of us** (2026-12-14). The terminal's tools are for looking things up: they answer a question
you already know how to ask (`echo $JAVA_HOME`, `grep JAVA_HOME ~/.profile`), for someone who knows what
environment variables are, where they're kept, and exactly what they're after. This app is for finding out,
for everyone else: what is set, where it comes from and why it differs, without knowing what to ask first.
And two parts stay hard even for someone at home in the terminal, since no terminal tool shows them: where a
value came from (the chain of files and lines that set it, like a stack trace) and why another program has
another value (its context: what started it, and when).
Environment variables are state nobody can see (a terminal shows one only when asked, and the answer scrolls
away), so the app holds them on screen. Two users above all: the one who notices the mess (above), and the one
**told to set a variable**, by a README or an install guide, who doesn't know where, how, or why it didn't
stick (`how-to`, §10).

## 2. Principles (non-negotiable)

1. **Read-only, except for the `PATH` folders it added itself** (revised 2026-12-27, was "Read-only in v1"). The window can add a folder to the user's own `PATH`, and change or remove a folder added that way. Everything else is view-only, for the reason the rule was made: startup files are small programs whose result is known only when they run, so changing lines the app didn't write is likely to break them, and a broken one can stop the desktop session from starting. `PATH` is the exception because adding a folder is probably the commonest change people need, and it is simple: a new line that keeps what `PATH` holds, with nothing existing changed. The CLI never writes. (The app may also keep its own settings under the XDG config dir, and puts a copy of its CLI on a server it shows, §7.4.)
2. **Never run the GUI as root.** Privileged reads happen in a tiny helper, launched per action, then it exits. No lingering root process.
3. **Honest about uncertainty.** What is known is shown as known; what isn't is marked in its own place, in words, with why (§5, Doubts): the part of a value that isn't known, a line that may not run, a source that is unknown ("source unknown"). Never a general label over the whole value (reworded 2026-12-25, was "label it **estimated**": it either is or it isn't, and "estimated" made a value with one unknown part look like a guess from end to end). Never fake precision.
4. **Secrets masked by default.** Click to reveal. Never write unmasked secrets to logs, caches, or "copy" output unless the user explicitly reveals them.
5. **The mode is always obvious.** Elevated or other-user views are visually unmistakable and auto-revert. Whose view it is shows in every mode, the current user's included (there, "Your settings" in the heading says it, §10), since what can be read and what a value resolves to depend on it (§5, Doubts).
6. **Linux only.** No cross-platform abstractions.
7. **Simplest thing that works.** Do not build abstractions for features outside v1 unless the item is listed under "Design for later" in §3.

## 3. Scope

### In v1
Narrowed 2026-12-27 to what a viewer needs, for a desktop and a headless server. What moved out is under After version 1, its design kept.
- **This computer, and a server over SSH**, in the same window (§7.4, §8): the server has no screen, so its settings are shown on this one.
- **What is shown:** what your account's startup files give, read as a login shell reads them, and the whole of `PATH` (§10).
- **Views:** flat list (name + resolved value); stack view (ordered layers, winner highlighted, shadowed values greyed); By place (the files, line by line); the entries of list-valued variables (`PATH`, `XDG_DATA_DIRS`, …) with existence checks; search.
- **Problems with the setup** (§10): departures from convention and fragile setups, found and located, graded, never fixed by the app (read-only).
- **Refresh** with highlight of what changed since the last capture, plus a plain-language note about what existing shells/apps won't see.
- **How to change a setting** (`how-to`, §10; decided 2026-12-12): for a setting to set, unset or add to, the
  file to edit, the exact line and where it goes, and when it applies. One answer for the user's account,
  terminals and desktop apps alike (decided 2026-12-14); in the CLI only (2026-12-27, below), for someone told to set a
  variable (§1). `how-to` never writes (§2.1): the user makes the
  edit, and `show` confirms it took.
- **Your `PATH` folders** (§10, 2026-12-27): in the window, add a folder to your own `PATH`; change, move or remove the folders added there. The only thing the app writes.
- **Provenance:** static layer detection.
- **Secret masking**, auto-detected system status line.

### After version 1, if use shows a need (2026-12-27)
Their sections stay in this spec as designs, not as work to do. Each keeps its milestone number (§14).
- **Why a program doesn't get a setting** (M6): the desktop session, a running process and a project folder as contexts, and Compare. On hold: a real question, but an occasional one. If it comes up in use, a smaller version goes first: marking what only terminals get.
- **Administrator's and another user's views** (M7, M8), with the privileged helper, the mode indicator and auto-revert.
- **The dynamic trace** (M10, §7.3).

### Out of v1 (do not build)
- Any write path other than your `PATH` folders (§10): editing or deleting a line the app didn't write, any other variable, undo/redo, transactions, journals.
- For anything but your `PATH` folders, the app writing the line itself, or opening an editor at it: `how-to` says what to write, the user writes it
  (2026-12-12: a broken startup file can stop the desktop session from starting, and a tool that never writes
  is one anyone can run on any machine; still true of the CLI, which never writes).
- A `how-to` panel in the window (2026-12-27): the command is enough. What most people come for, a folder in `PATH`, has its own screen there (§10), and the window still shows the steps where that screen can't write.
- A choice of context in `how-to` (terminals only, desktop only), considered and left out (2026-12-14): users
  don't know which context they mean, and settings that differ by context are what frustrates them; an expert
  who wants one already knows the file, and the stack view names it. Not planned for a later version either:
  revisit only if asked. `how-to` for system files and for other accounts: left out too (§10).
- Per-app override generator, post-install tidy assistant — v2.
- Remote **sudo** and remote **other-user** views — post-v1 (sudo over SSH needs TTY/password handling that needs its own design).
- Containers/CI providers (what a container gets from its compose file is Compost's work; below, Related
  apps), `direnv` execution, persistent cross-session history, audit-log export, scope-policy engine, fleet compare.
- Manifests for distros other than Linux Mint and Ubuntu (§3, §12: anyone may add one), non-bash shell parsing (fish/zsh quirks), non-systemd distros, NixOS/immutable distros: detect and show "not supported here", don't guess.
- A CLI-vs-GUI plugin system, a WASM build, a front end served to a browser (§11: no local server). (Tauri,
  once listed here, is the GUI's toolkit since 2026-12-12: a page in the app's own window, served with no port; §4.)

### Related apps: Compost (drafted 2026-12-12)

[Compost](https://github.com/TobekSoft/Compost), Tobeksoft's compose file compositor, works out what each container
gets from its compose file, env files and `.env`. EnviroMentat works out what the shell and the session give.
They meet where Docker Compose reads the shell's environment, which Compost can't see:

- **The terminal beats `.env`, silently.** Compose fills `${NAME}` from the environment of the shell it runs
  in first, then `--env-file` files, then the project folder's `.env`; a bare key in `environment:` (`- DEBUG`)
  passes the shell's value straight into the container. So a name set in `~/.profile` overrides a project's
  `.env` with no sign. With the project folder context (§6, M6): a problem, `TerminalOverridesDotenv`, for a
  name that new terminals get and the project's `.env` also sets, worth a look.
- **`.env` has no standard; Compose's reading is the reference.** Each tool reads it its own way (Compose,
  python-dotenv, direnv's `dotenv`). The project folder's parser follows Compose's rules, as Compost checked
  them against Docker Compose 5.8.0: unquoted and `"double"` values are interpolated, `'single'` ones are
  literal, `\n` escapes only in double quotes, an inline `#` needs a space before it, `KEY: value` reads as
  `KEY=value`, a bare `KEY` is empty.
- **Names:** Compose accepts names in `.env` that no shell can use (`A.B`, `9DIGIT`, non-ASCII). EnviroMentat
  keeps judging names by the shell's rule (§10), since a shell is its context; the words say so.
- **A `$` in a value is where writing goes wrong.** Compost wrote every value in single quotes, which kept
  references from being filled in, and found the bug only by running Compose. `how-to` learns from that: every
  line it gives is read back through the same parser before it's shown (§10).

Neither app depends on the other; what they share is knowledge, kept in step by hand.

### Design for later (cheap now, expensive to retrofit)
- Context is a triple: **`(host, user, source)`**. v1 only populates the host: this computer, or a server as the SSH login user.
- Elevated helper exposes **named operations** only (§9), so adding operations is additive.
- **Layers are data**: a variable owns an ordered `Vec<Layer>`; new layer providers plug in without UI changes.
- Core crate is **UI-free and OS-I/O-free at its API boundary** so a CLI, a different GUI, or a `wasm32` build can reuse it.
- **Distro knowledge is data: one manifest per distro** (decided 2026-12-12). Which files each reader reads
  (login shell, PAM, the systemd user manager, later the display manager), in what order and in which format
  (§7.2), and how to recognise the distro, is a **platform manifest**: an XML file in `platforms/`, one per
  distro. v1 ships one for Linux Mint and one for Ubuntu (§12).
  - **Detection** tries each manifest's own rule; one that matches is used, none gives "not supported here",
    never a guess.
  - **Adding a distro** means a manifest, its fixtures (`fixtures/<distro>/`) and nothing else: `core`, the
    parsers and the UI are unchanged. Contributions are welcome as a pull request with both; nobody needs to
    fork for it. The fixtures are what let a distro the maintainer doesn't run stay working.
  - **How: a documented procedure, not a builder** (decided 2026-12-13). `docs/adding-a-distro.md` gives the
    steps, as first done for Ubuntu 24.04 (§13): a read-only inventory on a machine running the distro
    (names, packages and `dpkg -V` or its equivalent, never contents), its packages fetched at pinned versions
    and sums (`fixtures/<distro>/fetch.sh`), each file compared with the machine's by size, licence files to
    `licenses/<distro>-fixtures/`, a first test on the tree, then the manifest and its detection rule.
    Updating is the same script with new versions: the fixtures' diff and the tests show what changed. Written
    for a person, and plain enough for a contributor's AI agent to follow; it carries the privacy rules (the
    inventory's output is looked at by its owner before an agent reads it), since the machines are strangers'.
    Not a builder in the app: a manifest records rules (which reader reads what, in what order) that come
    from the distro's documentation and packaging, not from one machine, which shows only which files exist,
    and with its owner's changes in them. Building one would mean guessing (§2.3). Written with the first two
    manifests: building Mint 22.3's by following the draft is the procedure's test.
  - **The app checks, never builds**: `manifest check <file> [--fixtures <dir>]` in the CLI (§4) loads a
    manifest with the same strict reading and `validate()` as the built-in ones, and with fixtures shows what
    each reader would read from them, as `files` does. For a contributor's manifest, and later for a user's
    own (below).
    How it works (decided 2026-12-13):
    - **Without fixtures** it reads the manifest and lists every problem `validate()` finds, or says it loaded.
    - **With fixtures** (`<dir>` as in the manifest's `<checked fixtures="…">`: the folder holding `tree/`, its
      made-up account at `/home/u`, §13), it also runs the checks the test suite runs on the built-in ones, as
      one library function both call, so they can't drift apart: each `<sets-nothing>` file is in the tree and
      sets nothing (§7.2); each `<reads-the-above>` program is in the tree; the tree is detected as this
      manifest (§12: the three facts match, or what differs, in the not-supported words); its `VERSION_ID` is
      one `<checked>` lists. Then, if all pass, the startup-files view of the tree read with this manifest's
      rules, as `files --root` prints it.
    - **The problems' words** are the manifest's own terms (element and attribute names; a fixture file's
      line), in English, not through `words`' Fluent files: they are for the people writing manifests, in a
      format whose names aren't translated either, like a compiler's errors.
    - **Exit codes**: 0 when nothing was found, 1 when a problem was (each listed, not only the first), as for
      any other failure. Text only: no `--json` until something needs to read the result.
  - **Each distro says how it was checked**, in the app and in the docs: "checked on a real machine" (Mint,
    Ubuntu), "contributed, checked against fixtures from <release>", or "not checked for <release>" once its
    fixtures go stale. Never dropped or trusted silently. The manifest lists the releases it was checked
    against (`<checked>`, `VERSION_ID` in `/etc/os-release`); detection doesn't look at the release, so a
    release not listed (Mint 27) is read with the same rules and labelled "not checked for 27", not turned away
    (decided 2026-12-13).
  - **The vocabulary is small and fixed**: a file; a glob with its sort order (bytes or language, §7.1); the first
    of several that exists; read only if the file before it mentions it; a file known to set no variables and read
    no other file, so not followed when sourced (§7.2; checked, not trusted: the tests parse each such file in the
    fixtures whole and fail if it doesn't parse to its end, or has an exported assignment, an assignment to a name
    the login sets (`PATH`), an `export`, an `unset` of a name it didn't set itself earlier, or a `. file` line; a
    plain assignment to any other name is a shell variable, accepted); folders merged by file name, highest
    precedence first, a name in a higher folder replacing the same name lower down and a link to `/dev/null`
    turning a file off (systemd's `environment.d`); a folder under the user manager's `XDG_CONFIG_HOME` (§12:
    asked, not assumed), so no path holds a `$`; folders of programs that add settings no file shows (each gets a
    note, §7.1), less the one named as reading the folders above (systemd's own generator); under a condition on
    the display manager or session type (M6). Each file has a format (shell, pam-env, pam-env-conf, environment-d,
    §7.2), set on its reader and overridable per file; a pam-env file other than PAM's default says it is named by
    pam.d's `envfile=` option (`via="envfile"`), which is what sets it apart from `/etc/environment` (added
    2026-12-13, with the first manifest: the three folder kinds were rules in code until then). A distro that
    needs a rule the vocabulary lacks needs a new rule kind, written in Rust with tests: manifests describe, they
    never compute (no expressions, no logic). A new file format is likewise a new parser beside the others.
  - **Why XML**: the desktop's rules (M6) nest conditions inside readers inside files, and every rule should
    carry its reason as a comment. TOML gets awkward past three levels, JSON has no comments, YAML changes
    meaning with indentation and misreads unquoted values. Read with `quick-xml` and serde into strict types
    (unknown elements and attributes refused, values from enums), then a `validate()` step for what types can't
    say (paths absolute or under `~/`, globs valid, the files a rule refers to listed earlier). No XSD in v1:
    the pure-Rust validators were all under a year old when checked (2026-12-12), and libxml2 is C; revisit in
    late 2027. An XSD for contributors' editors, checked in tests only, may come earlier.
  - **Versioned**: each manifest says its format version; a build refuses a version it doesn't know, rather
    than misread it.
  - **Built in for v1**: compiled into the binary (`include_str!`), and every one loaded by the test suite, so
    a broken manifest fails the build, not a user's run. Later, the user's own folder
    (`~/.config/enviromentat/platforms/`, read at runtime, labelled "your own description, not checked"): the
    way to add a distro without a pull request.
  - **The privileged helper ignores manifests** (§9): its allowed files stay compiled in, so a manifest, a
    user's own above all, can never widen what is read as root.
  - No plugin system: distros differ in data, not behaviour, and code loaded at runtime has no place in an app
    that reads secrets and starts a privileged helper.

  Ubuntu's manifest, the first (elements settled 2026-12-13; it holds what the three readers did in code
  until then, and nothing more; `terminal-window` added 2026-12-26, for `how-to`, §10). Mint's differs in its names, detection and checked releases:

  ```xml
  <?xml version="1.0" encoding="UTF-8"?>
  <!-- How Ubuntu sets the environment, for EnviroMentat (spec §3). Describes, never computes. -->
  <platform id="ubuntu" name="Ubuntu" format="1">

    <!-- All three must hold, or this manifest isn't used (§12) -->
    <detect os-release-id="ubuntu" init="systemd" login-shell="/bin/bash"/>

    <!-- Releases these rules were checked against; others run, labelled "not checked for <release>" -->
    <checked release="24.04" how="real-machine" fixtures="fixtures/ubuntu"/>

    <!-- bash -l: what a new terminal gets (§7.1) -->
    <reader name="login-shell" format="shell">
      <file path="/etc/profile"/>
      <!-- /etc/profile's own loop; only *.sh, in the language's order (§7.1) -->
      <glob path="/etc/profile.d/*.sh" order="language" if-file-mentions="/etc/profile.d"/>
      <!-- bash reads only the first that exists; the others are shown as skipped -->
      <first-existing>
        <file path="~/.bash_profile"/>
        <file path="~/.bash_login"/>
        <file path="~/.profile"/>
      </first-existing>
    </reader>

    <!-- bash in a new terminal window: not a login shell (§12). Only how-to uses it until M6 -->
    <reader name="terminal-window" format="shell">
      <!-- Debian's and Ubuntu's bash reads this first (bash(1), INVOCATION) -->
      <file path="/etc/bash.bashrc"/>
      <file path="~/.bashrc"/>
    </reader>

    <!-- pam_env at login; which services use it is per /etc/pam.d file, worked out at M6 (§12) -->
    <reader name="pam">
      <file path="/etc/security/pam_env.conf" format="pam-env-conf"/>
      <file path="/etc/environment" format="pam-env"/>
      <!-- Named by pam.d's envfile= option, not read by default -->
      <file path="/etc/default/locale" format="pam-env" via="envfile"/>
      <file path="~/.pam_environment" format="pam-env-conf"/>
    </reader>

    <!-- systemd's user manager (man environment.d) -->
    <reader name="environment-d" format="environment-d">
      <!-- One list sorted by file name across all folders; a name in a higher folder replaces
           the same name lower down; a link to /dev/null turns it off. Highest first. -->
      <merged-folders suffix=".conf">
        <!-- Under the user manager's XDG_CONFIG_HOME -->
        <config-home-folder path="environment.d"/>
        <folder path="/etc/environment.d"/>
        <folder path="/run/environment.d"/>
        <folder path="/usr/local/lib/environment.d"/>
        <folder path="/usr/lib/environment.d"/>
      </merged-folders>
      <!-- Programs that add settings no file shows -->
      <runs-programs>
        <folder path="/etc/systemd/user-environment-generators"/>
        <folder path="/usr/local/lib/systemd/user-environment-generators"/>
        <folder path="/usr/lib/systemd/user-environment-generators"/>
        <!-- systemd's own: it reads the folders above -->
        <reads-the-above path="/usr/lib/systemd/user-environment-generators/30-systemd-environment-d-generator"/>
      </runs-programs>
    </reader>
  </platform>
  ```

## 4. Architecture

Cargo workspace:

```
enviromentat/
├─ Cargo.toml                # [workspace]
├─ crates/
│  ├─ core/                  # model, resolve, parsers, diff, masking. Pure + heavily unit-tested.
│  ├─ collect-local/         # gathers a Snapshot from this machine
│  ├─ collect-remote/        # asks the CLI on a server for its views, over the system ssh (§7.4)
│  ├─ path-folders/          # writes the user's own PATH folders (§10): the only crate that writes; only gui uses it
│  ├─ helper/                # after version 1: tiny privileged binary (named read-only probes)
│  ├─ words/                 # facts into words (notes, skip reasons, doubts, problems), shared by the front ends
│  ├─ view/                  # what each view shows (rows, with facts and their words): the boundary, below
│  ├─ cli/                   # a front end: text for people, the views' JSON for scripts and other front ends
│  └─ gui/                   # a front end: Tauri, its page in gui/ui/, its TypeScript in gui/ts/ (below)

├─ platforms/                # one XML manifest per distro (§3), compiled in
├─ fixtures/                 # sample snapshots + sample startup files for tests
├─ LICENSE                   # MIT, for everything but the fixtures
├─ licenses/                 # third-party licence texts (the fixtures' packages; crates that come without theirs)
├─ packaging/                # the menu entry, and what lists the licences of the code built in
├─ package-deb.sh            # builds the .deb
└─ docs/                     # the spec; adding-a-distro.md (§3)
```
One package, `enviromentat` (2026-12-27, built at M11; was two, to keep the window's libraries off a server, but nothing is installed there now, §7.4). It holds the CLI, `enviromentat` (its name since M9; `enviromentat-cli` before, still the crate's), and the window, `enviromentat-gui`, which copies that CLI to a server it shows. The helper (M7) will go in it too. Nothing in the CLI
may depend on the GUI.

**How the package is made** (2026-12-27): `package-deb.sh`, a plain script on `dpkg-deb`, which every Debian-based system has; `cargo-deb` and Tauri's bundler were weighed and are one more tool each to install and keep up, for nothing this needs. Both programs go in `/usr/bin`, since the window looks for the CLI beside itself. The libraries are what `dpkg-shlibdeps` finds the programs linked to; `openssh-client` is needed too, and `ssh-askpass-gnome`, the window that asks for a server's password (§7.4), is recommended, which `apt` installs by default, as is `xdg-utils` (About's two buttons, §10). No install scripts. Source paths are remapped, and the script stops if a program still holds a path of the computer it was built on. The licences of the crates built in come with it, and the script stops if one has no text (a few crates ship without: theirs are in `licenses/crates/`). The version is the workspace's, raised for each build that is installed: `apt` skips one it already has. Removing the package leaves the user's settings and the `PATH` folders added (§10): the line in `~/.profile` reads a file of the user's own.

**The boundary: front ends present, Rust decides** (decided 2026-12-12). Everything the app knows (the
collectors, resolution, doubts, problems, masking, the words) is in Rust, behind one boundary: the **views**,
what each screen shows, as data. A front end only presents a view and sends back requests (refresh, reveal a
name); it never works anything out. The same reasoning as the platform manifests (§3): keep the knowledge in
one place and the parts that change apart, so no front end, like no distro, is built into the rest.

- **Why:** no lock-in to a GUI toolkit (chosen 2026-12-12, below, and still reversible: changing it costs a
  front end, not the app); the CLI is a front end in its own right (below); and anything a front end shows,
  a script can get too.
- **A view is asked for with a context** (host, account, source: §3), even while only one context works,
  so the context selector and Compare (§10) need no change to the boundary. **Compare is a view too**: two
  contexts, rows matched by name, each difference (and each list entry's) a fact with its words.
- **A view is a Rust type in the `view` crate and, the same thing, versioned JSON** (the least power between
  programs that does the job). A front end in Rust uses the type; one in any other language or
  in a web page reads the JSON. The first view is M4's: what new terminals get from the startup files (shape
  below).
- **Facts and their words travel together.** Every doubt, note, skip reason and problem is in a view as its
  fact (for front ends and scripts to act on) and its sentence (from `words`, for people), so wording stays in
  one place and no front end re-implements it. A value comes whole and in its display form (long `$(…)`
  shortened, §5); escaping is the front end's, since what's safe depends on where it goes (a terminal, a page).
- **Masked at the boundary.** A sensitive value is not in a view at all unless that name was asked for
  (§11): a front end reveals by asking again with the name, so what isn't revealed never crosses, whatever is
  on the other side.
- **Versioned for the people who build on it.** Each view's JSON carries `"format": n`. Adding a field
  keeps the number; removing, renaming or changing the meaning of one raises it. A front end refuses a number
  it doesn't know, saying so, rather than showing something half-understood.
- **The CLI is a supported front end**, not only a development harness: text for people, `--json` for
  scripts. The JSON is the stable interface; the text may change between versions (git's convention: plumbing
  for scripts, porcelain for people). Exit codes and options are kept stable once released.
- **Guards against a view taking one front end's shape** (decided 2026-12-12; an abstraction tends to fit
  its first user):
  1. **A view says what is there, never how it is drawn.** No widget or layout terms (tooltip, column,
     expanded, colours, sizes): facts, words and structure (groups, rows, entries, differences). How it is
     shown, and the screen's own state (what is open, selected, scrolled), are the front end's. The test
     for a field: it means the same to a terminal, a web page and a script.
  2. **Every view has a CLI presentation, text and JSON, before or with its GUI.** A terminal and a GUI are
     far apart, so a view serving both can't be shaped round either.
  3. **Requests are named actions, not callbacks**: refresh, reveal a name, choose a context, compare two,
     filter. Each maps as well to a CLI option as to a button or a call from a page. Filtering (search) is a
     request, not front-end logic: what matches is a fact, so every front end matches the same way.
  4. **Golden files pin each view's JSON**: built from fixtures and committed, so a change in a view's shape
     shows as a diff in review, and raises `"format"` when it breaks anything.
- **The CLI's text is a presentation of the same views**, like the GUI: the same facts and words, laid out
  for a terminal. People read the text; scripts read the JSON (`--json`); neither works anything out that the
  other doesn't. `files` presents the startup-files view, `show --terminal` the flat view (`--filter TEXT` is
  search, `--since FILE` is refresh against a view saved with `--json`). `manifest check` (§3) is the one
  command that isn't a view of a context: it checks a platform manifest, for people adding a distro.

Two views so far (as built 2026-12-12): **`startup-files`**, each group of startup files with what each file
sets, line by line (the CLI's `files`), and **`flat`**, what a context gets, one row per variable (the GUI's
table). The flat view's JSON:

```json
{
  "format": 1,
  "view": "flat",
  "context": { "fact": { "host": "Local", "user": "Current", "source": "Terminal" },
               "words": "Your settings, and where each comes from" },
  "captured_at": 1796990400,
  "system": { "distro": "Linux Mint 22.3", "init": "systemd", "shell": "/bin/bash", "session_type": "x11", … },
  "status": { "distro": "Linux Mint 22.3", …, "host": "this computer", "user": "you",
              "likely_mistakes": 1, "worth_a_look": 0, "problems": "1 likely mistake" },
  "not_shown": [ { "fact": "InheritedFromDesktopAndLogin",
                   "words": "Read as a login shell reads the files. …" } ],
  "rows": [
    { "name": "PATH",
      "setting": {
        "value": { "Set": { "value": "/home/sam/bin:$PATH", "shown": "/home/sam/bin:$PATH",
                            "parts": [ { "Known": "/home/sam/bin:" },
                                       { "Unknown": { "fact": { "FromLogin": "PATH" }, "words": "from the login" } } ] } },
        "sensitive": false,
        "doubts": [ { "fact": { "MayNotRun": "If" }, "words": "may not run: inside an `if`" } ],
        "doubts_words": "may not run: inside an `if`" },
      "set_by": { "fact": { "Line": { "file": "/home/sam/.profile", "line": 31 } }, "words": "~/.profile:31" }, "times_set": 3 },
    { "name": "GH_TOKEN",
      "setting": { "value": "Masked", "sensitive": true, "doubts": [], "doubts_words": null },
      "set_by": { "fact": { "Line": { "file": "/etc/profile.d/a.sh", "line": 1 } }, "words": "/etc/profile.d/a.sh:1" }, "times_set": 1 }
  ],
  "notes": [ { "fact": { "File": { "file": "/etc/profile", "note": "…" } }, "words": "…" } ]
}
```

Both views carry the setup's problems (§10) as `problems`: each with its fact, its words, its grade (fact and
words) and every place involved (`"/home/sam/.profile:12"`), likely mistakes first; the flat view's rows say
which problems they are part of (`"problems": [0]`, places in that list), the startup-files view lists them
per group. The golden files are `fixtures/golden/*.json`, from a made-up tree beside them.

The flat view also carries (as built 2026-12-12): `captured_at`, seconds since 1970 UTC, which a front end
shows in local time; `system`, the status line's facts, and `status`, their words with "not detected" for a
fact not found; `filter`, the search asked for, with each row's `matches` (rows that don't match stay, so a
front end can show them dimmed or leave them out; a hidden value never matches, or the search would give it
away); and after a refresh, each row's `change` (`New`, `Changed`, `Same`, or `NotCompared` when a value is
hidden on either side), `gone` (names no longer set), each problem's `since` (`New`, `Still`), `fixed` and
`who_sees_changes` (§10). Refresh is refused against a view of another context or format.

**`"format"` stays 1 until the first release** (decided 2026-12-12): no reader outside this repo exists yet,
so a change in shape is caught by the golden files alone; from the release on, the rule above applies.

A value is one of `"Masked"`, `"Unset"` or `{"Set": {"value", "shown"}}`, so a masked value can't be read as
an unset one. `doubts_words` (was `estimated`, 2026-12-25) is all the doubts' reasons as one sentence, for a front end that shows them
together (the CLI's text). The `startup-files` view has the same `setting` for each line.

Added 2026-12-25, for §10's first layer: a set value's `parts`, the known text and each unknown part in order, the unknown ones with their fact and words; `set_by` as a fact with its words, `{"Line": …}` or `"Login"` (each layer of a row's stack says its place, `at`, the same way, and `times_set` counts lines, so not the login, and one read again counts once); and in the flat view's rows, `only_if` ("only if line 36 runs") and `more_lines` ("and 1 more line"), words or null; and in the `startup-files` view, each file's `shown_path` (its path as words) and `owner` (`Yours`, `System`, `App`) with its words. Facts keep full paths; only words write the home folder as `~`.

Names, values and paths follow `RawText`'s rule (§5): a string when valid UTF-8, else `{"hex": "…"}`.

Rules:
- **A front end never works anything out.** It shows views and sends requests; a GUI in Rust links the `view`
  crate and calls it on background threads, sending results over channels; one in another language or a page
  gets the same views as JSON.
- **The UI only ever reads `Snapshot` values, through views.** Local, remote, and (later) offline-file sources all produce the same type.
- `core` must not touch the filesystem, network, or processes directly (take readers/strings as input). This keeps it testable and `wasm32`-friendly.
- GUI toolkit: **Tauri 2** (decided 2026-12-12, after a prototype of the flat view on Cinnamon:
  "much better than egui, more native"; font and colours follow the desktop). A page in the app's own window:
  WebKitGTK in a GTK3 window, so the title bar is the desktop's own. How it was reached: an egui window,
  built for M4's first steps, was judged foreign on Cinnamon (its own widgets, no theme). Weighed: egui
  tuned; GTK4 through gtk4-rs (native-ish), not libadwaita (GNOME's look, ignoring the theme); not Python +
  GTK3, the most native (Mint's own tools) but another language to maintain; not Qt, iced or Slint
  (each a look of its own). The boundary above keeps the choice reversible.
  - **The Rust side** (`crates/gui`) links the `view` crate and offers the page a few commands, one per named
    request (guard 3: the view with its reveal and search, refresh, later choose a context and compare); they
    run off the window's thread (`#[tauri::command(async)]`). The page gets each view as the same JSON as
    `--json`, and presents it.
  - **The page** (`crates/gui/ui/`): HTML and CSS, its script written in **TypeScript** (`crates/gui/ts/`)
    and compiled to plain ES modules in `ui/js/` (generated, gitignored, never edited). No framework, no
    bundler, and nothing from npm in the page itself: a page that only presents needs none of it. TypeScript
    rather than JavaScript (decided 2026-12-12): its types catch mistakes before the page runs, and they pin the views' JSON on the page's side too (below). Values go in as
    text, never as HTML. Colours are CSS system colours with
    `color-scheme: light dark` (the theme's, light or dark), see-through tints where none fits; the font is
    the desktop's (`font: menu`).
  - **Conditions, from the security check:** only the app's own embedded files, never a remote page or a
    navigation away; a strict content security policy (`default-src 'self'`, with only Tauri's IPC added);
    Tauri's `custom-protocol` feature always on, so the page is served through `tauri://localhost` with no
    port even in development (`tauri dev` without it starts an HTTP server on `127.0.0.1:1430`); permissions
    granting the window our own commands and Tauri's core only, no plugins. Kept up to date with Tauri's
    patch releases (both 2026 advisories needed hostile content in a window; fixed in 2.11.1 and 2.11.6).
  - **No `tauri-cli`** needed to build or run (`cargo build`), nor to package: `package-deb.sh` does that (above).
  - **The page's tools** (decided 2026-12-12): Microsoft's TypeScript compiler (`tsc`: checks the types and
    compiles) and Vitest (tests), from npm, as development tools only. Node from its long-term support line,
    pinned in `crates/gui/.nvmrc` (26 today), installed with nvm: Ubuntu's packaged Node (18) is too old for
    Vitest. npm runs code from a few dozen packages on the developer's machine, so it is held to four limits:
    1. **Nothing from npm reaches the page or the binary.**
    2. **Exact versions**, in the committed lockfile with each package's checksum; installed with `npm ci`
       only, never `npm update`, and no `npx` of anything not already installed.
    3. **`crates/gui/.npmrc`**: `ignore-scripts=true` (no code runs at install), `allow-git=none` (registry
       packages only), `min-release-age=7` (days: a poisoned new version is usually pulled within days).
    4. **Upgrades by the upgrade rule**, like the crates (§15).

    Accepted, not defended: while building and testing, those packages run with the developer's own access
    (a dev container would confine them: more setup than this project warrants). Weighed: Deno, one program
    with TypeScript built in and the network refused by flags, first chosen and dropped the same day: its
    team joined Cloudflare (announced 2026-10-09), and the runtime gets fixes only until October 2027, then
    depends on a foundation or fork not yet settled. Revisit if one takes it on.
  - **Building and testing the page:** `build.rs` runs `tsc` from `crates/gui/node_modules/` before Tauri
    embeds `ui/`, and stops, saying how to fix it, if `npm ci` hasn't been run. So building the workspace needs
    Node; the CLI's package alone doesn't. `build.rs` finds Node itself (decided 2026-12-12): nvm's copy of
    the `.nvmrc` version first, then `node` on the PATH, and says where it looked when neither is there. An IDE
    started from the desktop menu never reads `~/.bashrc`, where nvm puts Node on the PATH, so its builds
    failed (seen in RustRover). Vitest tests modules that touch neither the page nor Tauri: logic
    that needs neither (filling in labels, sorting, formatting) lives in such modules so it can be tested.
    The page's types for the views are written by hand, and a type test assigns the golden JSON files (guard 4,
    above) to them, so a view change the page doesn't know about fails the type check.

## 5. Data model (sketch — refine as needed)

```rust
pub struct Snapshot {
    pub captured_at: SystemTime,
    pub context: Context,
    pub system: SystemInfo,        // distro, init, shell, session type, display manager
    pub vars: Vec<Var>,
    pub notes: Vec<Note>,          // e.g. NotReadable { path: /etc/sudoers, account, .. }
}                                  // Snapshot::problems() works out the setup's problems (§10)

pub struct Problem {               // facts, not sentences: the UI words them (`core::problems`)
    pub kind: ProblemKind,         // kind.grade(): LikelyMistake | WorthALook, fixed per kind
    pub at: Vec<Location>,         // every file and line involved, when known
}

pub enum ProblemKind {
    TwinOfSystemName { name: RawText, meant: RawText, how: Twin }, // Twin::Case `Path`, Twin::Lookalike `PАTH`
    ProxyPairDisagrees { lower: RawText, upper: RawText }, // `http_proxy` and `HTTP_PROXY` differ
    OrderByLanguage { name: RawText, files: Vec<RawText> }, // which value wins depends on the language setting
    NotPortableName { name: RawText },                 // outside POSIX's portable form
    DiffersOnlyInCase { names: Vec<RawText> },         // `foo` beside `FOO`
    StartupFileNotRead { file: RawText, read_instead: RawText, names: Vec<RawText> },
                                                       // `~/.profile` sets `EDITOR`, `~/.bash_profile` hides it
    DuplicateListEntry { name: RawText, entry: RawText }, // the same folder twice in `PATH`
    EmptyListEntry { name: RawText },                  // `PATH="/usr/bin:"`: the current folder
    RelativeListEntry { name: RawText, entry: RawText }, // `bin` rather than `/home/u/bin`
    SpacesInListEntry { name: RawText, entry: RawText }, // `PATH="$PATH: /opt/bin"`
}

pub struct Context {
    pub host: Host,                // Local | Ssh { alias_or_host }
    pub user: UserMode,            // Current | Administrator | Other(String)
    pub source: Source,            // Terminal | Desktop | Process(Pid) | Project(RawText)
}

pub struct Var {
    pub name: RawText,             // do not assume UTF-8
    pub layers: Vec<Layer>,        // ordered, earliest first; the last one wins
    pub sensitive: bool,           // the rule in §11; user-overridable later
}

pub struct Layer {
    pub origin: Origin,            // SystemEnvironmentFile, EnvironmentD, Profile, Bashrc, ProcessInherited, CommandLine, ...
    pub location: Option<(RawText, Option<u32>)>, // file + line when known
    pub via: Vec<Location>,        // the `. file` lines that led here, outermost first (§7.2); empty = read directly
    pub value: Option<RawText>,    // None = unset at this layer
    pub provenance: Provenance,    // Observed | Traced | Parsed | Unknown: how the layer was found
    pub doubts: Vec<Doubt>,        // why it may be wrong; empty = as sure as its provenance
    pub skipped: Option<SkipReason>, // Some(why) = this context doesn't read it
    pub effect: Effect,            // what the line does to the value before it (§7.1's edit or replacement)
}

pub enum Effect {                  // what a layer does to the value before it
    Replaces,                      // sets it outright, or unsets it; observed and inherited layers too
    Adds { before: RawText, after: RawText }, // `before$NAME after`: keeps the earlier value, adds around it
}

pub enum SkipReason {              // facts, not sentences: the UI words them
    NotFirstExisting { read_instead: RawText, among: Vec<RawText> }, // bash reads only the first of `among`
    ReplacedBy { winner: RawText },             // an environment.d file of the same name elsewhere wins
    TurnedOff,                                  // an environment.d file linked to /dev/null
    NotInteractive { at: Location },            // after an interactive check (§7.2), the shell not interactive
    NoFolder { path: RawText, at: Location },   // inside a folder check (§7.2) for a folder that isn't there
    FolderThere { path: RawText, at: Location }, // in the `else` of a folder check for a folder that is there
    InListAlready { entry: RawText, name: RawText, at: Location }, // inside a check (§7.2) that the list doesn't have it
}

pub enum Note {                    // facts, not sentences; one kind per thing worth saying, each with its data
    StartedWith, NoSettings, Malformed { count: usize }, SetMoreThanOnce { name: RawText }, // a process's own
    Masked { count: usize },                             // values that may be secret (§11)
    RunsPrograms { program: RawText },                   // environment generators: source unknown
    FolderNotReadable { folder: RawText, error: OsError },
    ConfigHomeAssumed { assumed: RawText, message: String }, // the user manager couldn't be asked (§7.1)
    File { file: RawText, note: FileNote },              // about one file
}

pub enum FileNote {
    Line { line: u32, note: LineNote },                  // about one line of it
    NotReadable { error: OsError },                      // the effect is unknown (§5, Doubts)
    PamEnvConfSettings,                                  // a format not parsed yet (§7.2)
}

pub enum LineNote {
    Ignored { problem: LineProblem, consequence: Consequence }, // "no `=`", "so systemd ignores this line"
    ReadsAnotherFile { path: RawText, outcome: Sourced },       // `. file` (§7.2)
}

pub enum Sourced {                 // what became of a `. file` (§7.2)
    Followed,                      // its layers follow, each with this line in `via`
    NotThere,                      // the file doesn't exist: it sets nothing
    PathNotKnown,                  // built from a variable other than `$HOME`, or from `$(…)`
    SetsNothing,                   // the platform manifest lists it (§3)
    TooDeep,                       // more than three files below the startup file
    Loop,                          // already being read further up the chain
}

pub struct OsError {               // an error from the system, kept as found
    pub kind: OsErrorKind,         // PermissionDenied | Other: the fact the UI words
    pub message: String,           // the OS's own text, shown as is where an exact error helps (to copy)
}

pub enum Doubt {                   // facts, not sentences: the UI words them
    MayNotRun(Condition),          // If | Case | Loop | Braces (a `{ }` group) | AndOr; the innermost block
    ReadConditionally { at: Location, condition: Condition }, // the `. file` line that read this may not run
    AfterReturn { at: Location, condition: Condition }, // a `return` at `at`, inside `condition`, may end the file first
    MayNotReachEnvironment(Vec<Location>), // a plain assignment, exported only if the name already was, as
                                   // these places in another source suggest (§7.2)
    PartlyKnown(Vec<Unknown>),     // FromLogin(name) | Unseen(name: no file read here sets it) | Runtime(`$(…)`, `$1`)
    FromOtherLines(Vec<Location>), // filled in from earlier layers, so only as good as they are
    AfterUnfollowed(RawText),      // an earlier `. file` wasn't read (path not known, too deep, a loop,
                                   // not readable) and may change what this uses
    FileMayNotBeRead,              // whether the context reads the file at all isn't known (PAM, M6)
    OrderByLanguage(Vec<RawText>), // which of these files wins depends on the language setting (§7.1)
    NotVerified,                   // the context's own rules couldn't be read (sudo's, §12) without elevation
    Simulated,                     // the account never logs in (nologin, §6)
}
```

Notes:
- **The resolved value and the winner are worked out from `layers`, never stored** (decided 2026-12-11): stored
  copies could disagree with the layers. `Var::winner()` gives the last layer that isn't skipped,
  `Var::resolved()` its value (`None` when it unsets the variable or no layer applies). Every other layer that
  applies is either **overridden**, when a later layer that applies replaces the value (an unset included), or
  **added to**, when every later layer up to the winner adds to it, so its part is still in the value (decided
  2026-12-14: stock `~/.profile`'s `~/bin` line was called overridden, though line 26 builds on it).
- **Skipped layers stay in the stack, greyed, with the reason** (decided 2026-12-11, was §16): a file the
  context doesn't read (`~/.profile` when `~/.bash_profile` exists, §7.1) is shown in place as "not read here:
  ~/.bash_profile exists". Explaining that trap is what the app is for; leaving the layer out would hide it.
  (The reason was first a plain-language string; a `SkipReason` since 2026-12-12, below.)
- **Core and the collectors return facts, never sentences** (decided 2026-12-12, reversing 2026-12-11's
  plain-language `skipped`). Skip reasons, notes, doubts (§5) and problems (§10) are enums with their data; the
  front ends turn them into words. Why:
  - **Translation**: words in one place can be translated; sentences built inside the parsers can't, short of
    finding them all.
  - **The UI needs the parts, not the prose**: "replaced by `/etc/…`" links to that file, "line 9" marks the
    line, notes are grouped by kind. From a sentence that means parsing it back.
  - **One style in the model**: doubts and problems were facts from the start.
  - **The JSON export** carries notes a script can act on, rather than English to match.
  - A note about a file names the file as data, rather than a `"<path>: "` glued in front.
- **The words live in one place, shared by the front ends**: the `words` crate (§4), one function per kind, in
  English for now. The CLI's text and the GUI's labels come from it, so the same fact reads the same in both.
  They are in Fluent files since M4 (Mozilla's translation format, `fluent-rs`), which is the Rust way of
  keeping strings in resources rather than code, keyed by these enums.
- **An error from the system keeps its kind and the OS's own message** (`OsError`): the kind is the fact the
  UI words; the message is kept as is, since an exact error is what a user copies into a search or a report. The kind
  is our own small enum, not `std::io::ErrorKind`, which can't be saved in a snapshot. "Not readable" names the
  viewing account from M7, when there is more than one to look as; until then it says "this user".
- **Names, values and paths are `RawText`**, a small type of our own holding the bytes (`Vec<u8>`) as found
  (decided 2026-12-11). `/proc/<pid>/environ` is NUL-separated and not guaranteed UTF-8, so text can't be assumed;
  `OsString`/`PathBuf` were the first choice but don't fit `core`:
  - **Serialisation (§16):** serde writes an `OsString` as `{"Unix":[…]}`, and a `PathBuf` that isn't valid UTF-8
    fails to serialise at all. M2's JSON export needs both to work.
  - **`wasm32` (§3):** an `OsString`'s bytes are only reachable through `std::os::unix`, which doesn't exist there.
    `Vec<u8>` builds everywhere. (This alone wouldn't decide it: a browser could only ever view exported snapshots,
    since collecting needs the local machine.)
  - `RawText` gives the text when the bytes are valid UTF-8, and a lossy form for display otherwise.
  - In JSON it is a plain string when the bytes are valid UTF-8, otherwise `{"hex": "…"}` (std only, no new crate),
    so the common case stays readable and the rare one survives a round trip.
  - Conversions from and to `OsString`/`PathBuf` live in the collectors (and anything else that touches the OS),
    never in `core`'s API.
- **Problems are worked out from the snapshot, never stored** (decided 2026-12-12), for the same reason as the
  resolved value: a stored list could disagree with the layers. They are per context, like doubts.
- `Provenance` and `doubts` drive the UI's words ("source unknown"; each doubt's reason). Where each doubt shows is §10's (Values in words).
- **Doubts** (decided 2026-12-12): one "estimated" label didn't say why, and a layer can be uncertain in
  several ways at once (`PATH="$HOME/bin:$PATH"` inside an `if` may not run, and its value is partly known), so
  each layer carries a list, each reason
  in plain words, as the UI words them (the "estimated" label in front of them dropped 2026-12-25, §2.3): "may not run: inside an `if`", "partly known: `$PATH` comes from the
  login", "worked out from line 12", "may be changed by $NVM_DIR/nvm.sh (not read)", "only if `JAVA_HOME` was
  already exported", "not verified: sudo's rules need admin rights to read", "which file wins depends on the
  language setting".  The desktop's order is not a doubt: M6 detects it, and a setup it can't detect is "not
  supported here" (§3). `FromOtherLines` is the weakest and is
  shown as such: the line runs and nothing in it is unknown.
- **Doubts depend on who is looking**, so they are worked out per context (§5 `Context`), never per file:
  - **Not readable** is not a doubt but the absence of a layer: a file or process the viewing account can't
    read has no layers, and a note names the account and what follows ("not readable as sam: what it sets
    is unknown").
  - **Who it is can decide a doubt.** `$HOME`, `~`, `$USER` and conditions on the account (`if [ "$(id -u)"
    -eq 0 ]`, Debian's `/etc/profile`) are known for a given context, so viewing as root picks the root
    branch: that layer loses `MayNotRun` and the UI says why it applies ("applies: viewing as root").
  - **What is partly known resolves at runtime, as that user.** The same file gives different values for
    different accounts, and under sudo (`env_reset`, `secure_path`). Comparing contexts (§6, Compare) is how
    the differences show; the dynamic trace (§7.3) resolves them for the current user only, so for any other
    account they stay unknown, and say so.
- List-valued variables are parsed on demand into entries (split on `:`) for the tree view; keep the raw value as the source of truth.
- **Each entry knows the line that added it** (decided 2026-12-13, for the tree and `DuplicateListEntry`, §10).
  The layers that apply are walked in reading order, each layer's entries compared with the ones before it in
  order, as a diff compares lines: an entry the layer before didn't have where this one has it is added by this
  layer's line; the others keep the line that added them. So `PATH="$HOME/bin:$PATH"` adds `~/bin` and keeps
  the rest, and a line that sets the whole list adds every entry. A part not filled in (`$PATH` from the login)
  is one entry of its own, "from the login", with no ✓/✗, never a duplicate. Done on the layers already built,
  from their values, so no parser changes.

## 6. Contexts

| Context | Source of truth | Needs elevation? | Notes |
|---|---|---|---|
| Desktop/menu | This app's own environment; `systemctl --user show-environment` | No | The "GUI world" |
| Terminal | `$SHELL -ilc env` (login-shell environment) | No (current user) | Detect actual login shell; v1 = bash |
| Running process | `/proc/<pid>/environ` | Own processes: no. Others: yes | Shows environment **at exec time**, not later mutations; some processes unreadable → show "not readable", not empty |
| Project folder | `.env` / `.envrc` parsed statically | No | Never execute `.envrc` in v1 |
| Administrator (sudo) | Helper probe: `sudo`-style environment | Yes, at switch | Show the view from readable `/etc` files, headed "not verified", until verified |
| Another user | Helper probe as that user | Yes, at switch | `nologin` accounts: label view as simulated |
| Server | The CLI there, over ssh (§7.4) | SSH login only (password or key) | Login user only |

**Compare mode** takes any two contexts and shows them side by side: only-in-A, only-in-B, differs, with why
(§10, Compare). Most "works in terminal, fails from menu" answers fall out of Terminal vs Desktop.

## 7. Collectors and provenance

### 7.1 Local collector
Gather, as the current user, without elevation: own process environment, `/proc/<pid>/environ` for own processes, `systemctl --user show-environment`, and the readable files below. Note the known bash trap: if `~/.bash_profile` exists, bash login shells ignore `~/.profile`.

The files, by who reads them (checked 2026-12-11 against the man pages and `/etc/pam.d` on a systemd 255,
Linux-PAM 1.5.3, LightDM system; other distros may differ, so the collector detects rather than assumes):

| Read by | Files | Format (§7.2) |
|---|---|---|
| Login shell (bash) | `/etc/profile`, `/etc/profile.d/*.sh`; then the first that exists of `~/.bash_profile`, `~/.bash_login`, `~/.profile` | Shell |
| Interactive non-login shell (bash) | the system bashrc (`/etc/bash.bashrc` on Debian), `~/.bashrc` | Shell |
| PAM at login (`pam_env`, per `/etc/pam.d`) | `/etc/environment`, `envfile=` files such as `/etc/default/locale`; `/etc/security/pam_env.conf`; `~/.pam_environment` when `user_readenv=1` | pam_env; the last two pam_env.conf |
| systemd user manager | every `*.conf` in `$XDG_CONFIG_HOME/environment.d/` (below), `/etc/environment.d/`, `/run/environment.d/`, `/usr/local/lib/environment.d/`, `/usr/lib/environment.d/` (often including a link to `/etc/environment`) | environment.d |
| systemd user environment generators | programs in `/usr/lib/systemd/user-environment-generators/` (e.g. flatpak's) | none: they run, so what they add is "source unknown" |

Files the shell files read in turn (`. ~/.bashrc` in Debian's `~/.profile`, `. "$HOME/.cargo/env"`) are followed
by §7.2's rule for sourced files.

`/etc/profile.d/*.sh` order: bash sorts the names by the session's language setting (`LC_COLLATE`), not by
bytes, so capitals, punctuation and non-ASCII letters can move a file (checked 2026-12-12: `B.sh` sorts before
`a-b.sh` in `C` but after `a_c.sh` in `en_AU.UTF-8`, and `a_c.sh` and `ab.sh` swap). The app sorts by
bytes (`C`). When two of these files set the same variable, the two orders could give different values (below),
and their order could differ by language, each of their layers for it gets `OrderByLanguage`, and the snapshot has the problem of the same name (§10): this is a fault in the setup, not only the app's uncertainty (which value a
user gets depends on their language), so the UI says so plainly, as a problem to fix, the kind of trap the app
exists to show (§1). Whether two names could sort differently is decided without the C library's collation
(that needs `unsafe` or a new crate, decided 2026-12-12): languages compare letters and digits first, ignoring
case and punctuation, so two ASCII names whose letters and digits, compared that way, are different and give
the same order as their bytes sort the same everywhere. Anything else could sort differently: a different
order (capitals, punctuation that bytes put first), a tie (`ab.sh` and `a-b.sh`, decided by rules that vary),
or a non-ASCII byte. Accepted: the few alphabets that move a letter (Estonian puts `z` after `s`).

Whether the two orders give different values (decided 2026-12-13, was "different values": stock Ubuntu's
`Z97-byobu.sh`, through `~/.profile`, adds `~/bin` before `PATH` and `apps-bin-path.sh` adds `/snap/bin` after
it, either order giving the same `PATH`, and the app called it a likely mistake). Files that set the same
value never differ. Otherwise each line that sets the variable is an **edit** when its value uses the variable
itself once, `P$PATH S` (adds `P` before and `S` after, as written), and a **replacement** when it doesn't (no
`$PATH`, or `$PATH` twice). Two edits give the same result in either order when their `P`s are the same or one
is empty, and their `S`s are too; two files do when every edit of one does with every edit of the other (then
any order of their lines gives the same value). A replacement with a different value never does: flagged as
before.

The user's `environment.d` folder (decided 2026-12-12) is under the user manager's own `XDG_CONFIG_HOME`, which
only asking it gives (§12): the collector runs `systemctl --user show-environment` and keeps that one value,
never printing or storing the rest. Unset or not an absolute path: `~/.config`, systemd's own rule. When the
manager can't be asked, `~/.config` is assumed and a note says so (`ConfigHomeAssumed`). M6 asks the same
manager for the desktop's environment.

`environment.d` order: all `.conf` files are sorted together by file name, whatever their folder, and the later
name wins; a file in `/etc` replaces one of the same name in `/run`, `/usr/local/lib` or `/usr/lib`, and a link to
`/dev/null` turns one off. `/etc/environment` can be read twice for a desktop session: by PAM and, through such a
link, by the user manager, each with its own rules.

### 7.2 Static layer detection
Parse only simple, well-defined forms. Do **not** attempt to interpret conditionals or loops — mark the result `Parsed`, with its doubts (§5), never `Observed`. The exceptions are a few recognised forms whose answer is a fact the app has: interactive checks and folder checks (below). Sourced files are followed only by the rule below. One parser per format (checked 2026-12-11):

- **environment.d** (tested by running systemd 255's generator on sample files): `KEY=VALUE` per line, leading
  spaces allowed, `#` lines are comments. Quotes around the value are removed; `\` escapes the next character;
  `$VAR`, `${VAR}`, `${VAR:-default}` and `${VAR:+alt}` expand from earlier assignments and the user manager's
  own environment, **even inside single quotes**. `export KEY=VALUE` is refused (the line is ignored with a
  warning). A `#` after the value is part of the value.
- **pam_env** (`/etc/environment`, `envfile=` files; from `man pam_env.conf` and the module's own messages, not
  tested, since that needs a login): `NAME=VALUE` per line, an optional `export ` prefix, quotes only around the
  whole value, no expansion. A line ends at its first `#`, inside quotes too (Linux-PAM 1.5.3's code, 2026-12-27).
- **pam_env.conf** (`/etc/security/pam_env.conf`, `~/.pam_environment`): `NAME DEFAULT=… OVERRIDE=…`. Not parsed in
  v1: a file with any setting in it gets a note ("this file sets settings this app can't read yet").
- **Shell** (bash startup files): `export KEY=VALUE` and `KEY=VALUE` lines. A line at the top level is `Parsed`;
  inside `if`, `case`, a loop or a `{ }` group, or after `&&`/`||`, it gets `MayNotRun` (whether it runs
  isn't known). A function's body is the exception (below). Names the login sets (`HOME`, `LOGNAME`, `MAIL`,
  `PATH`, `SHELL`, `USER`: login(1), ssh(1)) are known to be exported. A plain assignment (no `export`) to
  any other name not exported earlier is a layer only when another source in the same view sets that name in
  the environment, so it may have been exported already
  (a `JAVA_HOME` from `environment.d`): the layer gets `MayNotReachEnvironment` with those places, "only if
  `JAVA_HOME` was already exported, as /etc/environment.d/50-java.conf:1 does". Other sources are, today, PAM's
  files and `environment.d` in the startup files' view; from M6 also the desktop's own environment, observed.
  Without such a source it is a shell variable and gives no layer (narrowed 2026-12-12, was every plain
  assignment: on stock files that added some 25 layers, `PS1`, `HISTSIZE`, `color_prompt`,
  `DOTNET_TOOLS_PATH`, none of them ever in the environment, burying the real question).
- **`declare -x` and `typeset -x`** count as `export`, except inside a function, where they make a variable of its own. An `export` that can't be read (`export $(cat .env)`) gets a note, never silence (2026-12-27).
- **`set -a`** (or `set -o allexport`; decided 2026-12-27) exports every plain `NAME=value` after it, until `set +a`. It's the usual way to load an `.env` file: `set -a`, `. ~/.env`, `set +a`. Without this rule the app showed nothing at all from such a file. So assignments made while it is on count as exported, in the files read meanwhile too, and a file that turns it on or off does so for the one that read it. When the `set -a` itself may not run (it's inside an `if`), what it exports gets that doubt.
- **Branches are alternatives** (decided 2026-12-13, was "read one after another": stock Ubuntu's
  `Z97-byobu.sh` reads `byobu-launch`, which reads `~/.profile`, in five branches of one `if`/`elif` chain,
  at most one of which runs; each was read on top of the one before, so `PATH` got `~/bin` five times). The
  branches of one `if`/`elif`/`else` chain, and the arms of one `case`, are each read from the state before
  the chain: what one branch sets is never the starting point of another. Their lines keep `MayNotRun`. A
  chain inside a branch works the same way, inside it.
  - **After the chain**, a line that uses a name a branch set takes, as after any block, the value of the last
    line in file order that set it, with `FromOtherLines` naming that line, whose own doubt says it may not
    run. Which branch runs isn't known; the last is the one shown, as a single `if`'s line is today.
  - **`export NAME` after branches** that set `NAME` without exporting it (`if …; then EDITOR=vim; else
    EDITOR=nano; fi; export EDITOR`, checked 2026-12-13 on a made-up tree: only `nano` showed) gives one
    layer per branch that set it, each with that branch's value and doubts, at the `export` line, in branch
    order: every alternative shows, not only the last. A branch that leaves it unset adds none (exporting an
    unset name sets nothing). Names already exported need nothing more: each branch's line is a layer of its
    own (Debian's `/etc/profile` sets `PATH` one way for root and another for everyone else; both show).
- **Functions** (decided 2026-12-13, was "`MayNotRun`" like any `{ }` group: gawk's `profile.d` file defines six
  helpers that export `AWKPATH` and `AWKLIBPATH` and never calls them, so every view showed layers that never
  run at login; and bash-completion's `<sets-nothing>` check, §3, failed on an `unset` inside a function).
  A function's body (`name() { … }`, `function name { … }`) doesn't run where it is defined, so its lines give
  no statements there: no layers, no `. file` followed, no `return`.
  - **A call in the same file runs the body there**: a command whose name is a function the file defined
    earlier brings the body's lines in at the call, each with its own line number, as if written there, and
    with the call's doubts (a call inside an `if` makes them `MayNotRun`). Arguments (`$1`, `$*`) are
    unknown (`PartlyKnown`), as everywhere. A call in a pipeline or `( … )` runs in a copy of the shell, so
    nothing it sets lasts and it brings nothing in. A `return` in the body ends the function, never the file;
    lines after one inside a block of the body get `MayNotRun`, and after one that always runs, none come in.
  - **Calls inside a body are run the same way**; a function already running isn't run again (no recursion
    followed), and the depth limit is the sourced files' (three).
  - **Not followed**: a call to a function defined in another file (one a sourced file defined, or one
    inherited from the environment); the call is an ordinary command, as before. `unset -f name` after the
    call changes nothing already brought in.
  - Checked on the Ubuntu fixtures (2026-12-13): of the files read at login, gawk's six helpers are never
    called, and cloud-init's two functions are called once each (one in a pipeline) and export nothing.
- **Sourced files** (decided 2026-12-12, was "not followed": `~/.bashrc` and `~/.cargo/env` were invisible,
  and that is where much of a Debian-family setup lives, added by installers and by hand; stock `~/.bashrc`
  exports nothing). A `. file` or `source file` line gets a note with its outcome (`Sourced`, §5), and:
  - **Followed when its path is fully known**: written out, or built only from `$HOME` and `~` (exact for the
    account being viewed, as in the expansion rule below). Its layers come in place, as if its lines stood at
    the `.` line, each with that line in `via`, so the stack reads "~/.cargo/env:9, read from ~/.bashrc:119".
    Not followed: `/dev/stdin` and anything else in `/dev` or `/proc`, which depends on the program that opens it (2026-12-27); a path built from any other variable (`$NVM_DIR/nvm.sh`) or from `$(…)`: the note says so,
    and later layers that use a variable get `AfterUnfollowed`.
  - **Doubts carry in**: when the `.` line is inside a block (`if [ -f ~/.bashrc ]`), every layer from the file
    gets `ReadConditionally` with that line and its block, beside its own doubts.
  - **A file that doesn't exist** sets nothing (`NotThere`), with no doubt after it. One that exists but can't
    be read keeps `FileNote::NotReadable`, and later layers get `AfterUnfollowed`.
  - **Files that set no variables and read no other file** are listed in the platform manifest (§3) and not
    followed (`SetsNothing`), with no doubt after them: the list is data, and each entry is checked against
    the fixtures. None in v1's manifests (2026-12-13): bash-completion was listed, for its thousands of lines
    of functions, until function bodies ran only where called (Functions, above). Then following it gave no
    layers, and showed what listing it hid: it reads `/etc/bash_completion.d/*` and the user's own
    `~/.bash_completion` (paths known only when it runs, so `PathNotKnown`), a way for a user's settings to
    arrive. `gettext.sh` is a candidate (functions only).
  - **Limits**: three files deep below the startup file (`~/.profile` → `~/.bashrc` → `~/.cargo/env` is two);
    deeper gets `TooDeep`. A file already being read further up the chain isn't read again (`Loop`). The same
    file read twice in a row is read and shown twice: `~/.cargo/env` from both `~/.bashrc` and `~/.profile`,
    each read with its own doubts (its `case` guard makes the second a no-op, which `MayNotRun` says).
  - **Interactive checks are decided by the context**, not left as doubts: `~/.bashrc` usually starts with one,
    and without this everything in it would be "may not run". Recognised forms only: `case $- in *i*) ;; *)
    return;; esac`, `[ -z "$PS1" ] && return`, `[[ $- != *i* ]] && return`. In an interactive shell the check
    passes and adds nothing; otherwise the rest of the file is skipped (`SkipReason::NotInteractive`, greyed,
    shown in place). The terminal context is interactive (§6: `$SHELL -ilc`); the desktop's are worked out at
    M6.
  - **Folder checks are decided by looking** (decided 2026-12-14, was `MayNotRun`: stock `~/.profile` adds
    `~/bin` and `~/.local/bin` to `PATH` only if each folder exists, and with the line left as "may not run"
    the value listed both, each with a red ✗ "no such folder", on an account that has neither: a false alarm,
    and a value that isn't the one the terminal gets). Recognised forms only: an `if` whose whole condition
    is one folder test, `[ -d WORD ]`, `[[ -d WORD ]]` or `test -d WORD`, with no `elif`. `WORD` is expanded
    from the earlier layers; if any part of it isn't known, the `if` stays `MayNotRun`. The collector looks,
    as it does for the list's ✓/✗ (core is given the answer, and stays pure):
    - **A folder there** (or a link to one): the `then` branch runs. Its lines lose this `if`'s `MayNotRun`
      (any other doubt stays), and an `else` branch's lines are skipped (`SkipReason::FolderThere`: "not
      run: the `if` at ~/.profile:20 found the folder ~/bin, so its `else` doesn't run").
    - **No folder there** (nothing, or a file): the `then` branch's lines are skipped
      (`SkipReason::NoFolder`, greyed, shown in place: "not run: the `if` at ~/.profile:20 checks for the
      folder ~/bin, and there isn't one"), and an `else` branch runs. What they would have added isn't in the
      value, so it gets no ✗.
    - **The system wouldn't say** (a folder on the way not readable): the `if` stays `MayNotRun`.
    The answer is for now: a folder made later is in the terminals started after the next login, and Refresh
    looks again. On the stock files this settles three `if`s: the two in `~/.profile` and `/etc/profile`'s
    `if [ -d /etc/profile.d ]` (whose reading line gets no note anyway, §7.1). bash-completion's folder tests
    are inside functions, or combined with `&&`, `||` or `[[ … && … ]]`, so none of them is recognised.
  - **"Is it in the list already?" is decided when the list is known** (decided 2026-12-27): snapd's `/etc/profile.d/apps-bin-path.sh` adds `/snap/bin` only if `PATH` doesn't have it. Since `PATH` is known from `/etc/environment` (§10), Ubuntu's showed `/snap/bin` twice, though that line never runs there. Only this form: `if test -n "${NAME##*X}" && test -n "${NAME##*X:*}"` (or with `[ … ]`), the same `NAME` and `X` in both, no `elif` or `else`, and `X` a folder's path. It's worked out as the shell does: true when the value neither ends with `X` nor has `X:` in it. When it's false, the branch's lines aren't read, and say why: "`/snap/bin` is in `PATH` already". When any part of the value or of `X` isn't known, or a line that may not run makes the difference (it may add `X`, or replace a value that has it), the lines stay "may not run"; also when only a longer path ends with `X` (`/opt/snap/bin`): the shell skips the lines then, but `/snap/bin` isn't in the list.
  - **Any other `return`** outside a function (decided 2026-12-12, was "`MayNotRun` for its block", which
    read as "inside an `if`" on lines that aren't in one, the first real-machine run of following showed):
    inside a block, every later layer in the file, and in the files it reads after it, gets `AfterReturn`
    with the `return`'s place and block ("may not run: after a `return` at im-config_wayland.sh:11, inside an
    `if`"). One that always runs ends the file: the lines after it never run, so they give no layers.
  - Other conditions the context could decide (`[ -n "$BASH_VERSION" ]`, root or not) stay `MayNotRun` until
    M6 brings more than one context (§5, Doubts depend on who is looking).
  - The one chain not followed this way is §7.1's own: `/etc/profile` reading `/etc/profile.d/*.sh` is listed
    there, so the reading line gets no note.
- **Expansion:** a value with `$` in it is expanded as far as the earlier layers allow and given its doubts
  (`PartlyKnown` for each part left as written, `FromOtherLines` for each part filled in from an earlier line).
  A part filled in from what the context knows exactly before the first file (the account's `$HOME`) adds no
  doubt (decided 2026-12-12): it is exact for the account being viewed, and marking it would cry wolf. For the
  same reason `FromOtherLines` names only earlier lines that have doubts themselves: a line with none
  is exact. And unknown parts travel (decided 2026-12-12, from the first real-machine run): a value filled in
  from a line with doubts takes that line's `PartlyKnown` parts too, each listed once, so `PartlyKnown` lists
  everything unknown in the value wherever it came from (`flatpak.sh`'s `XDG_DATA_DIRS` is mostly an earlier
  line's `$(…)`). Whether those lines ran stays with `FromOtherLines`. Every
  layer after an unfollowed
  `. file` that uses a variable gets `AfterUnfollowed`,
  since the starting environment isn't known statically.

### 7.3 Dynamic trace (current user only; after version 1)
Run the user's own login shell with tracing and parse assignments to get real file:line provenance, e.g. a PS4 that prints `${BASH_SOURCE}:${LINENO}`.
- **This executes the user's startup files.** It can start agents, print output, or prompt. Therefore: **current user only**, with a timeout, stdin closed, output size capped. For other users/root, use static detection and say so in the view's heading.
- Treat all captured output as untrusted data. Never `eval` it.

### 7.4 A server, over SSH (rewritten 2026-12-27)
One app for both (2026-12-27): the window on the desktop shows this computer or a server, whichever is chosen in it (§10, Which computer). A headless server has no screen to show its settings on. The CLI already gives everything a screen shows, as JSON (§4, the boundary), so the window runs it on the server, over `ssh`, and draws the answer as it draws a local one.

- **Nothing to install on the server, and no versions to keep in step**: the window copies the CLI there itself, from the one installed beside it, to `~/.cache/enviromentat/enviromentat` in the login user's home folder. Each time a server is chosen, it compares checksums and copies again if they differ. It doesn't ask first: the user has just chosen that server and logged in to it, and the file is harmless. The window says it in a line: "The program that reads them was copied to the server, into ~/.cache/enviromentat." That file is the only thing ever written there; deleting it does no harm.
- **The same program has to run on both.** Before copying, the window asks the server for its processor type and compares it with this computer's; a program that then doesn't start there is said plainly. Mint 22.3 and Ubuntu 24.04 share a base, so those two match.
- **Replaces the collector script** (`collect.sh`, piped to the server, its output parsed here): a second collector, in shell, to keep in step with the Rust one.
- **Weighed and not chosen** (2026-12-27): the server serving the screens as a web page. It would need no app on the desktop, but the desktop has the app anyway, for its own settings and `PATH` folders; and it would leave something listening on the network that shows settings, with a login, a certificate and three libraries of its own. Better only for looking from a phone, or from a computer without the app: not asked for.
- **What runs there**: `enviromentat show --terminal --json`, or `files --json`, as the SSH login user, besides the checks and the copy above. The CLI never writes (§2.1).
- **Secrets stay on the server.** The CLI masks before it prints, so a masked value never crosses the network. Reveal asks again for that one name: a new option, `--reveal-name NAME`, since `--reveal` would send every one. The name is a plain one (letters, digits, `_`), or it's refused: a shell on the server reads the command.
- **Search and Refresh work here**, on the view received: a search sends nothing, and Refresh compares two views from the same server.
- **The system `ssh`** does the connecting, so `~/.ssh/config`, keys, the agent and jump hosts work, with connection and read timeouts and a limit on the size of the answer. **Never implement SSH, never store passwords**, never suppress host-key warnings.
- **A password is enough; a key is a convenience** (2026-12-27: a key can stop working, and nobody should have to mend one to look at their settings). `ssh` is first run in a way that asks nothing (`BatchMode=yes`), so a key that works is all it takes. When that is refused, it's run again without keys and asks for the server's password, once, in a window of its own (`SSH_ASKPASS`; the `ssh-askpass-gnome` package on Mint), so the app never sees what is typed. A key's passphrase is asked for only when the server takes no password. The app never sends the user off to mend a key. A wrong password, or closing that window, which `ssh` reports as the same thing, gives a page with **Try again**.
- **One connection while the server is shown** (`ControlMaster`), so Refresh and Reveal don't ask again. It's closed on leaving the server or the app, and ends by itself after an idle hour if the app was killed. One lost meanwhile is made again without a word, unless the password is needed.
- **A server never connected to before** is agreed to in the app's own window, with its key's fingerprint, before any password is asked for; then `ssh` remembers it (`accept-new`). Not in `ssh`'s window, where one has to type "yes" into a password box.
- **When it doesn't work**, the window says which of these it is, and what to do:
  - the login was refused: the user name or the password is wrong, or the password window was closed;
  - there is no program to ask for the password with: which package to install;
  - the server's own key has changed: `ssh`'s warning, as it gives it;
  - no answer;
  - the copy couldn't be made, or doesn't run there (another processor type, no room, a home folder programs can't run from);
  - the distro isn't supported (§12), as the server's own answer says.
- What comes back is text from another machine: shown as text, never as markup, never run (§11).

## 8. Remote scope limits (v1)
A server is seen as its **SSH login user, view-only**: no sudo there, no other user, nothing written but the CLI's own copy (§7.4). Its `PATH` folders can't be changed from the window: the buttons aren't there, and the window's own code refuses too. Anything only root can read is "not readable as this user".

## 9. Privileged helper (after version 1)

- Separate small binary (`crates/helper`). The GUI **never** elevates itself.
- Launched per action via **`pkexec`** (graphical polkit prompt). Exits after one job. No daemon.
- Exposes a **fixed set of named, read-only operations** (e.g. `ReadEnvironAsUser { user }`, `ReadFile { allowlisted_path }`). Anything else is refused **by the helper**, not just the UI.
- Authentication happens **at the context switch**. The app never keeps the privilege, and keeps what it read
  with it **only while the elevated mode lasts** (decided 2026-12-13, was "keeps the captured snapshot data, not
  the privilege": data read with a privilege stays inside that privilege, so what root read, `/etc/sudoers` or
  another account's process environment, isn't left in the unprivileged window after the revert). Snapshot is
  marked with its capture time and is refreshable while the mode lasts.
- Elevated/other-user mode **auto-reverts** to current user after inactivity (default ~10 min) with a visible notice. Cancelled/failed auth leaves the app in current-user mode and says so.
- **Reverting drops what was read with elevation** (decided 2026-12-13), by timeout or by **Return to my
  account** alike: the elevated snapshot, the elevated side of a Compare (§10), the copy Refresh compares with,
  values revealed from it, and the problems found in it. Seeing it again means authenticating again. The notice
  says so: "What was read as Administrator was cleared. Switch again to see it." What else could carry it past
  the revert, each closed:
  - **Refresh**: an elevated capture is compared only with an elevated one, never kept for the next
    unprivileged view.
  - **The clipboard**: the app remembers what it copied from the elevated view, and at the revert clears the
    clipboard if it still holds that (not if the user has copied something else since). How it reads the
    clipboard is M7's to work out, under the dependency rules (§15).
  - **The in-app log** of elevated actions (below) holds no values, so it stays.
  - **The CLI**: what it prints is the user's own request, to their terminal or a file they chose, outside the
    app's hold. Its `--json` says the view was read with elevation, and `--since` refuses a saved elevated view
    in a run without elevation, which would otherwise show what changed in data it can't read.
- Development: `pkexec` needs an installed polkit policy file and fixed helper path. During early dev, invoke the helper via `sudo` directly; add polkit packaging in the final milestone.
- Log each elevated action in-app (time, operation, user, result) — in memory for v1.

## 10. UI specification

Layout:
- **The first layer** (decided 2026-12-25, from trying the window as an averagely informed user, 2026-12-14): what the window says before anything is opened has to make sense to someone who doesn't know what a login shell is. Its parts are below: the heading, By name and By place, values in words. The detail is one click down, never gone.
- **Top bar:** the heading (from M6, the context selector, below), **By name | By place**, **Show every stack** (By name only), search, **Refresh**, **Compare…** (M6).
- **The heading** (2026-12-25, was the "Viewing as" chip beside "What new terminals get from the startup files"): **"Your settings, and where each comes from"**, with the ⓘ (below) beside it. "Your" says whose view it is (§2.5). The old heading was wrong on the machine the app is built for: on Mint a new terminal window doesn't read `~/.profile` (§12). Under it, one muted line says what was read and what isn't shown: "Read as a login shell reads the files. A terminal window gets most of this from your desktop login, then reads `~/.bashrc` again, so a name set in both places can end differently there. What the desktop adds isn't shown yet."
- **By name and By place** (2026-12-25): two ways round the same files. **By name** is the table (below). **By place** answers "what are the possible places?": the files, in the order they're read, each with what it sets, line by line. It presents the `startup-files` view (§4), which the CLI's `files` already does, so nothing new is worked out.
  - A file read by another sits under the line that reads it. A file not read stays in its place, greyed, with why (`SkipReason`).
  - Files that set nothing are places too, but on stock Mint they are most of the list, so each run of them is folded into one line with a count ("4 files that set nothing"). Only files that certainly set nothing are folded (2026-12-26): one that reads a file the app couldn't check may set something there, so it stays in view with its notes, and so does a file not read, with why.
  - The groups the table doesn't draw on (PAM's files, `environment.d`) come after, under "Also read when you log in: not in the list by name yet", until M6.
  - **Search** (2026-12-26) works as in By name: it shows only the lines whose name or shown value matches, each with its file (and the lines that led to that file); a hidden value never matches.
  - **Each file has an owner tag**, one word with its meaning as the tooltip, decided by where the file is and nothing else:
    - **Yours**: in your home folder. "Yours to change."
    - **System**: outside it, and either directly in `/etc` (`/etc/profile`, `/etc/bash.bashrc`) or named by the platform manifest (`/etc/security/pam_env.conf`). "Part of the system; for every account." (Reworded 2026-12-26, was only the files the manifest names: that missed `/etc/bash.bashrc`, which `/etc/profile` reads, and `/etc/default/locale`, a link to `/etc/locale.conf`.)
    - **App**: any other file outside it: one in a drop-in folder (`/etc/profile.d/`, `environment.d`), or read by another file (`/usr/bin/byobu-launch`). "Put there by an installed program, or by the system."
    A link is tagged by the file it leads to. The tag says where, not who wrote it: `~/.cargo/env` is Yours, though rustup made it, since the user can change it.
- **Where settings come from** (the ⓘ beside the heading, 2026-12-25): a short text that unfolds under the heading; no dialog, folded at every start. Purpose first (`words` holds the text, so the CLI can print it later):
  1. "Settings like these (environment variables) tell programs things they'd otherwise have to ask: which editor you use, where to look for commands, which language you read."
  2. "They're lines in text files. The files are read in order when you log in, and a later line can replace an earlier one or add to it. Each program gets a copy when it starts, so a change reaches only what is started after it."
  3. "If you know Windows: these are its user and system variables, but kept in several files instead of one window."
  4. "If you write code: the scope is a program and everything it starts; the lifetime is until that program ends. Each one has its own copy, so nothing set in one reaches the one that started it."
  5. "In By place, the box after each file says whose it is. Yours: yours to change. System: part of the system, for every account. App: put there by an installed program, or by the system." (2026-12-26: what the boxes were for wasn't clear on screen, and a tooltip has to be found first.)
- **The context selector** (drafted 2026-12-12, from trying the M4 window; after version 1, except the host, which is the list under Which computer, below, 2026-12-27). A context is three
  parts (§3): the host, the account (you, Administrator, another
  user…) and the source (Terminal, Desktop, Process…, Project…). The "Viewing as" chip *is* the selector:
  clicking it changes the context, so what says whose view it is and what changes it can never disagree
  (§2.5). Choosing re-reads, with the spinner, and the view's heading says which context it now shows. Each
  part appears in the selector only once it works (accounts at M7 and M8, sources at M6): until a
  second choice exists there is no chip, only the heading (above), since a selector with one usable choice is a false
  affordance (2026-12-25, was a chip that only stated the context: it looked like something to click, and "Viewing as: you" answers a question nobody has yet). The chip arrives with the first second choice of account or source.
- **Main pane:** table — name, resolved value (masked if sensitive), and where it comes from ("Set by"). When more than one line sets it, Set by says so in words ("~/.profile:26 and 1 more line"), not in a badge (2026-12-25). A line read more than once counts once (2026-12-27: stock Ubuntu's byobu reads `~/.profile` again, so one line there said "and 5 more lines"); the stack still shows each reading. Row click expands the stack inline; the global toggle expands all.
  Columns resize by dragging their header's edge, as in any desktop table (missed in the Tauri
  prototype, 2026-12-12); a double-click on the edge fits the column to its contents. Widths
  are the screen's own state (guard 1), kept between runs with the app's settings (§2.1).
- **Values in words** (2026-12-25; §2.3). The table shows a value as text, with each part that isn't known in its place, in words and set apart (a shape as well as a colour; `‹…›` in the CLI), never as shell syntax:

  | The line has | The table shows |
  |---|---|
  | `$PATH`, from the login | `/home/sam/bin:`‹from the login› |
  | `${XDG_CACHE_HOME:-$HOME/.cache}/tool`, the name set by no file read | ‹XDG_CACHE_HOME, or /home/sam/.cache if it isn't set›`/tool` |
  | `$NAME`, set by no file read | ‹NAME, not set in these files› |
  | `${NAME:-word}`, the word itself needing the shell | ‹NAME, or something else if it isn't set› |
  | `${NAME:+word}`, the name set by no file read (at-spi's `environment.d` file) | ‹more, if NAME is set› |
  | `$(…)`, `$1` | ‹worked out when it runs› |

  The line as written is in the stack. Of the doubts (§5), the table shows only those that change what the user should make of the value:
  - **It may not be set at all** (`MayNotRun`, `ReadConditionally`, `AfterReturn`, `MayNotReachEnvironment`): "only if line 36 runs" after the value, or "only if it was already exported" for the last.
  - **Partly known**: the part itself, as above.
  - **In the stack only**: `FromOtherLines` (the value is filled in, and those lines are in view) and `AfterUnfollowed` (the status line's "files not checked" counts those files already, and on stock Ubuntu it marked every row that uses `PATH`).
  - `OrderByLanguage` is a problem with its own marker (below).
- **What the login sets has rows too** (2026-12-25, was only names the files set: on a new Mint account neither of `~/.profile`'s `PATH` lines runs, since neither folder is there, so the variable people look for most had no row). `HOME`, `LOGNAME`, `SHELL` and `USER`, with their values from `/etc/passwd`, and `PATH`, all with Set by "the login". `PATH`'s value there is ‹from the login›, not known until M6 reads the desktop's; its stack opens with that and shows the skipped lines with why. `MAIL` has no row: not every login sets it, and nothing here can tell. Five more rows on every machine, against stock Mint's one today.
- **Places are written with `~`** (2026-12-25) for the account's home folder, everywhere a file is named. Values aren't: a value shows exactly what programs get, and `~` inside one often isn't understood by the program that reads it.
- **Each line in a stack says what it does** (2026-12-25), then its part in the result: "adds `~/bin` in front", "adds `/snap/bin` at the end", "sets it to `vim`" or "unsets it" (`Effect`, §5); then "decides the value", "kept", "replaced by ~/.profile:26" or "not run: …". The whole value so far is one click away. (In "adds …" an entry in the home folder is written with `~`, being a place; the value itself keeps the full path.) A line that refers to the value and adds nothing (`PATH="$PATH"`) "leaves it as it was"; one that adds an empty entry says so; a hidden value stays hidden here too: "sets it to a hidden value", "adds a hidden part". A line in a file read more than once is "replaced when the same line runs again", not replaced by its own place (2026-12-26; stock Ubuntu reads byobu's file five times). The words carry code in backticks, for the terminal; the window sets it in its own font instead (2026-12-27), except where a value's own backticks make it unclear which are which: then the words stay as they are.
- **The login's entry in a stack** (2026-12-26) says the same two things: "sets it to `/home/sam`", or for `PATH` "sets it first; its value isn't worked out here yet" (until M6 reads the desktop's; reworded 2026-12-26, was "the value isn't in these files": By place lists `/etc/environment`, which does set `PATH`); then its part in the result, as a line's. It isn't a line, so the texts around a stack say "what sets it", not "the lines that set it".
- **Stack view:** layers in reading order, the deciding one last (decided 2026-12-13: as the files run, and
  as an entry's "added by" reads), each with its origin label ("~/.bashrc:42", "environment.d", "source
  unknown"), value and role in words: the winner highlighted ("decides the value"); one whose part is still in
  the value not greyed ("kept"); one replaced greyed ("replaced by
  ~/.profile:26"); a file not read greyed with why. Each doubt's reason in words (§5). Provenance is shown on a layer only when the view mixes kinds, so not before M6 (2026-12-25, was said in every stack's heading: all of them are "read from the file"). The line that explains the order ("What sets each one, in order: the login first, then the files' lines as they're read. The last one read decides.") stands once above the table while any stack is open, not over each stack.
- **List-valued vars:** expandable into entries with ✓/✗ existence and duplicate flags (read-only checks), each
  entry with the line that added it (§5), a link that opens the stack at that layer. An
  empty or relative entry gets no ✓/✗ (checking it against the app's own current folder would mean nothing)
  but its problem (below). Spaces at either end of an entry are shown as visible marks (`␣/opt/bin`), here, in
  the pane and in the table's values, since a plain space can't be seen.
- **About the app** (2026-12-27; as TunerFish has it): "About" at the right end of the status line opens a dialog with the icon, the name, the version, what the app is for, the credits, the copyright and licence, and the versions of what it is built with, and says where the licences of the code built in are. Close or Esc closes it. It is not the ⓘ, which is about settings, not the app. **"Report a problem"** and **"Suggest a feature"** open a new issue on GitHub in the user's browser (`xdg-open`; the package recommends `xdg-utils`), with a title and a few short questions filled in. The user writes and posts it; the app sends nothing itself. Filled in too are the app's version and the system's name, never a setting, a name or a path; opening the page hands GitHub those two, so About says so beside the buttons, and that what is posted is public. The form asks people to leave out passwords, tokens and server names. If no browser opens, About gives the address.
- **Status line:** distro · init system · shell · session type · host · captured-at · problems (below).
  Read from (2026-12-12): `PRETTY_NAME` in `/etc/os-release`; the name of process 1 (`/proc/1/comm`); the
  account's login shell in `/etc/passwd`, found by its home folder; `XDG_SESSION_TYPE` as the app finds it.
  Each one not found says "not detected". The display manager waits for M6. After the distro, when its rules
  weren't checked for this release: "not checked for 27" (§12, Detection).

Problems with the setup (decided 2026-12-12):

Why: a setup that departs from convention, or works only by luck, is the kind of bug that is hardest to find
and fix by hand, since the names and files look right. Finding it, and where it comes from, is what the app is
for (§1). Doubts (§5) are about what the app can't know; problems are about the setup, whatever the app knows.

- **What counts, graded by what the convention says.** The source for names is POSIX Base Definitions §8.1
  (unchanged on names from Issue 6, 2004, to Issue 8, IEEE Std 1003.1-2024): names the standard tools use are
  upper-case letters, digits and `_`, not starting with a digit; case is never folded; lower-case names are
  reserved for applications; other bytes may be permitted and must be tolerated.
  - **Likely a mistake:**
    - `TwinOfSystemName`: a name equal to a system name ignoring ASCII case (`Path`), or a non-portable name
      whose ASCII letters match one with lookalikes in the other places (`PАTH`: no Unicode tables needed).
      Whatever set it probably meant the system name. System names: a fixed list in `core` (the login's names,
      §7.2; POSIX §8's `LANG`, `LC_*`, `TERM`, `TMPDIR`, `TZ`; the XDG base folders), grown when a case is seen.
    - `ProxyPairDisagrees`: `http_proxy` and `HTTP_PROXY` (and `https_`, `ftp_`, `no_`, `all_`) both set, to
      different values. Both forms are in normal use, and tools differ in which they read (curl reads only
      lower-case `http_proxy`), so different programs go through different proxies.
    - `OrderByLanguage`: §7.1.
    - **List entries that depend on where you are, or don't say what they look like** (checked 2026-12-12 with
      fixtures in `sh` and `bash`: `PATH` is split at `:` only, nothing is trimmed, and a path is bytes):
      - `EmptyListEntry`: a leading or trailing `:`, or `::` (often `"$EXTRA:$PATH"` with `EXTRA` empty). In
        `PATH` it means the current folder: a program in whatever folder the user is in runs, the classic
        security hole; said so in the pane.
      - `RelativeListEntry`: an entry not starting with `/`. It is relative to the current folder, so the same
        setting finds programs in one folder and not in another.
      - `SpacesInListEntry`: spaces or tabs at either end (often `"$PATH: /opt/bin"`). ` /opt/bin` is a
        different, relative folder whose name starts with a space, not `/opt/bin`.
      For any list-valued variable, not only `PATH`; outside `PATH` and `LD_LIBRARY_PATH` the pane drops the
      security wording.
      **Which variables are lists, and what an empty entry means in each** (decided 2026-12-13, from each
      one's documentation as installed on Mint 22.3, and the XDG Base Directory spec 0.8; was "`PATH`,
      `XDG_DATA_DIRS`, …"). A fixed list in core, like the system names: a name joins it only once its
      documentation is checked, so a name not listed is never split (`PYTHONPATH`: python3(1) doesn't say what
      an empty entry means; `PKG_CONFIG_PATH`: pkgconf(1) neither; `PERL5LIB`: perlrun not installed to check).
      `SpacesInListEntry` and `DuplicateListEntry` apply to every one; the empty and relative entries differ:

      | Name | An empty entry means | `EmptyListEntry` | `RelativeListEntry` |
      |---|---|---|---|
      | `PATH` | the current folder (bash(1)) | yes, with the security wording | yes |
      | `LD_LIBRARY_PATH` | the current folder (ld.so(8)); `;` separates too | yes, with the security wording (libraries from wherever the user is) | yes |
      | `CDPATH` | the current folder (bash(1)) | no: `cd`'s own folder is normal there (bash's sample value is `.:~:/usr`) | no, for the same reason |
      | `MANPATH` | the default search path, put in at that place: start, end or `::` (manpath(5)) | no: it's how a folder is added to the default | yes |
      | `INFOPATH` | at the end, the default folders appended (Info's manual); elsewhere not documented | only when not at the end | yes |
      | `XDG_DATA_DIRS`, `XDG_CONFIG_DIRS` | not documented; a relative path is "invalid" and ignored | yes: it does nothing, so likely a slip | yes, for the same reason |
  - **Worth a look:**
    - `NotPortableName`: tolerated by POSIX, but bash can't set or use it and `environment.d` refuses it.
    - `DiffersOnlyInCase`: two names equal ignoring ASCII case, neither a system name (often a habit from
      Windows, where names ignore case). The proxy pairs aren't counted (above).
    - `StartupFileNotRead`: a startup file that sets things but isn't read in this context (`~/.profile` when
      `~/.bash_profile` exists, §7.1).
    - `DuplicateListEntry` (M5): the same entry twice in a list-valued variable. The tree marks every one; it
      is counted as a problem only when it is the user's to fix and sure to happen (decided 2026-12-13: stock
      Ubuntu's terminal `PATH` has `~/bin` and `~/.local/bin` twice, one of each from `~/.profile` read inside
      byobu's branch, which never runs there, and `/snap/bin` twice in the user manager's from
      `/etc/environment` and snapd's file; counting either would report every stock Ubuntu):
      - **From a line that may not run**: when a line that added either copy may not run (`MayNotRun`, read
        conditionally, after a `return`), the tree says "twice if <file> line <n> runs", naming that line, and
        it isn't counted.
      - **From the system's own files**: when every line that added a copy is in a file outside the account's
        home folder, the tree says "twice, from the system's own files: harmless" (a second copy changes nothing:
        the first match wins), and it isn't counted. One the user's files cause stays a problem.
  - **Not a problem:** lower-case names (POSIX's space for applications); a list entry that doesn't exist
    (common and harmless: it keeps its ✗ in the tree, and listing it would teach the user to skip the list).
    One added inside a folder check for itself, as stock `~/.profile` adds `~/bin`, isn't in the list at all
    while the folder isn't there (§7.2, Folder checks).
- **The count, always in view.** The status line ends with the count by grade, icon and words, never colour
  alone: "⚠ 1 likely mistake · 2 worth a look", or "No problems found". When anything wasn't checked (below),
  it says so beside the count: "No problems found · 3 files not checked" (decided 2026-12-14, was the count
  alone: on stock Mint "No problems found" sat beside three files bash reads that the app couldn't, the
  pane's "Not checked" list never having been built). Clicking it opens the problems pane. Nothing pops up:
  no dialog, since nothing is at risk (read-only).
- **In version 1** (noted 2026-12-27, when the documents were checked against the app): the problems are a section under the table, each with its grade, what it means, and where, which opens the row's stack at that line. Not built, and kept below as the design: the pane beside the table, the odd letter's name and bytes, how to fix it by hand, why it matters, the filter for rows with problems, and opening it from the count in the status line.
- **The problems pane** (beside the table, not over it), likely mistakes first. Each problem, in this order:
  1. **What it means for the user**, in plain words: "Something sets `PАTH`, which looks like `PATH` but isn't:
     programs won't use it as the search path."
  2. **Where**: every file and line involved, each a link that shows the variable's row in the table with its
     stack open at that layer. With no file (a name only seen in a process's environment): "set by something
     this app can't see (source unknown)", and where to look by hand.
  3. **What differs, made visible**: the odd letter marked, with its name and bytes ("`А`: Cyrillic capital
     A, bytes D0 90"); twins and pairs side by side.
  4. **How to fix it by hand**, in words ("in `~/.profile`, line 12, the name should be `PATH`"). The app
     never edits (§2.1), and a ready-to-run command is v2 (§3).
  5. **Why it matters**, folded, one click away.
  Text in the pane can be selected and copied. Values stay masked as in the table (§11): "differ" is said
  without showing either value until revealed.
- **In the table:** each row involved gets a marker in its own column (icon, with the problem as its
  tooltip), and a filter shows only rows with problems. Search ignores case, so `PATH` also finds `Path`;
  the rows stay separate, each with its marker.
- **Refresh** marks each problem as new, still there, or fixed since the last capture, so a fix can be checked
  where it was found ("fixed since the last refresh"). **Compare** lists problems found in only one of the two
  contexts.
- **What wasn't checked**, under the count in the pane, folded with its own count ("Not checked (3)"): files
  that were sourced but not followed (§7.2: the path known only when it runs, too deep, a loop), files not
  readable as the viewing account, the desktop order before M6. Each says what it is and why, with the
  lines that read it: a file read from two places (bash-completion's `$user_completion`, read through
  `/etc/profile.d/bash_completion.sh` and `~/.bashrc`) is one entry with both, and counts once. Files that don't exist aren't
  listed: they set nothing, which is known. So "No problems found" never claims more than was checked.
  These files move here from the view's notes, not repeated in both (decided 2026-12-14: on stock Mint each
  was in the notes twice, once for each way bash-completion is read); the notes keep what is worth knowing
  but isn't a gap.
- **Worth knowing (n)** (2026-12-25, was "Notes"; the name `how-to` uses for the same kind of thing), folded, and not shown at all when empty. It keeps what the user could act on or be misled by: a line that is ignored and why, hidden values, a program that adds settings (source unknown), a settings folder that was assumed, a folder that couldn't be read (added 2026-12-26: settings may be missing). Left out, because By place shows them where they happen: "reads X; what it sets is shown with it", "reads X, which doesn't exist", and "reads X, which sets no variables" (added 2026-12-26). On the stock fixtures the first two kinds are every note there is: 7 on Mint, 26 on Ubuntu.
- No way to dismiss a problem in v1: a problem in a system file the user can't change stays listed, graded.
  Revisit if that turns out to be noise in use.

Compare (drafted 2026-12-12; M6, moved from M5 on 2026-12-13: until M6 the only context is Terminal, so
both sides would be the same):
- **Side by side, two panes, each with its own context selector** and its own mode indicator (below), so
  either side can be any context: Terminal and Desktop, you and `postgres`, this computer and a server.
- **Rows are matched by name, not by position.** A set of variables is keyed, not ordered, so a line-by-line
  diff (GitHub's, for files) would pair rows by accident. Each name is the same on both sides, differs, or is
  in only one (an empty cell opposite, like a diff's blank half-row). Rows that differ get a marker and a
  word (added, removed, differs), never colour alone; colours are the theme's.
- **Only what differs**, by default: a filter, like a diff's folded unchanged lines, one click to show all.
- **Inside a value that differs, the diff is the familiar one:**
  - **List values** (`PATH`, `XDG_DATA_DIRS`, …) are compared entry by entry, in order, as a diff compares
    lines: order is meaning in a list (the first match wins), so an entry missing, extra, or in a different
    place each show as such ("`~/.cargo/bin` comes before `/usr/bin` on the left, after it on the right").
  - **A plain value** has its changed characters highlighted within it (`en_AU.UTF-8` against `en_AU.utf8`).
- **Each side says why.** Each cell carries its side's "set by" (file and line, or source unknown), so a
  difference comes with its cause: "the desktop gets `PATH` from `/etc/environment`; the terminal adds
  `~/.profile` line 31". A same value set in different places counts as the same (what a program sees),
  its causes shown when the row is opened.
- **Masked values** say only "same" or "differs", showing neither (§11); revealing is per name, per side.
- **The CLI** prints the same compare view as terminal tools do (`git diff --word-diff`'s style for the
  values); its JSON has each difference as a fact with its words (§4).
- Problems found in only one of the two contexts are listed (above).

How to change a setting (`how-to`, decided 2026-12-12, revised 2026-12-14):

Why: the person the app is for (§1) can see what's wrong, and where, and still not know how to change a setting
on Linux: which file, what to write, where in it, and when it applies. The app says all of that, worked out from
what it already knows (the files each context reads, their order, their formats), and leaves the edit to the
user (§2.1).

**One answer, for the account** (decided 2026-12-14). Someone who sets `EDITOR` expects `EDITOR` to be set: in
their terminals and their apps alike, without knowing which files Linux reads for which. Settings that differ by
context are the frustration the app exists to show, so `how-to` never creates one, and never asks the user to
choose a context. Nothing makes a change reach everything from the next thing opened, so the answer is the
closest to that: one file, and one rule that is always true, **it applies after you log out and back in**. Not a
change that some terminals see at once: someone who opens one of those, sees the value, and then finds a desktop
app without it, has been misled. The contexts are for looking (the views, Compare), not for changing.

- **Three actions**, named as questions so nobody reads them as doing it:
  - `how-to set NAME=value`;
  - `how-to unset NAME`;
  - `how-to add NAME /folder`, for list values, at the front (what a list's order means: the first match wins),
    or at the end with `--end`.
- **Choosing a place is choosing a scope**, as in code: who should see the setting. The narrowest that does the
  job is right, since a wider one reaches programs it wasn't meant for (a token in `~/.profile` reaches every
  program the user runs). `how-to` answers for **the account**, from M5: the scope most instructions mean ("set
  `JAVA_HOME`"). The answer says which scope it chose, in a line: "This sets it for all your programs, in terminals and on the desktop." (2026-12-27: it no longer names a project's `.env` there, which answered a question nobody had asked yet.) A project's `.env` (`--project <folder>`, with the project folder context, M6)
  is the one other scope offered; a container's `environment:` is Compost's (§3, Related apps). Not offered for
  system files (they need the administrator: the answer says only which system file sets the name), nor in
  the administrator's or another user's view (M7, M8). These are scopes, chosen by who needs the setting, not
  contexts (terminal, desktop), which would split one scope into settings that differ.
- **As steps** (2026-12-27, after a newcomer to it couldn't tell what the first version was for or what to do): a title saying what the steps are for, then numbered steps in the order they are done: open the file (its path whole, and on a desktop how to show a hidden file), write the line, log out and back in, check that it worked. No step for what isn't needed. With nothing the user can change, one sentence says why instead. The background comes below the steps.
- **In two layers** (said, then rolled up, as for anything not checked). **The main answer**, always shown: the
  steps, the scope line, whether it wins, and, before the steps, anything that means the line won't do
  what was asked everywhere (something read later wins, `~/.bashrc` keeps another value in terminals, a login
  file that hides `~/.profile`, a folder that doesn't exist). Then **Worth knowing (n)**: a heading with a
  count, always shown, its items folded on every visit: what the app couldn't check, and why (desktop files
  not read until M6, files it doesn't follow), and the rest of the checks below. The files bash loads for Tab completion are one item, in plain words (2026-12-27): they are on almost every answer, and `$user_completion` means nothing to a reader.
- **What it says** (facts and words in a `how-to` view, §4, which the CLI prints):
  - **the file**: `~/.profile`, the one file both the desktop login and a login shell read (§12, checked on Mint
    22.3). Not `~/.bashrc`, which only terminals read. When `~/.profile` doesn't exist, "create it". When bash
    reads `~/.bash_profile` or `~/.bash_login` instead and it doesn't read `~/.profile` in turn, the line still
    goes in `~/.profile`, and the answer says that terminals which start a login shell won't see it, naming
    that file;
  - **the line**, in that file's format, quoted so it gives exactly the value: plain words as they are, anything
    else in single quotes (a `'` inside written `'\''`); for `add`, `export PATH="/folder:$PATH"`, with
    `$HOME/…` for a folder under the home folder, as the stock `~/.profile` writes it, and no guard against
    adding it twice (hard to read; a repeat is reported as a problem, §10). Every line is read back through
    the same parser before it's shown, and a value the format can't hold, or one with a newline or another
    control character, is refused, saying why.

    For `add`, the simple line above is for the lists where it does no harm when the list isn't set yet (2026-12-26): `$NAME` is then empty, which leaves an empty entry (`/folder:`). `PATH` is always set by the login, and in `MANPATH`, `CDPATH` and `INFOPATH` (at the front) an empty entry is meant (the table above). The others get a line that leaves none, both forms checked in `sh` and `bash`:

    | Name | At the front | With `--end` | Why |
    |---|---|---|---|
    | `LD_LIBRARY_PATH` | `"/folder${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"` | `"${LD_LIBRARY_PATH:+$LD_LIBRARY_PATH:}/folder"` | an empty entry loads libraries from the current folder |
    | `XDG_DATA_DIRS` | `"/folder:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"` | `"${XDG_DATA_DIRS:-/usr/local/share:/usr/share}:/folder"` | once set, the default folders no longer apply, so the line names them (as flatpak's own `flatpak.sh` does) |
    | `XDG_CONFIG_DIRS` | the same, with `/etc/xdg` | the same, with `/etc/xdg` | the same |

    `INFOPATH` with `--end` is refused, suggesting the front: the empty entry would come first, where its meaning isn't documented;
  - **where it goes**: at the end of the file (above the first line that can end it, a `return` or an `exec`, when there is one, 2026-12-27), or "change line 31 instead" when a line in `~/.profile` already
    sets the name, is sure to run, is a plain assignment and holds nothing else (2026-12-27: not `export A=1 B=2`, nor a value over several lines), so the file doesn't set it twice. Other lines
    that set it (inside an `if`, several of them) are named, and the new line goes after them. That is for `set`; the other two differ (2026-12-26, from trying these rules on the stock files):
    - **`add` is always a new line**: changing `export PATH="/opt/x:$PATH"` would lose `/opt/x`. Lines that only add to the list aren't named, since the new one builds on them (the stock `~/.profile` has two for `PATH`);
    - **a folder `~/.profile` already adds** needs no line: when the line that adds it waits for the folder to exist (the stock file's `~/bin` and `~/.local/bin`), the answer is "Create the folder: `~/.profile` line 26 then adds it, from your next login". A second line would list it twice;
    - **`unset` of a name `~/.profile` sets** says "delete line 31", when that line is sure to run and nothing else sets the name; the same when the only line is in `~/.bashrc` (2026-12-26); otherwise the `unset` line goes at the end. When no file read here sets the name, it says so and gives no line. When `environment.d` sets it, the answer points to that file instead: an `unset` in `~/.profile` doesn't reach the apps the systemd user manager starts, since the desktop login only adds to the manager's settings (§12);
  - **bash's own settings go in `~/.bashrc`** (2026-12-26): the one exception to `~/.profile`. Only bash uses them, so `~/.bashrc` reaches everything that needs them, while in `~/.profile` the common ones do nothing for a new terminal window: the stock `~/.bashrc` sets `HISTSIZE`, `HISTFILESIZE`, `HISTCONTROL` and `PS1` again. A fixed list from bash(1): `HISTCONTROL`, `HISTFILE`, `HISTFILESIZE`, `HISTIGNORE`, `HISTSIZE`, `HISTTIMEFORMAT`, `PROMPT_COMMAND`, `PROMPT_DIRTRIM`, `PS0` to `PS4`. The line has no `export` (`HISTSIZE=5000`), "change line 19 instead" works as above, the scope line says "This is a setting of bash itself, so it goes in the file terminals read", and it applies in terminals opened from then on, with no new login;
  - **whether it will win**, in each place the setting reaches:
    - something read after it sets the name: it says so and points there ("`~/.profile` line 40 reads
      `~/.config/env`, whose line 3 sets EDITOR after this: change that line");
    - a file only terminals read sets the name (`~/.bashrc`, `/etc/bash.bashrc`, the files they read): a
      terminal reads it after taking the desktop's value, so it wins in terminals whatever the login order (which files: the manifest's `terminal-window` reader, §3).
      Said as a fact with its consequence, not as a mistake, since it may be meant: "`~/.bashrc` line 20 also
      sets EDITOR, for terminals only: terminals will keep that value". A plain assignment counts here even where the views leave it out (§7.2): once `~/.profile` exports the name, it changes what programs get;
    - **an `eval` in one of those files** (2026-12-26) can set names no line shows. The two in the stock `~/.bashrc` are recognised by their command: `dircolors` sets `LS_COLORS`, `lesspipe` sets `LESSOPEN` and `LESSCLOSE`, each then said as above. Any other `eval` is named as not checked, under Worth knowing;
    - **the desktop's own scripts** (`/etc/X11/Xsession.d/*`, 2026-12-26) run after `~/.profile`, and on Mint they set, among others, `QT_ACCESSIBILITY`, `GTK_MODULES` and `CLUTTER_BACKEND`. Until M6 reads them properly, `how-to` only searches them for the name, as a whole word outside comments. Found: "`/etc/X11/Xsession.d/90qt-a11y` mentions QT_ACCESSIBILITY and runs after `~/.profile`, so desktop apps may get another value". Not found: nothing is said, since it would be on every answer;
    - a file the desktop login reads after `~/.profile` exists (`/etc/xprofile`, `~/.xprofile`, `~/.xsessionrc`;
      §12): the app doesn't read these until M6, so the answer names it as not checked, never silence;
    - a file this app doesn't follow (§7.1's notes) gets the same caution;
    - otherwise "Nothing this app reads after it sets EDITOR, so this value wins" (2026-12-26, was "Nothing read after it", which claims more than is checked);
  - **when it applies**: after logging out and back in, as a step of its own, with "Opening a new terminal isn't enough". (Until 2026-12-27 the answer also said that `export` typed in a terminal doesn't last; left out, as background nobody had asked for.) Without a desktop (no `/etc/X11/Xsession.d`: the Ubuntu server), desktop apps aren't mentioned, here or in the scope line (2026-12-26);
  - **a value taken literally** (2026-12-26): `set` gives exactly the characters asked for, so `$HOME/x` or `~/x` (quoted on the command line) is kept as text, not as the home folder. The answer says so, with the path to write instead: "This keeps `$HOME` as text. For your home folder, write `/home/sam/x`.";
  - **checks on the value**: for `add`, a folder that doesn't exist, or is already in the list; for `unset`, a
    name the system relies on (`PATH`, `HOME`, `USER`, `SHELL`: "commands will no longer be found"), a warning,
    not a refusal; for `set` of a list the login fills (`PATH`), a warning that it replaces the whole list, so commands will no longer be found, suggesting `add` (2026-12-26); a name bash keeps read-only (`BASHOPTS`, `BASH_VERSINFO`, `EUID`, `PPID`, `SHELLOPTS`, `UID`) is refused, saying so (2026-12-26); any name with a problem (§10, a twin of a system name above all: `how-to set Path=…` says
    it's probably `PATH`).
- **Secrets**: a name that may be secret (§11) gets the same mask in the output, `--reveal` to print the line
  in full, and two warnings: a value typed on the command line stays in the shell's history, and a startup
  file is readable by every program the user runs.
- **Confirming it took**: after logging back in, `show --terminal` (or the GUI's Refresh) shows the setting
  from that file and line; the how-to's words say so.
- **In reading order** (2026-12-26, from the first version of the command): a likely mistake in what was asked, or a line that would undo it (2026-12-27), comes before the steps, under "Check first", since after it is too late: the name of another setting, a whole list replaced, `$HOME` kept as text, a secret, a name the system relies on, a folder that isn't there or is in the list already. A milder name problem (worth a look, §10) goes under Worth knowing. When only a system file in `environment.d` sets a name to unset, the answer names the file and gives no line.
- **CLI** (names and paths between backticks, as in the app's other sentences):
  ```
  $ enviromentat how-to add PATH ~/tools/bin
  To add `~/tools/bin` to `PATH` each time you log in:

    1. Open this file in a text editor: `/home/sam/.profile`
       Its name starts with a dot, so the file manager hides it: press Ctrl+H there to show it.
    2. Add this line at the very end, change nothing else, and save:

           export PATH="$HOME/tools/bin:$PATH"

    3. Log out and back in. Opening a new terminal isn't enough.
    4. To check that it worked, run this in a terminal:

           enviromentat show --terminal --filter PATH

  Good to know
    - This adds it for all your programs, in terminals and on the desktop.
    - Nothing this app reads after it replaces `PATH`, so the folder stays in it.
    - Not checked: the files bash loads for completing commands with the Tab key. They are unlikely to change `PATH`.
  ```
  The CLI can't fold: it prints the background and what is worth knowing as one list, "Good to know". Adding a folder to `PATH` is the example here and in the help (2026-12-27, was `EDITOR=nano`, which changes nothing on Mint, where nano is already the default), and the help opens with when to use the command.
  `--json` gives the view. No option prints the bare line for appending with `>>` (an append to the wrong file,
  or one with no final newline, breaks it): added only if asked for, with those checks.

Which computer (decided 2026-12-27, M9):

- **A list in the top bar**, before the heading: "This computer", then each server added, then "Add a server…". The same window and screens for all of them. It always starts at this computer. Until a server is added, the list has only "Add a server…" besides this computer. A server can be removed from it again.
- **Adding one** asks for what you would type after `ssh`: a name from `~/.ssh/config`, or `sam@server`. The app keeps that text in its own settings and nothing else; it doesn't read `~/.ssh`. One starting with `-` is refused: `ssh` would take it for an option.
- **Never mistaken for this computer**: the heading names the server ("Settings on sam@server"), a band under the top bar says the same in words, and so does the window's title. While it's being asked, the last computer's settings aren't left on screen.
- Values revealed, and what Refresh compares with, belong to one computer and are dropped on switching.

The whole of `PATH` (decided 2026-12-27, M5c): the login sets `PATH` before the first file is read, so the files alone leave its folders as one `$PATH` entry, "comes from the login". For the variable people most want to see, and the one the window edits, that isn't enough.

- **The login gets it from `/etc/environment`** on both Mint and Ubuntu (checked 2026-12-27 in the fixtures: its `PATH=` line, which `pam_env` reads for the desktop login, a text console and SSH). The app reads that file already, for By place. So the `$PATH` entry becomes the folders in that line, in order, each with its ✓/✗ and the line it comes from, and the row's value is filled in the same way.
- **Only when it's the one that decides**: when `/etc/security/pam_env.conf` or `~/.pam_environment` sets `PATH` too, or `/etc/environment` doesn't, the `$PATH` entry stays, "comes from the login". Which files a login reads is worked out from `/etc/pam.d` only at M6.
- **Only `PATH`**: the other names a login sets have their values already (§7.2).
- **In Your settings only**: By place shows each line as it's written, `$PATH` and all.
- The same on a server, since it comes from the server's files, not from whatever `PATH` the program was started with.

Your `PATH` folders (decided 2026-12-27; the one thing the app writes, §2.1):

For someone who unpacked a tool, typed its name and got "command not found". The window lists the folders in `PATH` in the order they are searched, each with where it comes from, as Windows' `Path` dialog does:

| Folder | From | You can |
|---|---|---|
| `~/tools/bin` | Added here | Change, move, remove |
| `~/.local/bin` | `~/.profile` line 26 | View |
| `/usr/bin` | The system | View |

- **What can be changed**: only folders added here. A folder the user added to `~/.profile` by hand is view-only, however simple its line. Moving changes the order among the folders added here, nothing else. Removing takes the folder out of `PATH`; the folder itself is never touched, and the window says so.
- **Where they are kept**: in a file of the app's own, `~/.config/enviromentat/path.sh`, one line per folder (`export PATH="$HOME/tools/bin:$PATH"`), with a comment at the top saying what it is. Each line goes in front of what is there, so the last line is searched first. It is an ordinary shell file, so the folders keep working if the app is uninstalled. The path is fixed, whatever `XDG_CONFIG_HOME` says: a departure from XDG, because `~/.profile` has to find the file before anything has set that name.
- **How it is loaded**: by one line at the end of `~/.profile`, added with the first folder and never again:

  ```sh
  if [ -r "$HOME/.config/enviromentat/path.sh" ]; then . "$HOME/.config/enviromentat/path.sh"; fi
  ```

  Rust's installer does much the same with `~/.cargo/env`. Preferred to writing each folder into `~/.profile`: that file is changed once, and every later change is to a file only the app writes. With the last folder removed the line stays and does nothing; the window says it can be deleted by hand.
- **Before the first change to `~/.profile`**, the window shows the exact line and the name of the copy it will keep, and asks. Later changes to the app's own file don't ask.
- **How it writes**, each check before the write it guards:
  1. the file is the one that was read: if it changed since, read it again and start over;
  2. the new text is read back through the app's parser, and checked with `sh -n`, which finds syntax errors without running anything;
  3. for `~/.profile`, a copy is kept beside it (`~/.profile.before-enviromentat`, never overwriting an earlier one);
  4. the new text goes to a temporary file in the same folder, with the same permissions, which then replaces the old file in one step, so a crash never leaves half a file. The app's own file is written before the line that loads it.
- **When it doesn't write**, it says why and shows `how-to`'s answer instead: `~/.profile` doesn't exist, is a link (some people keep these files in a repository) or can't be written; it fails `sh -n` already; bash reads `~/.bash_profile` or `~/.bash_login` instead of it; or the app can't tell that a line at its end will run (a `return` or `exit` before it). When the app's own file holds anything the app wouldn't have written, someone edited it: its folders become view-only until it's put right, and it is never overwritten.
- **What it checks about the folder**: it exists, and is given as a full path. A name with `:` is refused, since `PATH` can't hold one, and so is one with a control character. Already in the list: it says so and adds nothing. One `~/.profile` adds by itself once it exists (`~/bin`, `~/.local/bin`): it says to log out and back in. One other accounts can write to gets a warning, since these folders are searched before the system's.
- **When it applies**: after logging out and back in, said beside the list. A folder added but not in use yet is marked so. **In a terminal already open, at once** (2026-12-27: a folder is often added halfway through setting something up, and logging out interrupts that): after adding or changing a folder, the window gives the command that reads the list there, `. ~/.config/enviromentat/path.sh`. Not after removing or moving one: the command only adds.
- **If login goes wrong**: the first change's question says how to put the copy back from a text console, before anything is written.
- **Only the user's own account on this machine**: not in the administrator's or another user's view, not on a remote host, and not when the window itself runs as root.

Mode indicator (required):
- Persistent **title-bar chip**, in every mode once there is a choice of context (M6; until then the heading, "Your settings, …", says whose view it is, 2026-12-25): "Viewing as: sam (you)" / "Viewing as: Administrator" / "Viewing as: postgres" (§2.5: doubts and "not readable" depend on it). It is also the context selector (above).
- Coloured **banner/frame** per mode with a one-click **Return to my account**. In Compare, per pane: only
  the elevated side gets the banner, and only it reverts, its data dropped (§9).
- Never colour alone: always text + icon (accessibility).
- Window title includes the mode.

Behaviours:
- Always **start** as current user; never persist an elevated mode across launches.
- Refresh shows a diff since last capture and explains staleness: "Changes to `~/.bashrc` reach terminals you open from now on. Changes to the other files reach your terminals and apps after you log out and back in. What is already open keeps what it had." (Corrected 2026-12-25, was "shows what *new* terminals will see; menu apps after re-login": on Mint a new window doesn't read `~/.profile` (§12), and `how-to` says to log out and back in.)
- Long operations run on background threads; the UI never blocks.
- Plain-language labels over jargon ("Settings terminals see" / "Settings desktop apps see"). Tooltips carry the technical term.

## 11. Security and privacy rules

- **On this computer, two files are ever written outside the app's own settings** (2026-12-27; on a server, only the CLI's own copy, §7.4): `~/.config/enviromentat/path.sh`, and `~/.profile` once, with its copy beside it (§10). Only `path-folders` writes them, always as the user, never through the helper. The CLI doesn't depend on that crate, so it can't write.
- Bind nothing, listen on nothing. No local server in v1.
- No network access other than `ssh` subprocesses the user explicitly initiates, by choosing a server (§7.4).
- **Mask what may be secret by default** (show a "may be secret" hint; allow reveal per row). The rule (decided
  2026-12-12, was §16; a heuristic, so it errs towards masking):
  1. **The name**: masked if it contains `KEY`, `TOKEN`, `SECRET`, `PASSWORD`, `PASS`, `CREDENTIAL` or `AUTH`
     anywhere, ignoring case. Parts of names, not whole words: whole words would miss `GITHUBTOKEN`. ASCII case
     only: a lookalike letter (`TOKЕN` with a Cyrillic `Е`) isn't matched, accepted, since the risk is an honest
     mistake on the user's own machine, not a name made to dodge the mask.
  2. **Known-safe names**, matched exactly, are not masked by rule 1: `SSH_AUTH_SOCK` (a socket path),
     `XAUTHORITY` (a file path), `CARGO_PKG_AUTHORS` (author names from `Cargo.toml`),
     `XDG_ACTIVATION_TOKEN` (a one-time token a launched app uses to bring its window to the front; it unlocks
     nothing else), case included, since names are case-sensitive: `ssh_auth_sock` is another variable. The
     first three were all the masked values on a real desktop (2026-12-11), the fourth the only one there a day
     later (2026-12-12); all false alarms. A name joins the list only when seen as
     a false alarm, with what it holds; exact, so `SSH_AUTH_SOCK_TOKEN` is still masked.
  3. **The value**: masked whatever the name if any layer's value holds a password in a URL
     (`scheme://user:password@host`), the shape behind `DATABASE_URL`, which rule 1 misses. Rule 2 doesn't
     override this.
  4. **A value made from a hidden one** (decided 2026-12-27): when a line fills in `$NAME` and `NAME` is hidden by rule 1 or 3, the variable it sets is hidden too, and so on down the line. `HEADERS="Bearer $GH_TOKEN"` holds the whole token, whatever its own name. Except the lists of folders (`PATH` and the others in §10's table): `PATH="$KEYCLOAK_HOME/bin:$PATH"` would hide all of `PATH`, because `KEYCLOAK` has `KEY` in it, and a secret has no business in a list of folders. A false alarm is one click on Reveal; a shown secret can't be taken back. It works where the lines are known: plain `show` in the CLI reads a running program's values, which don't say what they were made from, so there only rules 1 to 3 apply.
  A hidden value's text is left out of its doubts as well ("partly known: `$(…)`"), since it may be the secret itself (2026-12-27).
  Override: per-row reveal only in v1. The user's own lists (names to mask, names never to mask) in the app's
  settings come later; `Var::sensitive` stays a field so they fit.
- Do not write snapshots to disk in v1. If caching is added later: owner-only permissions (0600) and masked by default.
- **What was read with elevation stays inside it**: held only while the elevated mode lasts, and dropped at the
  revert with everything that could carry it (§9). Never cached, elevated mode or not.
- Show only what the authenticated account could already read; state this in the docs.
- Treat every collected string as untrusted input: no `eval`, no shell interpolation, pass arguments as argv arrays, never build commands by concatenating collected text.
- Spawn subprocesses with explicit argv and a minimal, explicit environment where appropriate.

## 12. Platform assumptions and **things to verify** (do not assume)

- `systemd` user manager present for `$XDG_CONFIG_HOME/environment.d` (§7.1). Behaviour and expansion checked 2026-12-11 (§7.2): `$HOME` and others expand from the user manager's own environment, which is only known by asking it (`systemctl --user show-environment`); don't hardcode it.
- Whether `~/.profile` reaches menu-launched apps depends on display manager and session type — **detect and test**, don't assume.
  Checked 2026-12-14 on Mint 22.3 (LightDM 1.30.0, X session), by reading its scripts: Mint's LightDM config
  keeps the default session wrapper, `/usr/sbin/lightdm-session`, which reads `/etc/profile`, `~/.profile`
  (always that one, whatever bash would read: never `~/.bash_profile`), `/etc/xprofile` and `~/.xprofile`, with
  `BASH_VERSION` emptied, so the stock `~/.profile` doesn't read `~/.bashrc` there; then
  `/etc/X11/Xsession.d/*`, among them `~/.xsessionrc`; and last `95dbus_update-activation-env` hands the whole
  session environment to D-Bus and the systemd user manager, so the apps they start get it too. Wayland
  sessions not checked. `how-to` relies on this (§10); M6 reads these files as the desktop's order.
  Added 2026-12-26, from the same scripts: `95dbus_update-activation-env` only adds and changes the user manager's settings, never removes one. And `90x11-common_ssh-agent`, which would start the desktop through `ssh-agent` (a setgid program, so the system would drop `LD_LIBRARY_PATH` on the way), does nothing on Mint: it asks `has_option`, which only `/etc/X11/Xsession` defines, and `lightdm-session` doesn't read that file (tried with the real script; no `ssh-agent` runs on the desktop). A login that goes through `/etc/X11/Xsession` would drop it: to check with the first distro that does.
- `/etc/environment` is `KEY=VALUE` (PAM), with an optional `export ` prefix and whole-value quotes, no expansion; presence varies by distro. (Was "no `export`": corrected 2026-12-11 from `pam_env`'s own messages. Through `environment.d` the same file is read with that format's rules instead, where `export` is refused.)
- Which PAM modules and files apply at login is per service in `/etc/pam.d` (`login`, the display manager's): read it rather than assume.
- Terminals usually start **non-login** shells; detect rather than assume. Checked 2026-12-25 on Mint 22.3: gnome-terminal 3.52.0's packaged default is `login-shell` = false (its settings schema; what this account's profile has set wasn't read). So a new terminal window there reads `~/.bashrc` only, on top of what the desktop login read from `/etc/profile` and `~/.profile` (above). The flat view reads the files as a login shell does, which differs in two ways: a change to `~/.profile` needs a new login, not a new window; and when `~/.profile` sets a name after its line that reads `~/.bashrc`, and `~/.bashrc` sets it too, the login shell ends with `~/.profile`'s value and the window with `~/.bashrc`'s. §10's heading and its line say this until M6 shows each order as its own.
- `sudo`: `env_reset` and `secure_path` are policy in `/etc/sudoers` (not world-readable). Without elevation the sudo view is **not verified**, and its heading says so.
- **Checked in v1** (decided 2026-12-12, was "systemd + bash on the Debian/Ubuntu/Fedora/Arch families"):
  **Linux Mint** as the desktop (checked on Mint 22.3, built on Ubuntu 24.04, with systemd 255 and bash 5.2)
  and **Ubuntu** as a server over SSH (Ubuntu 24.04.5, recorded 2026-12-13). These are the machines the app is
  built for, and the only manifests v1 ships (§3). Others aren't refused by design, only not written yet: anyone
  can add one, in the codebase or for themselves. Until then a distro without a manifest, other Ubuntu-based
  ones included, gets "not supported here", with what was found (distro, init, shell) and where the
  procedure for adding one is (§3).
- **Detection** is each manifest's own rule: v1's read `/etc/os-release` (`ID` is `linuxmint` or `ubuntu`) and
  check for systemd as the init system and bash as the login shell; not the release (§3: one not checked
  is labelled, not refused). Strict on purpose: a distro built on Ubuntu
  probably works, but "probably" is a guess (§2.3); its own manifest, checked against its own files, makes it
  real. Detection is the one part of the app that must be right on every setup, since it is what turns the
  others away; tested with fixtures that pretend to be other distros (§13).
  How it works (decided 2026-12-13):
  - **Three facts, read as the status line reads them** (§10): `ID` and `VERSION_ID` in `/etc/os-release`, the
    name of process 1, and the account's login shell in `/etc/passwd` (found by its home folder). Compared
    exactly: no `ID_LIKE`, no `/usr/bin/bash` for `/bin/bash`. A fact not found matches nothing, so an
    account kept outside `/etc/passwd` (LDAP, sssd) is not supported in v1: accepted, revisit if one turns up.
  - **Once, when the places to read are set up**, for this machine and for a `--root` tree alike, so the
    fixtures go through the same detection as a real machine. Unit tests on made-up trees name their manifest
    instead. No two built-in manifests may detect the same `ID` (a test checks).
  - **Matched**: the manifest's rules are read, and the status carries which rules and how they were checked
    (§3): "Linux Mint's rules, checked on a real machine", or "Linux Mint's rules, not checked for 27" when
    `VERSION_ID` isn't in its `<checked>` list (or is missing). The status line shows the words only when not
    checked; the JSON always has them.
  - **Not matched**: no view is built. In its place, "not supported here" with the three facts as found
    ("not found" for a missing one), the manifest whose `ID` matched if one did, with what differed ("Ubuntu,
    but the login shell is /bin/zsh"), and where the procedure is: the address of `docs/adding-a-distro.md` on GitHub, which the window also opens in the browser with a button (2026-12-27). The CLI
    prints it and exits with its own code (3), `--json` gives it as a view of its own (`"view":
    "not-supported"`); the GUI shows it in place of the table.

## 13. Testing

- `core` is pure: unit-test parsers, layer resolution, shadowing, diff, masking, list splitting.
- **Fixture snapshots** and fixture startup files in `fixtures/` drive tests; no test may depend on the real machine's `/proc` or home directory.
- Property-style tests where cheap (e.g. a view's JSON read back with awkward values: newlines, `=`, empty values, non-UTF-8 bytes).
- A server without a server: tests put a stand-in for `ssh` in place that runs the CLI on a fixture tree, or fails in each of the ways §7.4 lists.
- Collector tests use temp directories and fake `/proc` trees.
- The GUI is thin; keep logic in `core` so it's covered by tests.
- **The test bed** (decided 2026-12-12): one real desktop can't show the setups the app looks for, nor another
  distro's stock files. So:
  - **Ubuntu's stock startup files** (`/etc/profile`, `profile.d`, `/etc/environment`, `environment.d`,
    `/etc/pam.d`), copied into `fixtures/ubuntu/` from the Ubuntu packages that hold them on the server
    (`apt download` from Ubuntu's archive, whose signatures apt checks, unpacked with `dpkg-deb -x`; never
    installed or run), never from a real server, so nothing private comes with them. Mint's files, where they
    differ, come from Mint's own packages the same way, not from this machine's `/etc`, which may have been
    changed. Each file comes with its package's copyright file, and the licences are checked before they're
    committed, since the repo is public. (Decided 2026-12-13, was "an Ubuntu container image": Docker's
    `ubuntu` image leaves out systemd and snapd, whose files are much of the stack. A server cloud image was
    weighed the same day and not needed once the server check below gave the packages.)
  - **The real server says which packages**, first (decided 2026-12-13): a read-only script its owner runs
    over SSH lists which startup files exist, which package owns each and which differ from their package's
    copy (`dpkg -V`), printing names, never contents. A change made on the server is modelled, if it matters,
    in a broken-setup fixture with made-up values. Files no package holds are made the way their maker makes
    them, and checked against the server by checksum (`sha256sum`: same or not, nothing more): `/etc/profile`
    is base-files' `/usr/share/base-files/profile`, `/etc/environment` the `PATH` line libpam-modules'
    install script writes. `/etc/locale.conf` (`/etc/default/locale` links to it), set by the installer,
    gets a made-up locale. Left out: pam.d's `common-*` (`pam-auth-update` writes them, and none uses
    `pam_env`) and the pam.d files of services the app doesn't model. The full run on the server stays M9's (below).
  - **Broken setups made on purpose**, one fixture tree per problem (§10) and per doubt (§5): the real
    machines have few of them, and they are what the app is for.
  - **Detection fixtures** pretending to be other distros, no systemd, another login shell: each must give
    "not supported here". Made-up trees of three files (`etc/os-release`, `proc/1/comm`, `etc/passwd`), written
    by the tests; Mint's and Ubuntu's fixture trees must each be detected as their own, with their release
    checked.
  - **The real machines last**: their owner runs the app on them and shares only what's needed (it can show
    secrets the masking misses). The Ubuntu server is M9's test host.
  - Not used: virtual machines for other desktops, reports from other people's machines. Not needed for two
    targets; a fork that adds a distro brings its own.
- Run in CI-equivalent locally, all passing before every commit: `cargo build --workspace`,
  `cargo test --workspace`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`
  (`--all-targets` so tests are linted too).

## 14. Milestones (build in this order, reordered 2026-12-27, the numbers kept; each should leave `main` working)

1. **M0 — Workspace + core model.** Types from §5, masking, diff, tests.
2. **M1 — Local collector.** Own env + `/proc/<pid>/environ` for own processes (handles unreadable/non-UTF-8).
3. **M2 — CLI dump.** `cli` prints a snapshot (text + JSON). First real proof the data is right.
4. **M3 — Static layers.** Parse the readable system/user files (§7.1) into layers with provenance labels, one parser per format (§7.2); skipped layers with their reason; the login-shell (terminal) order, since bash defines it exactly. CLI `files` lists each file found and what it sets.
5. **M4 — GUI: flat view**, search, masking, refresh, status line; problems with names (§10: count, pane, row markers).
   First the boundary (§4): the `view` crate with the flat and startup-files views, and the CLI's `files`
   (text and `--json`) made from the latter; then the front end, in Tauri (§4, chosen 2026-12-12).
   The view shows what new terminals get from the startup files (M3's login-shell layers, each name's last read
   layer), saying plainly that what they inherit from the desktop and login is not shown until M6 (decided
   2026-12-12). Not the window's own environment: a process's settings never change, so Refresh would have
   nothing to do there; it stays in the CLI's `show` until M6's source selector. Only controls that work are
   shown: no Run as, source, host, Stack or Compare until their milestones.
   Done before the toolkit choice (2026-12-12): the views, name problems, the status line's facts, search and
   refresh as requests, all with their CLI presentation (`show --terminal`). What remains is the front end.
6. **M5 — GUI: stack view + list-valued tree**; first, following sourced files (§7.2, decided 2026-12-12) in core and the CLI's `files`, since it changes what the stacks hold; the problems that need them (`OrderByLanguage`, `StartupFileNotRead`, `DuplicateListEntry`). The first layer (§10, 2026-12-25: heading, By place, values in words, the login's rows, the ⓘ) comes before `how-to`. `how-to` for the account (§10, one answer for terminals and desktop apps, 2026-12-14), in the CLI: it needs the stack to say whether a line will win. Compare moved to M6 (2026-12-13): it needs two contexts.
   **M5b — Your `PATH` folders** (§10, 2026-12-27; lettered, so later milestones keep their numbers): after the `how-to` command. First the `path-folders` crate, tested on made-up home folders only: each reason not to write, a write that fails halfway, a file changed in between, and the result run in `sh` and `bash` with an empty environment. Then the screen.
   **M5c — The whole of `PATH`** (§10, 2026-12-27).
7. **M9 — A server in the window** (§7.4, §10): `--reveal-name`, the CLI under its final name (`enviromentat`), then `collect-remote` (the checks, the copy, the views), then the list of computers.
8. **M11 — Packaging:** one `.deb`, `enviromentat`, with the CLI and the window (§4). The server needs neither (§7.4). No helper or polkit policy: they come with M7.
9. **In use**: on a real desktop and server for a while, fixing what turns up.
10. **Version 1**: the release.

After version 1, if use shows a need (§3), in no fixed order:

- **M6 — Contexts:** terminal vs desktop vs process; compare (side by side, §10) with its own-context problems; `how-to`'s checks of the desktop's own files (`~/.xprofile`, `~/.xsessionrc`), and with the project folder context, `how-to --project` and `TerminalOverridesDotenv` (§3, Related apps). The desktop order (PAM, `environment.d`, the display manager's own scripts) is worked out here, since it depends on the display manager (§12).
- **M7 — Helper + administrator mode** (via `sudo` in dev), mode indicator, auto-revert, not verified→verified flow; the "Viewing as" chip becomes the context selector (§10).
- **M8 — Another user** (read-only), `nologin` handling.
- **M10 — Dynamic trace** (current user only, sandboxed with timeout).

## 15. Conventions for Claude Code

- Stable Rust, edition per `cargo new` default; `rustfmt` and `clippy` clean. **No `unsafe`** without asking.
- Errors: `thiserror` in library crates, `anyhow` in binaries. No `unwrap()`/`expect()` outside tests except for provable invariants (comment why).
- Allowed dependencies to start: `serde`/`serde_json`, `thiserror`, `anyhow`, `clap`, `dirs`. **Ask before adding any other crate.** (`eframe`/`egui` were on this list until the toolkit was chosen, 2026-12-12.)
  Added since, each after asking:
  - `tauri` 2 and `tauri-build` (2026-12-12), in `gui` only, pinned to the exact version (2.13.0 and 2.8.0) and
    upgraded by the upgrade rule. Checked: the tauri-apps organisation, actively maintained (commits daily;
    78 issues opened and 80 closed in November 2026), about 53 million downloads, MIT or Apache-2.0, needs
    Rust 1.92. Nine security advisories since 2022, all fixed. About 250 crates in the Linux build, all in the
    GUI package (§4), none in the CLI's. Needs WebKitGTK 4.1 (`libwebkit2gtk-4.1-dev` to build).
  - `jiff` (2026-12-11), in the CLI only (the Tauri page formats times itself, with the browser's `Intl`), for times in local time ("captured at"). Chosen
    over `time`, which won't give the local time zone in a program with more than one thread on Linux, and over
    `chrono`, still pre-1.0; jiff 1.x promises a stable API and brings only `jiff-core` on Linux.
  - `fluent` 0.17 (2026-12-12), in `words`, for the words in Fluent files (§5). Checked: Project Fluent's
    (Mozilla's GitHub organisation), about 21 million downloads, MIT or Apache-2.0, about 19 small crates. In
    maintenance (last release May 2025, commits into 2026); pre-1.0, so pin the minor version. Chosen over
    `fluent-templates` and `i18n-embed` (one maintainer each, more machinery than one built-in language needs).
    Isolation marks off (they'd put invisible bytes in the CLI's output); revisit with a right-to-left
    translation.
  - `quick-xml` with its `serialize` feature (2026-12-12), in `collect-local`, for the platform manifests (§3).
    Checked: in steady development since 2016, three maintainers, about 629 million downloads, MIT. Still
    pre-1.0, so minor releases may break things: pin the minor version. XML was chosen over TOML, JSON and YAML
    (§3); the pure-Rust XSD validators weren't (all under a year old, one maintainer each).
- **npm packages** (the page's development tools, §4) follow the same rule: ask first, after the same check;
  pinned to the exact version. Added, each after asking:
  - `typescript` 7.1.2 (2026-12-26, was 7.0.2) and `vitest` 5.1.2 (2026-12-12), development tools in `gui` only. Together 37 packages
    from 46 maintainer accounts on Linux, none with install scripts; three carry compiled programs
    (TypeScript's compiler, and Vite's `rolldown` and `lightningcss`, which Vitest brings in though the page
    doesn't use Vite). TypeScript 7 is Microsoft's compiler ported to Go (July 2026; 6.0 was the last in
    JavaScript), about 480 million downloads a week, Apache-2.0, no security advisories; strict by default.
    Vitest (about 200 million a week, MIT) needs Node 22 or newer; none of its advisories, nor Vite's, affect
    the versions resolved, and the worst were in Browser Mode and the UI server, neither used here. Not
    confirmed: how well JetBrains' IDEs support TypeScript 7 (the build's `tsc` is the check either way).
- Prefer `std` for `/proc` reading (this is also a learning goal). Reach for `procfs` only if asked.
- The project is also a way to **learn Rust**: favour clear, idiomatic code over clever code; short comments explaining non-obvious ownership/lifetime choices; explain new concepts briefly in the PR/commit message.
- Small, reviewable commits; one milestone step at a time; tests alongside code.
- **Never run privileged commands (`sudo`, `pkexec`) or modify files outside the workspace without asking first.**
- Never read, print, or commit real secrets from the environment of the machine you work on. Use fixtures.
- When this spec and reality disagree (e.g. a §12 item turns out different), **stop and flag it** rather than silently working around it, and propose a spec update.

## 16. Open questions

- ~~The GUI toolkit (§4)~~: Tauri 2, decided 2026-12-12 after the prototype.
- Default inactivity timeout for elevated modes.
- ~~Snapshot file format for later offline/WASM use (JSON schema versioning)~~: answered by the views' JSON and
  its `"format"` number (§4, 2026-12-12). A saved snapshot for offline use, if it comes, is a view saved as
  is, masked (§11).
- ~~Whether project-folder context belongs in v1~~: after version 1, with M6 (2026-12-27). (Since 2026-12-12 it
  carries `how-to --project` and the Compose crossover, §3: a reason to keep it.)
- ~~`how-to` for a system file (`/etc/environment` for every account)~~: left out of v1 (2026-12-14); the
  answer only says which system file sets the name (§10).
