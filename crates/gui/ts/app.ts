// Presents the views Rust builds, By name (the flat view) and By place (the startup files;
// spec §4: front ends present, Rust decides). Every fact
// and its words come with the view; the page's own labels come from gui.ftl. This file lays
// them out, and turns clicks and keys into requests: search, reveal, refresh.

import {
  codeParts, countLines, entryMark, fileItems, fill, groupItems, hasMoreToShow, layerAt, problemList, sign,
  statusLine, text, worstSign, type FileItem, type Values,
} from "./present.js";
import type {
  Answered, Asked, AskedFiles, AskedPath, FileEntry, FileGroup, FileLine, FilesView, FlatView, Layout,
  ListEntry, NotSupportedView, Owner, PathAnswer, PathEdit, PathState, ProblemEntry, RawText, Row, Setting, SetValue, StackLayer, TroubleView,
} from "./view.js";

// What Tauri puts on `window` (`withGlobalTauri` in tauri.conf.json). `declare global` adds
// to the browser's own types instead of replacing them.
declare global {
  interface Window {
    __TAURI__: {
      core: { invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> };
    };
  }
}

// A script error shows in the page, where it can be selected and copied, rather than
// leaving a blank or half-drawn window with nothing said (say what wasn't done).
function showScriptError(message: string): void {
  const box = document.getElementById("error");
  if (!box) return;
  box.textContent = `Script error: ${message}`;
  box.hidden = false;
}
window.addEventListener("error", (event) => showScriptError(`${event.message} (line ${event.lineno})`));
window.addEventListener("unhandledrejection", (event) => showScriptError(String(event.reason)));

const invoke = window.__TAURI__.core.invoke;

/** An element of index.html; a missing one is a mistake in the page, said as an error. */
function $(id: string): HTMLElement {
  const node = document.getElementById(id);
  if (!node) throw new Error(`index.html has no #${id}`);
  return node;
}

function showStacksBox(): HTMLInputElement {
  const node = $("show-stacks");
  if (!(node instanceof HTMLInputElement)) throw new Error("#show-stacks isn't an input");
  return node;
}

function searchBox(): HTMLInputElement {
  const node = $("search");
  if (!(node instanceof HTMLInputElement)) throw new Error("#search isn't an input");
  return node;
}

// The columns that can be resized, and their widths in pixels until the user drags them.
const COLUMNS = ["name", "value", "set-by"] as const;
type Column = (typeof COLUMNS)[number];
const DEFAULT_WIDTHS: Record<Column, number> = { name: 260, value: 520, "set-by": 300 };

// The paragraphs of "Where settings come from", in order (words::ABOUT).
const ABOUT = ["about-purpose", "about-files", "about-windows", "about-code", "about-owners"];

// The screen's own state (spec §4, guard 1: the front end's, not the view's).
const state = {
  /** The servers added, by name, and the one shown; null for this computer (spec §10). */
  servers: [] as readonly string[],
  server: null as string | null,
  reveal: [] as RawText[],
  filter: "",
  view: null as FlatView | null,
  /** Which way round the files are shown; By name at every start. */
  by: "name" as "name" | "place",
  /** The view behind By place; null until it's first asked for. */
  files: null as FilesView | null,
  /** The runs of files that set nothing that are unfolded, by their first file. */
  openRuns: new Set<string>(),
  labels: {} as Readonly<Record<string, string>>,
  widths: {} as Record<string, number>,
  /** The rows opened to show their stack, by name; kept across searches and refreshes. */
  open: new Set<string>(),
  /** The lines in opened stacks whose whole value is unfolded, as "name#place in the stack". */
  openValues: new Set<string>(),
  /** The folders added to PATH here: whether they can be changed, and which wait for a login. */
  path: { why_not: null, waiting: [] } as PathState,
  /** The form open under PATH, if any. */
  pathForm: null as PathForm | null,
  /** The last change to PATH, once made: said until the next one. */
  pathSaved: null as Extract<PathAnswer, { answer: "Done" }> | null,
};

/** The form for a folder: what it changes, what was typed, and what came back. */
interface PathForm {
  /** The folder to change; null to add one. */
  readonly from: RawText | null;
  typed: string;
  answer: PathAnswer | null;
  /** Waiting for an answer: a second click asks nothing. */
  busy: boolean;
}

/** A label from gui.ftl, its gaps filled in; the id itself if the label is missing. */
function L(id: string, values: Values = {}): string {
  return fill(state.labels[id] ?? id, values);
}

/**
 * Makes an element holding text, never HTML, so nothing in a value can become markup.
 * `K extends keyof HTMLElementTagNameMap` ties the tag to its type: `el("td")` is an
 * HTMLTableCellElement, so `colSpan` is there without a cast.
 */
function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  content?: string,
  className?: string,
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (content !== undefined) node.textContent = content;
  if (className) node.className = className;
  return node;
}

/** Puts the view's words in `node`, the code in them in its own font. Never for a value by
 *  itself, which is shown exactly as it is. */
function say(node: HTMLElement, words: string): void {
  node.replaceChildren(...codeParts(words).map((part) => part.code ? el("code", part.text) : part.text));
}

/** `el`, for the view's words. */
function said<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  words: string,
  className?: string,
): HTMLElementTagNameMap[K] {
  const node = el(tag, undefined, className);
  say(node, words);
  return node;
}

function button(
  label: string,
  tooltip: string,
  onClick: () => void,
  className = "small",
): HTMLButtonElement {
  const b = el("button", label, className);
  b.title = tooltip;
  b.addEventListener("click", onClick);
  return b;
}

// --- Requests -------------------------------------------------------------------------

// Each request's number, so an answer that a later request has overtaken is dropped.
let lastRequest = 0;

