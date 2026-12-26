// Applications: what is installed, when it was last opened, and everything
// each app left around the Mac — sorted by what it is, with whatever only
// looks related kept apart and unticked. Uninstalling quits the app if it is
// open and moves the lot to the Trash.

import { call } from "../api.js";
import { app } from "../app.js";
import { h, icon, size, sizeText, count, plural, ago, daysSince, tildify } from "../dom.js";
import { frame, button, iconButton, check, groupState, seg, tag, gate, scanning, confirm, reportOutcome, toast } from "../ui.js";

export const UNUSED_DAYS = 180;

const s = {
  phase: "idle", // idle → loading → ready
  apps: [],
  query: "",
  sort: "size",
  picked: null, // path of the app in the inspector
  leftovers: new Map(), // path → array, or null while loading
  kept: new Set(), // leftover keys the user unticked
  extra: new Set(), // keys of "might be related" items the user ticked
  folds: new Map(), // group key → open or shut, once the user has said
  icons: new Map(), // path → data URL
  busy: false,
  inspectorIsNew: false,
};

// What a leftover is for, in the order the inspector lists them.
const KINDS = [
  ["data", "App data"],
  ["containers", "Sandbox containers"],
  ["caches", "Caches"],
  ["preferences", "Preferences"],
  ["logs", "Logs & crash reports"],
  ["background", "Background items"],
];

// A longer group starts folded, so every kind fits on one screen.
const FOLD_OVER = 4;

const sum = (list) => list.reduce((n, a) => n + a.size, 0);
// Long identifiers keep both ends: the start says whose, the end says what.
const squeeze = (name, most = 26) => (name.length <= most ? name : `${name.slice(0, 11)}…${name.slice(12 - most)}`);
// By path, not id: ids are positions, and they move when a list is re-read.
const keyOf = (appPath, left) => appPath + "\n" + left.path;

/**
 * Ticked by default only when it certainly belongs to the app, and never
 * while macOS keeps it locked: that one cannot be moved, ticked or not.
 */
const isChosen = (appPath, left) =>
  !left.locked && (left.certain ? !s.kept.has(keyOf(appPath, left)) : s.extra.has(keyOf(appPath, left)));

/** Stands where a size would: macOS will not let this one be measured. */
const lockMark = () => h("span", { class: "left-lock" }, icon("lock", 11), "Locked");

function setChosen(appPath, left, on) {
  const key = keyOf(appPath, left);
  if (left.certain) on ? s.kept.delete(key) : s.kept.add(key);
  else on ? s.extra.add(key) : s.extra.delete(key);
}

function draw() {
  app.draw("apps");
}

async function load() {
  if (s.phase === "loading") return;
  s.phase = "loading";
  draw();
  try {
    s.apps = await call("list_apps");
    app.setFigure("apps", sum(s.apps));
  } catch (error) {
    toast(`Could not list apps: ${error}`, { alarm: true });
  }
  s.phase = "ready";
  draw();
}

/** The list was read once; the app may have been opened or quit since. */
async function refreshRunning(path) {
  try {
    const running = await call("app_running", { path });
    const target = s.apps.find((a) => a.path === path);
    if (target && target.running !== running) {
      target.running = running;
      draw();
    }
  } catch {
    // Keep what the list said.
  }
}

async function pick(path) {
  s.inspectorIsNew = s.picked !== path;
  s.picked = path;
  draw();
  refreshRunning(path);
  if (s.leftovers.has(path)) return;
  s.leftovers.set(path, null);
  try {
    s.leftovers.set(path, await call("app_leftovers", { path }));
  } catch {
    s.leftovers.set(path, []);
  }
  draw();
}

