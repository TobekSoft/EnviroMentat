# The words for the facts core and the collectors return (spec §5), in English.
# Keyed by the facts' kinds; `words/src/lib.rs` picks the message and fills in its
# variables. Fluent's syntax: https://projectfluent.org/fluent/guide/
# Text in `{ "..." }` is a literal: used for braces, and for spaces Fluent would trim.

## Lists: "a", "a and b", "a, b and c"

list-separator = {", "}
list-last = { $rest } and { $last }

## Which program reads a group of startup files

reader-login-shell = Login shell (bash -l), in the order it reads them
reader-pam = Login (PAM), every file it may read; which ones it does depends on the login
reader-environment-d = systemd user session (environment.d), in the order it reads them

## Whose a startup file is, by where it is (spec §10, By place)

owner-yours = Yours
owner-system = System
owner-app = App

## Which context a view shows (spec §3: host, account, source)

context-terminal = Your settings, and where each comes from
context-terminal-ssh = Settings on { $host }
context-desktop = What desktop apps get
context-process = What process { $pid } started with
context-project = What the project folder { $folder } sets
host-local = this computer
host-ssh = { $host } (over SSH)
user-current = you
user-administrator = Administrator
user-other = { $name }

## The status line (spec §10)

problems-none = No problems found
problems-likely =
    { $count ->
        [one] { $count } likely mistake
       *[other] { $count } likely mistakes
    }
problems-worth = { $count } worth a look
files-not-checked =
    { $count ->
        [one] { $count } file not checked
       *[other] { $count } files not checked
    }
not-detected = not detected

## Whose rules the startup files are read with (spec §3, §12)

rules-real-machine = { $platform }'s rules, checked on a real machine
rules-fixtures = { $platform }'s rules, checked against fixtures only
rules-not-checked = { $platform }'s rules, { $not-checked }
not-checked-release = not checked for { $release }
not-checked-no-release = not checked for this release, which wasn't found

## When no description of the distro matches (spec §12)

not-supported = Not supported here: EnviroMentat reads the startup files by a description of how each distro sets the environment, and has none that fits this system. It doesn't guess.
not-supported-found = Found: { $distro } (ID { $id }), init system { $init }, login shell { $shell }.
not-supported-found-unnamed = Found: ID { $id }, init system { $init }, login shell { $shell }.
not-supported-near = There is one for { $platform }, but { $differs }.
differs-init = the init system is { $found }, not { $expected }
differs-shell = the login shell is { $found }, not { $expected }
differs-init-missing = the init system wasn't found ({ $expected } is needed)
differs-shell-missing = this account's login shell isn't in /etc/passwd ({ $expected } is needed)
not-found = not found
not-supported-how = How to add one: https://github.com/TobekSoft/EnviroMentat/blob/main/docs/adding-a-distro.md

## Refresh: what changed since the last capture (spec §10)

change-new = new since the last capture
change-changed = changed since the last capture
change-same = the same as at the last capture
change-not-compared = not compared: the value is hidden, so a change to it can't be seen
change-gone = gone since the last capture
problem-new = new since the last capture
problem-still = still there
problem-fixed = fixed since the last capture
who-sees-changes = Changes to ~/.bashrc reach terminals you open from now on. Changes to the other files reach your terminals and apps after you log out and back in. What is already open keeps what it had.

## What a view leaves out

not-shown-inherited = Read as a login shell reads the files. A terminal window gets most of this from your desktop login, then reads ~/.bashrc again, so a name set in both places can end differently there. What the desktop adds isn't shown yet.
not-shown-ssh = What you get when you log in there over SSH, read from the server's startup files.

## Why a context passes over a file it could read

skip-not-first-existing = not read here: { $read-instead } exists, and bash reads only the first of { $among }
skip-replaced-by = not read: replaced by { $winner }
skip-turned-off = turned off (links to /dev/null)
# $at is a place, "~/.bashrc:8": the check that stops the file.
skip-not-interactive = not read: the check at { $at } stops here when the shell isn't interactive
# $at is the `if` line, "~/.profile:20"; $path the folder it checks for.
skip-no-folder = not run: the `if` at { $at } checks for the folder { $path }, and there isn't one
skip-folder-there = not run: the `if` at { $at } found the folder { $path }, so its `else` doesn't run
# $at is the `if` line; $entry the folder it looks for; $name the list, "PATH".
skip-in-list-already = not run: { $entry } is in { $name } already, which the `if` at { $at } checks

