// Smart Scan: the whole Mac on one screen.
//
// One button runs every scanner. What is safe to remove lands in four cards
// and is cleaned with one more click; what needs your judgement is listed
// beside them and opens the tool that handles it. The orb is the disk: its
// level is how full it is, its coral band is what this clean will return.

import { call, on } from "../api.js";
import { app } from "../app.js";
import { h, icon, tile, size, sizeText, splitSize, plural, daysSince, tildify } from "../dom.js";
import { frame, button, flip, spinner } from "../ui.js";
import { createOrb } from "../orb.js";
import { junk } from "./junk.js";
import { sims } from "./simulators.js";
import { builds } from "./projects.js";
import { files } from "./large.js";
import { dupes } from "./duplicates.js";
import { installed, UNUSED_DAYS } from "./apps.js";

const s = {
  scanning: false, // a Smart Scan is running (the scanners also run by themselves)
  stopped: false,
  ticker: "", // the folder a scanner last reported, kept across redraws
};

const orb = createOrb(252);
const sum = (list, f) => list.reduce((n, x) => n + f(x), 0);

function phase() {
  if (junk.s.phase === "cleaning") return "cleaning";
  if (s.scanning || junk.s.phase === "scanning") return "scanning";
  if (junk.s.phase !== "ready") return "idle";
  return junk.s.freed > 0 ? "done" : "ready";
}

// ── Scanning ────────────────────────────────────────────────────────────

const SCANS = ["junk", "projects", "large", "apps", "duplicates"];

async function smartScan() {
  if (s.scanning || junk.s.phase === "cleaning") return;
  Object.assign(s, { scanning: true, stopped: false, ticker: "" });
  app.redraw();

  // Whichever scanner spoke last names the folder it is in.
  let spoke = 0;
  const offProgress = await on("scan:progress", (p) => {
    const now = performance.now();
    if (now - spoke < 70 || !p.current) return;
    spoke = now;
    s.ticker = tildify(p.current, app.home);
    const el = document.getElementById("hub-ticker");
    if (el) el.textContent = s.ticker;
  });

  await Promise.allSettled([junk.scan(), sims.load(), builds.scan(), files.scan(), installed.load()]);
  offProgress();
  s.scanning = false;
  app.redraw();
  // Comparing files byte for byte takes longest, so it follows on its own
  // and its row fills in when it is done.
  if (!s.stopped) dupes.scan();
}

function stop() {
  s.stopped = true;
  for (const kind of SCANS) call("cancel_scan", { kind });
}

// ── The figure in the headline counts toward its value ─────────────────

const fig = { shown: 0, target: -1, raf: 0 };

function figParts() {
  const [value, unit] = splitSize(fig.shown);
  return [value, h("span", { class: "unit" }, unit)];
}

function aim(bytes, instant) {
  if (bytes === fig.target) return;
  fig.target = bytes;
  cancelAnimationFrame(fig.raf);
  if (instant) {
    fig.shown = bytes;
    document.getElementById("hub-fig")?.replaceChildren(...figParts());
    return;
  }
  const from = fig.shown;
  const began = performance.now();
  const step = (now) => {
    const k = Math.min(1, (now - began) / 800);
    fig.shown = from + (bytes - from) * (1 - Math.pow(1 - k, 4));
    document.getElementById("hub-fig")?.replaceChildren(...figParts());
    if (k < 1) fig.raf = requestAnimationFrame(step);
  };
  fig.raf = requestAnimationFrame(step);
}

// ── Orb ─────────────────────────────────────────────────────────────────

function syncOrb(ph) {
  const v = app.volume;
  if (!v) return;
  // What this clean returns: while scanning, everything safe found so far.
  const picked = ph === "scanning" ? junk.safeBytes() : ph === "idle" ? 0 : junk.selectedBytes();
  const gone = junk.s.cleaned * picked;
  orb.set({
    used: (v.total - v.free - gone) / v.total,
    junk: Math.max(0, picked - gone) / v.total,
    mode: ph === "ready" ? "idle" : ph,
    progress: junk.s.cleaned,
    caption: "full",
    celebrate: junk.s.celebrate,
  });
  junk.s.celebrate = false;
}

// A clean reports item by item; follow it without redrawing the screen.
junk.onProgress = (done, all) => {
  if (app.current !== "home") return;
  syncOrb("cleaning");
  const left = junk.selectedBytes() * (1 - junk.s.cleaned);
  aim(left, true);
  const line = document.getElementById("hub-line");
  if (line) line.textContent = `Removing item ${done.toLocaleString("en-US")} of ${all.toLocaleString("en-US")}. Large caches can take a minute.`;
};

// ── Hero ────────────────────────────────────────────────────────────────