async function uninstall(target) {
  const found = s.leftovers.get(target.path) || [];
  const left = found.filter((l) => isChosen(target.path, l));
  // App Store apps belong to root, like whatever was installed system-wide.
  const locked = left.filter((l) => l.admin).length + (target.fromAppStore ? 1 : 0);
  const staying = found.filter((l) => l.locked).length;
  await refreshRunning(target.path);
  const quit = target.running;
  const bytes = target.size + sum(left);
  const ok = await confirm({
    title: `Uninstall ${target.name}?`,
    text: quit
      ? `${target.name} is open. It will be asked to quit, then the app and everything you ticked move to the Trash. Until you empty it, you can put it all back.`
      : "The app and everything you ticked move to the Trash. Until you empty it, you can put it all back.",
    facts: [
      ["App", size(target.size)],
      [plural(left.length, "related item"), size(sum(left))],
      locked > 0 && ["Needs your password", plural(locked, "item")],
      staying > 0 && ["Stays behind, locked by macOS", plural(staying, "folder")],
    ].filter(Boolean),
    action: h("span", {}, quit ? "Quit and move " : "Move ", size(bytes), " to Trash"),
  });
  if (!ok) return;

  s.busy = true;
  draw();
  try {
    const outcome = await call("uninstall_app", { path: target.path, leftoverIds: left.map((l) => l.id), quit });
    // The bundle is first; if it did not move, nothing else was touched.
    const failed = new Set(outcome.failures.map((f) => f.path));
    const removed = !failed.has(target.path);
    if (removed) {
      s.apps = s.apps.filter((a) => a.path !== target.path);
      // What the remaining apps may claim has changed with this one gone.
      s.leftovers.clear();
      s.picked = null;
      app.setFigure("apps", sum(s.apps));
    } else {
      refreshRunning(target.path);
    }
    reportOutcome(outcome, "Moved to Trash");
    // A system daemon is out of this user's reach: it runs until a restart.
    if (removed && left.some((l) => l.kind === "background" && l.admin && !failed.has(l.path))) {
      toast(`Restart your Mac to stop ${target.name}’s background service`, {
        detail: "macOS loaded it at startup, and it runs until the next one.",
        ms: 10000,
      });
    }
  } catch (error) {
    toast(`Could not uninstall: ${error}`, { alarm: true });
  }
  s.busy = false;
  await app.refresh();
  draw();
}

// ── Icons, fetched as rows scroll into view ─────────────────────────────

const watcher = new IntersectionObserver((entries) => {
  for (const entry of entries) {
    if (!entry.isIntersecting) continue;
    watcher.unobserve(entry.target);
    const path = entry.target.dataset.app;
    call("app_icon", { path }).then((url) => {
      if (!url) return;
      s.icons.set(path, url);
      for (const el of document.querySelectorAll(`.app-icon[data-app="${CSS.escape(path)}"]`)) {
        el.replaceChildren(h("img", { src: url, alt: "" }));
      }
    });
  }
});

function appIcon(a, px) {
  const url = s.icons.get(a.path);
  const el = h(
    "span",
    { class: "app-icon", "data-app": a.path, style: { width: px + "px", height: px + "px" } },
    url ? h("img", { src: url, alt: "" }) : a.name.slice(0, 1).toUpperCase(),
  );
  if (!url) watcher.observe(el);
  return el;
}

// ── View ────────────────────────────────────────────────────────────────

const SORTS = {
  size: (a, b) => b.size - a.size,
  used: (a, b) => (a.lastUsed || 0) - (b.lastUsed || 0),
  name: (a, b) => a.name.localeCompare(b.name),
};

function list(visible) {
  return h(
    "div",
    { class: "rows app-rows" },
    visible.map((a) =>
      h(
        "button",
        {
          type: "button",
          class: "row app-row" + (s.picked === a.path ? " is-on" : ""),
          "data-key": "app-" + a.path,
          onClick: () => pick(a.path),
        },
        appIcon(a, 28),
        h(
          "div",
          { class: "lead clip" },
          h("span", { class: "name clip" }, a.name),
          a.running && tag("Running", "live"),
          !a.running && daysSince(a.lastUsed) > UNUSED_DAYS && tag("Unused", "review"),
        ),
        h("span", { class: "meta clip" }, a.lastUsed ? `Opened ${ago(a.lastUsed)}` : "Never opened"),
        size(a.size),
      ),
    ),
  );
}

function leftRow(a, l) {
  const key = keyOf(a.path, l);
  const name = l.path.split("/").pop();
  const full = tildify(l.path, app.home);
  return h(
    "label",
    {
      class: "row left-row" + (l.locked ? " is-locked" : ""),
      title: l.locked ? `${full} — macOS keeps it locked until DiskRinse has Full Disk Access` : full,
    },
    check(isChosen(a.path, l), (on) => { setChosen(a.path, l, on); draw(); }, { label: full, key: "l-" + key, disabled: s.busy || l.locked }),
    h(
      "div",
      { class: "clip" },
      // The lock mark is wider than a size, so the name gives up a little.
      h("div", { class: "left-name clip" }, squeeze(name, l.locked ? 22 : 26)),
      h(
        "div",
        { class: "left-place meta clip" + (l.admin ? " is-outside" : "") },
        l.admin && icon("lock", 11),
        l.place,
      ),
    ),
    l.locked ? lockMark() : size(l.size),
    h("div", { class: "hover-tools" }, iconButton("reveal", "Show in Finder", () => call("reveal", { path: l.path }))),
  );
}

