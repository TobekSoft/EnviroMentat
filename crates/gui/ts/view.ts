// The views' JSON as the page reads it: the same JSON as `show --terminal --json` and
// `files --json`, made by the `view` crate (spec §4). Written by hand from the Rust types; the
// golden views are checked against them on every build, so a change on either side that the other doesn't
// know about stops the build (build.rs, gen/ts/golden.ts).
//
// Everything is `readonly`: the page presents a view and never changes it. A fact the page
// never looks inside is `unknown`: it shows only that fact's words.

/** A name, value or path: a string, or its bytes in hex when they aren't text. */
export type RawText = string | { readonly hex: string };

/** A fact with the words that say it. */
export interface Worded<T> {
  readonly fact: T;
  readonly words: string;
}

/** A place in a file. `line` is null for a file as a whole. */
export interface Location {
  readonly file: RawText;
  readonly line: number | null;
}

export type Value =
  | {
    readonly Set: {
      readonly value: RawText;
      /** The line's own form, long `$(…)` shortened. */
      readonly shown: string;
      /** What is known and what isn't, in order (spec §10, Values in words). */
      readonly parts: readonly Part[];
    };
  }
  | "Unset"
  | "Masked";

/** What a value that is set holds. */
export type SetValue = Extract<Value, { readonly Set: unknown }>["Set"];

/** A piece of a value: text a program gets as it is, or a part that isn't known, in words. */
export type Part = { readonly Known: RawText } | { readonly Unknown: Worded<unknown> };

export interface Setting {
  readonly value: Value;
  readonly sensitive: boolean;
  readonly doubts: readonly Worded<unknown>[];
  /** The doubts in one sentence, or null when the value is known. */
  readonly doubts_words: string | null;
}

export type Grade = "LikelyMistake" | "WorthALook";

export interface ProblemEntry {
  readonly fact: unknown;
  readonly words: string;
  readonly grade: Worded<Grade>;
  readonly at: readonly Worded<Location>[];
  /** After a refresh: new since the last capture, or still there. */
  readonly since: Worded<"New" | "Still"> | null;
}

export type Change = "New" | "Changed" | "Same" | "NotCompared";

/** What a layer does to the value before it. */
export type Does = "Sets" | "Unsets" | "Adds" | "Nothing";

/** A layer's part in the result: decides the value, is replaced, is kept, or isn't read (and
 *  why). */
export type Role = "Decides" | "Overridden" | "AddedTo" | { readonly NotRead: unknown };

/** Where a value comes from: a line in a file, or the login itself. */
export type SetBy = { readonly Line: Location } | "Login";

/** The login, or one line that sets a variable, in reading order (spec §10's stack). */
export interface StackLayer {
  /** Null when the place isn't known: "source unknown". */
  readonly at: Worded<SetBy> | null;
  /** The `. file` lines that led to its file, outermost first. */
  readonly via: readonly Worded<Location>[];
  /** The whole value so far. */
  readonly setting: Setting;
  /** What it does: "adds `~/bin` in front". */
  readonly does: Worded<Does>;
  readonly role: Worded<Role>;
  /** How sure it is; null when seen in a running program. */
  readonly provenance: Worded<string> | null;
}

/** What is at a list entry's path: a folder is ✓, a file or nothing ✗; couldn't look, neither. */
export type OnDisk =
  | "Folder"
  | "NotAFolder"
  | "Missing"
  | { readonly CouldNotLook: { readonly kind: string; readonly message: string } };

/** A second copy in a list: counted as a problem, only if a line runs, or harmless. */
export type Duplicate = "Counted" | { readonly IfRuns: Location } | "FromTheSystem";

/** One entry of a list-valued variable (spec §10's tree). */
export interface ListEntry {
  readonly text: RawText;
  /** Spaces at either end made visible, a long `$(…)` shortened. */
  readonly shown: string;
  /** The layer whose line added it, as a place in the stack. */
  readonly layer: number;
  readonly added_by: Worded<Location> | null;
  /** Added in the window, so it can be changed there. */
  readonly added_here: boolean;
  /** Null for an empty, relative or unknown entry: no ✓/✗. */
  readonly on_disk: Worded<OnDisk> | null;
  /** Known only when the files run, and why. */
  readonly unknown: string | null;
  readonly duplicate: Worded<Duplicate> | null;
}

