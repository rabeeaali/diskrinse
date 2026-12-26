// Facts every view shares: the disk, the home folder, and the figures the
// rail shows beside each destination.

import { call } from "./api.js";

export const app = {
  home: "",
  volume: null,
  history: null,
  fullDiskAccess: true,
  /** view id → { bytes, junk } shown in the rail. */
  figures: {},
  /** view id → { label, icon, tone }, filled in by main.js. */
  meta: {},
  current: "home",

  // Wired up by main.js.
  redraw() {},
  redrawRail() {},
  go() {},

  /** A tool's results changed: repaint if it is on screen, itself or on Smart Scan. */
  draw(view) {
    if (this.current === view || this.current === "home") this.redraw();
  },

  /** Re-read free space and the reclaimed total. Call after anything is deleted. */
  async refresh() {
    const o = await call("overview");
    this.home = o.home;
    this.volume = o.volume;
    this.history = o.history;
    this.fullDiskAccess = o.fullDiskAccess;
    this.redrawRail();
  },

  /** Views tell each other when they removed something the other one lists. */
  listeners: [],
  onDeleted(listener) {
    this.listeners.push(listener);
  },
  deleted(what) {
    for (const listener of this.listeners) listener(what);
  },

  setFigure(view, bytes, junk = false) {
    if (bytes > 0) this.figures[view] = { bytes, junk };
    else delete this.figures[view];
    this.redrawRail();
  },
};
