// Disk map: a treemap of a folder. Area is size; every top-level folder has
// its own colour, and coral means it usually holds data that can be made
// again. Click a folder to step into it.

import { call } from "../api.js";
import { app } from "../app.js";
import { h, icon, size, sizeText, count, tildify } from "../dom.js";
import { frame, button, iconButton, seg, bar, gate, scanning, confirm, reportOutcome, toast } from "../ui.js";

const s = {
  phase: "idle", // idle → scanning → ready
  root: "home",
  rel: [], // folder names below the scanned root
  view: null,
  fresh: false, // the next paint is the first after a scan
};

const calm = window.matchMedia("(prefers-reduced-motion: reduce)");
/** Where the next paint grows from: a tile's box, "out", or nothing. */
let zoom = null;

function draw() {
  if (app.current === "diskmap") app.redraw();
}

async function scan(root = s.root) {
  Object.assign(s, { phase: "scanning", root, rel: [], view: null });
  draw();
  try {
    s.view = await call("scan_tree", { root });
    s.phase = "ready";
    s.fresh = true;
    app.setFigure("diskmap", s.view.size);
  } catch (error) {
    s.phase = "idle";
    if (error !== "cancelled") toast(`Scan failed: ${error}`, { alarm: true });
  }
  draw();
}

async function open(rel, from) {
  try {
    s.view = await call("tree_view", { rel });
    zoom = from || (rel.length < s.rel.length ? "out" : null);
    s.rel = rel;
  } catch (error) {
    toast(String(error), { alarm: true });
  }
  draw();
}

async function trash(rel, node) {
  const ok = await confirm({
    title: `Move “${node.name}” to the Trash?`,
    text:
      node.kind === "dir"
        ? "The whole folder and everything in it goes to the Trash. You can put it back until the Trash is emptied."
        : "You can put it back until the Trash is emptied.",
    facts: [
      ["Size", size(node.size)],
      ["Where", h("span", { class: "mono" }, tildify(node.path, app.home))],
    ],
    action: "Move to Trash",
    kind: "primary",
  });
  if (!ok) return;
  try {
    const outcome = await call("tree_trash", { rel });
    reportOutcome(outcome, "Moved to Trash");
    // If the folder being viewed is the one that went, step out of it.
    const here = outcome.done && rel.length <= s.rel.length ? rel.slice(0, -1) : s.rel;
    await app.refresh();
    await open(here);
  } catch (error) {
    toast(String(error), { alarm: true });
  }
}

const label = (node) => node.name || (node.files > 1 ? `${count(node.files)} smaller items` : "Smaller items");

// ── Squarified treemap ──────────────────────────────────────────────────

/** Lay `nodes` (largest first) into `box`, keeping tiles close to square. */
function squarify(nodes, box) {
  const total = nodes.reduce((n, x) => n + x.size, 0);
  if (!total || box.w <= 0 || box.h <= 0) return [];
  const scale = (box.w * box.h) / total;
  const out = [];
  let { x, y, w, h: ht } = box;
  let row = [];
  let rowArea = 0;

  const worst = (areas, sumArea, side) => {
    const s2 = side * side;
    return Math.max((s2 * Math.max(...areas)) / (sumArea * sumArea), (sumArea * sumArea) / (s2 * Math.min(...areas)));
  };
  const flush = () => {
    if (w >= ht) {
      const cw = rowArea / ht;
      let cy = y;
      for (const r of row) {
        out.push({ node: r.node, x, y: cy, w: cw, h: r.area / cw });
        cy += r.area / cw;
      }
      x += cw;
      w -= cw;
    } else {
      const rh = rowArea / w;
      let cx = x;
      for (const r of row) {
        out.push({ node: r.node, x: cx, y, w: r.area / rh, h: rh });
        cx += r.area / rh;
      }
      y += rh;
      ht -= rh;
    }
    row = [];
    rowArea = 0;
  };

  for (const node of nodes) {
    const area = node.size * scale;
    if (area <= 0) continue;
    const side = Math.min(w, ht);
    const areas = row.map((r) => r.area);
    if (row.length && worst([...areas, area], rowArea + area, side) > worst(areas, rowArea, side)) flush();
    row.push({ node, area });
    rowArea += area;
  }
  if (row.length) flush();
  return out;
}

const HUES = 8;