async function request(refresh: boolean, acceptNew = false): Promise<void> {
  const thisRequest = ++lastRequest;
  const reveal = state.reveal;
  const filter = state.filter || null;
  const server = state.server;
  const asked: Asked = { server, accept_new: acceptNew, reveal, filter, refresh };
  const askedFiles: AskedFiles = { server, reveal, filter };
  try {
    const { shown: view, band } = await invoke<Answered>("view", { asked });
    // Overtaken, by another computer perhaps: nothing more is asked about this one.
    if (thisRequest !== lastRequest) return;
    const path = view.view === "flat" ? await invoke<PathState>("path_state") : state.path;
    // The files only while By place shows them; switching to it asks again.
    const files = state.by === "place" && view.view === "flat"
      ? await invoke<FilesView>("files", { asked: askedFiles })
      : null;
    if (thisRequest !== lastRequest) return;
    $("error").hidden = true;
    renderBand(band);
    if (view.view === "trouble") {
      state.view = null;
      renderTrouble(view);
      return;
    }
    if (view.view === "not-supported") {
      state.view = null;
      renderNotSupported(view);
      return;
    }
    state.view = view;
    state.files = files;
    state.path = path;
    render(view);
  } catch (error) {
    if (thisRequest !== lastRequest) return;
    // Stays until the next request succeeds, and can be selected and copied.
    $("error").textContent = L("error", { error: String(error) });
    $("error").hidden = false;
  }
}

// --- The view -------------------------------------------------------------------------

// Nothing was read: the reason, what was found and where to read more, in place of the
// table, its search and its status line (say what wasn't done, and why).
function renderNotSupported(view: NotSupportedView): void {
  showNoView(L("not-supported-heading"));
  $("refresh").hidden = false;
  $("not-supported").hidden = false;
  const guide = button(L("not-supported-guide"), L("not-supported-guide-tooltip"), () => {
    invoke("guide").catch((words: unknown) => {
      $("error").textContent = String(words);
      $("error").hidden = false;
    });
  }, "");
  $("not-supported").replaceChildren(...view.words.map((words) => said("p", words)), guide);
}

/** Takes the settings, and all that goes with them, off the screen. */
function showNoView(heading: string, note = ""): void {
  $("heading").textContent = heading;
  $("not-shown").textContent = note;
  searchBox().hidden = true;
  $("flat").hidden = true;
  $("about-toggle").hidden = true;
  showAbout(false);
  $("by").hidden = true;
  $("show-stacks-toggle").hidden = true;
  $("refresh").hidden = true;
  $("status").textContent = "";
  $("not-supported").hidden = true;
  $("trouble").hidden = true;
}

// --- Which computer (spec §10) ----------------------------------------------------------

function computerList(): HTMLSelectElement {
  const node = $("computer");
  if (!(node instanceof HTMLSelectElement)) throw new Error("#computer isn't a select");
  return node;
}

function serverBox(): HTMLInputElement {
  const node = $("server-name");
  if (!(node instanceof HTMLInputElement)) throw new Error("#server-name isn't an input");
  return node;
}

// The options that aren't servers. A server's name never starts with `-` (ServerName).
const HERE = "-here";
const ADD = "-add";

function renderComputers(): void {
  const option = (value: string, label: string): HTMLOptionElement => {
    const node = el("option", label);
    node.value = value;
    return node;
  };
  computerList().replaceChildren(
    option(HERE, L("computer-here")),
    ...state.servers.map((server) => option(server, server)),
    option(ADD, L("computer-add")),
  );
  computerList().value = state.server ?? HERE;
}

/** Shows another computer. What was revealed or opened belongs to the one before. */
async function show(server: string | null): Promise<void> {
  state.server = server;
  state.reveal = [];
  state.filter = "";
  searchBox().value = "";
  state.view = null;
  state.files = null;
  state.open.clear();
  state.openValues.clear();
  state.openRuns.clear();
  state.pathForm = null;
  state.pathSaved = null;
  showServerForm(false);
  renderComputers();
  await connect(false);
}

/** Asks for the computer chosen, with nothing of the last one left on screen meanwhile. */
async function connect(acceptNew: boolean): Promise<void> {
  renderBand([]);
  $("error").hidden = true;
  if (state.server === null) showNoView(L("loading"));
  else showNoView(L("connecting", { server: state.server }), L("connecting-password"));
  await request(false, acceptNew);
}

function showServerForm(open: boolean): void {
  $("server-form").hidden = !open;
  $("server-refused").hidden = true;
  serverBox().value = "";
  if (open) serverBox().focus();
}

async function addServer(): Promise<void> {
  try {
    const server = await invoke<string>("add_server", { typed: serverBox().value });
    state.servers = await invoke<readonly string[]>("servers");
    await show(server);
  } catch (error) {
    say($("server-refused"), String(error));
    $("server-refused").hidden = false;
  }
}

async function removeServer(server: string): Promise<void> {
  try {
    await invoke("remove_server", { name: server });
    state.servers = await invoke<readonly string[]>("servers");
    await show(null);
  } catch (error) {
    $("error").textContent = String(error);
    $("error").hidden = false;
  }
}

function removeButton(server: string): HTMLButtonElement {
  return button(L("server-remove"), L("server-remove-tooltip"), () => void removeServer(server));
}

function renderBand(words: readonly string[]): void {
  $("band").hidden = words.length === 0;
  const lines = el("div");
  lines.append(...words.map((paragraph) => said("p", paragraph)));
  $("band").replaceChildren(lines, ...(state.server === null ? [] : [removeButton(state.server)]));
}

