// Duplicates: sets of byte-identical files. One copy of each always stays.

import { call, on } from "../api.js";
import { app } from "../app.js";
import { h, icon, size, sizeText, plural, ago, tildify, parentOf } from "../dom.js";
import { frame, button, iconButton, check, tag, gate, scanning, actionBar, confirm, reportOutcome, whileCleaning, toast } from "../ui.js";
import { KINDS } from "./large.js";

const MIN_SIZE = 1e6;
const PAGE = 60;
const STAGES = {
  listing: "Listing your files…",
  comparing: "Comparing files of the same size…",
  verifying: "Checking candidates byte for byte…",
};

const s = {
  phase: "idle", // idle → scanning → ready ⇄ trashing
  groups: [],
  selected: new Set(), // paths
  shown: PAGE,
  fresh: false,
  stage: "listing", // which pass a running scan is on
};

const wasted = () => s.groups.reduce((n, g) => n + g.wasted, 0);
const pickedIn = (g) => g.files.filter((f) => s.selected.has(f.path));
const pickedBytes = () => s.groups.reduce((n, g) => n + pickedIn(g).length * g.size, 0);

function draw() {
  app.draw("duplicates");
}

on("scan:stage", ([kind, stage]) => {
  if (kind !== "duplicates") return;
  s.stage = stage;
  const title = document.querySelector('.gate[data-scan="duplicates"] h2');
  if (title) title.textContent = STAGES[stage] || title.textContent;
  if (app.current === "home") app.redraw();
});

async function scan() {
  if (s.phase === "scanning" || s.phase === "trashing") return;
  s.stage = "listing";
  s.phase = "scanning";
  s.selected.clear();
  draw();
  try {
    s.groups = await call("scan_duplicates", { minSize: MIN_SIZE });
    Object.assign(s, { phase: "ready", fresh: true, shown: PAGE });
    app.setFigure("duplicates", wasted());
  } catch (error) {
    s.phase = s.groups.length ? "ready" : "idle";
    if (error !== "cancelled") toast(`Scan failed: ${error}`, { alarm: true });
  }
  draw();
}

function toggle(group, path, on) {
  if (on && pickedIn(group).length === group.files.length - 1) {
    toast("One copy of each file always stays", { detail: "Untick another copy first if you’d rather keep this one." });
    draw();
    return;
  }
  on ? s.selected.add(path) : s.selected.delete(path);
  draw();
}

/** Select every copy except one per set. Files arrive oldest first. */
function keepOnly(which) {
  s.selected = new Set(
    s.groups.flatMap((g) => {
      const keep = which === "oldest" ? 0 : g.files.length - 1;
      return g.files.filter((_, i) => i !== keep).map((f) => f.path);
    }),
  );
  draw();
}

async function trash() {
  const paths = [...s.selected];
  const ok = await confirm({
    title: `Move ${plural(paths.length, "duplicate")} to the Trash?`,
    text: "An identical copy of every one of these files stays where it is. The space is returned when you empty the Trash.",
    facts: [["Total", size(pickedBytes())]],
    action: "Move to Trash",
    kind: "primary",
  });
  if (!ok) return;

  s.phase = "trashing";
  draw();
  try {
    const outcome = await whileCleaning("Moving", () => call("trash_paths", { paths }));
    const failed = new Set(outcome.failures.map((f) => f.path));
    const gone = new Set(paths.filter((p) => !failed.has(p)));
    s.groups = s.groups
      .map((g) => {
        const files = g.files.filter((f) => !gone.has(f.path));
        return { ...g, files, wasted: g.size * (files.length - 1) };
      })
      .filter((g) => g.files.length > 1);
    s.selected = new Set([...s.selected].filter((p) => !gone.has(p)));
    app.setFigure("duplicates", wasted());
    reportOutcome(outcome, "Moved to Trash");
  } catch (error) {
    toast(`Could not move files: ${error}`, { alarm: true });
  }
  s.phase = "ready";
  await app.refresh();
  draw();
}

function groupBlock(g) {
  const picked = pickedIn(g);
  const busy = s.phase !== "ready";
  return h(
    "section",
    { class: "dup" },
    h(
      "div",
      { class: "dup-head" },
      h(
        "div",
        { class: "lead clip" },
        h("span", { class: "name clip" }, g.files[0].name),
        tag(KINDS[g.kind] || "Other"),
        h("span", { class: "meta" }, `${g.files.length} copies · ${sizeText(g.size)} each`),
      ),
      size(g.wasted),
    ),
    g.files.map((f) => {
      const on = s.selected.has(f.path);
      const keeper = !on && picked.length === g.files.length - 1;
      return h(
        "label",
        { class: "row dup-row" + (on ? " is-on" : "") },
        check(on, (v) => toggle(g, f.path, v), { label: f.path, key: "d-" + f.path, disabled: busy }),
        h(
          "div",
          { class: "clip" },
          h("span", { class: "mono meta clip" }, tildify(parentOf(f.path), app.home) + "/"),
          h("span", { class: "mono" }, f.name),
        ),
        keeper ? tag("Stays", "live") : h("span"),
        h("span", { class: "meta" }, `Changed ${ago(f.modified)}`),
        h("div", { class: "hover-tools" }, iconButton("reveal", "Show in Finder", () => call("reveal", { path: f.path }))),
      );
    }),
  );
}

function render(root) {
  let body;
  if (s.phase === "scanning") {
    body = scanning({
      kind: "duplicates",
      title: STAGES[s.stage] || STAGES.listing,
      text: "Files are only reported as duplicates when every byte matches.",
      unit: "files",
    });
  } else if (s.phase === "idle") {
    body = gate({
      title: "The same file, saved twice",
      text:
        "Downloads fetched again, exports copied between folders, photos imported more than once. " +
        "DiskRinse compares files over 1 MB by content, not by name, and always leaves one copy in place.",
      action: button("Find duplicates", { kind: "primary", large: true, onClick: scan }),
    });
  } else if (!s.groups.length) {
    body = gate({ title: "No duplicates", text: "Every file over 1 MB in your home folder is one of a kind." });
  } else {
    const fresh = s.fresh;
    s.fresh = false;
    body = [
      h(
        "div",
        { class: "strip" },
        h(
          "div",
          { class: "picks" },
          h("span", { class: "hint" }, "In every set, keep only the"),
          button("Oldest copy", { onClick: () => keepOnly("oldest"), disabled: s.phase !== "ready" }),
          button("Newest copy", { onClick: () => keepOnly("newest"), disabled: s.phase !== "ready" }),
        ),
      ),
      h("div", { class: "rows dups" + (fresh ? " is-fresh" : "") }, s.groups.slice(0, s.shown).map(groupBlock)),
      s.groups.length > s.shown &&
        h(
          "div",
          { class: "more" },
          button(`Show ${Math.min(PAGE, s.groups.length - s.shown)} more sets`, {
            onClick: () => {
              s.shown += PAGE;
              draw();
            },
          }),
        ),
    ];
  }

  frame(root, {
    title: "Duplicates",
    sub: s.groups.length ? `${plural(s.groups.length, "set")} · ${sizeText(wasted())} held by extra copies` : null,
    tools: s.phase === "ready" && [button([icon("refresh", 14), "Scan again"], { kind: "quiet", onClick: scan })],
    body,
    bar:
      s.selected.size > 0 &&
      actionBar({
        bytes: pickedBytes(),
        items: s.selected.size,
        noun: "copy",
        nouns: "copies",
        note: "one of each stays",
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
export const dupes = { s, scan, STAGES };

export default { id: "duplicates", label: "Duplicates", icon: "copies", tone: "sky", render };