/** A tile inside a junk folder is junk too: all of it can be rebuilt. */
function tileClass(node, inJunk = false) {
  return ["tile", `is-${node.kind}`, (node.junk || inJunk) && "is-junk"].filter(Boolean).join(" ");
}

/** The colour a top-level entry wears, in the map and in the list beside it. */
function hueClass(node, index) {
  return node.kind === "rest" ? "hue-rest" : `hue-${index % HUES}`;
}

function swatchClass(node, index) {
  return ["swatch", hueClass(node, index), node.junk && "is-junk"].filter(Boolean).join(" ");
}

function place(el, r, gap = 1) {
  Object.assign(el.style, {
    left: r.x + gap + "px",
    top: r.y + gap + "px",
    width: Math.max(0, r.w - gap * 2) + "px",
    height: Math.max(0, r.h - gap * 2) + "px",
  });
  return el;
}

/** A tile's box in canvas coordinates. */
function boxOf(tile) {
  const canvas = tile?.closest(".map-canvas");
  if (!canvas) return null;
  const a = tile.getBoundingClientRect();
  const b = canvas.getBoundingClientRect();
  return { x: a.left - b.left, y: a.top - b.top, w: a.width, h: a.height };
}

/** Stepping into a folder: its tile swells until it is the whole map. */
function animateIn(layer, box) {
  const from = zoom;
  const fresh = s.fresh;
  zoom = null;
  s.fresh = false;
  if (calm.matches) return;

  if (fresh) {
    [...layer.children].forEach((tile, i) => {
      tile.style.animation = `tile-in 420ms var(--ease-out) ${Math.min(i * 16, 420)}ms backwards`;
    });
    return;
  }
  if (!from) return;
  if (from === "out") {
    layer.style.transformOrigin = "50% 50%";
    layer.style.transform = "scale(1.12)";
  } else {
    layer.style.transformOrigin = "0 0";
    layer.style.transform = `translate(${from.x}px, ${from.y}px) scale(${from.w / box.w}, ${from.h / box.h})`;
  }
  layer.style.opacity = "0";
  layer.getBoundingClientRect(); // commit the starting frame
  layer.classList.add("is-zooming");
  layer.style.transform = "";
  layer.style.opacity = "";
}

function paint(canvas) {
  const box = { x: 0, y: 0, w: canvas.clientWidth, h: canvas.clientHeight };
  if (!s.view || box.w < 10 || box.h < 10) return;
  const tiles = [];

  const order = new Map(s.view.children.map((child, i) => [child, i]));
  for (const r of squarify(s.view.children, box)) {
    const node = r.node;
    const rel = [...s.rel, node.name];
    const roomy = r.w >= 84 && r.h >= 46;
    const el = place(
      h(
        "div",
        {
          class: `${tileClass(node)} is-outer ${hueClass(node, order.get(node))}` + (roomy ? " has-label" : ""),
          title: `${label(node)} — ${sizeText(node.size)}`,
          "data-name": node.name,
          onClick: (e) => node.kind === "dir" && open(rel, boxOf(e.currentTarget)),
          onMouseenter: () => hot(node.name, true),
          onMouseleave: () => hot(node.name, false),
        },
        roomy && h("div", { class: "tile-label" }, h("span", { class: "clip" }, label(node)), size(node.size)),
      ),
      r,
    );

    if (roomy && node.children.length) {
      const inner = { x: 3, y: 22, w: r.w - 2 - 6, h: r.h - 2 - 25 };
      for (const c of squarify(node.children, inner)) {
        if (c.w < 4 || c.h < 4) continue;
        const child = c.node;
        const named = c.w >= 62 && c.h >= 22;
        el.append(
          place(
            h(
              "div",
              {
                class: tileClass(child, node.junk) + (named ? " has-label" : ""),
                title: `${label(node)}/${label(child)} — ${sizeText(child.size)}`,
                onClick: (e) => {
                  if (child.kind !== "dir") return;
                  e.stopPropagation();
                  open([...rel, child.name], boxOf(e.currentTarget));
                },
              },
              named &&
                h(
                  "div",
                  { class: "tile-label" },
                  h("span", { class: "clip" }, label(child)),
                  c.h >= 38 && c.w >= 76 && size(child.size),
                ),
            ),
            c,
            0.5,
          ),
        );
      }
    }
    tiles.push(el);
  }
  const layer = h("div", { class: "map-layer" }, tiles);
  canvas.replaceChildren(layer);
  animateIn(layer, box);
}

