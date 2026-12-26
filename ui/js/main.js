// The shell: the rail of tools, routing between them, and the disk at its foot.

import { app } from "./app.js";
import { h, tile, size, sizeText, brandMark } from "./dom.js";
import home from "./views/home.js";
import junk from "./views/junk.js";
import simulators from "./views/simulators.js";
import projects from "./views/projects.js";
import large from "./views/large.js";
import duplicates from "./views/duplicates.js";
import diskmap from "./views/diskmap.js";
import apps from "./views/apps.js";

const NAV = [
  { group: null, views: [home] },
  { group: "Clean up", views: [junk, simulators, projects] },
  { group: "Files", views: [large, duplicates, diskmap] },
  { group: "Apps", views: [apps] },
];
const VIEWS = Object.fromEntries(NAV.flatMap((g) => g.views).map((v) => [v.id, v]));
for (const v of Object.values(VIEWS)) app.meta[v.id] = { label: v.label, icon: v.icon, tone: v.tone };

const shell = document.querySelector(".app");
const stage = document.getElementById("stage");

// ── Rail ────────────────────────────────────────────────────────────────
// Built once and then updated in place, so the highlight can slide between
// destinations and the disk bar can ease to a new level.

const rail = {
  items: new Map(), // view id → { button, figure }
  marker: h("div", { class: "nav-marker" }),
  storage: h("div", { class: "rail-storage" }),
  name: h("span", { class: "clip" }),
  pct: h("span", { class: "pct" }),
  used: h("i", { class: "is-used" }),
  junk: h("i", { class: "is-junk", title: "Can be cleaned" }),
  free: h("div", { class: "line" }),
  freed: h("div", { class: "line" }),
};

function buildRail() {
  const nav = h(
    "nav",
    { class: "rail-nav", "aria-label": "Tools" },
    rail.marker,
    NAV.map(({ group, views }) => [
      group && h("div", { class: "rail-group" }, group),
      views.map((view) => {
        const figure = h("span", { class: "nav-figure" });
        const button = h(
          "button",
          { type: "button", class: "nav-item", "data-key": "nav-" + view.id, onClick: () => app.go(view.id) },
          tile(view.icon, view.tone),
          h("span", { class: "clip" }, view.label),
          figure,
        );
        rail.items.set(view.id, { button, figure });
        return button;
      }),
    ]),
  );
  rail.storage.append(
    h("div", { class: "head" }, rail.name, rail.pct),
    h("div", { class: "tide" }, rail.used, rail.junk),
    rail.free,
    rail.freed,
  );
  document.getElementById("rail").replaceChildren(h("div", { class: "rail-brand" }, brandMark(26), "DiskRinse"), nav, rail.storage);
}

function drawRail() {
  if (!rail.items.size) buildRail();

  for (const [id, { button, figure }] of rail.items) {
    const current = id === app.current;
    current ? button.setAttribute("aria-current", "page") : button.removeAttribute("aria-current");
    const fig = app.figures[id];
    figure.replaceChildren(fig ? size(fig.bytes, fig.junk ? "is-junk" : "") : "");
  }

  const active = rail.items.get(app.current).button;
  rail.marker.style.transform = `translateY(${active.offsetTop}px)`;
  // The first placement is a jump; every one after it slides.
  requestAnimationFrame(() => rail.marker.classList.add("is-live"));

  const v = app.volume;
  rail.storage.hidden = !v;
  if (!v) return;
  // Junk is part of what is used; the bar shows it as its own stretch.
  const junkBytes = Math.min(app.figures.junk?.bytes || 0, v.total - v.free);
  const share = (bytes) => (Math.max(0, bytes) / v.total) * 100 + "%";
  rail.name.textContent = v.name;
  rail.pct.textContent = `${Math.round(((v.total - v.free) / v.total) * 100)}% full`;
  rail.used.style.width = share(v.total - v.free - junkBytes);
  rail.junk.style.width = share(junkBytes);
  rail.free.replaceChildren(h("span", {}, "Free"), h("span", {}, size(v.free), ` of ${sizeText(v.total)}`));
  const lifetime = app.history?.lifetime || 0;
  rail.freed.hidden = lifetime <= 0;
  rail.freed.replaceChildren(h("span", {}, "Freed so far"), size(lifetime, "is-freed"));
}

// ── Stage ───────────────────────────────────────────────────────────────

function drawStage() {
  VIEWS[app.current].render(stage);
}

app.redraw = drawStage;
app.redrawRail = drawRail;
app.go = (id) => {
  if (!VIEWS[id] || id === app.current) return;
  app.current = id;
  stage.classList.remove("is-entering");
  void stage.offsetWidth; // restart the entrance if one is still playing
  stage.classList.add("is-entering");
  drawRail();
  drawStage();
};
stage.addEventListener("animationend", (e) => {
  if (e.target.classList.contains("stage-body")) stage.classList.remove("is-entering");
});

// `#duplicates` opens a view directly — handy when working on one screen.
const start = location.hash.slice(1).split("?")[0];
if (VIEWS[start]) app.current = start;

drawRail();
drawStage();
app.refresh().then(drawStage);
setTimeout(() => shell.classList.remove("is-booting"), 1000);