export interface Row {
  readonly name: RawText;
  readonly setting: Setting;
  /** Beside the value when it may not be set at all: "only if line 36 runs". */
  readonly only_if: string | null;
  readonly set_by: Worded<SetBy>;
  readonly times_set: number;
  /** The other lines that set it: "and 1 more line". */
  readonly more_lines: string | null;
  /** Indices into the view's `problems`. */
  readonly problems: readonly number[];
  /** The login if it sets it, then every line that does, in reading order. */
  readonly stack: readonly StackLayer[];
  /** A list's entries; null when it isn't a list or its value isn't shown. */
  readonly entries: readonly ListEntry[] | null;
  /** False when a search is on and this row doesn't match it. */
  readonly matches: boolean;
  readonly change: Worded<Change> | null;
}

export interface SystemInfo {
  readonly distro: string | null;
  readonly init: string | null;
  readonly shell: string | null;
  readonly session_type: string | null;
  readonly display_manager: string | null;
  readonly rules: Rules | null;
}

/** Whose rules the files were read with, and how they were checked for this release. */
export interface Rules {
  readonly platform: string;
  readonly release: string | null;
  readonly checked: "RealMachine" | "Fixtures" | "NotChecked";
}

/** The status line's words, with "not detected" where a fact wasn't found. */
export interface Status {
  readonly distro: string;
  readonly init: string;
  readonly shell: string;
  readonly session_type: string;
  readonly host: string;
  readonly user: string;
  /** Whose rules the files were read with, and how they were checked (spec §3). */
  readonly rules: string | null;
  /** Only when the rules weren't checked for this release: "not checked for 27". */
  readonly not_checked: string | null;
  readonly likely_mistakes: number;
  readonly worth_a_look: number;
  /** Files the shell reads that the app didn't (spec §10, What wasn't checked). */
  readonly files_not_checked: number;
  readonly problems: string;
}

/** A file the shell reads that the app didn't, with every way it is reached, as words. */
export interface NotCheckedEntry {
  readonly file: Worded<unknown>;
  readonly reached: readonly string[];
}

export interface FlatView {
  readonly format: 1;
  readonly view: "flat";
  readonly context: Worded<unknown>;
  /** Seconds since 1970-01-01 UTC. */
  readonly captured_at: number;
  readonly system: SystemInfo;
  readonly status: Status;
  readonly not_shown: readonly Worded<unknown>[];
  readonly filter: string | null;
  readonly rows: readonly Row[];
  readonly gone: readonly Worded<RawText>[];
  readonly notes: readonly Worded<unknown>[];
  readonly problems: readonly ProblemEntry[];
  readonly files_not_checked: readonly NotCheckedEntry[];
  readonly fixed: readonly ProblemEntry[];
  readonly who_sees_changes: Worded<"BashrcAtOnceOthersAfterLogin"> | null;
}

/** Whose a file is, by where it is (spec §10). */
export type Owner = "Yours" | "System" | "App";

/** What became of a file another one reads; the page looks only for one that was followed. */
export type Sourced = "Followed" | "NotThere" | "PathNotKnown" | "SetsNothing" | "TooDeep" | "Loop";

/** Something about one line of a file. */
export type LineNote =
  | { readonly ReadsAnotherFile: { readonly path: RawText; readonly outcome: Sourced } }
  | { readonly Ignored: unknown };

/** Something about a file: one line of it, or the whole. */
export type FileNote =
  | { readonly Line: { readonly line: number; readonly note: LineNote } }
  | { readonly NotReadable: unknown }
  | "PamEnvConfSettings";

/** One setting on one line of a file. */
export interface FileLine {
  readonly line: number | null;
  readonly name: RawText;
  readonly setting: Setting;
  /** Why the line may not set anything: "may not run: inside an `if`". */
  readonly only_if: string | null;
  /** Why it doesn't run; left out when it does, and when the whole file is passed over. */
  readonly skipped?: Worded<unknown>;
  /** False when a search is on and this line doesn't match it. */
  readonly matches: boolean;
}

export interface FileEntry {
  readonly path: RawText;
  readonly shown_path: string;
  readonly owner: Worded<Owner>;
  /** Why the file is passed over, if it is. */
  readonly skipped: Worded<unknown> | null;
  readonly lines: readonly FileLine[];
  readonly notes: readonly Worded<FileNote>[];
  /** The files it reads, each with the line that does. */
  readonly sourced: readonly { readonly line: number; readonly file: FileEntry }[];
}

