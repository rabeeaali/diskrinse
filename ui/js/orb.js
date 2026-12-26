// The orb: the disk as a glass sphere of water.
//
// How high the water stands is how full the disk is. The coral band floating
// on top is what a clean would remove, so cleaning is watching that band drain
// and the level fall to where it will really end up.

import { h } from "./dom.js";

const calm = window.matchMedia("(prefers-reduced-motion: reduce)");
const TAU = Math.PI * 2;

/** How far up a circle the water must reach to cover share `f` of its area. */
function levelFor(f) {
  if (f <= 0) return 0;
  if (f >= 1) return 1;
  let lo = 0;
  let hi = 1;
  for (let i = 0; i < 22; i++) {
    const mid = (lo + hi) / 2;
    const c = 1 - 2 * mid;
    const area = (Math.acos(c) - c * Math.sqrt(1 - c * c)) / Math.PI;
    if (area < f) lo = mid;
    else hi = mid;
  }
  return (lo + hi) / 2;
}

/**
 * @param px     side of the square the orb is drawn in
 * @param label  show the percentage in the middle
 */
export function createOrb(px, { label = true } = {}) {
  const dpr = Math.max(1, Math.min(3, window.devicePixelRatio || 1));
  const canvas = h("canvas", { width: Math.round(px * dpr), height: Math.round(px * dpr), "aria-hidden": "true" });
  canvas.style.width = canvas.style.height = px + "px";
  const pct = h("b", {}, "0");
  const caption = h("span", {});
  const el = h(
    "div",
    { class: "orb", style: { width: px + "px", height: px + "px" } },
    canvas,
    label && h("div", { class: "orb-label" }, h("div", { class: "orb-pct" }, pct, h("i", {}, "%")), caption),
  );
  el.style.setProperty("--orb", px + "px");
  const ctx = canvas.getContext("2d");

  const c = px / 2;
  const R = px * 0.4; // the sphere
  const ringR = px * 0.462; // the ring around it
  const unit = px / 240; // scales speeds and sizes that were tuned at 240px

  /** Where things should be, and where they are this frame. */
  const want = { used: 0, junk: 0, mode: "idle", progress: 0 };
  const now = { used: 0, junk: 0, stir: 0, beam: 0, clean: 0, progress: 0, glow: 0 };
  const bubbles = [];
  const sparks = [];
  const ripples = [];
  let phase = 0;
  let last = 0;
  let running = false;
  let seen = false;
  let shownPct = -1;

  // ── Drawing ───────────────────────────────────────────────────────────

  /** The water's surface at height `y`, left edge to right edge. */
  function surface(y, amp, ph, len) {
    ctx.beginPath();
    for (let x = -R - 2; x <= R + 2; x += 3) {
      const u = x / R;
      const lift = Math.sin(u * len + ph) * amp + Math.sin(u * len * 2.3 + ph * 1.7) * amp * 0.35;
      ctx.lineTo(c + x, y + lift);
    }
  }

  function body() {
    ctx.lineTo(c + R + 2, c + R + 2);
    ctx.lineTo(c - R - 2, c + R + 2);
    ctx.closePath();
  }

  function drawRing(t) {
    ctx.lineCap = "round";
    ctx.lineWidth = 2;
    ctx.strokeStyle = "rgba(214, 236, 255, 0.075)";
    ctx.beginPath();
    ctx.arc(c, c, ringR, 0, TAU);
    ctx.stroke();

    // Scanning: a comet circling the sphere.
    if (now.beam > 0.02) {
      const head = t * 2.6;
      const steps = 14;
      ctx.lineWidth = 3;
      for (let i = 0; i < steps; i++) {
        const k = (i + 1) / steps;
        ctx.strokeStyle = `rgba(46, 230, 197, ${k * k * 0.9 * now.beam})`;
        ctx.beginPath();
        ctx.arc(c, c, ringR, head - 1.5 * (1 - i / steps), head - 1.5 * (1 - (i + 1) / steps) + 0.02);
        ctx.stroke();
      }
      ctx.save();
      ctx.shadowColor = "rgba(125, 245, 227, 0.9)";
      ctx.shadowBlur = 12 * unit;
      ctx.fillStyle = `rgba(210, 255, 248, ${now.beam})`;
      ctx.beginPath();
      ctx.arc(c + Math.cos(head) * ringR, c + Math.sin(head) * ringR, 3 * unit + 1, 0, TAU);
      ctx.fill();
      ctx.restore();
    }

    // Cleaning: the ring closes as items go.
    if (now.clean > 0.02) {
      ctx.save();
      ctx.shadowColor = "rgba(46, 230, 197, 0.8)";
      ctx.shadowBlur = 10 * unit;
      ctx.lineWidth = 3.5;
      ctx.strokeStyle = `rgba(46, 230, 197, ${now.clean})`;
      ctx.beginPath();
      ctx.arc(c, c, ringR, -TAU / 4, -TAU / 4 + Math.max(0.02, TAU * now.progress));
      ctx.stroke();
      ctx.restore();
    }

    // Done: the whole ring lights up.
    if (now.glow > 0.02) {
      ctx.save();
      ctx.shadowColor = "rgba(72, 227, 164, 0.9)";
      ctx.shadowBlur = 16 * unit;
      ctx.lineWidth = 3;
      ctx.strokeStyle = `rgba(72, 227, 164, ${now.glow})`;
      ctx.beginPath();
      ctx.arc(c, c, ringR, 0, TAU);
      ctx.stroke();
      ctx.restore();
    }
  }

  function drawBubbles(dt, yTop) {
    const rate = 1.1 + now.stir * 15;
    if (now.used > 0.03 && Math.random() < rate * dt && bubbles.length < 60) {
      const x = (Math.random() * 2 - 1) * R * 0.82;
      bubbles.push({
        x,
        y: c + Math.sqrt(R * R - x * x) - 3,
        r: (1.2 + Math.random() * 2.6) * unit,
        v: (16 + Math.random() * 34) * unit * (1 + now.stir),
        seed: Math.random() * TAU,
      });
    }
    ctx.lineWidth = 1;
    for (let i = bubbles.length - 1; i >= 0; i--) {
      const b = bubbles[i];
      b.y -= b.v * dt;
      if (b.y < yTop + b.r) {
        bubbles.splice(i, 1);
        continue;
      }
      const x = c + b.x + Math.sin(b.y * 0.05 + b.seed) * 3 * unit;
      ctx.beginPath();
      ctx.arc(x, b.y, b.r, 0, TAU);
      ctx.fillStyle = "rgba(255, 255, 255, 0.1)";
      ctx.fill();
      ctx.strokeStyle = "rgba(255, 255, 255, 0.42)";
      ctx.stroke();
    }
  }

  function drawSphere(t, dt) {
    ctx.save();
    ctx.beginPath();
    ctx.arc(c, c, R, 0, TAU);
    ctx.clip();

    // Empty glass.
    let g = ctx.createRadialGradient(c - R * 0.35, c - R * 0.45, R * 0.05, c, c, R * 1.05);
    g.addColorStop(0, "rgba(190, 228, 255, 0.2)");
    g.addColorStop(0.55, "rgba(70, 130, 180, 0.1)");
    g.addColorStop(1, "rgba(4, 16, 30, 0.5)");
    ctx.fillStyle = g;
    ctx.fillRect(c - R, c - R, R * 2, R * 2);

    const amp = R * (0.02 + 0.05 * now.stir);
    phase += dt * (0.9 + 1.7 * now.stir);
    const keep = Math.max(0, now.used - now.junk);
    const yUsed = c + R - 2 * R * levelFor(now.used);
    const yKeep = c + R - 2 * R * levelFor(keep);
    const silted = now.junk > 0.0015;

    if (now.used > 0.002) {
      // The far side of the surface, so the water has a top and not an edge.
      surface(yUsed - amp * 0.5, amp * 0.9, -phase * 0.8 + 1.7, 3.1);
      body();
      ctx.fillStyle = silted ? "rgba(255, 160, 120, 0.42)" : "rgba(120, 210, 255, 0.4)";
      ctx.fill();
    }

    if (silted) {
      surface(yUsed, amp, phase, 3.6);
      body();
      g = ctx.createLinearGradient(0, yUsed - amp, 0, Math.max(yKeep, yUsed + 1) + amp);
      g.addColorStop(0, "#ffab73");
      g.addColorStop(1, "#ff4d73");
      ctx.fillStyle = g;
      ctx.fill();
      surface(yUsed, amp, phase, 3.6);
      ctx.lineWidth = 1.25;
      ctx.strokeStyle = "rgba(255, 236, 220, 0.6)";
      ctx.stroke();
    }

    if (keep > 0.002) {
      const a = silted ? amp * 0.55 : amp;
      surface(yKeep, a, phase * 1.15 + 0.9, 3.3);
      body();
      g = ctx.createLinearGradient(0, yKeep - a, 0, c + R);
      g.addColorStop(0, "#5fd0ff");
      g.addColorStop(0.5, "#1877dd");
      g.addColorStop(1, "#0a3d96");
      ctx.fillStyle = g;
      ctx.fill();
      surface(yKeep, a, phase * 1.15 + 0.9, 3.3);
      ctx.lineWidth = 1.25;
      ctx.strokeStyle = silted ? "rgba(255, 255, 255, 0.28)" : "rgba(220, 245, 255, 0.6)";
      ctx.stroke();
    }

    ctx.globalCompositeOperation = "lighter";
    // Light coming up through the water.
    g = ctx.createRadialGradient(c, c + R * 0.95, 0, c, c + R * 0.95, R);
    g.addColorStop(0, "rgba(90, 220, 255, 0.3)");
    g.addColorStop(1, "rgba(90, 220, 255, 0)");
    ctx.fillStyle = g;
    ctx.fillRect(c - R, c - R, R * 2, R * 2);

    // Scanning: a sheet of light passing up and down through the sphere.
    if (now.beam > 0.02) {
      const y = c + Math.sin(t * 1.9) * R * 0.84;
      const half = R * 0.24;
      g = ctx.createLinearGradient(0, y - half, 0, y + half);
      g.addColorStop(0, "rgba(125, 245, 227, 0)");
      g.addColorStop(0.5, `rgba(125, 245, 227, ${0.5 * now.beam})`);
      g.addColorStop(1, "rgba(125, 245, 227, 0)");
      ctx.fillStyle = g;
      ctx.fillRect(c - R, y - half, R * 2, half * 2);
      ctx.fillStyle = `rgba(255, 255, 255, ${0.7 * now.beam})`;
      ctx.fillRect(c - R, y - 0.75, R * 2, 1.5);
    }
    ctx.globalCompositeOperation = "source-over";

    drawBubbles(dt, yUsed);

    // The sphere turns away from you at its edge.
    g = ctx.createRadialGradient(c, c, R * 0.55, c, c, R);
    g.addColorStop(0, "rgba(2, 10, 22, 0)");
    g.addColorStop(1, "rgba(2, 10, 22, 0.46)");
    ctx.fillStyle = g;
    ctx.fillRect(c - R, c - R, R * 2, R * 2);

    // The window reflected in the glass.
    ctx.save();
    ctx.translate(c - R * 0.36, c - R * 0.52);
    ctx.rotate(-0.62);
    ctx.scale(1, 0.48);
    g = ctx.createRadialGradient(0, 0, 0, 0, 0, R * 0.46);
    g.addColorStop(0, "rgba(255, 255, 255, 0.5)");
    g.addColorStop(1, "rgba(255, 255, 255, 0)");
    ctx.fillStyle = g;
    ctx.beginPath();
    ctx.arc(0, 0, R * 0.46, 0, TAU);
    ctx.fill();
    ctx.restore();

    ctx.restore();

    g = ctx.createLinearGradient(c - R, c - R, c + R, c + R);
    g.addColorStop(0, "rgba(255, 255, 255, 0.75)");
    g.addColorStop(0.5, "rgba(255, 255, 255, 0.14)");
    g.addColorStop(1, "rgba(255, 255, 255, 0.34)");
    ctx.lineWidth = 1.5;
    ctx.strokeStyle = g;
    ctx.beginPath();
    ctx.arc(c, c, R - 0.75, 0, TAU);
    ctx.stroke();

    ctx.lineCap = "round";
    ctx.lineWidth = R * 0.034;
    ctx.strokeStyle = "rgba(255, 255, 255, 0.42)";
    ctx.beginPath();
    ctx.arc(c, c, R * 0.88, 3.52, 4.06);
    ctx.stroke();
  }

  function drawCelebration(dt) {
    for (let i = ripples.length - 1; i >= 0; i--) {
      const r = ripples[i];
      r.age += dt;
      const k = r.age / 1.1;
      if (k >= 1) {
        ripples.splice(i, 1);
        continue;
      }
      if (k < 0) continue;
      ctx.lineWidth = 2 * (1 - k);
      ctx.strokeStyle = `rgba(72, 227, 164, ${0.6 * (1 - k)})`;
      ctx.beginPath();
      ctx.arc(c, c, R + (px / 2 - R) * (1 - Math.pow(1 - k, 3)), 0, TAU);
      ctx.stroke();
    }

    ctx.globalCompositeOperation = "lighter";
    for (let i = sparks.length - 1; i >= 0; i--) {
      const s = sparks[i];
      s.life -= dt / 1.25;
      if (s.life <= 0) {
        sparks.splice(i, 1);
        continue;
      }
      s.d += s.v * s.life * dt;
      const x = c + Math.cos(s.a) * s.d;
      const y = c + Math.sin(s.a) * s.d;
      const r = s.size * (0.4 + s.life);
      ctx.fillStyle = `rgba(190, 255, 232, ${Math.min(1, s.life * 1.6)})`;
      ctx.beginPath();
      ctx.moveTo(x, y - r);
      ctx.quadraticCurveTo(x, y, x + r, y);
      ctx.quadraticCurveTo(x, y, x, y + r);
      ctx.quadraticCurveTo(x, y, x - r, y);
      ctx.quadraticCurveTo(x, y, x, y - r);
      ctx.fill();
    }
    ctx.globalCompositeOperation = "source-over";
  }

  function draw(t, dt) {
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, px, px);
    drawRing(t);
    drawSphere(t, dt);
    drawCelebration(dt);

    const shown = Math.round(now.used * 100);
    if (label && shown !== shownPct) {
      shownPct = shown;
      pct.textContent = String(shown);
    }
  }

  // ── Time ──────────────────────────────────────────────────────────────

  const ease = (dt, rate) => 1 - Math.exp(-dt * rate);

  function advance(dt) {
    const level = ease(dt, 2.6);
    now.used += (want.used - now.used) * level;
    now.junk += (want.junk - now.junk) * level;
    now.progress += (want.progress - now.progress) * ease(dt, 6);

    const mode = want.mode;
    const slow = ease(dt, 2.4);
    now.stir += ((mode === "scanning" ? 0.55 : mode === "cleaning" ? 1 : 0) - now.stir) * slow;
    now.beam += ((mode === "scanning" ? 1 : 0) - now.beam) * ease(dt, 4);
    now.clean += ((mode === "cleaning" ? 1 : 0) - now.clean) * ease(dt, 5);
    now.glow += ((mode === "done" ? 0.55 : 0) - now.glow) * ease(dt, 1.6);
  }

  function frame(ms) {
    // Off screen: stop. `set` starts the clock again.
    if (!canvas.isConnected) {
      if (seen) {
        running = false;
        return;
      }
    } else {
      seen = true;
    }
    const t = ms / 1000;
    const dt = Math.min(0.05, last ? t - last : 0.016);
    last = t;
    advance(dt);
    draw(t, dt);
    requestAnimationFrame(frame);
  }

  function start() {
    if (calm.matches) {
      // No motion: jump to the values and draw once.
      Object.assign(now, { used: want.used, junk: want.junk, progress: want.progress });
      now.clean = want.mode === "cleaning" ? 1 : 0;
      now.glow = want.mode === "done" ? 0.55 : 0;
      requestAnimationFrame(() => draw(0, 0));
      return;
    }
    if (running) return;
    running = true;
    seen = false;
    last = 0;
    requestAnimationFrame(frame);
  }

  return {
    el,
    /**
     * used:     share of the disk that is full, junk included
     * junk:     share of the disk a clean would return
     * mode:     idle | scanning | cleaning | done
     * progress: 0→1 while cleaning
     * caption:  the word under the percentage
     * celebrate: burst once
     */
    set(next) {
      for (const key of ["used", "junk", "mode", "progress"]) {
        if (next[key] != null) want[key] = next[key];
      }
      if (want.mode !== "cleaning") want.progress = 0;
      if (next.caption != null && caption.textContent !== next.caption) caption.textContent = next.caption;
      el.dataset.mode = want.mode;

      if (next.celebrate && !calm.matches) {
        now.glow = 1;
        ripples.push({ age: 0 }, { age: -0.22 });
        for (let i = 0; i < 22; i++) {
          sparks.push({
            a: Math.random() * TAU,
            d: R * (0.96 + Math.random() * 0.1),
            v: (50 + Math.random() * 90) * unit,
            size: (2.5 + Math.random() * 3.5) * unit,
            life: 0.6 + Math.random() * 0.4,
          });
        }
      }
      start();
    },
  };
}