/** Why a server's settings aren't shown, and what can be done about it from here. */
function renderTrouble(view: TroubleView): void {
  const server = state.server ?? "";
  showNoView(L("server-trouble-heading", { server }));
  const parts: HTMLElement[] = view.words.map((words) => said("p", words));
  if (view.said !== null) {
    const details = el("details");
    details.append(el("summary", L("server-said")), el("pre", view.said));
    parts.push(details);
  }
  const buttons = el("div", undefined, "path-buttons");
  buttons.append(
    button(L(view.agree ? "server-connect" : "server-try-again"), "", () => void connect(view.agree), ""),
    removeButton(server),
  );
  $("trouble").replaceChildren(...parts, buttons);
  $("trouble").hidden = false;
}

// --- The settings -----------------------------------------------------------------------

function render(view: FlatView): void {
  $("not-supported").hidden = true;
  $("trouble").hidden = true;
  $("refresh").hidden = false;
  $("flat").hidden = false;
  searchBox().hidden = false;
  $("about-toggle").hidden = false;
  renderBy();
  $("heading").textContent = view.context.words;
  say($("not-shown"), view.not_shown.map((n) => n.words).join(" "));

  const rows = view.rows.filter((row) => row.matches);
  $("matching").hidden = view.filter === null;
  $("matching").textContent = L("matching", {
    filter: view.filter ?? "", shown: rows.length, all: view.rows.length,
  });

  const body = $("rows");
  body.replaceChildren(...rows.flatMap((row) => {
    const tr = renderRow(row, view);
    return state.open.has(text(row.name)) ? [tr, renderDetail(row)] : [tr];
  }));
  $("stack-order").hidden = !rows.some((row) => state.open.has(text(row.name)));
  showStacksBox().checked = rows.length > 0 && rows.every((row) => state.open.has(text(row.name)));
  if (rows.length === 0) {
    const tr = el("tr");
    const td = el("td", view.rows.length ? L("no-match") : L("nothing-set"), "muted");
    td.colSpan = 4;
    tr.append(td);
    body.append(tr);
  }

  $("gone").hidden = view.gone.length === 0;
  $("gone").textContent = L("gone", { names: view.gone.map((g) => text(g.fact)).join(", ") });

  $("who-sees").hidden = !view.who_sees_changes;
  say($("who-sees"), view.who_sees_changes?.words ?? "");

  if (state.files) renderPlaces(state.files);
  renderProblems(view);
  renderNotes(view);
  renderStatus(view);
}

/** Folds or unfolds "Where settings come from". */
function showAbout(open: boolean): void {
  $("about").hidden = !open;
  $("about-toggle").setAttribute("aria-expanded", String(open));
}

// --- By name and By place (spec §10) ----------------------------------------------------

/** The switch, and which of the two is in view. */
function renderBy(): void {
  const place = state.by === "place";
  $("by").hidden = false;
  $("by-name").setAttribute("aria-pressed", String(!place));
  $("by-place").setAttribute("aria-pressed", String(place));
  $("names").hidden = place;
  $("places").hidden = !place;
  $("show-stacks-toggle").hidden = place;
}

/** Turns to By name or By place, asking for what it shows. */
async function turnTo(by: "name" | "place"): Promise<void> {
  if (state.by === by) return;
  state.by = by;
  renderBy();
  // By name's view is always there; By place's is read when it's turned to.
  if (by === "place") await request(false);
}

function renderPlaces(view: FilesView): void {
  const searching = view.filter !== null;
  const { shown, all } = countLines(view);
  $("matching-lines").hidden = !searching;
  $("matching-lines").textContent = L("matching-lines", { filter: view.filter ?? "", shown, all });

  const inList = view.groups.filter((group) => group.in_flat_view);
  const later = view.groups.filter((group) => !group.in_flat_view);
  const parts: HTMLElement[] = inList.map((group) => renderGroup(group, searching));
  const laterParts = later
    .filter((group) => !searching || groupItems(group, true).length > 0)
    .flatMap((group) => [
      el("h3", group.reader.words),
      renderGroup(group, searching),
      ...renderAboutGroup(group, searching),
    ]);
  if (laterParts.length) parts.push(el("h2", L("also-read")), ...laterParts);
  if (searching && shown === 0) parts.push(el("p", L("no-line-match"), "muted"));
  $("files").replaceChildren(...parts);
}

function renderGroup(group: FileGroup, searching: boolean): HTMLElement {
  if (group.files.length === 0) return el("p", L("no-files"), "muted");
  const list = el("ol", undefined, "files");
  list.append(...groupItems(group, searching).map((item) =>
    item.kind === "file" ? renderFile(item.file, searching) : renderRun(item.words, item.files)));
  return list;
}

/** What is said about a group By name doesn't draw on: its notes and problems. The other
 *  group's are below, in the page's own lists. */
function renderAboutGroup(group: FileGroup, searching: boolean): HTMLElement[] {
  if (searching || group.notes.length + group.problems.length === 0) return [];
  const list = el("ul", undefined, "about");
  list.append(
    ...group.problems.map((problem) => renderProblem(problem, problem.grade.words)),
    ...group.notes.map((note) => said("li", note.words, "muted")),
  );
  return [list];
}

/** Files next to each other that set nothing, folded into one line. */
function renderRun(words: string, files: readonly FileEntry[]): HTMLLIElement {
  const li = el("li", undefined, "run");
  const key = files.map((file) => text(file.path))[0] ?? "";
  const details = el("details");
  details.open = state.openRuns.has(key);
  details.addEventListener("toggle", () => {
    if (details.open) state.openRuns.add(key);
    else state.openRuns.delete(key);
  });
  const list = el("ol", undefined, "files");
  list.append(...files.map((file) => renderFile(file, false)));
  details.append(el("summary", words), list);
  li.append(details);
  return li;
}

function renderFile(file: FileEntry, searching: boolean): HTMLLIElement {
  const li = el("li", undefined, file.skipped ? "file not-read" : "file");
  const head = el("div", undefined, "file-head");
  head.append(...fileName(file));
  li.append(head, ...renderItems(file, searching));
  return li;
}

