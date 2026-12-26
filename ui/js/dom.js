// DOM building, formatting and icons. No state lives here.

/** Build an element. `on*` props are listeners; null/false children are skipped. */
export function h(tag, props, ...kids) {
  const el = document.createElement(tag);
  for (const [key, value] of Object.entries(props || {})) {
    if (value == null || value === false) continue;
    if (key === "class") el.className = value;
    else if (key === "style") Object.assign(el.style, value);
    else if (key.startsWith("on")) el.addEventListener(key.slice(2).toLowerCase(), value);
    else if (key === "checked" || key === "indeterminate" || key === "disabled" || key === "value") el[key] = value;
    else el.setAttribute(key, value === true ? "" : value);
  }
  el.append(...kids.flat(Infinity).filter((k) => k != null && k !== false));
  return el;
}

// ── Sizes ───────────────────────────────────────────────────────────────
// Decimal units, as Finder and the storage settings pane show them.

const UNITS = ["KB", "MB", "GB", "TB"];

/** 148234567890 → ["148.2", "GB"] */
export function splitSize(bytes) {
  if (!bytes || bytes < 1) return ["0", "KB"];
  let value = bytes / 1000;
  let unit = 0;
  while (value >= 999.5 && unit < UNITS.length - 1) {
    value /= 1000;
    unit += 1;
  }
  let digits = 0;
  if (unit >= 2) digits = value < 10 ? 2 : 1;
  else if (unit === 1) digits = value < 10 ? 1 : 0;
  if (unit === 0 && value < 1) value = 1;
  return [value.toFixed(digits), UNITS[unit]];
}

export function sizeText(bytes) {
  return splitSize(bytes).join(" ");
}

/** A byte count set as a figure, unit demoted. */
export function size(bytes, extraClass) {
  const [value, unit] = splitSize(bytes);
  return h("span", { class: "fig" + (extraClass ? " " + extraClass : "") }, value, h("span", { class: "unit" }, unit));
}

export function count(n) {
  return n.toLocaleString("en-US");
}

export function plural(n, one, many) {
  return `${count(n)} ${n === 1 ? one : many || one + "s"}`;
}

// ── Time ────────────────────────────────────────────────────────────────

export function daysSince(unixSeconds) {
  if (!unixSeconds) return Infinity;
  return (Date.now() / 1000 - unixSeconds) / 86400;
}

export function ago(unixSeconds) {
  const days = daysSince(unixSeconds);
  if (days === Infinity) return "never";
  if (days < 1) return "today";
  if (days < 2) return "yesterday";
  if (days < 14) return `${Math.floor(days)} days ago`;
  if (days < 61) return `${Math.floor(days / 7)} weeks ago`;
  if (days < 730) return `${Math.floor(days / 30.4)} months ago`;
  return `${Math.floor(days / 365)} years ago`;
}

// ── Paths ───────────────────────────────────────────────────────────────

export function tildify(path, home) {
  if (home && (path === home || path.startsWith(home + "/"))) return "~" + path.slice(home.length);
  return path;
}

/** A path that loses its beginning, not its end, when space runs out. */
export function pathLabel(path, home, extraClass = "") {
  const text = tildify(path, home);
  return h("span", { class: `mono meta clip-start ${extraClass}`.trim(), title: text }, h("bdo", { dir: "ltr" }, text));
}

export function parentOf(path) {
  const cut = path.lastIndexOf("/");
  return cut > 0 ? path.slice(0, cut) : "/";
}

// ── Icons ───────────────────────────────────────────────────────────────
// 16px, 1.5px stroke, drawn for this app.