function hero(ph) {
  const v = app.volume;
  const picked = junk.selectedBytes();
  const found = junk.total();
  let eyebrow, bytes, label, line, actions, tone = "";

  if (ph === "scanning") {
    eyebrow = "Scanning your Mac";
    bytes = found;
    label = "found so far";
    line = h("span", { id: "hub-ticker", class: "mono" }, s.ticker || "\u00a0");
    actions = button([icon("stop", 14), "Stop"], { large: true, onClick: stop });
  } else if (ph === "cleaning") {
    eyebrow = "Cleaning";
    bytes = picked * (1 - junk.s.cleaned);
    label = "left to clear";
    line = "Removing what you chose. Large caches can take a minute.";
    actions = h("button", { class: "btn btn-lg btn-hero", disabled: true, "data-cleaning": "" }, "Cleaning…");
  } else if (ph === "done") {
    eyebrow = "All clear";
    bytes = junk.s.freed;
    label = "freed";
    tone = " is-freed";
    line = v
      ? [`${v.name} now has `, h("strong", {}, sizeText(v.free)), " free.", found > 0 ? ` ${sizeText(found)} more is waiting for your review.` : ""]
      : "";
    actions = [
      button([icon("refresh", 15), "Scan again"], { large: true, onClick: smartScan }),
      found > 0 && button("See what’s left", { kind: "quiet", large: true, onClick: () => app.go("junk") }),
    ];
  } else if (ph === "ready") {
    eyebrow = "Scan complete";
    if (found === 0) {
      bytes = v ? v.free : 0;
      label = "free, and nothing to clean";
      line = "No junk worth removing. The list on the right shows where the bigger wins are.";
    } else {
      bytes = picked;
      label = picked > 0 ? "ready to clean" : "selected";
      line =
        picked > 0 && v
          ? ["Free space goes from ", h("strong", {}, sizeText(v.free)), " to ", h("strong", {}, sizeText(v.free + picked)), "."]
          : "Switch on what you want cleaned, or open a card to choose item by item.";
    }
    actions = [
      found > 0 &&
        button(picked > 0 ? "Clean now" : "Nothing selected", {
          kind: picked > 0 ? "primary" : "",
          large: true,
          disabled: picked === 0,
          onClick: junk.clean,
        }),
      button([icon("refresh", 15), "Scan again"], { kind: "quiet", large: true, onClick: smartScan }),
    ];
  } else {
    eyebrow = v ? v.name : "Your Mac";
    bytes = v ? v.free : 0;
    label = v ? `free of ${sizeText(v.total)}` : "";
    line = "One scan finds everything that is safe to remove, and points out the big files, duplicates and apps you no longer use.";
    actions = button("Scan my Mac", { kind: "primary", large: true, onClick: smartScan });
  }

  aim(bytes, ph === "cleaning");
  return h(
    "div",
    { class: "hub-hero", "data-phase": ph },
    h("div", { class: "hub-orb" }, orb.el),
    h(
      "div",
      { class: "hub-lead" },
      h("div", { class: "hub-eyebrow" }, ph === "scanning" && spinner(), eyebrow),
      h("div", { class: "hub-figure" + tone }, h("span", { class: "fig", id: "hub-fig" }, figParts()), h("span", { class: "hub-label" }, label)),
      h("p", { class: "hub-line", id: "hub-line" }, line),
      h("div", { class: "hub-actions" }, actions),
      ph === "idle" && h("p", { class: "hub-fine" }, "Nothing is deleted until you confirm it."),
    ),
  );
}

// ── Cards: what is safe to clean ────────────────────────────────────────

function card(g, ph, biggest) {
  const info = junk.group(g.id);
  const known = ph !== "idle";
  const busy = ph === "scanning";
  // Nothing here that is safe to remove: either it was just cleaned or never there.
  const clear = known && !busy && info.safe === 0;
  const off = known && !busy && !clear && info.state === false;

  let note = g.blurb;
  if (clear) {
    if (info.picked > 0) note = `${sizeText(info.picked)} selected by hand`;
    else if (info.review > 0) note = `${sizeText(info.review)} left for you to review`;
    else note = info.locked ? "Needs Full Disk Access" : "Nothing to remove";
  } else if (known && !busy) {
    if (info.picked !== (info.state === true ? info.safe : 0) && info.picked > 0) note = `${sizeText(info.picked)} selected by hand`;
    else if (info.review > 0) note = `+ ${sizeText(info.review)} to review`;
  }

  const open = () => {
    junk.s.filter = g.id;
    app.go("junk");
  };
  return h(
    "div",
    {
      class: ["hub-card", `tone-${g.tone}`, off && "is-off", clear && "is-clear", !known && "is-blank"].filter(Boolean).join(" "),
      role: "button",
      tabindex: "0",
      "data-key": "card-" + g.id,
      title: "Open the list",
      onClick: open,
      onKeydown: (e) => (e.key === "Enter" || e.key === " ") && e.target === e.currentTarget && open(),
    },
    h(
      "div",
      { class: "top" },
      tile(g.icon, g.tone, 34),
      busy
        ? spinner()
        : clear
          ? h("span", { class: "hub-tick" }, icon("check", 14))
          : known && flip(info.state, (on) => junk.toggleGroup(g.id, on), { label: `Clean ${g.label}`, key: "sw-" + g.id, disabled: ph === "cleaning" }),
    ),
    h("div", { class: "name" }, g.label),
    clear ? h("span", { class: "fig" }, "Clean") : known ? size(info.safe) : h("span", { class: "fig is-blank" }, "—"),
    h("div", { class: "note clip" }, note),
    h("i", { class: "level", style: { transform: `scaleX(${known ? Math.max(0, info.bytes / biggest) : 0})` } }),
  );
}