/** A file's path, its owner tag, and why it isn't read when it isn't. */
function fileName(file: FileEntry): HTMLElement[] {
  const tag = el("span", file.owner.words, "owner");
  tag.title = L(OWNER_TOOLTIPS[file.owner.fact]);
  const parts: HTMLElement[] = [el("span", file.shown_path, "path"), tag];
  if (file.skipped) parts.push(said("span", file.skipped.words, "said"));
  return parts;
}

const OWNER_TOOLTIPS: Record<Owner, string> = {
  Yours: "owner-yours-tooltip",
  System: "owner-system-tooltip",
  App: "owner-app-tooltip",
};

/** What a file sets, line by line, each file it reads under the line that reads it. */
function renderItems(file: FileEntry, searching: boolean): HTMLElement[] {
  const items = fileItems(file, searching);
  if (items.length === 0) return [];
  const list = el("ol", undefined, "lines");
  list.append(...items.map((item) => renderItem(item, searching)));
  return [list];
}

function renderItem(item: FileItem, searching: boolean): HTMLLIElement {
  if (item.kind === "note") return said("li", item.words, "muted");
  const li = el("li");
  li.append(el("span", item.line === null ? "" : L("line", { line: item.line }), "line"));
  if (item.kind === "setting") {
    renderSetting(li, item.setting);
  } else {
    if (item.file.skipped) li.className = "not-read";
    li.append(el("span", L("reads-file"), "reads"), ...fileName(item.file));
    li.append(...renderItems(item.file, searching));
  }
  return li;
}

/** One line's setting: its name, its value as the table shows one, and why it doesn't or may
 *  not run. */
function renderSetting(li: HTMLLIElement, line: FileLine): void {
  li.append(el("span", text(line.name), "setting"));
  const value = el("span", "", "mono");
  appendValue(value, line.name, line.setting, inWords);
  li.append(value);
  const why = line.skipped?.words ?? line.only_if;
  if (line.skipped) li.className = "not-read";
  if (why) li.append(said("span", why, "said"));
}

// --- By name: the table -----------------------------------------------------------------

function renderRow(row: Row, view: FlatView): HTMLTableRowElement {
  const tr = el("tr", undefined, "row");
  const key = text(row.name);
  tr.dataset.name = key;
  const change = row.change?.fact ?? null;
  if (change === "New") tr.classList.add("new");
  if (change === "Changed") tr.classList.add("changed");

  // The marker column: one sign per row with problems, their words as the tooltip.
  const marker = el("td", "", "marker");
  // `flatMap` drops an index with no problem behind it, which `noUncheckedIndexedAccess`
  // makes us consider: Rust never sends one, but the type can't know that.
  const problems = row.problems.flatMap((i) => view.problems[i] ?? []);
  if (problems.length) {
    marker.textContent = worstSign(problems);
    marker.title = problems.map((p) => `${p.grade.words}: ${p.words}`).join("\n\n");
    marker.setAttribute("aria-label", marker.title);
  }

  // The row opens on a click anywhere in it (spec §10), or on its ▸ from the keyboard.
  const isOpen = state.open.has(key);
  const name = el("td", "", "name");
  const disclosure = el("button", isOpen ? "▾" : "▸", "disclosure");
  disclosure.setAttribute("aria-expanded", String(isOpen));
  disclosure.title = L(isOpen ? "collapse-tooltip" : "expand-tooltip");
  disclosure.setAttribute("aria-label", disclosure.title);
  name.append(disclosure, el("span", key));
  name.title = key;
  if (key === "PATH" && state.path.why_not === null) {
    name.append(button(L("path-add"), L("path-add-tooltip"), () => openPathForm(null)));
  }
  tr.addEventListener("click", (event) => {
    // Not when a button in the row was meant (Reveal, Hide), nor when text was selected.
    const target = event.target;
    if (target instanceof Element && target.closest("button") && target !== disclosure) return;
    if (target !== disclosure && (window.getSelection()?.toString() ?? "") !== "") return;
    toggle(key);
  });

  const value = el("td", "", "value");
  appendValue(value, row.name, row.setting, inWords);
  if (row.only_if) value.append(el("span", row.only_if, "only-if"));
  if (row.change && change !== "Same") value.append(el("span", row.change.words, "badge"));

  const setBy = el("td", "", "set-by");
  const at = row.more_lines ? `${row.set_by.words} ${row.more_lines}` : row.set_by.words;
  setBy.append(el("span", at));
  setBy.title = at;

  tr.append(marker, name, value, setBy);
  return tr;
}

/** A value set, as the page's nodes: how the table and the stack differ. */
type ShowSet = (set: SetValue) => HTMLElement[];

/** For the table: each part that isn't known in its place, in words (spec §10). */
const inWords: ShowSet = (set) => set.parts.map((part) =>
  "Known" in part ? el("span", text(part.Known)) : said("span", part.Unknown.words, "unknown"));

/** For the stack: the line as written, the whole of a shortened one as the tooltip. */
const asWritten: ShowSet = (set) => {
  const span = el("span", set.shown);
  if (set.shown !== text(set.value)) span.title = text(set.value);
  return [span];
};

/** A value as the table, the stack and By place show it: masked with Reveal, unset, or the value with
 *  Hide when it may be secret. */
function appendValue(value: HTMLElement, name: RawText, setting: Setting, show: ShowSet): void {
  // Narrowing: after each check TypeScript knows which of Value's three forms is left, so
  // `setting.value.Set` in the last branch needs no cast.
  if (setting.value === "Masked") {
    value.append(el("span", "••••••••"));
    value.append(button(L("reveal"), L("reveal-tooltip"), () => {
      state.reveal = [...state.reveal, name];
      void request(false);
    }));
  } else if (setting.value === "Unset") {
    value.append(el("span", L("unset"), "muted"));
  } else {
    value.append(...show(setting.value.Set));
    if (setting.sensitive) {
      value.append(button(L("hide"), L("hide-tooltip"), () => {
        state.reveal = state.reveal.filter((n) => text(n) !== text(name));
        void request(false);
      }));
    }
  }
}