/** One kind of leftover: a line to tick or fold the lot, then its items. */
function leftGroup(a, kind, label, items) {
  const key = a.path + "\n" + kind;
  const open = s.folds.has(key) ? s.folds.get(key) : items.length <= FOLD_OVER;
  // The line ticks what can be ticked; what macOS locked is not its to offer.
  const free = items.filter((l) => !l.locked);
  const chosen = free.filter((l) => isChosen(a.path, l));
  return h(
    "div",
    { class: "rows leftovers" },
    h(
      "div",
      { class: "row left-kind" + (open ? " is-open" : "") },
      check(
        groupState(chosen.length, free.length),
        (on) => {
          for (const l of free) setChosen(a.path, l, on);
          draw();
        },
        { label: `All ${label.toLowerCase()}`, key: "lk-" + key, disabled: s.busy || free.length === 0 },
      ),
      h(
        "button",
        {
          type: "button",
          class: "left-fold",
          "aria-expanded": String(open),
          "data-key": "lf-" + key,
          onClick: () => {
            s.folds.set(key, !open);
            draw();
          },
        },
        h("span", { class: "eyebrow clip" }, label),
        h("span", { class: "meta" }, count(items.length)),
        free.length > 0 ? size(sum(free)) : lockMark(),
        icon("chevron", 12),
      ),
    ),
    open && items.map((l) => leftRow(a, l)),
  );
}

function leftovers(a, left) {
  if (left === null || left === undefined) return h("p", { class: "meta pad" }, "Looking through this Mac…");
  if (left.length === 0) return h("p", { class: "meta pad" }, "Nothing. This app keeps no files outside its bundle.");

  const sure = left.filter((l) => l.certain);
  const maybe = left.filter((l) => !l.certain);
  const locked = left.filter((l) => l.locked).length;
  return [
    locked > 0 &&
      h(
        "div",
        { class: "notice left-notice" },
        icon("lock"),
        h(
          "p",
          {},
          h("strong", {}, `macOS is keeping ${plural(locked, "folder")} locked. `),
          `Turn on Full Disk Access for DiskRinse, reopen it, and ${locked === 1 ? "it goes" : "they go"} to the Trash with the rest.`,
        ),
        button("Open Settings", { onClick: () => call("open_privacy_settings") }),
      ),
    KINDS.map(([kind, label]) => {
      const items = sure.filter((l) => l.kind === kind);
      return items.length > 0 && leftGroup(a, kind, label, items);
    }),
    maybe.length > 0 && [
      h("div", { class: "group-head" }, h("span", { class: "eyebrow" }, "Might be related"), h("span", { class: "meta" }, plural(maybe.length, "item"))),
      h("p", { class: "meta left-doubt" }, `Named like ${a.name}, but nothing ties them to it. Tick only what you recognise.`),
      h("div", { class: "rows leftovers is-doubt" }, maybe.map((l) => leftRow(a, l))),
    ],
  ];
}