## Where a row's value was set, and how many more lines set it (spec §10)

more-lines =
    { $count ->
        [one] and { $count } more line
       *[other] and { $count } more lines
    }

## A run of files that set nothing, folded into one line (spec §10, By place)

files-that-set-nothing =
    { $count ->
        [one] { $count } file that sets nothing
       *[other] { $count } files that set nothing
    }

## Beside a value that may not be set at all (spec §10, Values in words)

only-if-line-runs = only if line { $line } runs
only-if-it-runs = only if its line runs
only-if-exported = only if it was already exported

## A part of a value that isn't known, in its place in the value (spec §10)

part-from-login = from the login
part-unseen = { $name }, not set in these files
part-unseen-default = { $name }, or { $default } if it isn't set
part-unseen-other = { $name }, or something else if it isn't set
part-if-set = more, if { $name } is set
part-runtime = worked out when it runs

## Why a layer may be wrong: the reasons, joined by the separator

doubt-separator = {"; "}
doubt-may-not-run = may not run: { $condition }
doubt-partly-known = partly known: { $parts }
doubt-from-other-lines = worked out from { $lines }
# $at is the place of the line that read this file, "~/.profile:15".
doubt-read-conditionally = may not run: read by { $at }, { $condition }
# $at is the place of the `return`, "im-config_wayland.sh:11".
doubt-after-return = may not run: after a `return` at { $at }, { $condition }
# $places: where other sources set the name in the environment, as a list.
doubt-may-not-reach = may not reach the environment: only if already exported, as { $places } { $count ->
        [one] does
       *[other] do
    }
doubt-after-unfollowed = may be changed by { $path } (not read)
doubt-order-by-language = which value wins depends on the language setting: { $files } may be read in either order
# More than one: each is listed, with what became of it, under the line that reads it.
doubt-after-unfollowed-many = may be changed by { $count } files not read

condition-if = inside an `if`
condition-case = inside a `case`
condition-loop = inside a loop
condition-braces = inside `{"{ }"}`, usually a function
condition-and-or = after `&&` or `||`

# $name is a variable's name, shown as `$NAME`.
unknown-from-login = `${ $name }` comes from the login
unknown-unseen = `${ $name }` isn't set by any file read here
unknown-runtime = `{ $source }` is known only when it runs

location-line = line { $line }
location-some-line = a line
# $line is location-line's text: "/etc/profile line 3".
location-in-file = { $file } { $line }

## Problems with the setup (spec §10): what it means for the user, in plain words

grade-likely-mistake = Likely a mistake
grade-worth-a-look = Worth a look

setup-problem-twin-case = `{ $name }` differs from `{ $meant }` only in upper and lower case, so it's a different setting: programs that read `{ $meant }` don't see it.
setup-problem-twin-lookalike = `{ $name }` looks like `{ $meant }`, but a letter in it is from another alphabet, so it's a different setting: programs that read `{ $meant }` don't see it.
setup-problem-proxy-pair = `{ $lower }` and `{ $upper }` are set to different values. Programs differ in which one they read, so they go through different proxies.
setup-problem-not-portable = `{ $name }` isn't a name bash can set or use, and systemd's environment.d refuses it.
setup-problem-order-by-language = { $files } set `{ $name }` to different values, and which is read last depends on the language setting (bash sorts these files by it), so people with different languages get different values. Renaming one so they sort the same way in every language (lower-case letters and digits) fixes it.
setup-problem-differs-only-in-case = { $names } differ only in upper and lower case: they are separate settings, though they look like one.
setup-problem-empty-entry-programs = `{ $name }` has an empty entry (a `:` at either end, or `::`), which means the folder you're in: a program in whatever folder you're in runs, even one someone else put there.
setup-problem-empty-entry-libraries = `{ $name }` has an empty entry (a `:` or `;` at either end, or two together), which means the folder you're in: programs load libraries from whatever folder you're in, even ones someone else put there.
setup-problem-empty-entry = `{ $name }` has an empty entry (a `:` at either end, or `::`), which does nothing there: often a variable that was empty when it was added.
setup-problem-relative-entry = `{ $name }` has `{ $entry }`, which doesn't start with `/`, so it depends on the folder you're in: it finds different things in different folders.
setup-problem-spaces-in-entry = `{ $name }` has `{ $entry }`, with a space or tab at one end (shown as ␣ or ⇥): that's a different folder from the one without it.
setup-problem-startup-file-not-read = `{ $file }` sets { $names }, but bash doesn't read it here: it reads only the first of its startup files that exists, and that's `{ $read-instead }`. A line `. { $file }` in `{ $read-instead }` reads it too.
setup-problem-duplicate-entry = `{ $entry }` is in `{ $name }` twice. The second copy changes nothing, since the first match wins, so one of the lines that add it can go.