function toggle(name: string): void {
  if (!state.open.delete(name)) state.open.add(name);
  if (state.view) render(state.view);
  // Re-rendering replaced the rows: keep the keyboard on the one just toggled.
  rowOf(name)?.querySelector<HTMLElement>("button.disclosure")?.focus();
}

function rowOf(name: string): HTMLElement | undefined {
  return [...$("rows").children].find(
    (t): t is HTMLElement => t instanceof HTMLElement && t.classList.contains("row")
      && t.dataset.name === name,
  );
}

// The opened part under a row: the lines that set it, in reading order, then a list's entries,
// each linked to the line that added it (spec §10).
function renderDetail(row: Row): HTMLTableRowElement {
  const tr = el("tr", undefined, "detail");
  const td = el("td");
  td.colSpan = 4;

  // Its order is said once, above the table; provenance not until a view mixes kinds (M6).
  const stack = el("ol", undefined, "stack");
  stack.append(...row.stack.map((layer, index) => renderLayer(row, layer, index)));
  const isPath = text(row.name) === "PATH";
  if (!isPath) td.append(stack);

  if (row.entries) {
    td.append(el("h3", L("entries-heading")));
    if (isPath) td.append(...renderPathForm());
    const entries = el("ol", undefined, "entries");
    const here = row.entries.filter((entry) => entry.added_here);
    entries.append(...row.entries.map((entry) => {
      const li = renderEntry(entry, stack);
      if (isPath && entry.added_here) li.append(...renderPathButtons(entry, here));
      return li;
    }));
    td.append(entries);
  }
  // PATH's folders come first: they are what can be changed here (spec §10).
  if (isPath) td.append(el("h3", L("path-lines-heading")), stack);
  tr.append(td);
  return tr;
}

function renderLayer(row: Row, layer: StackLayer, index: number): HTMLLIElement {
  const role = layer.role.fact;
  const li = el("li", undefined,
    role === "Decides" ? "decides"
      : role === "Overridden" ? "overridden"
      : role === "AddedTo" ? "added-to"
      : "not-read");
  li.append(el("span", layer.at?.words ?? L("source-unknown"), "place"));
  li.append(said("span", layer.does.words), said("span", layer.role.words, "role"));
  // Why the line may be wrong, except on one that isn't read, whose role says why already,
  // and on the login, whose words do.
  if (layer.setting.doubts_words && !(typeof role === "object") && layer.at?.fact !== "Login") {
    li.append(said("span", layer.setting.doubts_words, "said"));
  }
  if (layer.via.length) {
    li.append(el("span", L("via", { places: layer.via.map((v) => v.words).join(" → ") }), "via"));
  }
  if (hasMoreToShow(layer)) li.append(renderWholeValue(row, layer, `${text(row.name)}#${index}`));
  return li;
}

/** The whole value so far, folded under its line. `key` remembers it is open, since a reveal
 *  or a refresh draws the page again. */
function renderWholeValue(row: Row, layer: StackLayer, key: string): HTMLDetailsElement {
  const details = el("details");
  details.open = state.openValues.has(key);
  details.addEventListener("toggle", () => {
    if (details.open) state.openValues.add(key);
    else state.openValues.delete(key);
  });
  const value = el("span", "", "mono");
  appendValue(value, row.name, layer.setting, asWritten);
  details.append(el("summary", L("whole-value")), value);
  return details;
}

function renderEntry(entry: ListEntry, stack: HTMLOListElement): HTMLLIElement {
  const li = el("li");
  const mark = el("span", entryMark(entry.on_disk?.fact), "mark");
  if (entry.on_disk) {
    mark.title = entry.on_disk.words;
    mark.setAttribute("aria-label", entry.on_disk.words);
  }
  li.append(mark, el("span", entry.shown, "mono"));
  // A ✓ says it all; anything else is said in words too.
  if (entry.on_disk && entry.on_disk.fact !== "Folder") li.append(el("span", entry.on_disk.words, "said"));
  if (entry.unknown) li.append(said("span", entry.unknown, "said"));
  if (entry.duplicate) li.append(el("span", entry.duplicate.words, "badge"));
  if (entry.added_by) {
    const by = entry.added_here ? L("path-added-here") : entry.added_by.words;
    li.append(button(by, L("entry-line-tooltip"), () => {
      markLayer(stack, entry.layer);
    }, "link"));
  }
  return li;
}

// --- Your PATH folders (spec §10): the one thing the window changes ------------------------

function openPathForm(from: RawText | null): void {
  state.pathForm = { from, typed: from === null ? "" : text(from), answer: null, busy: false };
  state.pathSaved = null;
  state.open.add("PATH");
  if (state.view) render(state.view);
  const input = document.querySelector<HTMLInputElement>("#path-folder");
  input?.focus();
  input?.select();
}

function closePathForm(): void {
  state.pathForm = null;
  if (state.view) render(state.view);
  rowOf("PATH")?.querySelector<HTMLElement>("button.small")?.focus();
}

/** Asks for the change the form describes. */
function sendPathForm(form: PathForm, confirmed: boolean): void {
  const edit: PathEdit = form.from === null
    ? { Add: { folder: form.typed } }
    : { Change: { from: form.from, to: form.typed } };
  void changePath(edit, confirmed, form);
}

/** Makes a change. What comes back is shown in `form`, or in a new one for a button that has
 *  none (Remove, the arrows): those have nothing to ask, but can be refused. */
