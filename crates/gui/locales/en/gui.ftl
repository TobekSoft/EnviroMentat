# The GUI's own labels, in English (spec §5, §10). The words for facts (problems, doubts,
# notes, the status line) come with the view, from the words crate, shared with the CLI.
#
# The page gets these through the `labels` command. A variable shows there as Fluent's
# own gap, `{$name}`, which the page fills in; so a label with a plural (`{ $count -> }`)
# isn't possible here: counts that need one are worded in Rust and sent with the view.

## The top bar

loading = Reading the startup files…
# In place of the heading when no description of this distro fits (spec §12); the reason
# comes with the view.
not-supported-heading = Nothing read
not-supported-guide = Open the guide
not-supported-guide-tooltip = Opens it on GitHub, in your browser
about-tooltip = Where settings come from
search-placeholder = Search names and values (Ctrl+F)
search-label = Search
refresh = Refresh
refresh-tooltip = Read the files again and mark what changed since the last time (F5)
show-stacks = Show every stack
show-stacks-tooltip = Open the lines behind every setting at once. A click on a row opens just its own.

# Which computer is shown (spec §7.4, §10).
computer-label = Which computer's settings to show
computer-here = This computer
computer-add = Add a server…
server-form = Your user name and the server:
server-form-example = for example sam@server
server-do-add = Add
server-cancel = Cancel
server-remove = Remove from the list
server-remove-tooltip = Take this server off the list of computers. Nothing on the server changes.
connecting = Connecting to { $server }…
connecting-password = If the server wants its password, a window asks for it.
server-trouble-heading = { $server } can't be shown
server-try-again = Try again
server-connect = Connect
server-said = What it said

# Two ways round the same files (spec §10).
by-label = Show the settings
by-name = By name
by-name-tooltip = One row for each setting, with the value it ends up with
by-place = By place
by-place-tooltip = The files your settings can come from, in the order they're read, each with what it sets

## The table

column-problems = Problems
column-name = Name
column-value = Value
column-set-by = Set by
resize-tooltip = Drag to resize; double-click to fit the contents
matching = Matching “{ $filter }”: { $shown } of { $all } settings.
no-match = No setting matches the search.
nothing-set = No startup file read here sets anything.
unset = (unset here)
reveal = Reveal
reveal-tooltip = May be a secret, so it's hidden. Show it here; it stays hidden everywhere else.
hide = Hide
hide-tooltip = Hide the value again.
gone = Gone since the last capture: { $names }

## A row opened: its stack, and a list's entries (spec §10)

expand-tooltip = Show what sets it (Enter)
collapse-tooltip = Hide what sets it (Enter)
# Once above the table, while any row is open.
stack-order = What sets each one, in order: the login first, then the files' lines as they're read. The last one read decides.
whole-value = The value so far, as written
source-unknown = source unknown
via = reached through { $places }
entries-heading = Its entries, in the order they're searched: the first match wins
entry-line-tooltip = Mark the line that added it, in the stack above

## Your `PATH` folders: the ones added here can be changed (spec §10)

path-add = Add a folder…
path-add-tooltip = Add a folder to PATH, so the commands in it are found by name
path-form-add = Folder to add to PATH: its commands can then be run by name
path-form-change = Change this folder to
path-form-example = for example ~/tools/bin
path-do-add = Add
path-do-change = Change
path-do-confirm = Go ahead
path-cancel = Cancel
path-added-here = Added here
path-change = Change
path-change-tooltip = Put another folder in its place
path-remove = Remove
path-remove-tooltip = Take it out of PATH. The folder itself stays as it is.
path-earlier-tooltip = Search it one place earlier
path-later-tooltip = Search it one place later
path-lines-heading = What sets it, line by line
path-waiting = in use after you log out and back in
path-saved = Saved. Your programs get it after you next log in.
path-use-now = To use it now in a terminal you have open, run this there:
path-by-hand = You can do it by hand instead:
path-error = Couldn't change the folders: { $error }

## By place: the files, each with what it sets, line by line (spec §10)

line = line { $line }
reads-file = reads
owner-yours-tooltip = Yours to change.
owner-system-tooltip = Part of the system; for every account.
owner-app-tooltip = Put there by an installed program, or by the system.
also-read = Also read when you log in: not in the list by name yet
no-files = No files found.
matching-lines = Matching “{ $filter }”: { $shown } of { $all } lines.
no-line-match = No line matches the search.

## Below the table

problems-heading = Problems: { $summary }
fixed = Fixed since the last capture
show-row = Show the row
not-checked-heading = Not checked ({ $count })
notes-heading = Worth knowing ({ $count })

## The status line and errors

captured = captured { $time }
error = Couldn't read the view: { $error }

## About the app (spec §10)

app-about-open = About
app-about-name = EnviroMentat
app-about-version = Version { $app-version }
app-about-description = Shows your environment variables, on this computer or on a server, and why they have their values.
app-about-credit = Design by Tobeksoft. Code by Claude (Anthropic).
app-about-copyright = © 2026 Tobeksoft. Free to use, change and share under the MIT licence.
app-about-built-with = Built with Tauri { $tauri-version } and WebKitGTK { $webkit-version }.
# Where the package puts them.
app-about-licences = The licences of the code it's built with are in /usr/share/doc/enviromentat.
app-about-report = Report a problem
app-about-suggest = Suggest a feature
app-about-sending = These open GitHub in your browser, with this app's version and your system's name filled in. You need a GitHub account, and what you post there is public.
app-about-close = Close

## The form those two open on GitHub. Its text is written for GitHub: Markdown.

report-title-problem = EnviroMentat { $version }: problem
report-title-suggestion = EnviroMentat { $version }: suggestion
report-public = This page is public: leave out passwords, tokens and the names of your servers.
report-doing = What were you doing?
report-happened = What happened?
report-expected = What did you expect instead?
report-wanted = What would you like EnviroMentat to do?
report-not-opened = Couldn't open your browser. The page is { $address }