const ICONS = {
  gauge: '<path d="M2.5 11.5a5.5 5.5 0 1 1 11 0"/><path d="m8 11.5 2.6-4"/><path d="M1.8 13.5h12.4"/>',
  phone: '<rect x="4.25" y="1.75" width="7.5" height="12.5" rx="1.8"/><path d="M7 11.9h2"/>',
  cube: '<path d="M8 1.9 13.4 4.9v6.2L8 14.1l-5.4-3V4.9z"/><path d="m2.6 4.9 5.4 3 5.4-3"/><path d="M8 7.9v6.2"/>',
  file: '<path d="M4 1.75h4.8l3.2 3.2v9.3H4z"/><path d="M8.8 1.75v3.2H12"/>',
  copies: '<rect x="5.5" y="5.5" width="8" height="8" rx="1.5"/><path d="M3.5 10.5h-.25a.75.75 0 0 1-.75-.75v-6.5a.75.75 0 0 1 .75-.75h6.5a.75.75 0 0 1 .75.75v.25"/>',
  map: '<rect x="2" y="2" width="12" height="12" rx="1.5"/><path d="M8.5 2v12"/><path d="M2 9.2h6.5"/><path d="M8.5 6.3H14"/>',
  apps: '<rect x="2.25" y="2.25" width="4.75" height="4.75" rx="1.2"/><rect x="9" y="2.25" width="4.75" height="4.75" rx="1.2"/><rect x="2.25" y="9" width="4.75" height="4.75" rx="1.2"/><rect x="9" y="9" width="4.75" height="4.75" rx="1.2"/>',
  chevron: '<path d="m6 3.5 4.5 4.5L6 12.5"/>',
  reveal: '<path d="M9.5 2.5h4v4"/><path d="M13.5 2.5 8 8"/><path d="M12 9.6v2.9a1 1 0 0 1-1 1H3.5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1h2.9"/>',
  trash: '<path d="M2.5 4.5h11"/><path d="M6 4.5V3a.5.5 0 0 1 .5-.5h3a.5.5 0 0 1 .5.5v1.5"/><path d="m4 4.5.6 8.1a1 1 0 0 0 1 .9h4.8a1 1 0 0 0 1-.9l.6-8.1"/>',
  lock: '<rect x="3.5" y="7" width="9" height="6.5" rx="1.5"/><path d="M5.5 7V5a2.5 2.5 0 0 1 5 0v2"/>',
  refresh: '<path d="M13 8a5 5 0 1 1-1.5-3.6"/><path d="M13.3 2.2v2.6h-2.6"/>',
  search: '<circle cx="7" cy="7" r="4.2"/><path d="m10.2 10.2 3.3 3.3"/>',
  folder: '<path d="M2 4.5a1 1 0 0 1 1-1h3l1.5 1.5H13a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1z"/>',
  warn: '<path d="M8 2.2 14.2 13H1.8z"/><path d="M8 6.5v3"/><path d="M8 11.4v.1"/>',
  check: '<path d="m3.5 8.5 3 3 6-7"/>',
  back: '<path d="M10 3.5 5.5 8l4.5 4.5"/>',
  drop: '<path d="M8 1.9c2.5 3 4.3 5.1 4.3 7.5a4.3 4.3 0 0 1-8.6 0c0-2.4 1.8-4.5 4.3-7.5z"/><path d="M6 9.8a2.1 2.1 0 0 0 1.7 1.9"/>',
  sparkles: '<path d="M6.4 2.4 7.6 6l3.6 1.2L7.6 8.4l-1.2 3.6-1.2-3.6L1.6 7.2 5.2 6z"/><path d="m12 9.8.6 1.6 1.6.6-1.6.6-.6 1.6-.6-1.6-1.6-.6 1.6-.6z"/>',
  layers: '<path d="M8 2.2 14 5.2 8 8.2 2 5.2z"/><path d="m2 8.2 6 3 6-3"/><path d="m2 11.1 6 3 6-3"/>',
  globe: '<circle cx="8" cy="8" r="6"/><path d="M2 8h12"/><path d="M8 2c1.9 1.9 2.6 3.9 2.6 6S9.9 12.1 8 14c-1.9-1.9-2.6-3.9-2.6-6S6.1 3.9 8 2z"/>',
  code: '<path d="M5.3 4.5 1.8 8l3.5 3.5"/><path d="m10.7 4.5 3.5 3.5-3.5 3.5"/><path d="m9.1 2.8-2.2 10.4"/>',
  box: '<rect x="2" y="2.8" width="12" height="3.4" rx="1"/><path d="M3 6.2v6.1a1 1 0 0 0 1 1h8a1 1 0 0 0 1-1V6.2"/><path d="M6.4 9h3.2"/>',
  stop: '<rect x="4" y="4" width="8" height="8" rx="1.6"/>',
};

export function icon(name, px = 16) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 16 16");
  if (px) {
    svg.setAttribute("width", px);
    svg.setAttribute("height", px);
  }
  svg.setAttribute("fill", "none");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-width", "1.5");
  svg.setAttribute("stroke-linecap", "round");
  svg.setAttribute("stroke-linejoin", "round");
  svg.setAttribute("aria-hidden", "true");
  svg.innerHTML = ICONS[name] || "";
  return svg;
}

/** A tool's icon on its own colour. Sized by CSS where it sits, or by `px`. */
export function tile(name, tone, px) {
  const el = h("span", { class: `tile-icon tone-${tone}` }, icon(name, 0));
  if (px) el.style.setProperty("--px", px + "px");
  return el;
}

/** The app mark: the orb, small. */
export function brandMark(px = 24) {
  const wrap = document.createElement("span");
  wrap.style.cssText = `display:block;width:${px}px;height:${px}px;flex:none`;
  wrap.innerHTML = `
    <svg viewBox="0 0 24 24" width="${px}" height="${px}" aria-hidden="true">
      <defs>
        <linearGradient id="bm-water" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stop-color="#6ad6ff"/><stop offset="1" stop-color="#0f5fc9"/>
        </linearGradient>
        <clipPath id="bm-glass"><circle cx="12" cy="12" r="10"/></clipPath>
      </defs>
      <circle cx="12" cy="12" r="10" fill="rgba(190,228,255,0.16)"/>
      <g clip-path="url(#bm-glass)">
        <path d="M1 10.5c2.4-1.9 4.3-1.9 6.7 0s4.3 1.9 6.7 0 4.3-1.9 6.7 0L24 12v12H1z" fill="#2ee6c5" opacity="0.85"/>
        <path d="M0 12.6c2.4-1.9 4.3-1.9 6.7 0s4.3 1.9 6.7 0 4.3-1.9 6.7 0L24 14v10H0z" fill="url(#bm-water)"/>
      </g>
      <circle cx="12" cy="12" r="9.4" fill="none" stroke="rgba(255,255,255,0.72)" stroke-width="1.2"/>
      <path d="M6.2 8.3a6.8 6.8 0 0 1 3.1-2.7" fill="none" stroke="#fff" stroke-width="1.3" stroke-linecap="round" opacity="0.85"/>
    </svg>`;
  return wrap;
}
