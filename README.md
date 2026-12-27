# EnviroMentat

See what your environment variables are on Linux, on this computer or on a server, and **why** they have those values: which file and which line set each one. It can also add folders to your `PATH`.

![The window: each setting with its value and the line that set it. JAVA_HOME is open, showing that line 33 of ~/.profile replaced what line 30 set.](docs/images/window.png)

It is for the moment when a program can't find Java, or an install guide says "add this to your `PATH`", and you'd rather not search a dozen startup files to work out what is going on.

## What it does

- **Lists your settings**, each with its value and the line that set it. Open one to see every line that had a say, in order, and which one decided.
- **Shows the same thing file by file** (By place), and searches names and values.
- **Lays out `PATH` folder by folder**, in the order they're searched, and marks the ones that don't exist.
- **Adds folders to your `PATH`**, and changes or removes the ones it added.
- **Shows a server's settings in the same window**, over SSH.
- **Points out likely mistakes** in how things are set up.
- **Says when it isn't sure.** A line that may not run, or a file it couldn't follow, is marked as that, never guessed.
- **Hides values that look secret**, such as tokens and passwords, until you click Reveal. It goes by the setting's name, by passwords inside web addresses, and by whether a hidden value was used to make it, so it can miss one: look before you share a screenshot.

![PATH open: its folders in the order they're searched. The first was added in the window and has Change and Remove buttons.](docs/images/path.png)

## What it changes

Only the `PATH` folders you add in the window. They go in a file of their own, `~/.config/enviromentat/path.sh`, and one line at the end of your `~/.profile` reads it. The first time, the window shows you that line and asks before writing it, and keeps a copy of your `~/.profile` as it was.

Everything else is view-only. Startup files are small programs, and a mistake in one can stop you logging in, so EnviroMentat never edits lines it didn't write.

## Install

For **Linux Mint 22** and **Ubuntu 24.04**, on 64-bit Intel or AMD computers. Take the `.deb` from the [releases page](https://github.com/TobekSoft/EnviroMentat/releases), then, in the folder it was saved in:

```sh
sudo apt install ./enviromentat_<version>_amd64.deb
```

EnviroMentat is then in the menu, and there is an `enviromentat` command for the terminal. `sudo apt remove enviromentat` removes both. The `PATH` folders you added keep working.

It needs systemd, and bash as your login shell, which both systems have as standard. On other distributions it says that it isn't supported rather than guess. [Adding a distro](docs/adding-a-distro.md) takes two things, a description of its startup files and samples of them, and no code.

## A server

Choose **Add a server…** in the list at the top left, and type your user name and the server, such as `sam@server`. A password is enough; if you use SSH keys, they work too.

![A server's settings in the same window, with a note saying they are the server's and view-only.](docs/images/server.png)

- Nothing needs installing on the server. EnviroMentat copies one small program to `~/.cache/enviromentat` there, which reads the settings and changes nothing.
- The server has to run Ubuntu or Linux Mint too, on the same kind of processor.
- Your password goes to `ssh`, the system's own program. EnviroMentat never sees or keeps it.

## In the terminal

`enviromentat how-to` is for when you're told to set a variable. It says which file to edit, what to write, and when it takes effect, and changes nothing itself:

```console
$ enviromentat how-to set MAVEN_OPTS=-Xmx2g
To set `MAVEN_OPTS` each time you log in:

  1. Open this file in a text editor: `/home/sam/.profile`
     Its name starts with a dot, so the file manager hides it: press Ctrl+H there to show it.
  2. Add this line at the very end, change nothing else, and save:

         export MAVEN_OPTS=-Xmx2g

  3. Log out and back in. Opening a new terminal isn't enough.
  ...
```

`enviromentat show --terminal` prints the settings the window shows, and `enviromentat files` the startup files and what each one sets. Both take `--json` for scripts.

## What it can't tell you yet

It works out what your startup files give you when you log in. It doesn't look inside programs that are already running, so one started before a change, or one with settings of its own, may have something different. What the desktop itself adds isn't shown either.

## Privacy

EnviroMentat sends nothing anywhere. The only connections it makes are to the servers you add.

The **Report a problem** and **Suggest a feature** buttons in About open a GitHub page in your browser, with the app's version and your system's name filled in. The rest is what you write, and nothing is posted until you do it.

## Build it yourself

You need [Rust](https://rustup.rs), Node (the version in `crates/gui/.nvmrc`) and three packages:

```sh
sudo apt install build-essential libwebkit2gtk-4.1-dev dpkg-dev
(cd crates/gui && npm ci)
./package-deb.sh
```

The package is then in `artifacts/`. [The spec](docs/SPEC.md) says how it works and why.

## Licence

[MIT](LICENSE). One exception: the sample startup files in `fixtures/` come from Ubuntu's and Linux Mint's own packages and keep those packages' licences, which are in `licenses/`. They are used by the tests only and aren't in the installed app.

Design by Tobeksoft. Code by Claude (Anthropic).