async function changePath(edit: PathEdit, confirmed: boolean, form: PathForm | null): Promise<void> {
  if (form?.busy) return;
  if (form) form.busy = true;
  const asked: AskedPath = { edit, confirmed };
  try {
    const answer = await invoke<PathAnswer>("change_path", { asked });
    if (answer.answer === "Done") {
      state.pathForm = null;
      state.pathSaved = answer;
      // As Refresh does: read again, with what changed marked.
      await request(true);
      return;
    }
    if (form) {
      form.answer = answer;
    } else {
      state.pathForm = null;
      if (answer.answer === "Refused") showError(answer.words);
      return;
    }
    if (state.view) render(state.view);
    document.querySelector<HTMLElement>("#path-form .answer")?.scrollIntoView({ block: "nearest" });
  } catch (error) {
    showError(L("path-error", { error: String(error) }));
  } finally {
    if (form) form.busy = false;
  }
}

function showError(words: string): void {
  say($("error"), words);
  $("error").hidden = false;
}

/** The form, or what became of the last change, or why nothing can be changed here. */
function renderPathForm(): HTMLElement[] {
  if (state.path.why_not !== null) return [said("p", state.path.why_not, "muted")];
  const form = state.pathForm;
  if (!form) return state.pathSaved ? [renderPathSaved(state.pathSaved.use_now)] : [];

  const node = el("form");
  node.id = "path-form";
  const label = el("label", L(form.from === null ? "path-form-add" : "path-form-change"));
  label.htmlFor = "path-folder";
  const input = el("input");
  input.id = "path-folder";
  input.type = "text";
  input.value = form.typed;
  input.placeholder = L("path-form-example");
  input.spellcheck = false;
  input.addEventListener("input", () => {
    form.typed = input.value;
    // What was said is about another folder now.
    if (form.answer) {
      form.answer = null;
      node.querySelector(".answer")?.remove();
      ok.textContent = first;
    }
  });
  const first = L(form.from === null ? "path-do-add" : "path-do-change");
  const asks = form.answer?.answer === "Confirm";
  const ok = el("button", asks ? L("path-do-confirm") : first);
  ok.type = "submit";
  const cancel = button(L("path-cancel"), "", closePathForm, "");
  cancel.type = "button";
  node.addEventListener("submit", (event) => {
    event.preventDefault();
    if (form.typed.trim() !== "") sendPathForm(form, form.answer?.answer === "Confirm");
  });
  node.addEventListener("keydown", (event) => {
    if (event.key === "Escape") closePathForm();
  });
  const line = el("div", undefined, "path-line");
  line.append(input);
  const buttons = el("div", undefined, "path-buttons");
  buttons.append(ok, cancel);
  node.append(label, line);
  // What to read comes before the button that agrees to it.
  if (form.answer) node.append(renderPathAnswer(form.answer));
  node.append(buttons);
  return [node];
}

function renderPathSaved(useNow: string | null): HTMLElement {
  const box = el("div", undefined, "saved");
  box.setAttribute("role", "status");
  box.append(el("p", L("path-saved")));
  if (useNow !== null) box.append(el("p", L("path-use-now")), el("pre", useNow));
  return box;
}

function renderPathAnswer(answer: PathAnswer): HTMLElement {
  const box = el("div", undefined, "answer");
  box.setAttribute("role", "status");
  if (answer.answer === "Refused") {
    box.append(said("p", answer.words));
    if (answer.steps.length > 0) {
      box.append(el("p", L("path-by-hand")));
      const steps = el("ol");
      steps.append(...answer.steps.map((step) => {
        const li = said("li", step.do.words);
        if (step.note) li.append(said("div", step.note, "muted"));
        if (step.copy) li.append(el("pre", text(step.copy.text)));
        return li;
      }));
      box.append(steps);
    }
  } else if (answer.answer === "Confirm") {
    box.append(...answer.warnings.map((words) => said("p", `⚠ ${words}`)));
    const first = answer.first;
    if (first) {
      box.append(
        said("p", first.adds), el("pre", first.line),
        said("p", first.keeps),
        said("p", first.undo), el("pre", first.undo_command),
      );
    }
  }
  return box;
}

/** What can be done with a folder added here. `here`: all of them, in the order searched. */
function renderPathButtons(entry: ListEntry, here: readonly ListEntry[]): HTMLElement[] {
  const parts: HTMLElement[] = [];
  if (state.path.waiting.some((folder) => text(folder) === text(entry.text))) {
    parts.push(el("span", L("path-waiting"), "said"));
  }
  if (state.path.why_not !== null) return parts;
  const folder = entry.text;
  parts.push(
    button(L("path-change"), L("path-change-tooltip"), () => openPathForm(folder)),
    button(L("path-remove"), L("path-remove-tooltip"), () => {
      void changePath({ Remove: { folder } }, false, null);
    }),
  );
  // An arrow only where there is somewhere to go (no false affordances).
  const arrow = (sign: string, tooltip: string, earlier: boolean): HTMLButtonElement => {
    const b = button(sign, L(tooltip), () => {
      void changePath({ Move: { folder, earlier } }, false, null);
    });
    b.setAttribute("aria-label", L(tooltip));
    return b;
  };
  const at = here.indexOf(entry);
  if (at > 0) parts.push(arrow("↑", "path-earlier-tooltip", true));
  if (at < here.length - 1) parts.push(arrow("↓", "path-later-tooltip", false));
  return parts;
}

/** Marks one line of an opened stack and brings it into view. */
function markLayer(stack: HTMLOListElement, index: number): void {
  document.querySelectorAll("li.marked").forEach((li) => li.classList.remove("marked"));
  const li = stack.children[index];
  if (!(li instanceof HTMLElement)) return;
  li.classList.add("marked");
  li.scrollIntoView({ block: "nearest" });
}