## A layer in a variable's stack (spec §10): what it does, its part in the result, and how sure it is

# $value is the value as the table shows it, a part that isn't known as ‹…›.
does-sets = sets it to `{ $value }`
does-sets-empty = sets it to nothing (empty)
does-sets-hidden = sets it to a hidden value
does-login-unknown = sets it first; its value isn't worked out here yet
does-unsets = unsets it
# $front and $end are each a list of what is added: "`~/bin` and `/opt/bin`".
does-adds-in-front = adds { $front } in front
does-adds-at-the-end = adds { $end } at the end
does-adds-both = adds { $front } in front and { $end } at the end
does-adds-hidden = adds a hidden part
does-nothing = leaves it as it was
does-added = `{ $text }`
does-added-empty = an empty entry

role-decides = decides the value
# $place is place's text: "~/.profile:26".
role-overridden = replaced by { $place }
role-overridden-no-place = replaced later
# The same line, in a file read more than once.
role-overridden-same-line = replaced when the same line runs again
role-added-to = kept
provenance-observed = seen in a running program
provenance-traced = seen while the files ran
provenance-parsed = read from the file, without running it
provenance-unknown = source unknown

## A list's entries in the tree (spec §10): what is at each one's path, and a second copy

on-disk-folder = a folder
on-disk-not-a-folder = not a folder
on-disk-missing = no such folder
on-disk-not-looked-permission = couldn't look: a folder on the way isn't readable as this user
# $message is the system's own error text, kept as is.
on-disk-not-looked-other = couldn't look: { $message }
duplicate-counted = twice
# $at is location-in-file's text: "~/.profile line 27".
duplicate-if-runs = twice if { $at } runs
duplicate-from-the-system = twice, from the system's own files: harmless

# Where a problem is: a file and line.
place = { $file }:{ $line }
place-no-line = { $file }
# Where a value comes from when no line sets it: the login, before any startup file.
place-login = the login

## Notes about a snapshot or a group of files

note-started-with = Shows the settings this program started with; changes it made to itself later don't show.
note-no-settings = This process has no settings at all. Kernel threads and processes that are exiting have none.
note-malformed =
    { $count ->
        [one] { $count } entry was not in NAME=value form and is left out.
       *[other] { $count } entries were not in NAME=value form and are left out.
    }
note-set-more-than-once = { $name } is set more than once; showing the first, which is what most programs see.
note-masked =
    { $count ->
        [one] The values of { $count } setting that may be secret are masked ({ $mask }).
       *[other] The values of { $count } settings that may be secret are masked ({ $mask }).
    }
note-runs-programs = { $program } adds settings by running a program; anything it adds shows as source unknown.
# $message is the error as found, kept as is.
note-config-home-assumed = Couldn't ask systemd's user manager where your settings folder is ({ $message }), so { $assumed } is assumed for environment.d.
# A note about one file or folder: its path, then the note.
note-about = { $path }: { $text }

## Notes about one file, and one line of it

file-note-line = Line { $line }: { $text }
file-note-pam-env-conf = sets settings in a format this app can't read yet (pam_env.conf).

line-ignored = { $problem }, so { $consequence }.
line-reads-followed = reads { $path }; what it sets is shown with it.
line-reads-not-there = reads { $path }, which doesn't exist, so it sets nothing.
line-reads-path-not-known = reads another file ({ $path }); which one is known only when it runs, so what it sets isn't shown.
line-reads-sets-nothing = reads { $path }, which sets no variables, so it isn't followed.
line-reads-too-deep = reads { $path }, which isn't followed: it is more than three files deep. What it sets isn't shown.
line-reads-loop = reads { $path }, which is already being read: following it would go round in a loop.