function inspector(a) {
  const left = s.leftovers.get(a.path);
  const chosen = (left || []).filter((l) => isChosen(a.path, l));
  const bytes = a.size + sum(chosen);
  const fact = (label, value) => h("div", { class: "fact" }, h("span", { class: "meta" }, label), h("span", { class: "clip" }, value));
  const isNew = s.inspectorIsNew;
  s.inspectorIsNew = false;

  // App Store apps belong to root, like whatever was installed system-wide.
  const needsPassword = a.fromAppStore || chosen.some((l) => l.admin);
  const staying = (left || []).filter((l) => l.locked).length;
  const notes = [
    a.running && `${a.name} is open — it will be asked to quit first.`,
    needsPassword && "Finder will ask for your password along the way.",
    staying > 0 && `${plural(staying, "locked folder")} will stay behind.`,
  ].filter(Boolean);
  if (!notes.length) notes.push("Everything goes to the Trash, so it can be put back.");

  return h(
    "aside",
    { class: "inspector" + (isNew ? " is-new" : "") },
    h(
      "div",
      { class: "inspector-head" },
      appIcon(a, 52),
      h(
        "div",
        { class: "clip" },
        h("div", { class: "lead" }, h("h2", { class: "clip" }, a.name), a.running && tag("Running", "live")),
        h("p", { class: "mono meta clip selectable" }, a.bundleId),
      ),
      iconButton("reveal", "Show in Finder", () => call("reveal", { path: a.path })),
    ),
    h(
      "div",
      { class: "inspector-scroll" },
      h(
        "div",
        { class: "facts" },
        fact("Version", a.version || "—"),
        fact("Last opened", a.lastUsed ? ago(a.lastUsed) : "never"),
        fact("Source", a.fromAppStore ? "App Store" : "Downloaded"),
        fact("App size", size(a.size)),
      ),
      h(
        "div",
        { class: "group-head" },
        h("span", { class: "eyebrow" }, "Also on this Mac"),
        left && left.length > 0 && h("span", { class: "meta" }, `${count(chosen.length)} of ${count(left.length)} ticked`),
      ),
      leftovers(a, left),
    ),
    h(
      "div",
      { class: "inspector-foot" },
      h("div", { class: "foot-notes" }, notes.map((note) => h("p", { class: "meta" }, note))),
      button(
        h("span", {}, s.busy ? (a.running ? "Quitting…" : "Moving to Trash…") : [a.running ? "Quit & Uninstall · " : "Uninstall · ", size(bytes)]),
        {
          kind: "danger",
          large: true,
          disabled: s.busy || left == null,
          onClick: () => uninstall(a),
        },
      ),
    ),
  );
}

function render(root) {
  if (s.phase === "idle") load();
  // Both panes scroll on their own, and a redraw must not send them back up.
  const listAt = root.querySelector(".apps-list")?.scrollTop || 0;
  const inspectorAt = s.inspectorIsNew ? 0 : root.querySelector(".inspector-scroll")?.scrollTop || 0;

  const q = s.query.trim().toLowerCase();
  const visible = s.apps
    .filter((a) => !q || a.name.toLowerCase().includes(q) || a.bundleId.toLowerCase().includes(q))
    .sort(SORTS[s.sort]);
  const picked = s.apps.find((a) => a.path === s.picked);

  let body;
  let fixed = false;
  if (s.phase !== "ready") {
    body = scanning({ kind: "apps", title: "Weighing your applications…", unit: "files" });
  } else if (!s.apps.length) {
    body = gate({ title: "No applications found", text: "Nothing in /Applications or ~/Applications can be removed." });
  } else {
    fixed = true;
    body = h(
      "div",
      { class: "apps" + (picked ? " has-inspector" : "") },
      h(
        "div",
        { class: "apps-list" },
        visible.length ? list(visible) : h("p", { class: "meta pad" }, `No app matches “${s.query}”.`),
      ),
      picked && inspector(picked),
    );
  }

  frame(root, {
    title: "Applications",
    sub: s.apps.length ? `${plural(s.apps.length, "app")} · ${sizeText(sum(s.apps))}` : null,
    tools:
      s.phase === "ready" && [
        h(
          "label",
          { class: "field" },
          icon("search", 14),
          h("input", {
            type: "search",
            placeholder: "Find an app",
            value: s.query,
            "aria-label": "Find an app",
            "data-key": "app-search",
            onInput: (e) => {
              s.query = e.target.value;
              draw();
            },
          }),
        ),
        seg(
          [
            { id: "size", label: "Largest" },
            { id: "used", label: "Least used" },
            { id: "name", label: "A–Z" },
          ],
          s.sort,
          (id) => {
            s.sort = id;
            draw();
          },
          "Sort",
        ),
      ],
    body,
    fixed,
  });
  const listEl = root.querySelector(".apps-list");
  if (listEl) listEl.scrollTop = listAt;
  const inspectorEl = root.querySelector(".inspector-scroll");
  if (inspectorEl) inspectorEl.scrollTop = inspectorAt;
}

/** What Smart Scan needs from here. */
export const installed = { s, load };

export default { id: "apps", label: "Applications", icon: "apps", tone: "violet", render };
