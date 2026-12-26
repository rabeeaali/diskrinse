// Junk & caches: everything that can be deleted because something will make
// it again — caches, logs, build data, abandoned simulators. Smart Scan shows the
// four groups as cards; this view is the full list behind them.
// Nothing is deleted without the confirm dialog.

import { call, on } from "../api.js";
import { app } from "../app.js";
import { h, icon, tile, size, sizeText, plural, ago, pathLabel } from "../dom.js";
import { frame, button, iconButton, check, groupState, seg, tag, bar, gate, scanning, actionBar, confirm, reportOutcome, whileCleaning, toast } from "../ui.js";

const GROUPS = [
  { id: "system", label: "System junk", icon: "layers", tone: "coral", blurb: "App caches, logs, old installers" },
  { id: "browsers", label: "Browser caches", icon: "globe", tone: "sky", blurb: "Cached pages and scripts" },
  { id: "xcode", label: "Xcode", icon: "code", tone: "indigo", blurb: "Build data, old simulators" },
  { id: "packages", label: "Package caches", icon: "box", tone: "amber", blurb: "npm, Go, Gradle, Homebrew…" },
];
const ITEMS_SHOWN = 80;

const s = {
  phase: "idle", // idle → scanning → ready ⇄ cleaning
  targets: [],
  selected: new Set(), // item ids
  open: new Set(), // expanded target ids
  filter: "all", // a group id, or all
  freed: 0, // by the last clean, until the next scan
  cleaned: 0, // 0→1 while a clean runs: how much of the selection is gone
  celebrate: false, // the last clean freed something and nobody has cheered yet
  fresh: false,
};

const sum = (list, f) => list.reduce((n, x) => n + f(x), 0);
const total = () => sum(s.targets, (t) => t.size);
const selectedIn = (t) => t.items.filter((i) => s.selected.has(i.id));
const selectedBytes = () => sum(s.targets, (t) => sum(selectedIn(t), (i) => i.size));
const byGroup = (id) => s.targets.filter((t) => t.group === id);
// Targets whose items are simulators, not folders: cleaning them changes the Simulators list.
const SIMULATOR_TARGETS = ["dead-simulators", "stranded-simulators"];

const safeBytes = () => sum(s.targets.filter((t) => t.risk === "safe"), (t) => t.size);

/** One group as Smart Scan shows it. */
function group(id) {
  const targets = byGroup(id);
  const safe = targets.filter((t) => t.risk === "safe");
  const safeItems = safe.flatMap((t) => t.items);
  return {
    bytes: sum(targets, (t) => t.size),
    safe: sum(safe, (t) => t.size),
    review: sum(targets.filter((t) => t.risk !== "safe"), (t) => t.size),
    picked: sum(targets, (t) => sum(selectedIn(t), (i) => i.size)),
    state: groupState(safeItems.filter((i) => s.selected.has(i.id)).length, safeItems.length),
    locked: targets.some((t) => t.locked),
  };
}

/** On: everything safe in the group. Off: nothing from it at all. */
function toggleGroup(id, on) {
  for (const t of byGroup(id)) {
    for (const item of t.items) {
      if (!on) s.selected.delete(item.id);
      else if (t.risk === "safe") s.selected.add(item.id);
    }
  }
  draw();
}

function draw() {
  app.draw("junk");
}

let queued = false;
function drawSoon() {
  if (queued) return;
  queued = true;
  requestAnimationFrame(() => {
    queued = false;
    draw();
  });
}

// ── Scan and clean ──────────────────────────────────────────────────────

async function scan() {
  if (s.phase === "scanning" || s.phase === "cleaning") return;
  Object.assign(s, { phase: "scanning", targets: [], freed: 0 });
  s.selected.clear();
  draw();

  // Targets arrive one by one, so the totals grow while you watch.
  const offTarget = await on("junk:target", (t) => {
    if (s.phase !== "scanning") return;
    s.targets = [...s.targets.filter((x) => x.id !== t.id), t];
    // Smart Scan shows the totals growing; this view's own scanning gate
    // updates itself and must not be rebuilt under the reader.
    if (app.current === "home") drawSoon();
  });
  try {
    adopt(await call("scan_junk"), true);
    s.fresh = true;
    s.phase = "ready";
  } catch (error) {
    s.targets = [];
    s.phase = "idle";
    app.setFigure("junk", 0);
    if (error !== "cancelled") toast(`Scan failed: ${error}`, { alarm: true });
  } finally {
    offTarget();
  }
  draw();
}