/** Files next to each other in a group: `count` of them, from place `first`. */
export interface FileRun {
  readonly first: number;
  readonly count: number;
}

export interface FileGroup {
  readonly reader: Worded<"LoginShell" | "Pam" | "EnvironmentD">;
  /** Whether the flat view (By name) draws on these files. */
  readonly in_flat_view: boolean;
  readonly files: readonly FileEntry[];
  /** The runs of files that set nothing: "4 files that set nothing". */
  readonly set_nothing: readonly Worded<FileRun>[];
  readonly notes: readonly Worded<unknown>[];
  readonly problems: readonly ProblemEntry[];
}

/** By place: the files in reading order, each with what it sets (spec §10). */
export interface FilesView {
  readonly format: 1;
  readonly view: "startup-files";
  readonly host: unknown;
  readonly user: unknown;
  readonly filter: string | null;
  readonly groups: readonly FileGroup[];
}

/** The `files` command's request (crates/gui/src/session.rs). */
export interface AskedFiles {
  /** The server's name in the list; null for this computer. */
  readonly server: string | null;
  readonly reveal: readonly RawText[];
  readonly filter: string | null;
}

/** The `view` command's request (crates/gui/src/session.rs). */
export interface Asked {
  /** The server's name in the list; null for this computer. */
  readonly server: string | null;
  /** The user agreed to connect to a server never connected to before. */
  readonly accept_new: boolean;
  readonly reveal: readonly RawText[];
  readonly filter: string | null;
  readonly refresh: boolean;
}

/** The folders added to `PATH` in the window (crates/gui/src/path.rs). */
export interface PathState {
  /** Why they can't be changed; null when they can. */
  readonly why_not: string | null;
  /** Those that programs only get after the next login. */
  readonly waiting: readonly RawText[];
}

/** A change to those folders: a new one as typed, one in the list as the view gave it. */
export type PathEdit =
  | { readonly Add: { readonly folder: string } }
  | { readonly Change: { readonly from: RawText; readonly to: string } }
  | { readonly Remove: { readonly folder: RawText } }
  | { readonly Move: { readonly folder: RawText; readonly earlier: boolean } };

/** The `change_path` command's request. */
export interface AskedPath {
  readonly edit: PathEdit;
  readonly confirmed: boolean;
}

/** One step of doing it by hand, as `how-to` gives it. */
export interface Step {
  readonly do: Worded<unknown>;
  readonly note: string | null;
  /** The line to write or the command to run. */
  readonly copy: { readonly text: RawText; readonly masked: boolean } | null;
}

/** What the first change does to `~/.profile`: each sentence, then what it is about. */
export interface FirstTime {
  readonly adds: string;
  readonly line: string;
  readonly keeps: string;
  readonly undo: string;
  readonly undo_command: string;
}

/** What became of a change. */
export type PathAnswer =
  /** `use_now`: the command that gives an open terminal the folders at once, if there is one. */
  | { readonly answer: "Done"; readonly use_now: string | null }
  | { readonly answer: "Confirm"; readonly warnings: readonly string[]; readonly first: FirstTime | null }
  | { readonly answer: "Refused"; readonly words: string; readonly steps: readonly Step[] };

/** Column widths kept between runs (crates/gui/src/layout.rs). */
export interface Layout {
  readonly columns: Readonly<Record<string, number>>;
}

/** In place of the flat view when no platform manifest fits this system (spec §12). */
export interface NotSupportedView {
  readonly format: 1;
  readonly view: "not-supported";
  readonly fact: unknown;
  /** Why nothing is shown, what was found, and where to read how to add a distro. */
  readonly words: readonly string[];
}

/** In place of a server's settings when they can't be shown (spec §7.4). */
export interface TroubleView {
  readonly view: "trouble";
  readonly words: readonly string[];
  /** What `ssh` or the server said, as it came. */
  readonly said: string | null;
  /** Asking again needs the user's word for it: a server never connected to before. */
  readonly agree: boolean;
}

/** What is shown: its `view` says which. */
export type Shown = FlatView | NotSupportedView | TroubleView;

/** What the `view` command answers, with what to say above it when it's a server's. */
export interface Answered {
  readonly shown: Shown;
  readonly band: readonly string[];
}
