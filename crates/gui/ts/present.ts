// The page's logic that needs neither the page nor Tauri, kept apart so Vitest can test it
// (spec §4). Nothing here works anything out about the environment: that's Rust's (guard 1).
// These only turn what the view says into the strings the page shows.

import type {
  FileEntry, FileGroup, FileLine, FileNote, FilesView, FlatView, Grade, Location, OnDisk,
  ProblemEntry, RawText, StackLayer, Status,
} from "./view.js";

/** Values for a label's gaps. */
export type Values = Readonly<Record<string, string | number>>;

/**
 * A label with its gaps filled in. A gap is `{$name}`: Fluent's mark for a value it wasn't
 * given, since Rust formats the labels without values and the page fills them. A gap with no
 * value stays as it is, so a missing value shows rather than vanishing.
 */
export function fill(template: string, values: Values = {}): string {
  return template.replace(/\{\$([A-Za-z0-9_-]+)\}/g, (gap, name: string) => {
    const value = values[name];
    return value === undefined ? gap : String(value);
  });
}

/** A name, value or path as text: bytes that aren't text are said, in hex. */
export function text(raw: RawText): string {
  return typeof raw === "string" ? raw : `(not text: ${raw.hex})`;
}

/** A piece of the view's words: plain, or code (a name, value or path) to set in its own font. */
export interface WordsPart {
  readonly text: string;
  readonly code: boolean;
}

/**
 * Words with their code found. The words come with code in `backticks`, for the terminal; the
 * page takes the backticks off and changes the font instead. A value in them can hold backticks
 * of its own, so unless every backtick clearly opens or closes, in turn, the words stay whole.
 */