problem-no-equals = no `=`
problem-export-not-allowed = `export` isn't allowed here
problem-invalid-name = not a valid name
problem-unclosed-quote = a quote is never closed
problem-quotes-not-around-whole-value = quotes must go around the whole value
problem-unclosed-quote-or-bracket = a quote or bracket is never closed
problem-unclosed-here-document = the text started by `<<` never ends
problem-export-not-read = it exports settings in a way this app can't read

consequence-ignored-by-systemd = systemd ignores this line
consequence-ignored-by-pam = PAM ignores this line
consequence-left-out = this line is left out
consequence-rest-of-file-left-out = the rest of the file is left out
consequence-may-be-missing = what it sets isn't shown

# "Not readable as this user" names the account from M7 (spec §5).
not-readable-permission = not readable as this user.
# $message is the system's own error text, kept as is: it's what a user searches for.
not-readable-other = couldn't be read: { $message }.

## A file the shell reads that the app didn't (spec §10, What wasn't checked)

not-checked-path-not-known = { $path }: its path is known only when bash runs
not-checked-too-deep = { $path }: more than three files deep, so not followed
not-checked-loop = { $path }: already being read further up, so not followed again
not-checked-permission = { $path }: not readable as this user
not-checked-other = { $path }: couldn't be read: { $message }

## Where settings come from: the short text behind the ⓘ, purpose first (spec §10)

about-purpose = Settings like these (environment variables) tell programs things they'd otherwise have to ask: which editor you use, where to look for commands, which language you read.
about-files = They're lines in text files. The files are read in order when you log in, and a later line can replace an earlier one or add to it. Each program gets a copy when it starts, so a change reaches only what is started after it.
about-windows = If you know Windows: these are its user and system variables, but kept in several files instead of one window.
about-code = If you write code: the scope is a program and everything it starts; the lifetime is until that program ends. Each one has its own copy, so nothing set in one reaches the one that started it.
about-owners = In By place, the box after each file says whose it is. Yours: yours to change. System: part of the system, for every account. App: put there by an installed program, or by the system.

## How to change a setting (spec §10): what to do, and where

# $line-of is a place as "`~/.profile` line 31".
how-line = `{ $file }` line { $line }
how-line-via = { $line-of } (read by { $via })

# The steps, under a title. The file to open is given whole, since `~` means nothing in a file manager.
how-title-set = To set `{ $name }` each time you log in:
how-title-bash = To set `{ $name }` in every terminal you open:
how-title-unset = To remove `{ $name }`:
how-title-add = To add `{ $folder }` to `{ $name }` each time you log in:
how-step-open = Open this file in a text editor: `{ $file }`
how-step-open-hidden = Its name starts with a dot, so the file manager hides it: press Ctrl+H there to show it.
how-step-create = Create this file in a text editor: `{ $file }`
how-step-add-line = Add this line at the very end, change nothing else, and save:
how-step-add-line-above = Add this line just above { $line-of }, change nothing else, and save. The file can end there, so a line below it may never be read:
how-step-only-line = Put this line in it, and save:
how-step-change-line = Change { $line-of } to this, and save:
how-step-delete-line = Delete { $line-of }, which sets `{ $name }`, and save.
how-step-create-folder = Create the folder `{ $folder }`. No new line is needed: { $line-of } adds it to `{ $name }` once the folder is there.
how-step-log-in = Log out and back in.
how-step-log-in-desktop = Log out and back in. Opening a new terminal isn't enough.
how-step-new-terminal = Open a new terminal. The ones already open keep what they had.
how-step-check = To check that it worked, run this in a terminal:

# No steps: there is nothing the user can change.
how-environment-d-system = { $line-of } sets `{ $name }`, for every account on this computer. Only the administrator can change that file, so there is no line to give you.
how-not-set = No file this app reads sets `{ $name }`, so there is nothing to remove.

## Why there is no line for what was asked