/** A problem in a list: its sign and grade, what it is, and where. */
function renderProblem(problem: ProblemEntry, grade: string): HTMLLIElement {
  const li = el("li");
  li.append(el("span", `${sign(problem.grade.fact)} ${grade}`, "grade"));
  if (problem.since) li.append(el("span", ` (${problem.since.words})`, "muted"));
  li.append(said("span", `: ${problem.words} `));
  li.append(el("span", problem.at.map((a) => a.words).join(", "), "muted"));
  return li;
}

function renderProblems(view: FlatView): void {
  const all = problemList(view);
  const notChecked = view.files_not_checked;
  // Shown when something wasn't checked, even with no problems: the heading's "No
  // problems found" then says what it covers (spec §10).
  $("problems-section").hidden = all.length === 0 && notChecked.length === 0;
  $("problems-heading").textContent = L("problems-heading", { summary: view.status.problems });
  $("problems").replaceChildren(...all.map(({ problem, index }) => {
    const li = renderProblem(problem, index === null ? L("fixed") : problem.grade.words);
    // Only where there's a row to show (a signifier only where the action works).
    if (index !== null) li.append(button(L("show-row"), "", () => void showRow(index)));
    return li;
  }));
  // What wasn't checked, folded: each file once, with every way the shell reaches it.
  $("not-checked-section").hidden = notChecked.length === 0;
  $("not-checked-heading").textContent = L("not-checked-heading", { count: notChecked.length });
  $("not-checked").replaceChildren(...notChecked.map((entry) => {
    const li = el("li", entry.file.words);
    const ways = el("ul");
    ways.replaceChildren(...entry.reached.map((way) => el("li", way, "muted")));
    if (entry.reached.length > 0) li.append(ways);
    return li;
  }));
}

// Scrolls to the first row the problem is part of, marks it, and opens its stack at the
// problem's line (spec §10); clears the search first if the search hides that row.
async function showRow(problemIndex: number): Promise<void> {
  const view = state.view;
  const row = view?.rows.find((r) => r.problems.includes(problemIndex));
  const problem = view?.problems[problemIndex];
  if (!row || !problem) return;
  // The row is in By name's table.
  await turnTo("name");
  if (!row.matches) {
    searchBox().value = "";
    state.filter = "";
    await request(false);
  }
  state.open.add(text(row.name));
  if (state.view) render(state.view);
  const tr = rowOf(text(row.name));
  if (!tr) return;
  document.querySelectorAll("tr.shown").forEach((t) => t.classList.remove("shown"));
  tr.classList.add("shown");
  tr.scrollIntoView({ block: "center" });
  const stack = tr.nextElementSibling?.querySelector("ol.stack");
  const index = layerAt(row.stack, problem.at.map((a) => a.fact));
  if (stack instanceof HTMLOListElement && index !== null) markLayer(stack, index);
}

function renderNotes(view: FlatView): void {
  $("notes-section").hidden = view.notes.length === 0;
  $("notes-heading").textContent = L("notes-heading", { count: view.notes.length });
  $("notes").replaceChildren(...view.notes.map((n) => said("li", n.words)));
}

function renderStatus(view: FlatView): void {
  // The time in the desktop's time zone and the user's own date format.
  const time = new Date(view.captured_at * 1000).toLocaleString(undefined, {
    dateStyle: "medium", timeStyle: "short",
  });
  $("status").textContent = statusLine(view.status, L("captured", { time }));
}

// --- Columns: resized by dragging a header's edge, fitted by double-clicking it --------

function applyWidths(): void {
  let total = $("col-marker").getBoundingClientRect().width;
  for (const column of COLUMNS) {
    const width = state.widths[column] ?? DEFAULT_WIDTHS[column];
    $(`col-${column}`).style.width = `${width}px`;
    total += width;
  }
  // Fixed layout needs the table's own width: the columns' sum, scrolling sideways if wider.
  $("table").style.width = `${total}px`;
}

function saveWidths(): void {
  const layout: Layout = { columns: state.widths };
  invoke("save_layout", { layout }).catch(() => {
    // Not worth interrupting for: the columns just start at their defaults next time.
  });
}

// The width that shows a column's longest entry in full, measured off-screen.
function fittingWidth(column: Column): number {
  const index = [...document.querySelectorAll<HTMLElement>("thead th")]
    .findIndex((th) => th.dataset.column === column);
  const measure = el("div", undefined, "measure");
  document.body.append(measure);
  let widest = 0;
  for (const tr of document.querySelectorAll("table tr")) {
    const cell = tr.children[index];
    if (!(cell instanceof HTMLTableCellElement) || cell.colSpan > 1) continue;
    measure.className = `measure ${cell.className}`;
    measure.replaceChildren(...[...cell.childNodes]
      .filter((n) => !(n instanceof Element && n.classList.contains("resizer")))
      .map((n) => n.cloneNode(true)));
    widest = Math.max(widest, measure.scrollWidth);
  }
  measure.remove();
  // Cell padding, and a limit so one long PATH doesn't make the column a mile wide.
  return Math.min(Math.max(widest + 20, 60), 1600);
}

function isColumn(name: string | undefined): name is Column {
  return COLUMNS.some((c) => c === name);
}

function setUpResizers(): void {
  for (const th of document.querySelectorAll<HTMLElement>("th[data-column]")) {
    const column = th.dataset.column;
    const handle = th.querySelector<HTMLElement>(".resizer");
    if (!isColumn(column) || !handle) continue;
    handle.title = L("resize-tooltip");
    handle.addEventListener("pointerdown", (event) => {
      event.preventDefault();
      const startX = event.clientX;
      const startWidth = th.getBoundingClientRect().width;
      handle.setPointerCapture(event.pointerId);
      handle.classList.add("dragging");
      document.body.classList.add("resizing");
      const move = (e: PointerEvent): void => {
        state.widths[column] = Math.max(40, Math.round(startWidth + e.clientX - startX));
        applyWidths();
      };
      const up = (): void => {
        handle.removeEventListener("pointermove", move);
        handle.removeEventListener("pointerup", up);
        handle.classList.remove("dragging");
        document.body.classList.remove("resizing");
        saveWidths();
      };
      handle.addEventListener("pointermove", move);
      handle.addEventListener("pointerup", up);
    });
    handle.addEventListener("dblclick", () => {
      state.widths[column] = fittingWidth(column);
      applyWidths();
      saveWidths();
    });
  }
}