export function codeParts(words: string): WordsPart[] {
  const parts: WordsPart[] = [];
  let from = 0;
  let inside = false;
  const add = (to: number): void => {
    if (to > from) parts.push({ text: words.slice(from, to), code: inside });
    from = to + 1;
  };
  for (let at = words.indexOf("`"); at !== -1; at = words.indexOf("`", at + 1)) {
    const before = words.charAt(at - 1);
    const after = words.charAt(at + 1);
    const opens = /^[\s(]?$/.test(before) && /^[^\s`]$/.test(after);
    const closes = /^[^\s`]$/.test(before) && /^[\s.,;:!?)']?$/.test(after);
    if (inside ? opens || !closes : !opens) return [{ text: words, code: false }];
    add(at);
    inside = !inside;
  }
  if (inside) return [{ text: words, code: false }];
  add(words.length);
  return parts;
}

/** The sign for a grade: different shapes, so the grade never depends on colour. */
export function sign(grade: Grade): "⚠" | "ⓘ" {
  return grade === "LikelyMistake" ? "⚠" : "ⓘ";
}

/** The sign for a row with these problems: the worst one's. */
export function worstSign(problems: readonly ProblemEntry[]): "⚠" | "ⓘ" {
  return problems.some((p) => p.grade.fact === "LikelyMistake") ? "⚠" : "ⓘ";
}

/** One problem in the list under the table. */
export interface ListedProblem {
  readonly problem: ProblemEntry;
  /** Its index in the view's `problems`, for "Show the row"; null for one fixed since. */
  readonly index: number | null;
}

/** The problems found now, in the view's order (likely mistakes first), then those fixed. */
export function problemList(view: FlatView): ListedProblem[] {
  return [
    ...view.problems.map((problem, index) => ({ problem, index })),
    ...view.fixed.map((problem) => ({ problem, index: null })),
  ];
}

/** The status line: the facts, when it was captured, and the problems, marked when any.
 *  After the distro, "not checked for 27" when its rules weren't checked for this release. */
export function statusLine(status: Status, captured: string): string {
  const any = status.likely_mistakes + status.worth_a_look > 0;
  const problems = any ? `⚠ ${status.problems}` : status.problems;
  const distro = status.not_checked ? [status.distro, status.not_checked] : [status.distro];
  return [...distro, status.init, status.shell, status.session_type, status.host, captured, problems]
    .join("  ·  ");
}

/** An entry's mark (spec §10): ✓ for a folder, ✗ for a file or nothing there, ? when the
 *  system wouldn't say; none for an entry where looking means nothing. */
export function entryMark(onDisk: OnDisk | undefined): "✓" | "✗" | "?" | "" {
  if (onDisk === undefined) return "";
  if (onDisk === "Folder") return "✓";
  if (onDisk === "NotAFolder" || onDisk === "Missing") return "✗";
  return "?";
}

/** Whether two places are the same file and line. */
export function samePlace(a: Location, b: Location): boolean {
  return text(a.file) === text(b.file) && a.line === b.line;
}

/** Whether a layer's whole value says more than its words do: it adds to an earlier value, is
 *  hidden (so there is something to reveal), or holds a part the words don't give as written. */
export function hasMoreToShow(layer: StackLayer): boolean {
  const { value, sensitive } = layer.setting;
  if (value === "Unset" || layer.at?.fact === "Login") return false;
  if (value === "Masked" || sensitive || layer.does.fact !== "Sets") return true;
  return value.Set.parts.some((part) => "Unknown" in part);
}

/** One thing said under a file in By place, at its line: a setting, a file it reads, or a
 *  note (`line` null: about the whole file). */
export type FileItem =
  | { readonly kind: "setting"; readonly line: number | null; readonly setting: FileLine }
  | { readonly kind: "reads"; readonly line: number; readonly file: FileEntry }
  | { readonly kind: "note"; readonly line: number | null; readonly words: string };

/** Whether a search shows this file: a line in it, or in a file it reads, matches. */
export function hasMatch(file: FileEntry): boolean {
  return file.lines.some((line) => line.matches) || file.sourced.some((read) => hasMatch(read.file));
}

/** The line a note is about, or null for the whole file. */
function lineOf(note: FileNote): number | null {
  return typeof note === "object" && "Line" in note ? note.Line.line : null;
}

/** Whether a note only says that a file was read, which the file under that line shows. */
function saysFollowed(note: FileNote): boolean {
  if (typeof note !== "object" || !("Line" in note)) return false;
  const said = note.Line.note;
  return "ReadsAnotherFile" in said && said.ReadsAnotherFile.outcome === "Followed";
}

/** What to show under a file, in line order, notes about the whole file first. While
 *  searching, only the lines that match and the files that hold one. */
export function fileItems(file: FileEntry, searching: boolean): FileItem[] {
  const settings = file.lines
    .filter((line) => !searching || line.matches)
    .map((setting): FileItem => ({ kind: "setting", line: setting.line, setting }));
  const reads = file.sourced
    .filter((read) => !searching || hasMatch(read.file))
    .map((read): FileItem => ({ kind: "reads", line: read.line, file: read.file }));
  const notes = searching ? [] : file.notes
    .filter((note) => !saysFollowed(note.fact))
    .map((note): FileItem => ({ kind: "note", line: lineOf(note.fact), words: note.words }));
  // `sort` is stable: on one line, its settings come before the file it reads.
  return [...settings, ...reads, ...notes].sort((a, b) => (a.line ?? 0) - (b.line ?? 0));
}

/** A place in a group's list: one file, or a run of files that set nothing, folded. */
export type GroupItem =
  | { readonly kind: "file"; readonly file: FileEntry }
  | { readonly kind: "run"; readonly words: string; readonly files: readonly FileEntry[] };

/** A group's files in reading order, each run that sets nothing folded into one place. While
 *  searching, only the files that hold a match. */
export function groupItems(group: FileGroup, searching: boolean): GroupItem[] {
  if (searching) return group.files.filter(hasMatch).map((file) => ({ kind: "file", file }));
  const items: GroupItem[] = [];
  let next = 0;
  while (next < group.files.length) {
    const run = group.set_nothing.find((r) => r.fact.first === next && r.fact.count > 0);
    if (run) {
      const files = group.files.slice(next, next + run.fact.count);
      items.push({ kind: "run", words: run.words, files });
      next += run.fact.count;
    } else {
      items.push(...group.files.slice(next, next + 1).map((file) => ({ kind: "file" as const, file })));
      next += 1;
    }
  }
  return items;
}

/** How many lines By place shows of how many, for the search's "3 of 20". */
export function countLines(view: FilesView): { shown: number; all: number } {
  const lines = (file: FileEntry): FileLine[] =>
    [...file.lines, ...file.sourced.flatMap((read) => lines(read.file))];
  const all = view.groups.flatMap((group) => group.files.flatMap(lines));
  return { shown: all.filter((line) => line.matches).length, all: all.length };
}

/** The first layer of a stack set at one of these places, for "show the row" to open the
 *  stack there; null when none is. */
export function layerAt(stack: readonly StackLayer[], places: readonly Location[]): number | null {
  const index = stack.findIndex((layer) => {
    const at = layer.at?.fact;
    // The login isn't a place in a file, so no problem is there.
    if (!at || at === "Login") return false;
    return places.some((place) => samePlace(place, at.Line));
  });
  return index === -1 ? null : index;
}