how-refused-not-a-name = `{ $name }` can't be the name of a setting: a name is letters, digits and `_`, and doesn't start with a digit.
how-refused-read-only = `{ $name }` can't be changed: bash sets it itself and keeps it read-only.
how-refused-control-character = What you gave has a line break in it, or another character that doesn't show, so there is no line that is safe to copy.
how-refused-not-a-list = `{ $name }` isn't a list of folders this app knows how to add to (`PATH` is one). You can give it a whole value with `set`.
how-refused-not-a-full-path = Give the folder's full path, starting with `/`. Your home folder is `{ $home }`.
how-refused-holds-separator = The folder's name has a character in it that separates the folders in `{ $name }`, so it would be read as two folders.
how-refused-front-only = A folder can only be added to `{ $name }` at the front: its end is where the default folders go.
how-refused-reads-back = The app couldn't write a line for this that it's sure of, so it gives none.

## Said before the line: a likely mistake in what was asked

how-did-you-mean = Did you mean `{ $meant }`? { $problem }
how-replaces-list = This replaces the whole of `{ $name }`, so most commands will no longer be found. To add a folder and keep the rest, use `add`.
how-kept-as-text = This keeps `{ $written }` as text, not as your home folder. For your home folder, write `{ $instead }`.
how-may-be-secret = This looks like a secret. Every program you run can read the file this goes in.
how-may-be-secret-history = What you type in a terminal is also kept in its history, the secret included.
how-system-relies =
    { $name ->
        [PATH] Without `PATH`, commands will no longer be found.
       *[other] Many programs rely on `{ $name }`, and may stop working without it.
    }
how-folder-missing = There is no folder `{ $folder }`. The line does nothing until there is one.
how-folder-not-a-folder = `{ $folder }` is a file, not a folder: give the folder it is in.
how-folder-not-looked = Couldn't check that the folder `{ $folder }` is there.
how-already-in-list = `{ $name }` has this folder already: { $line-of } adds it. A second copy does no harm, but only the first one counts.
how-already-in-list-maybe = `{ $name }` may have this folder already: { $line-of } adds it, if that line runs. A second copy does no harm, but only the first one counts.
how-already-in-terminals = Terminals have this folder in `{ $name }` already: { $line-of } adds it, for terminals only. The new line is for desktop apps too.

## Whether it wins, whom it reaches, and when

how-also-sets = { $lines } also { $count ->
        [one] sets
       *[other] set
    } `{ $name }`. The new line goes after, so it has the last word.
# $where is "both" when it reaches terminals and the desktop alike.
how-scope =
    { $asked ->
        [set] This sets it for all your programs{ how-scope-where }
        [unset] This removes it for all your programs{ how-scope-where }
       *[add] This adds it for all your programs{ how-scope-where }
    }
how-scope-where =
    { $where ->
        [both] , in terminals and on the desktop.
       *[other] .
    }
how-scope-bash = This is a setting of bash itself, so it goes in the file terminals read.
how-wins =
    { $asked ->
        [set] Nothing this app reads after it sets `{ $name }`, so this value wins.
        [unset] Nothing this app reads after it sets `{ $name }`, so it stays unset.
       *[add] Nothing this app reads after it replaces `{ $name }`, so the folder stays in it.
    }
# What a line read later does: $line-of, then one of these. $sure is "yes" or "no".
how-again-sets =
    { $sure ->
        [yes] sets
       *[no] may set
    } `{ $name }`
how-again-unsets =
    { $sure ->
        [yes] unsets
       *[no] may unset
    } `{ $name }`
how-again-through =
    { $sure ->
        [yes] sets
       *[no] may set
    } `{ $name }` (by running `{ $command }`)
how-later = { $line-of } { $does } later, which would undo this. Change that line instead.
how-later-in-terminals = { $line-of } { $does }, for terminals only: terminals will go by that line instead.
how-later-in-shells = { $line-of } { $does }: a shell that reads `{ $file }` later, such as one you start by typing `bash`, will go by that line instead.
how-login-shell = Terminals that start a login shell, SSH ones among them, won't see this: there bash reads `{ $instead }` and not `{ $file }`. A line `. { $file }` in `{ $instead }` makes it read both.
how-desktop-mentions = `{ $file }` mentions `{ $name }` and runs after `{ $profile }`, so desktop apps may get another value.

## Worth knowing: what couldn't be checked

