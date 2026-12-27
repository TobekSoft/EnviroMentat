import { describe, expect, it } from "vitest";
import {
  codeParts, countLines, entryMark, fileItems, fill, groupItems, hasMoreToShow, layerAt, problemList, sign,
  statusLine, text, worstSign,
} from "./present.js";
import type {
  FileEntry, FileGroup, FileLine, FilesView, FlatView, Grade, Location, ProblemEntry, StackLayer, Status,
} from "./view.js";

// A problem with only what these functions read; the words say which one it is.
function problem(words: string, grade: Grade): ProblemEntry {
  return { fact: null, words, grade: { fact: grade, words: grade }, at: [], since: null };
}

const status: Status = {
  distro: "Example Linux 1.0",
  init: "systemd",
  shell: "/bin/bash",
  session_type: "x11",
  host: "this computer",
  user: "you",
  rules: "Ubuntu's rules, checked on a real machine",
  not_checked: null,
  likely_mistakes: 0,
  worth_a_look: 0,
  files_not_checked: 0,
  problems: "no problems found",
};

describe("fill", () => {
  it("fills each gap with its value", () => {
    expect(fill("{$shown} of {$all} match “{$filter}”", { shown: 2, all: 9, filter: "PATH" }))
      .toBe("2 of 9 match “PATH”");
  });

  it("leaves a gap with no value as it is, so it shows", () => {
    expect(fill("Viewing as {$user} on {$host}", { user: "you" })).toBe("Viewing as you on {$host}");
  });

  it("fills a gap used twice", () => {
    expect(fill("{$n} and {$n}", { n: 1 })).toBe("1 and 1");
  });
});

describe("text", () => {
  it("passes text through and says bytes that aren't text", () => {
    expect(text("PATH")).toBe("PATH");
    expect(text({ hex: "ff00" })).toBe("(not text: ff00)");
  });
});

describe("signs", () => {
  it("differ by grade", () => {
    expect(sign("LikelyMistake")).toBe("⚠");
    expect(sign("WorthALook")).toBe("ⓘ");
  });

  it("take the worst problem's for a row", () => {
    expect(worstSign([problem("a", "WorthALook"), problem("b", "LikelyMistake")])).toBe("⚠");
    expect(worstSign([problem("a", "WorthALook")])).toBe("ⓘ");
  });
});

describe("problemList", () => {
  it("lists the problems found now with their index, then those fixed without one", () => {
    const view = {
      problems: [problem("now 0", "LikelyMistake"), problem("now 1", "WorthALook")],
      fixed: [problem("gone", "LikelyMistake")],
    } as unknown as FlatView; // only the two fields problemList reads
    expect(problemList(view).map((p) => [p.problem.words, p.index])).toEqual([
      ["now 0", 0],
      ["now 1", 1],
      ["gone", null],
    ]);
  });
});

describe("statusLine", () => {
  it("joins the facts and marks problems only when there are some", () => {
    expect(statusLine(status, "captured 10:00")).toBe(
      "Example Linux 1.0  ·  systemd  ·  /bin/bash  ·  x11  ·  this computer  ·  captured 10:00  ·  no problems found",
    );
    const some = { ...status, likely_mistakes: 2, problems: "2 likely mistakes" };
    expect(statusLine(some, "captured 10:00").endsWith("·  ⚠ 2 likely mistakes")).toBe(true);
  });
  it("says after the distro when its rules weren't checked for this release", () => {
    const later = { ...status, not_checked: "not checked for 26.04" };
    expect(statusLine(later, "captured 10:00").startsWith(
      "Example Linux 1.0  ·  not checked for 26.04  ·  systemd",
    )).toBe(true);
  });
});

describe("entryMark", () => {
  it("ticks a folder, crosses a file or nothing, and doubts what it couldn't look at", () => {
    expect(entryMark("Folder")).toBe("✓");
    expect(entryMark("Missing")).toBe("✗");
    expect(entryMark("NotAFolder")).toBe("✗");
    expect(entryMark({ CouldNotLook: { kind: "PermissionDenied", message: "" } })).toBe("?");
  });

  it("marks nothing where looking means nothing", () => {
    expect(entryMark(undefined)).toBe("");
  });
});

describe("hasMoreToShow", () => {
  const layer = (value: StackLayer["setting"]["value"], does: StackLayer["does"]["fact"]): StackLayer => ({
    at: { fact: { Line: { file: "/f", line: 1 } }, words: "" },
    via: [],
    setting: { value, sensitive: false, doubts: [], doubts_words: null },
    does: { fact: does, words: "" },
    role: { fact: "Decides", words: "" },
    provenance: null,
  });
  const vim = { Set: { value: "vim", shown: "vim", parts: [{ Known: "vim" }] } };

  it("is false when the line's words say it all", () => {
    expect(hasMoreToShow(layer(vim, "Sets"))).toBe(false);
    expect(hasMoreToShow(layer("Unset", "Unsets"))).toBe(false);
    expect(hasMoreToShow({ ...layer(vim, "Adds"), at: { fact: "Login", words: "" } })).toBe(false);
  });

  it("is true when the line adds, is hidden, or has a part in words", () => {
    expect(hasMoreToShow(layer(vim, "Adds"))).toBe(true);
    expect(hasMoreToShow(layer("Masked", "Sets"))).toBe(true);
    const unknown = { Set: { value: "$X", shown: "$X", parts: [{ Unknown: { fact: null, words: "X" } }] } };
    expect(hasMoreToShow(layer(unknown, "Sets"))).toBe(true);
  });
});