// --- Start ----------------------------------------------------------------------------

async function start(): Promise<void> {
  state.labels = await invoke<Record<string, string>>("labels");
  const layout = await invoke<Layout>("layout");
  state.widths = { ...layout.columns };

  let listError: string | null = null;
  try {
    state.servers = await invoke<readonly string[]>("servers");
  } catch (error) {
    // Shown below, once this computer's settings are: they don't depend on the list.
    listError = String(error);
  }
  computerList().setAttribute("aria-label", L("computer-label"));
  computerList().title = L("computer-label");
  renderComputers();
  computerList().addEventListener("change", () => {
    const chosen = computerList().value;
    if (chosen === ADD) {
      // Still showing the same computer until one is added.
      renderComputers();
      showServerForm(true);
    } else {
      void show(chosen === HERE ? null : chosen);
    }
  });
  $("server-label").textContent = L("server-form");
  serverBox().placeholder = L("server-form-example");
  $("server-add").textContent = L("server-do-add");
  $("server-cancel").textContent = L("server-cancel");
  $("server-cancel").addEventListener("click", () => showServerForm(false));
  $("server-form").addEventListener("submit", (event) => {
    event.preventDefault();
    void addServer();
  });

  $("heading").textContent = L("loading");
  const search = searchBox();
  search.placeholder = L("search-placeholder");
  search.setAttribute("aria-label", L("search-label"));
  $("show-stacks-label").textContent = L("show-stacks");
  $("show-stacks-toggle").title = L("show-stacks-tooltip");
  $("about-toggle").title = L("about-tooltip");
  $("about-toggle").setAttribute("aria-label", L("about-tooltip"));
  $("about").replaceChildren(...ABOUT.map((id) => said("p", L(id))));
  $("about-toggle").addEventListener("click", () => showAbout($("about").hidden !== false));
  $("by").setAttribute("aria-label", L("by-label"));
  for (const by of ["name", "place"] as const) {
    $(`by-${by}`).textContent = L(`by-${by}`);
    $(`by-${by}`).title = L(`by-${by}-tooltip`);
    $(`by-${by}`).addEventListener("click", () => void turnTo(by));
  }
  showStacksBox().addEventListener("change", () => {
    // Every row shown opens, or every row closes; rows hidden by the search are left as they are.
    for (const row of state.view?.rows.filter((r) => r.matches) ?? []) {
      if (showStacksBox().checked) state.open.add(text(row.name));
      else state.open.delete(text(row.name));
    }
    if (state.view) render(state.view);
  });
  $("refresh").textContent = L("refresh");
  $("refresh").title = L("refresh-tooltip");
  $("head-marker").setAttribute("aria-label", L("column-problems"));
  setUpAppAbout();
  $("stack-order").textContent = L("stack-order");
  $("head-name").textContent = L("column-name");
  $("head-value").textContent = L("column-value");
  $("head-set-by").textContent = L("column-set-by");
  applyWidths();
  setUpResizers();

  // Search is a request (spec §4, guard 3): what matches is Rust's answer, asked as you type.
  let searchTimer: number | undefined;
  search.addEventListener("input", () => {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(() => { state.filter = search.value; void request(false); }, 150);
  });
  $("refresh").addEventListener("click", () => void request(true));

  // The desktop's keys (desktop apps keep the desktop's power).
  document.addEventListener("keydown", (event) => {
    // While About is open, the keys are its own (Esc closes it).
    if (document.querySelector("dialog[open]")) return;
    const inSearch = document.activeElement === search;
    // A folder's path has `/` in it: not the key for the search then.
    const typing = document.activeElement instanceof HTMLInputElement
      && document.activeElement.type === "text";
    if ((event.ctrlKey && event.key === "f") || (event.key === "/" && !inSearch && !typing)) {
      event.preventDefault();
      search.focus();
      search.select();
    } else if (event.key === "F5" || (event.ctrlKey && event.key === "r")) {
      event.preventDefault();
      // Not while a server is being connected to, or couldn't be: there is nothing to refresh.
      if (!$("refresh").hidden) void request(true);
    } else if (event.key === "Escape" && inSearch) {
      search.value = "";
      state.filter = "";
      void request(false);
    }
  });

  await request(false);
  if (listError !== null) showError(listError);
}

/** About the app: its texts, and the button at the end of the status line that opens it. */
function setUpAppAbout(): void {
  const parts = ["name", "version", "description", "credit", "copyright", "built-with", "licences", "report", "suggest", "sending", "close"];
  for (const part of parts) $(`app-about-${part}`).textContent = L(`app-about-${part}`);
  const open = $("app-about-open");
  open.textContent = L("app-about-open");
  const error = $("app-about-error");
  open.addEventListener("click", () => {
    error.hidden = true;
    (document.getElementById("app-about") as HTMLDialogElement).showModal();
  });
  const opens = (id: string, about: "Problem" | "Suggestion"): void => {
    $(id).addEventListener("click", () => {
      error.hidden = true;
      invoke("report", { about }).catch((words: unknown) => {
        error.textContent = String(words);
        error.hidden = false;
      });
    });
  };
  opens("app-about-report", "Problem");
  opens("app-about-suggest", "Suggestion");
}

void start();