how-good-to-know = Good to know
how-worth-knowing = Worth knowing ({ $count })
how-not-checked = Not checked: { $file }
how-not-checked-completion = Not checked: the files bash loads for completing commands with the Tab key. They are unlikely to change `{ $name }`.
how-not-checked-eval = Not checked: { $line-of } runs what another program prints (`eval`), which could set `{ $name }` too.
how-not-checked-desktop = Not checked: `{ $file }`, which the desktop reads after `{ $profile }`.

## Your `PATH` folders (spec §10): why a change isn't made

path-no-such-folder = There is no folder `{ $folder }`. Check the spelling, or create the folder first.
path-not-a-folder = `{ $folder }` is a file, not a folder: give the folder it is in.
path-could-not-look = Couldn't look at `{ $folder }`, so it isn't added.
path-added-already = `{ $folder }` is one of the folders added here already.
path-in-path-already = `PATH` has `{ $folder }` already: { $line-of } adds it. If its commands aren't found, log out and back in.
path-comes-by-itself = There is no folder `{ $folder }` yet. Create it, then log out and back in: { $line-of } adds it to `PATH` by itself.
path-gone = The list has changed since it was shown. Refresh, then try again.
path-as-root = The window is running as root, so it changes nothing. Start it from your own account.
path-no-profile = You have no `~/.profile`, the file your folders would be read from.
path-is-a-link = `{ $file }` is a link to another file, so the app doesn't write to it.
path-not-writable = `{ $file }` can't be written to from your account.
path-profile-has-mistake = `~/.profile` has a mistake in it already, so nothing is added to it. In a terminal, `sh -n ~/.profile` shows where. Once that is fixed, try again.
path-reads-instead = Terminals that start a login shell read `{ $file }` and not `~/.profile`, so a folder added here wouldn't reach all of them.
path-profile-may-stop = `~/.profile` may stop before its last line, so a line added at the end might never run.
path-edited-by-hand = `~/.config/enviromentat/path.sh`, where your folders are kept, was edited by hand, so the app leaves it alone.
path-changed-meanwhile = A file changed while it was being read, so nothing was written. Try again.
path-failed = Nothing was changed: { $message }

## Your `PATH` folders: asked before the change is made

path-others-can-write = Every account on this computer can write to `{ $folder }`, so any of them could put a command there that you would then run.
path-first = Your login has to be told about the folders you add here. This line goes at the end of `~/.profile`, the file read when you log in, this once:
path-first-copy = A copy of `~/.profile` as it is now is kept as `{ $copy }`.
path-first-undo = If you can't log in afterwards: press Ctrl+Alt+F3, log in there, run this, and restart the computer:
path-also = These folders, added here before, come back too: { $folders }.

## A server shown in the window (spec §7.4)

server-band = These are the settings on { $server }, not on this computer. View only: nothing can be changed there.
server-copied = The program that reads them was copied to the server, into ~/.cache/enviromentat.
server-paths-here-only = Folders can be added to `PATH` on this computer only.
server-list-not-read = The list of servers can't be read, so it was left as it is: `{ $file }` ({ $error }). Put it right in a text editor, or delete the file to start a new list.
server-not-a-name = That isn't a server's name. Type your user name there and the server's name, like sam@server.
server-login-refused = { $server } didn't let you in: the user name or the password is wrong, or the password window was closed.
server-no-password-window = Nothing on this computer can ask for a password in a window. Install the package `ssh-askpass-gnome`, then try again.
server-new = This computer hasn't connected to { $server } before.
server-new-key = Its key is { $fingerprint }. If you can, check that it's the server's own.
server-new-agree = If you go on, the server is remembered, and you'll be warned if it ever turns out to be a different one.
server-key-changed = { $server } isn't the server it was: its key has changed. That happens when a server is set up again. If this one wasn't, another computer may be answering in its place, so nothing was sent to it.
server-no-answer = Couldn't connect to { $server }. Check its name, and that it's on.
server-too-slow = { $server } took too long to answer.
server-other-processor = { $server } has another kind of processor ({ $there }; this computer's is { $here }), so the program that reads the settings can't run there.
server-no-program = The program that reads the settings (`enviromentat`) isn't beside this one, so there is nothing to copy to the server. Install the package again.
server-not-copied = Couldn't put the program that reads the settings on { $server }, in `~/.cache/enviromentat`.
server-does-not-run = The program that reads the settings didn't run on { $server }.
server-not-understood = { $server } gave an answer that can't be read.
