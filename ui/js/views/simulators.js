// Simulators: every Xcode simulator device, with the dead ones called out.

import { call } from "../api.js";
import { app } from "../app.js";
import { h, icon, size, sizeText, plural, ago, daysSince } from "../dom.js";
import { frame, button, iconButton, check, groupState, seg, tag, bar, gate, actionBar, confirm, reportOutcome, whileCleaning, toast } from "../ui.js";

const STALE_DAYS = 90;

const s = {
  phase: "idle", // idle → loading → ready ⇄ deleting
  xcode: true,
  devices: [],
  selected: new Set(), // udids
  filter: "all",
  fresh: false,
};

const sum = (list) => list.reduce((n, d) => n + d.size, 0);
const isStale = (d) => daysSince(d.lastUsed) > STALE_DAYS;
// Can't boot and untouched for months: what a junk clean treats as safe to drop (the core's rule).
// One that can't boot but was used lately only lacks its runtime, and comes back when that is installed.
const isAbandoned = (d) => !d.available && isStale(d);
const FILTERS = {
  all: () => true,
  dead: (d) => !d.available,
  stale: isStale,
};

function draw() {
  app.draw("simulators");
}

function adopt(result) {
  s.xcode = result.xcode;
  s.devices = result.devices;
  const alive = new Set(result.devices.map((d) => d.udid));
  s.selected = new Set([...s.selected].filter((id) => alive.has(id)));
  app.setFigure("simulators", sum(s.devices));
}

async function load() {
  if (s.phase === "loading" || s.phase === "deleting") return;
  s.phase = "loading";
  draw();
  try {
    adopt(await call("list_simulators"));
    s.fresh = true;
  } catch (error) {
    toast(`Could not list simulators: ${error}`, { alarm: true });
  }
  s.phase = "ready";
  draw();
}

async function remove() {
  const chosen = s.devices.filter((d) => s.selected.has(d.udid));
  const bytes = sum(chosen);
  const booted = chosen.filter((d) => d.state === "Booted").length;
  const ok = await confirm({
    title: `Delete ${plural(chosen.length, "simulator")}?`,
    text:
      "Each one is erased along with the apps and data installed in it. Xcode can create a fresh simulator of any type whenever you need it." +
      (booted ? ` ${plural(booted, "running simulator")} will be shut down first.` : ""),
    facts: [["Space returned", size(bytes)]],
    action: h("span", {}, "Delete ", size(bytes)),
  });
  if (!ok) return;

  s.phase = "deleting";
  draw();
  try {
    const result = await whileCleaning("Deleting", () => call("delete_simulators", { udids: chosen.map((d) => d.udid) }));
    adopt(result.remaining);
    reportOutcome(result.outcome);
    app.deleted("simulators");
  } catch (error) {
    toast(`Deleting failed: ${error}`, { alarm: true });
  }
  s.phase = "ready";
  await app.refresh();
  draw();
}

// A junk clean that removed dead simulators leaves this list out of date.
app.onDeleted((what) => {
  if (what === "junk-simulators" && s.phase === "ready") load();
});

function toggle(udids, on) {
  for (const id of udids) on ? s.selected.add(id) : s.selected.delete(id);
  draw();
}

