// Shared pieces every view is built from.

import { call, on } from "./api.js";
import { h, icon, tile, size, sizeText, count, plural } from "./dom.js";
import { app } from "./app.js";
import { createOrb } from "./orb.js";

/**
 * Lay a view onto the stage: header, scrolling body, optional action bar.
 * Scroll position and keyboard focus survive the redraw.
 */
export function frame(root, { title, sub, tools, body, bar, fixed }) {
  const before = root.querySelector(".stage-body");
  const scroll = before ? before.scrollTop : 0;
  const focusKey = document.activeElement?.dataset?.key;
  const tool = app.meta[app.current];
  // A bar that was already up stays put instead of sliding in again.
  if (bar && root.querySelector(".action-bar")) bar.classList.add("is-steady");

  const classes = ["stage-body", fixed && "is-fixed", !title && "is-headless"].filter(Boolean).join(" ");
  const bodyEl = h("section", { class: classes }, body);
  root.replaceChildren(
    // A view may go without a header and open straight on its own content.
    title
      ? h(
          "header",
          { class: "stage-head" },
          tool && tile(tool.icon, tool.tone),
          h("div", { class: "clip" }, h("h1", {}, title), sub && h("p", { class: "sub clip" }, sub)),
          h("div", { class: "tools" }, tools),
        )
      : "",
    bodyEl,
    bar || "",
  );
  bodyEl.scrollTop = scroll;
  if (focusKey) root.querySelector(`[data-key="${CSS.escape(focusKey)}"]`)?.focus();
}

export function button(content, { kind = "", large = false, disabled = false, onClick, title } = {}) {
  return h(
    "button",
    {
      type: "button",
      class: ["btn", kind && `btn-${kind}`, large && "btn-lg"].filter(Boolean).join(" "),
      disabled,
      title,
      onClick,
    },
    content,
  );
}

export function iconButton(name, label, onClick) {
  return h(
    "button",
    {
      type: "button",
      class: "icon-btn",
      title: label,
      "aria-label": label,
      onClick: (e) => {
        e.stopPropagation();
        onClick(e);
      },
    },
    icon(name),
  );
}

/** state: true | false | "some" */
export function check(state, onChange, { label, key, disabled } = {}) {
  return h("input", {
    type: "checkbox",
    class: "check",
    checked: state === true,
    indeterminate: state === "some",
    disabled,
    "aria-label": label,
    "data-key": key,
    onClick: (e) => e.stopPropagation(),
    onChange: (e) => onChange(e.target.checked),
  });
}

/** An on/off switch. state: true | false | "some" */
export function flip(state, onChange, { label, key, disabled } = {}) {
  return h("input", {
    type: "checkbox",
    role: "switch",
    class: "switch",
    checked: state === true,
    indeterminate: state === "some",
    disabled,
    "aria-label": label,
    "data-key": key,
    onClick: (e) => e.stopPropagation(),
    onChange: (e) => onChange(e.target.checked),
  });
}

export function spinner() {
  return h("span", { class: "spinner", role: "status", "aria-label": "Working" });
}

/** Tri-state for a group, given how many of its members are selected. */
export function groupState(selected, total) {
  if (selected === 0 || total === 0) return false;
  return selected === total ? true : "some";
}

export function seg(options, value, onChange, label) {
  return h(
    "div",
    { class: "seg", role: "radiogroup", "aria-label": label },
    options.map((o) =>
      h(
        "button",
        {
          type: "button",
          role: "radio",
          "aria-checked": String(o.id === value),
          "data-key": `seg-${label}-${o.id}`,
          onClick: () => o.id !== value && onChange(o.id),
        },
        o.label,
        o.count != null && h("span", { class: "count" }, count(o.count)),
      ),
    ),
  );
}

export function tag(text, tone) {
  return h("span", { class: "tag" + (tone ? ` is-${tone}` : "") }, text);
}

/** A proportion bar. `junk` colours the share as about to be removed. */
export function bar(fraction, junk) {
  const pct = Math.max(0, Math.min(1, fraction || 0)) * 100;
  return h("div", { class: "bar" }, h("i", { class: junk ? "is-junk" : "", style: { width: pct + "%" } }));
}

// ── Gate: before a scan, and during one ────────────────────────────────

export function gate({ title, text, action }) {
  const tool = app.meta[app.current];
  return h(
    "div",
    { class: "gate" },
    tool && tile(tool.icon, tool.tone),
    h("h2", {}, title),
    h("p", {}, text),
    action && h("div", { class: "actions" }, action),
  );
}

/**
 * The scanning state. Counters and the path ticker are updated in place from
 * `scan:progress` events, so the view does not redraw ten times a second.
 */