describe("layerAt", () => {
  const at = (file: string, line: number): Location => ({ file, line });
  const layer = (place: Location | "Login" | null): StackLayer => ({
    at: place && { fact: place === "Login" ? place : { Line: place }, words: "" },
    via: [],
    setting: { value: "Unset", sensitive: false, doubts: [], doubts_words: null },
    does: { fact: "Unsets", words: "" },
    role: { fact: "Overridden", words: "" },
    provenance: null,
  });
  const stack = [
    layer("Login"), layer(null), layer(at("/etc/profile", 1)), layer(at("/home/u/.profile", 9)),
  ];

  it("finds the first layer set at one of the places", () => {
    expect(layerAt(stack, [at("/home/u/.profile", 9), at("/etc/profile", 1)])).toBe(2);
  });

  it("finds none when no layer is there", () => {
    expect(layerAt(stack, [at("/home/u/.profile", 8)])).toBeNull();
  });
});

describe("By place", () => {
  const setting = (line: number, name: string, matches = true): FileLine => ({
    line, name, matches, only_if: null,
    setting: { value: "Unset", sensitive: false, doubts: [], doubts_words: null },
  });
  const file = (path: string, parts: Partial<FileEntry> = {}): FileEntry => ({
    path, shown_path: path, owner: { fact: "System", words: "System" }, skipped: null,
    lines: [], notes: [], sourced: [], ...parts,
  });
  const reads = (line: number, outcome: "Followed" | "NotThere") => ({
    fact: { Line: { line, note: { ReadsAnotherFile: { path: "/x", outcome } } } },
    words: `note ${line}`,
  });
  const said = (f: FileEntry, searching: boolean): string[] => fileItems(f, searching).map((item) =>
    item.kind === "setting" ? text(item.setting.name)
      : item.kind === "reads" ? `reads ${item.file.shown_path}` : item.words);

  const profile = file("~/.profile", {
    lines: [setting(2, "A", false), setting(9, "B", false)],
    sourced: [{ line: 5, file: file("~/.bashrc", { lines: [setting(1, "C")] }) }],
    notes: [
      reads(5, "Followed"), reads(7, "NotThere"),
      { fact: { NotReadable: null }, words: "whole file" },
    ],
  });

  it("puts a file's settings, the files it reads and its notes in line order", () => {
    // Line 5's note isn't said: the file it reads is shown there.
    expect(said(profile, false)).toEqual(["whole file", "A", "reads ~/.bashrc", "note 7", "B"]);
  });

  it("shows only what matches while searching, with the line that leads to it", () => {
    expect(said(profile, true)).toEqual(["reads ~/.bashrc"]);
  });

  const group = (files: FileEntry[], runs: [number, number][]): FileGroup => ({
    reader: { fact: "LoginShell", words: "" }, in_flat_view: true, files, notes: [], problems: [],
    set_nothing: runs.map(([first, count]) => ({ fact: { first, count }, words: `${count} files` })),
  });
  const places = (g: FileGroup, searching: boolean): string[] => groupItems(g, searching).map((item) =>
    item.kind === "file" ? item.file.shown_path
      : `${item.words}: ${item.files.map((f) => f.shown_path).join(" ")}`);

  it("folds each run of files that set nothing, in its place", () => {
    const g = group([file("/a"), file("/b"), profile, file("/c")], [[0, 2], [3, 1]]);
    expect(places(g, false)).toEqual(["2 files: /a /b", "~/.profile", "1 files: /c"]);
    expect(places(g, true)).toEqual(["~/.profile"]);
  });

  it("counts the lines in every file, and those that match", () => {
    const view = { groups: [group([profile], [])] } as unknown as FilesView;
    expect(countLines(view)).toEqual({ shown: 1, all: 3 });
  });
});

describe("codeParts", () => {
  const plain = (words: string) => [{ text: words, code: false }];

  it("takes the backticks off code, and says which parts are code", () => {
    expect(codeParts("sets it to `/opt/jdk`")).toEqual([
      { text: "sets it to ", code: false }, { text: "/opt/jdk", code: true },
    ]);
    expect(codeParts("(a `:` at either end, or `::`), so `PATH`'s")).toEqual([
      { text: "(a ", code: false }, { text: ":", code: true },
      { text: " at either end, or ", code: false }, { text: "::", code: true },
      { text: "), so ", code: false }, { text: "PATH", code: true }, { text: "'s", code: false },
    ]);
  });

  it("leaves words without code alone", () => {
    expect(codeParts("kept")).toEqual(plain("kept"));
  });

  // A value can hold backticks of its own: nothing of it may go missing.
  it("leaves the words as they are when a backtick may be the value's own", () => {
    for (const value of ["`date`", "x `date` y", "a`b`c", "it`s", " `", ""]) {
      const words = `sets it to \`${value}\``;
      expect(codeParts(words)).toEqual(plain(words));
    }
  });
});