function list(visible) {
  const biggest = Math.max(1, ...s.devices.map((d) => d.size));
  const runtimes = new Map();
  for (const d of visible) {
    if (!runtimes.has(d.runtime)) runtimes.set(d.runtime, []);
    runtimes.get(d.runtime).push(d);
  }
  const groups = [...runtimes.entries()].sort((a, b) => sum(b[1]) - sum(a[1]));
  const busy = s.phase !== "ready";
  const fresh = s.fresh;
  s.fresh = false;

  return groups.map(([runtime, devices]) => {
    const ids = devices.map((d) => d.udid);
    const picked = ids.filter((id) => s.selected.has(id)).length;
    const dead = devices.every((d) => !d.available);
    return [
      h(
        "div",
        { class: "group-head" },
        h(
          "div",
          { class: "lead" },
          check(groupState(picked, ids.length), (on) => toggle(ids, on), { label: runtime, key: "rt-" + runtime, disabled: busy }),
          h("span", { class: "eyebrow" }, runtime),
          dead && tag("Runtime not installed", "alarm"),
        ),
        size(sum(devices)),
      ),
      h(
        "div",
        { class: "rows" + (fresh ? " is-fresh" : "") },
        devices.map((d) =>
          h(
            "label",
            { class: "row sim-row" + (s.selected.has(d.udid) ? " is-on" : "") },
            check(s.selected.has(d.udid), (on) => toggle([d.udid], on), { label: d.name, key: "sim-" + d.udid, disabled: busy }),
            h(
              "div",
              { class: "lead clip" },
              h("span", { class: "name clip" }, d.name),
              d.state === "Booted" && tag("Running", "live"),
              isStale(d) && tag("Unused", "review"),
            ),
            h("span", { class: "meta" }, d.lastUsed ? `Used ${ago(d.lastUsed)}` : "Never booted"),
            h("div", { class: "hover-tools" }, iconButton("reveal", "Show in Finder", () => call("reveal", { path: d.path }))),
            bar(d.size / biggest, isAbandoned(d)),
            size(d.size),
          ),
        ),
      ),
    ];
  });
}

function render(root) {
  if (s.phase === "idle") load();

  const counts = Object.fromEntries(Object.entries(FILTERS).map(([id, test]) => [id, s.devices.filter(test).length]));
  const visible = s.devices.filter(FILTERS[s.filter]);
  const chosen = s.devices.filter((d) => s.selected.has(d.udid));
  const abandoned = s.devices.filter(isAbandoned);

  let body;
  if (s.phase === "loading" || s.phase === "idle") {
    body = gate({ title: "Asking Xcode for its simulators…", text: "This takes a second or two." });
  } else if (!s.xcode) {
    body = gate({
      title: "Xcode isn’t set up on this Mac",
      text: "Simulators are listed through Xcode’s command-line tools. Install Xcode, open it once, and come back.",
    });
  } else if (!s.devices.length) {
    body = gate({ title: "No simulators", text: "Nothing here is taking up space." });
  } else {
    body = [
      h(
        "div",
        { class: "strip" },
        seg(
          [
            { id: "all", label: "All", count: counts.all },
            { id: "dead", label: "Can’t boot", count: counts.dead },
            { id: "stale", label: `Unused ${STALE_DAYS}+ days`, count: counts.stale },
          ],
          s.filter,
          (id) => {
            s.filter = id;
            draw();
          },
          "Show",
        ),
        abandoned.length > 0 &&
          abandoned.some((d) => !s.selected.has(d.udid)) &&
          button(["Select ", String(abandoned.length), " unused that can’t boot"], {
            onClick: () => toggle(abandoned.map((d) => d.udid), true),
            disabled: s.phase !== "ready",
          }),
      ),
      visible.length ? list(visible) : h("p", { class: "strip hint" }, "No simulators match this filter."),
    ];
  }

  frame(root, {
    title: "Simulators",
    sub: s.devices.length ? `${plural(s.devices.length, "device")} · ${sizeText(sum(s.devices))}` : null,
    tools: s.phase === "ready" && [button([icon("refresh", 14), "Refresh"], { kind: "quiet", onClick: load })],
    body,
    bar:
      chosen.length > 0 &&
      actionBar({
        bytes: sum(chosen),
        items: chosen.length,
        noun: "simulator",
        note: "deleted for good",
        action:
          s.phase === "deleting"
            ? h("button", { class: "btn btn-lg", disabled: true, "data-cleaning": "" }, "Deleting…")
            : [
                button("Clear selection", { kind: "quiet", onClick: () => toggle([...s.selected], false) }),
                button(h("span", {}, "Delete ", size(sum(chosen))), { kind: "danger", large: true, onClick: remove }),
              ],
      }),
  });
}

/** What Smart Scan needs from here. */
export const sims = { s, load, isAbandoned };

export default { id: "simulators", label: "Simulators", icon: "phone", tone: "indigo", render };
