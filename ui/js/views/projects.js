// Project builds: node_modules, target, Pods… grouped by project, with how
// long each project has sat untouched.

import { call } from "../api.js";
import { app } from "../app.js";
import { h, icon, size, sizeText, plural, ago, daysSince, tildify, pathLabel } from "../dom.js";
import { frame, button, iconButton, check, groupState, bar, gate, scanning, actionBar, confirm, reportOutcome, whileCleaning, toast } from "../ui.js";

const s = {
  phase: "idle", // idle → scanning → ready ⇄ cleaning
  projects: [],
  selected: new Set(), // artifact ids
  fresh: false,
};

const sum = (list, f) => list.reduce((n, x) => n + f(x), 0);
const artifacts = () => s.projects.flatMap((p) => p.artifacts);

function draw() {
  app.draw("projects");
}

function adopt(projects) {
  s.projects = projects;
  const alive = new Set(artifacts().map((a) => a.id));
  s.selected = new Set([...s.selected].filter((id) => alive.has(id)));
  app.setFigure("projects", sum(projects, (p) => p.size));
}

async function scan() {
  if (s.phase === "scanning" || s.phase === "cleaning") return;
  s.phase = "scanning";
  s.selected.clear();
  draw();
  try {
    adopt(await call("scan_projects"));
    s.fresh = true;
    s.phase = "ready";
  } catch (error) {
    s.phase = s.projects.length ? "ready" : "idle";
    if (error !== "cancelled") toast(`Scan failed: ${error}`, { alarm: true });
  }
  draw();
}

async function clean() {
  const chosen = artifacts().filter((a) => s.selected.has(a.id));
  const bytes = sum(chosen, (a) => a.size);
  const projects = s.projects.filter((p) => p.artifacts.some((a) => s.selected.has(a.id))).length;
  const ok = await confirm({
    title: `Delete build output in ${plural(projects, "project")}?`,
    text:
      "Only generated folders are removed — your source files stay exactly as they are. " +
      "Each project rebuilds or reinstalls them the next time you work on it (npm install, cargo build, pod install…).",
    facts: [
      ["Folders", h("span", { class: "fig" }, String(chosen.length))],
      ["Space returned", size(bytes)],
    ],
    action: h("span", {}, "Delete ", size(bytes)),
  });
  if (!ok) return;

  s.phase = "cleaning";
  draw();
  try {
    const result = await whileCleaning("Deleting", () => call("clean_projects", { ids: chosen.map((a) => a.id) }));
    adopt(result.remaining);
    reportOutcome(result.outcome);
  } catch (error) {
    toast(`Deleting failed: ${error}`, { alarm: true });
  }
  s.phase = "ready";
  await app.refresh();
  draw();
}

function toggle(ids, on) {
  for (const id of ids) on ? s.selected.add(id) : s.selected.delete(id);
  draw();
}

/** Select exactly the projects untouched for at least `days`. */
function pickOlderThan(days) {
  s.selected = new Set(
    s.projects.filter((p) => daysSince(p.lastTouched) >= days).flatMap((p) => p.artifacts.map((a) => a.id)),
  );
  draw();
}

function list() {
  const biggest = Math.max(1, ...s.projects.map((p) => p.size));
  const busy = s.phase !== "ready";
  const fresh = s.fresh;
  s.fresh = false;

  return h(
    "div",
    { class: "rows" + (fresh ? " is-fresh" : "") },
    s.projects.map((p) => {
      const ids = p.artifacts.map((a) => a.id);
      const picked = ids.filter((id) => s.selected.has(id)).length;
      return h(
        "label",
        { class: "row project-row" + (picked ? " is-on" : "") },
        check(groupState(picked, ids.length), (on) => toggle(ids, on), { label: p.name, key: "p-" + p.path, disabled: busy }),
        h(
          "div",
          { class: "clip" },
          h("div", { class: "name clip" }, p.name),
          pathLabel(p.path, app.home),
        ),
        h(
          "div",
          { class: "chips clip" },
          p.artifacts.map((a) =>
            h(
              "span",
              { class: "chip" + (s.selected.has(a.id) ? " is-on" : ""), title: `${a.tool} · ${tildify(a.path, app.home)}` },
              h("span", { class: "mono" }, a.dir),
              size(a.size),
            ),
          ),
        ),
        h("span", { class: "meta" }, ago(p.lastTouched)),
        h("div", { class: "hover-tools" }, iconButton("reveal", "Show in Finder", () => call("reveal", { path: p.path }))),
        bar(p.size / biggest, picked > 0),
        size(p.size),
      );
    }),
  );
}

function render(root) {
  const chosen = artifacts().filter((a) => s.selected.has(a.id));
  const older = (days) => s.projects.filter((p) => daysSince(p.lastTouched) >= days).length;

  let body;
  if (s.phase === "scanning") {
    body = scanning({
      kind: "projects",
      title: "Looking through your projects…",
      text: "Finding dependency and build folders next to the files that prove what made them.",
      unit: "entries",
    });
  } else if (s.phase === "idle") {
    body = gate({
      title: "Build output piles up in every project you’ve ever opened",
      text:
        "DiskRinse finds node_modules, Cargo target, Pods, vendor, .next and similar folders across your home folder — " +
        "but only where a package.json, Cargo.toml, Podfile or composer.json beside them confirms what they are. " +
        "macOS may ask to let DiskRinse read Desktop, Documents and Downloads.",
      action: button("Find project builds", { kind: "primary", large: true, onClick: scan }),
    });
  } else if (!s.projects.length) {
    body = gate({ title: "No build output found", text: "None of your projects are carrying generated folders right now." });
  } else {
    body = [
      h(
        "div",
        { class: "strip" },
        h(
          "div",
          { class: "picks" },
          h("span", { class: "hint" }, "Select projects untouched for"),
          [30, 90, 365].map((days) =>
            button([days === 365 ? "1 year" : `${days} days`, h("span", { class: "count" }, String(older(days)))], {
              onClick: () => pickOlderThan(days),
              disabled: s.phase !== "ready" || older(days) === 0,
            }),
          ),
          button("All", { kind: "quiet", onClick: () => pickOlderThan(0), disabled: s.phase !== "ready" }),
        ),
      ),
      list(),
    ];
  }

  frame(root, {
    title: "Project builds",
    sub: s.projects.length
      ? `${plural(s.projects.length, "project")} · ${sizeText(sum(s.projects, (p) => p.size))} of generated folders`
      : null,
    tools: s.phase === "ready" && [button([icon("refresh", 14), "Scan again"], { kind: "quiet", onClick: scan })],
    body,
    bar:
      chosen.length > 0 &&
      actionBar({
        bytes: sum(chosen, (a) => a.size),
        items: chosen.length,
        noun: "folder",
        note: "sources are never touched",
        action:
          s.phase === "cleaning"
            ? h("button", { class: "btn btn-lg", disabled: true, "data-cleaning": "" }, "Deleting…")
            : [
                button("Clear selection", { kind: "quiet", onClick: () => toggle([...s.selected], false) }),
                button(h("span", {}, "Delete ", size(sum(chosen, (a) => a.size))), { kind: "danger", large: true, onClick: clean }),
              ],
      }),
  });
}

/** What Smart Scan needs from here. */
export const builds = { s, scan };

export default { id: "projects", label: "Project builds", icon: "cube", tone: "green", render };