/** Link a tile and its row in the side list while either is hovered. */
function hot(name, on) {
  for (const el of document.querySelectorAll(`.map [data-name="${CSS.escape(name)}"]`)) {
    el.classList.toggle("is-hot", on);
  }
}

// ── View ────────────────────────────────────────────────────────────────

function crumbs() {
  const rootName = s.root === "disk" ? app.volume?.name || "Disk" : "Home";
  const parts = [rootName, ...s.rel];
  return h(
    "nav",
    { class: "crumbs", "aria-label": "Folder" },
    s.rel.length > 0 && iconButton("back", "Up one folder", () => open(s.rel.slice(0, -1))),
    parts.map((name, i) => {
      const last = i === parts.length - 1;
      return [
        i > 0 && h("span", { class: "sep" }, icon("chevron", 12)),
        last
          ? h("span", { class: "here clip" }, name)
          : h("button", { type: "button", class: "crumb clip", onClick: () => open(s.rel.slice(0, i)) }, name),
      ];
    }),
  );
}

function sideList() {
  const v = s.view;
  const biggest = Math.max(1, ...v.children.map((c) => c.size));
  return h(
    "aside",
    { class: "map-side" },
    h(
      "div",
      { class: "map-total" },
      h("div", { class: "eyebrow clip" }, s.rel.length ? s.rel[s.rel.length - 1] : s.root === "disk" ? "Whole disk" : "Home folder"),
      size(v.size),
      h("p", { class: "meta" }, `${count(v.files)} ${v.files === 1 ? "file" : "files"}`),
    ),
    h(
      "div",
      { class: "rows map-rows" },
      v.children.map((c, index) => {
        const rel = [...s.rel, c.name];
        const real = c.kind !== "rest";
        return h(
          "div",
          {
            class: "row map-row" + (c.kind === "dir" ? " is-link" : ""),
            "data-name": c.name,
            onClick: () =>
              c.kind === "dir" && open(rel, boxOf(document.querySelector(`.map-canvas [data-name="${CSS.escape(c.name)}"]`))),
            onMouseenter: () => hot(c.name, true),
            onMouseleave: () => hot(c.name, false),
          },
          h("i", { class: swatchClass(c, index) }),
          h("span", { class: "name clip" }, label(c)),
          real
            ? h(
                "div",
                { class: "hover-tools" },
                iconButton("reveal", "Show in Finder", () => call("reveal", { path: c.path })),
                iconButton("trash", "Move to Trash", () => trash(rel, c)),
              )
            : h("span"),
          bar(c.size / biggest, c.junk),
          size(c.size),
        );
      }),
    ),
  );
}

let observer;

function render(root) {
  let body;
  let fixed = false;

  if (s.phase === "scanning") {
    body = scanning({
      kind: "tree",
      title: s.root === "disk" ? "Measuring the whole disk…" : "Measuring your home folder…",
      text: "Every folder is weighed once; after that the map is instant.",
      unit: "files",
    });
  } else if (s.phase === "idle" || !s.view) {
    body = gate({
      title: "See where the space actually went",
      text:
        "The map draws every folder as a tile sized by what it holds, so the heavy ones are impossible to miss. " +
        "Folders that usually hold rebuildable data are drawn in coral. Click any folder to step inside.",
      action: [
        button("Map my home folder", { kind: "primary", large: true, onClick: () => scan("home") }),
        button("Map the whole disk", { large: true, onClick: () => scan("disk") }),
      ],
    });
  } else {
    fixed = true;
    const canvas = h("div", { class: "map-canvas" });
    body = [crumbs(), h("div", { class: "map" }, canvas, sideList())];
    observer?.disconnect();
    observer = new ResizeObserver(() => paint(canvas));
    observer.observe(canvas);
  }

  frame(root, {
    title: "Disk map",
    sub: s.view ? (s.view.path === app.home ? s.view.path : tildify(s.view.path, app.home)) : null,
    tools:
      s.phase === "ready" && [
        seg(
          [
            { id: "home", label: "Home" },
            { id: "disk", label: "Whole disk" },
          ],
          s.root,
          (id) => scan(id),
          "Scope",
        ),
        button([icon("refresh", 14), "Rescan"], { kind: "quiet", onClick: () => scan() }),
      ],
    body,
    fixed,
  });
}

export default { id: "diskmap", label: "Disk map", icon: "map", tone: "lime", render };