function adopt(report, preselect) {
  s.targets = report.targets;
  const ids = (targets) => targets.flatMap((t) => t.items.map((i) => i.id));
  if (preselect) {
    s.selected = new Set(ids(report.targets.filter((t) => t.risk === "safe")));
  } else {
    const alive = new Set(ids(report.targets));
    s.selected = new Set([...s.selected].filter((id) => alive.has(id)));
  }
  app.setFigure("junk", report.total, true);
}

async function clean() {
  const bytes = selectedBytes();
  const ids = [...s.selected];
  if (!ids.length || s.phase !== "ready") return;

  const facts = GROUPS.map((g) => [g.label, group(g.id).picked])
    .filter(([, b]) => b > 0)
    .map(([label, b]) => [label, size(b)]);
  const emptiesTrash = s.targets.some((t) => t.id === "trash" && selectedIn(t).length);
  const simulators = s.targets.some((t) => SIMULATOR_TARGETS.includes(t.id) && selectedIn(t).length);

  const ok = await confirm({
    title: `Delete ${sizeText(bytes)} for good?`,
    text:
      "These are caches, build products and logs. The tools that made them rebuild them when needed. " +
      "This skips the Trash, so it cannot be undone." +
      (emptiesTrash ? " It also empties your Trash." : ""),
    facts,
    action: h("span", {}, "Delete ", size(bytes)),
  });
  if (!ok) return;

  s.phase = "cleaning";
  s.cleaned = 0;
  draw();
  const offProgress = await on("clean:progress", ([done, all]) => {
    s.cleaned = done / all;
    junk.onProgress?.(done, all);
  });
  try {
    const result = await whileCleaning("Cleaning", () => call("clean_junk", { ids }));
    await app.refresh(); // new free space first, so nothing jumps backwards
    s.freed = result.outcome.freed;
    s.celebrate = result.outcome.freed > 0;
    adopt(result.remaining, false);
    reportOutcome(result.outcome);
    if (simulators) app.deleted("junk-simulators");
  } catch (error) {
    toast(`Cleaning failed: ${error}`, { alarm: true });
    await app.refresh();
  } finally {
    offProgress();
  }
  s.cleaned = 0;
  s.phase = "ready";
  draw();
}

function toggle(ids, on) {
  for (const id of ids) on ? s.selected.add(id) : s.selected.delete(id);
  draw();
}

// Simulators deleted in their own view are gone from this list too.
app.onDeleted((what) => {
  if (what === "simulators" && s.phase === "ready") scan();
});

// ── List ────────────────────────────────────────────────────────────────

function ledger(groups) {
  const biggest = Math.max(1, ...s.targets.map((t) => t.size));
  const fresh = s.fresh;
  s.fresh = false;

  return groups.map((g) => {
    const targets = byGroup(g.id).sort((a, b) => b.size - a.size);
    if (!targets.length) return null;
    return [
      h(
        "div",
        { class: "group-head" },
        h("div", { class: "lead" }, tile(g.icon, g.tone), h("span", { class: "eyebrow" }, g.label)),
        size(sum(targets, (t) => t.size)),
      ),
      h(
        "div",
        { class: "rows" + (fresh ? " is-fresh" : "") },
        targets.map((t) => targetRow(t, biggest)),
      ),
    ];
  });
}

function targetRow(t, biggest) {
  const chosen = selectedIn(t);
  const open = s.open.has(t.id);
  const busy = s.phase !== "ready";
  const empty = t.items.length === 0;

  const row = h(
    "div",
    {
      class: "row ledger-row" + (open ? " is-open" : "") + (empty ? " is-locked" : "") + (chosen.length ? " is-on" : ""),
      onClick: () => {
        if (empty) return call("open_privacy_settings");
        open ? s.open.delete(t.id) : s.open.add(t.id);
        draw();
      },
    },
    empty
      ? h("span", { class: "lock" }, icon("lock"))
      : check(groupState(chosen.length, t.items.length), (on) => toggle(t.items.map((i) => i.id), on), {
          label: t.title,
          key: "t-" + t.id,
          disabled: busy,
        }),
    h(
      "div",
      { class: "lead clip" },
      h("span", { class: "name clip" }, t.title),
      t.risk === "review" && !empty && tag("Review", "review"),
    ),
    h("span", { class: "meta clip" }, empty ? "Needs Full Disk Access to measure" : t.blurb),
    empty ? h("span") : bar(t.size / biggest, chosen.length > 0),
    empty ? h("span") : size(t.size),
    empty ? h("span") : h("span", { class: "chev" }, icon("chevron", 14)),
  );
  if (!open || empty) return row;

  const shown = t.items.slice(0, ITEMS_SHOWN);
  return h(
    "div",
    { class: "ledger-open" },
    row,
    h(
      "div",
      { class: "items" },
      shown.map((item) =>
        h(
          "label",
          { class: "row item-row" },
          check(s.selected.has(item.id), (on) => toggle([item.id], on), {
            label: item.label,
            key: "i-" + item.id,
            disabled: busy,
          }),
          h("span", { class: "mono clip" }, item.label),
          pathLabel(item.path, app.home),
          h("span", { class: "meta" }, item.modified ? ago(item.modified) : ""),
          h("div", { class: "hover-tools" }, iconButton("reveal", "Show in Finder", () => call("reveal", { path: item.path }))),
          size(item.size),
        ),
      ),
      t.items.length > ITEMS_SHOWN &&
        h("p", { class: "more meta" }, `and ${plural(t.items.length - ITEMS_SHOWN, "smaller item")}, included with the rest`),
    ),
  );
}

