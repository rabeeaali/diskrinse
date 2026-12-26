// Large files: the biggest single files in the home folder.

import { call } from "../api.js";
import { app } from "../app.js";
import { h, icon, size, sizeText, plural, ago, parentOf, pathLabel } from "../dom.js";
import { frame, button, iconButton, check, seg, tag, gate, scanning, actionBar, confirm, reportOutcome, whileCleaning, toast } from "../ui.js";

const MB = 1e6;
const FLOOR = 100 * MB;
const PAGE = 200;

export const KINDS = {
  video: "Video",
  audio: "Audio",
  image: "Images",
  archive: "Archives",
  "disk-image": "Disk images",
  installer: "Installers",
  vm: "Virtual machines",
  document: "Documents",
  database: "Databases",
  library: "Libraries",
  build: "Build files",
  model: "ML models",
  other: "Other",
};

const s = {
  phase: "idle", // idle → scanning → ready ⇄ trashing
  files: [],
  selected: new Set(), // paths
  min: FLOOR,
  kind: "all",
  shown: PAGE,
  fresh: false,
};

const sum = (list) => list.reduce((n, f) => n + f.size, 0);

function draw() {
  app.draw("large");
}

async function scan() {
  if (s.phase === "scanning" || s.phase === "trashing") return;
  s.phase = "scanning";
  s.selected.clear();
  draw();
  try {
    s.files = await call("scan_large", { minSize: FLOOR });
    Object.assign(s, { phase: "ready", fresh: true, shown: PAGE, kind: "all" });
    app.setFigure("large", sum(s.files));
  } catch (error) {
    s.phase = s.files.length ? "ready" : "idle";
    if (error !== "cancelled") toast(`Scan failed: ${error}`, { alarm: true });
  }
  draw();
}

async function trash() {
  const chosen = s.files.filter((f) => s.selected.has(f.path));
  const ok = await confirm({
    title: `Move ${plural(chosen.length, "file")} to the Trash?`,
    text: "They wait in the Trash, so you can still put them back. The space is returned when you empty it.",
    facts: [["Total", size(sum(chosen))]],
    action: "Move to Trash",
    kind: "primary",
  });
  if (!ok) return;

  s.phase = "trashing";
  draw();
  try {
    const outcome = await whileCleaning("Moving", () => call("trash_paths", { paths: chosen.map((f) => f.path) }));
    const failed = new Set(outcome.failures.map((f) => f.path));
    const gone = new Set(chosen.map((f) => f.path).filter((p) => !failed.has(p)));
    s.files = s.files.filter((f) => !gone.has(f.path));
    s.selected = new Set([...s.selected].filter((p) => !gone.has(p)));
    app.setFigure("large", sum(s.files));
    reportOutcome(outcome, "Moved to Trash");
  } catch (error) {
    toast(`Could not move files: ${error}`, { alarm: true });
  }
  s.phase = "ready";
  await app.refresh();
  draw();
}

function toggle(path, on) {
  on ? s.selected.add(path) : s.selected.delete(path);
  draw();
}

function render(root) {
  const bySize = s.files.filter((f) => f.size >= s.min);
  const kinds = [...new Set(bySize.map((f) => f.kind))].sort((a, b) => sum(bySize.filter((f) => f.kind === b)) - sum(bySize.filter((f) => f.kind === a)));
  const kind = kinds.includes(s.kind) ? s.kind : "all";
  const visible = kind === "all" ? bySize : bySize.filter((f) => f.kind === kind);
  const chosen = s.files.filter((f) => s.selected.has(f.path));
  const busy = s.phase !== "ready";

  let body;
  if (s.phase === "scanning") {
    body = scanning({ kind: "large", title: "Weighing every file in your home folder…", unit: "entries" });
  } else if (s.phase === "idle") {
    body = gate({
      title: "A handful of files usually holds most of the space",
      text:
        "DiskRinse lists every file over 100 MB in your home folder — old videos, disk images, virtual machines, forgotten downloads. " +
        "Caches and iCloud Drive are left out. Nothing is selected for you: these are your files.",
      action: button("Find large files", { kind: "primary", large: true, onClick: scan }),
    });
  } else if (!s.files.length) {
    body = gate({ title: "No files over 100 MB", text: "Nothing large is hiding in your home folder." });
  } else {
    const fresh = s.fresh;
    s.fresh = false;
    body = [
      h(
        "div",
        { class: "strip" },
        seg(
          [{ id: "all", label: "All" }, ...kinds.slice(0, 6).map((k) => ({ id: k, label: KINDS[k] || k }))],
          kind,
          (id) => {
            s.kind = id;
            s.shown = PAGE;
            draw();
          },
          "Kind",
        ),
        seg(
          [
            { id: FLOOR, label: "100 MB+" },
            { id: 500 * MB, label: "500 MB+" },
            { id: 1000 * MB, label: "1 GB+" },
          ],
          s.min,
          (id) => {
            s.min = id;
            s.shown = PAGE;
            draw();
          },
          "Minimum size",
        ),
      ),
      h(
        "div",
        { class: "rows" + (fresh ? " is-fresh" : "") },
        visible.slice(0, s.shown).map((f) =>
          h(
            "label",
            { class: "row file-row" + (s.selected.has(f.path) ? " is-on" : "") },
            check(s.selected.has(f.path), (on) => toggle(f.path, on), { label: f.name, key: "f-" + f.path, disabled: busy }),
            h(
              "div",
              { class: "clip" },
              h("div", { class: "name clip" }, f.name),
              pathLabel(parentOf(f.path), app.home),
            ),
            tag(f.package ? "Package" : KINDS[f.kind] || "Other"),
            h("span", { class: "meta" }, `Changed ${ago(f.modified)}`),
            h("div", { class: "hover-tools" }, iconButton("reveal", "Show in Finder", () => call("reveal", { path: f.path }))),
            size(f.size),
          ),
        ),
      ),
      visible.length > s.shown &&
        h(
          "div",
          { class: "more" },
          button(`Show ${Math.min(PAGE, visible.length - s.shown)} more`, {
            onClick: () => {
              s.shown += PAGE;
              draw();
            },
          }),
        ),
      !visible.length && h("p", { class: "hint" }, "No files match these filters."),
    ];
  }

  frame(root, {
    title: "Large files",
    sub: s.files.length ? `${plural(visible.length, "file")} · ${sizeText(sum(visible))}` : null,
    tools: s.phase === "ready" && [button([icon("refresh", 14), "Scan again"], { kind: "quiet", onClick: scan })],
    body,
    bar:
      chosen.length > 0 &&
      actionBar({
        bytes: sum(chosen),
        items: chosen.length,
        noun: "file",
        note: "recoverable from the Trash",
        action:
          s.phase === "trashing"
            ? h("button", { class: "btn btn-lg", disabled: true, "data-cleaning": "" }, "Moving…")
            : [
                button("Clear selection", { kind: "quiet", onClick: () => { s.selected.clear(); draw(); } }),
                button([icon("trash", 14), "Move to Trash"], { kind: "primary", large: true, onClick: trash }),
              ],
      }),
  });
}

/** What Smart Scan needs from here. */
export const files = { s, scan };

export default { id: "large", label: "Large files", icon: "file", tone: "amber", render };