// ── List: what is worth a look ──────────────────────────────────────────

function reviewRows() {
  // Simulators a clean leaves alone: the working ones, and those that only lack a runtime.
  const kept = sims.s.devices.filter((d) => !sims.isAbandoned(d));
  const working = kept.filter((d) => d.available).length;
  const stranded = kept.length - working;
  const unused = installed.s.apps.filter((a) => !a.running && daysSince(a.lastUsed) > UNUSED_DAYS);
  const state = (phase, busy) => (phase === busy ? "busy" : phase === "idle" ? "blank" : "known");

  return [
    {
      id: "simulators",
      state: state(sims.s.phase, "loading"),
      bytes: sum(kept, (d) => d.size),
      blank: "Devices you may no longer test on",
      known: !sims.s.xcode
        ? "Xcode isn’t installed"
        : stranded && working
          ? `${working} working, ${stranded} lack a runtime`
          : stranded
            ? `${stranded} without their runtime`
            : working
              ? plural(working, "working device")
              : "None that still boot",
    },
    {
      id: "projects",
      state: state(builds.s.phase, "scanning"),
      bytes: sum(builds.s.projects, (p) => p.size),
      blank: "node_modules, target, Pods…",
      known: builds.s.projects.length ? `Build folders in ${plural(builds.s.projects.length, "project")}` : "No build folders",
    },
    {
      id: "large",
      state: state(files.s.phase, "scanning"),
      bytes: sum(files.s.files, (f) => f.size),
      blank: "Everything over 100 MB",
      known: files.s.files.length ? `${plural(files.s.files.length, "file")} over 100 MB` : "Nothing over 100 MB",
    },
    {
      id: "duplicates",
      state: state(dupes.s.phase, "scanning"),
      bytes: sum(dupes.s.groups, (g) => g.wasted),
      blank: "The same file saved twice",
      busy: dupes.STAGES[dupes.s.stage],
      known: dupes.s.groups.length ? `${plural(dupes.s.groups.length, "set")} of identical files` : "No duplicates",
    },
    {
      id: "apps",
      state: state(installed.s.phase, "loading"),
      bytes: sum(unused, (a) => a.size),
      blank: "Apps you no longer open",
      known: unused.length ? `${unused.length} unused for 6 months` : `${plural(installed.s.apps.length, "app")}, all in use`,
    },
    { id: "diskmap", state: "link", blank: "What fills the disk, by folder" },
  ].map((r) => {
    const tool = app.meta[r.id];
    return h(
      "button",
      { type: "button", class: "row hub-row", "data-key": "more-" + r.id, onClick: () => app.go(r.id) },
      tile(tool.icon, tool.tone, 30),
      h(
        "div",
        { class: "clip" },
        h("div", { class: "name clip" }, tool.label),
        h("div", { class: "meta clip" }, r.state === "known" ? r.known : r.state === "busy" ? r.busy || "Looking…" : r.blank),
      ),
      r.state === "busy" ? spinner() : r.state === "known" && r.bytes > 0 ? size(r.bytes) : h("span"),
      h("span", { class: "chev" }, icon("chevron", 14)),
    );
  });
}

// ── View ────────────────────────────────────────────────────────────────

function render(root) {
  const ph = phase();
  const biggest = Math.max(1, ...junk.GROUPS.map((g) => junk.group(g.id).bytes));
  const locked = (ph === "ready" || ph === "done") && !app.fullDiskAccess;

  const body = h(
    "div",
    { class: "hub" },
    hero(ph),
    h(
      "div",
      { class: "hub-grid" },
      h(
        "section",
        { class: "hub-safe" },
        h("div", { class: "hub-title" }, h("h2", {}, "Safe to clean"), h("span", { class: "meta" }, "Rebuilt by itself when needed")),
        h("div", { class: "hub-cards" }, junk.GROUPS.map((g) => card(g, ph, biggest))),
      ),
      h(
        "section",
        { class: "hub-more" },
        h("div", { class: "hub-title" }, h("h2", {}, "Worth a look"), h("span", { class: "meta" }, "You decide")),
        h("div", { class: "rows hub-list" }, reviewRows()),
      ),
    ),
    locked &&
      h(
        "div",
        { class: "notice hub-notice" },
        icon("lock"),
        h(
          "p",
          {},
          h("strong", {}, "Full Disk Access is off. "),
          "The Trash, Safari’s cache, Mail downloads and device backups can’t be measured without it.",
        ),
        button("Open Settings", { onClick: () => call("open_privacy_settings") }),
      ),
  );

  syncOrb(ph);
  frame(root, { body });
}

export default { id: "home", label: "Smart Scan", icon: "drop", tone: "aqua", render };