// ── View ────────────────────────────────────────────────────────────────

function render(root) {
  const picked = selectedBytes();
  const found = total();
  const present = GROUPS.filter((g) => byGroup(g.id).length);
  const filter = present.some((g) => g.id === s.filter) ? s.filter : "all";
  const shown = filter === "all" ? present : present.filter((g) => g.id === filter);
  const safeIds = s.targets.filter((t) => t.risk === "safe").flatMap((t) => t.items.map((i) => i.id));
  const allSafeOn = safeIds.every((id) => s.selected.has(id));

  let body;
  if (s.phase === "scanning") {
    body = scanning({
      kind: "junk",
      title: "Looking for junk…",
      text: "Caches, logs, build data and simulators nobody has opened in months.",
      unit: "items",
    });
  } else if (s.phase === "idle") {
    body = gate({
      title: "Space that comes back by itself",
      text:
        "Caches, logs and build data are made again by the apps that need them, so removing them costs nothing but a slower first launch. " +
        "Anything that might matter to you is marked Review and left unticked.",
      action: button("Find junk", { kind: "primary", large: true, onClick: scan }),
    });
  } else if (!s.targets.length || found === 0) {
    body = gate({ title: "Nothing to clean", text: "No caches, logs or build data worth removing. This Mac is tidy." });
  } else {
    body = [
      h(
        "div",
        { class: "strip" },
        seg(
          [{ id: "all", label: "All" }, ...present.map((g) => ({ id: g.id, label: g.label }))],
          filter,
          (id) => {
            s.filter = id;
            draw();
          },
          "Group",
        ),
        !allSafeOn &&
          button("Select everything safe", { onClick: () => toggle(safeIds, true), disabled: s.phase !== "ready" }),
      ),
      !app.fullDiskAccess &&
        h(
          "div",
          { class: "notice" },
          icon("lock"),
          h(
            "p",
            {},
            h("strong", {}, "Full Disk Access is off. "),
            "The Trash, Safari’s cache, Mail downloads and device backups can’t be measured without it. Turn it on for DiskRinse, then reopen the app.",
          ),
          button("Open Settings", { onClick: () => call("open_privacy_settings") }),
        ),
      h("div", { class: "ledger" }, ledger(shown)),
    ];
  }

  frame(root, {
    title: "Junk & caches",
    sub: s.phase === "ready" && found > 0 ? `${sizeText(found)} found · ${sizeText(picked)} selected` : null,
    tools: s.phase === "ready" && [button([icon("refresh", 14), "Scan again"], { kind: "quiet", onClick: scan })],
    body,
    bar:
      (s.selected.size > 0 || s.phase === "cleaning") &&
      s.phase !== "scanning" &&
      actionBar({
        bytes: picked,
        items: s.selected.size,
        noun: "item",
        note: "deleted for good",
        action:
          s.phase === "cleaning"
            ? h("button", { class: "btn btn-lg", disabled: true, "data-cleaning": "" }, "Cleaning…")
            : [
                button("Clear selection", { kind: "quiet", onClick: () => toggle([...s.selected], false) }),
                button(h("span", {}, "Clean ", size(picked)), { kind: "primary", large: true, onClick: clean }),
              ],
      }),
  });
}

/** What Smart Scan needs from here. */
export const junk = {
  s,
  GROUPS,
  scan,
  clean,
  total,
  safeBytes,
  selectedBytes,
  group,
  toggleGroup,
  /** Set by Smart Scan to follow a clean item by item. */
  onProgress: null,
};

export default { id: "junk", label: "Junk & caches", icon: "sparkles", tone: "coral", render };