export function scanning({ kind, title, text, unit = "items" }) {
  const files = h("span", { class: "fig" }, "0");
  const ticker = h("p", { class: "ticker mono clip" }, "\u00a0");
  const orb = createOrb(132, { label: false });
  orb.set({ used: 0.56, mode: "scanning" });
  const el = h(
    "div",
    { class: "gate is-scanning", "data-scan": kind },
    orb.el,
    h("h2", {}, title),
    text && h("p", {}, text),
    h(
      "div",
      { class: "figures" },
      h("div", {}, files, h("span", { class: "eyebrow" }, unit + " read")),
      h("div", {}, size(0), h("span", { class: "eyebrow" }, "measured")),
    ),
    ticker,
    button([icon("stop", 14), "Stop"], { onClick: () => call("cancel_scan", { kind }) }),
  );
  // `replaceWith` swaps the node, so look it up again each time.
  el.update = (p) => {
    files.textContent = count(p.files);
    el.querySelectorAll(".figures .fig")[1].replaceWith(size(p.bytes));
    ticker.textContent = p.current.replace(app.home, "~") || "\u00a0";
  };
  return el;
}

// One listener feeds whichever scanning gate is on screen.
on("scan:progress", (p) => {
  document.querySelector(`.gate[data-scan="${p.scan}"]`)?.update(p);
});

// ── Action bar ──────────────────────────────────────────────────────────

export function actionBar({ bytes, items, noun, nouns, note, action }) {
  return h(
    "footer",
    { class: "action-bar" },
    h(
      "div",
      { class: "summary" },
      size(bytes),
      h("span", {}, plural(items, noun, nouns), " selected"),
      note && h("span", { class: "note" }, "· ", note),
    ),
    h("div", { class: "tools" }, action),
  );
}

// ── Confirm ─────────────────────────────────────────────────────────────

/** Ask before deleting. Resolves true only on the explicit action button. */
export function confirm({ title, text, facts = [], action, kind = "danger" }) {
  return new Promise((resolve) => {
    const dialog = h(
      "dialog",
      { class: "confirm" },
      h("h2", {}, title),
      h("p", {}, text),
      facts.length > 0 &&
        h(
          "ul",
          { class: "facts" },
          facts.map(([label, value]) => h("li", {}, h("span", {}, label), value)),
        ),
      h(
        "div",
        { class: "buttons" },
        button("Cancel", { onClick: () => dialog.close("cancel") }),
        button(action, { kind, onClick: () => dialog.close("go") }),
      ),
    );
    dialog.addEventListener("close", () => {
      resolve(dialog.returnValue === "go");
      dialog.remove();
    });
    document.body.append(dialog);
    dialog.showModal();
    // Destructive default would be one stray Return away; focus Cancel.
    dialog.querySelector(".btn").focus();
  });
}

// ── Toasts ──────────────────────────────────────────────────────────────

export function toast(content, { detail, alarm = false, ms = 5200 } = {}) {
  const el = h(
    "div",
    { class: "toast" + (alarm ? " is-alarm" : "") },
    h("span", { class: "dot" }),
    h("div", {}, h("div", {}, content), detail && h("small", {}, detail)),
  );
  document.getElementById("toasts").append(el);
  setTimeout(() => {
    el.classList.add("is-leaving");
    setTimeout(() => el.remove(), 220);
  }, ms);
}

/** Report a clean/trash result, including what could not be removed. */
export function reportOutcome(outcome, verb = "Freed") {
  if (outcome.freed > 0) {
    toast(h("span", {}, verb + " ", size(outcome.freed)), {
      detail: outcome.failures.length ? `${plural(outcome.failures.length, "item")} could not be removed` : null,
    });
  }
  if (outcome.failures.length) {
    const first = outcome.failures[0];
    toast(`${first.label}: ${first.error}`, {
      alarm: true,
      detail: outcome.failures.length > 1 ? `and ${outcome.failures.length - 1} more` : first.path.replace(app.home, "~"),
      ms: 9000,
    });
  }
  if (!outcome.freed && !outcome.failures.length) toast("Nothing needed removing");
}

/** Show clean progress on a button while a deletion runs. */
export async function whileCleaning(label, work) {
  const off = await on("clean:progress", ([done, total]) => {
    const el = document.querySelector("[data-cleaning]");
    if (!el) return;
    el.textContent = `${label} ${count(done)} of ${count(total)}`;
    el.style.setProperty("--progress", (done / total) * 100 + "%");
  });
  try {
    return await work();
  } finally {
    off();
  }
}

export { sizeText };
