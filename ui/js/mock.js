// Demo backend, used only when the UI is opened in a plain browser.
// It answers the same commands as the Rust side with made-up data, so screens
// can be designed and reviewed without scanning (or deleting) anything real.

const GB = 1e9;
const HOME = "/Users/sam";
const now = Math.floor(Date.now() / 1000);
const daysAgo = (n) => now - n * 86400;
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

// ── Events ──────────────────────────────────────────────────────────────

const listeners = new Map();

export function on(event, handler) {
  if (!listeners.has(event)) listeners.set(event, new Set());
  listeners.get(event).add(handler);
  return () => listeners.get(event).delete(handler);
}

function emit(event, payload) {
  for (const handler of listeners.get(event) || []) handler(payload);
}

async function pretendToScan(scan, paths, ms) {
  const steps = Math.max(1, Math.round(ms / 90));
  for (let i = 1; i <= steps; i++) {
    emit("scan:progress", {
      scan,
      files: Math.round((i / steps) * 184_000),
      bytes: (i / steps) * 212 * GB,
      current: `${HOME}/${paths[i % paths.length]}`,
    });
    await wait(90);
  }
}

async function pretendToClean(total) {
  for (let done = 1; done <= total; done++) {
    emit("clean:progress", [done, total]);
    await wait(Math.min(120, 900 / total));
  }
}

// ── Disk ────────────────────────────────────────────────────────────────

const volume = { name: "Macintosh HD", total: 994.66 * GB, free: 99.4 * GB, purgeable: 4.6 * GB };
const history = { lifetime: 0, runs: 0, last: null };

function credit(bytes, toTrash = false) {
  if (!toTrash) volume.free += bytes;
  history.lifetime += bytes;
  history.runs += 1;
}

// ── Junk ────────────────────────────────────────────────────────────────

function target(id, group, title, blurb, risk, items) {
  const built = items.map(([label, path, gb, age], i) => ({
    id: `${id}#${i}`,
    label,
    path: `${HOME}/${path}`,
    size: gb * GB,
    modified: daysAgo(age),
  }));
  return { id, group, title, blurb, risk, locked: false, size: built.reduce((n, i) => n + i.size, 0), items: built };
}

const sims = (names) => names.map(([name, gb, age]) => [name, `Library/Developer/CoreSimulator/Devices/${name.replace(/\W/g, "")}`, gb, age]);

let junk = [
  target("app-caches", "system", "App caches", "Temporary data apps keep to launch faster. Rebuilt as you use them.", "safe", [
    ["com.spotify.client", "Library/Caches/com.spotify.client", 2.4, 1],
    ["com.figma.Desktop", "Library/Caches/com.figma.Desktop", 0.82, 3],
    ["com.tinyspeck.slackmacgap", "Library/Caches/com.tinyspeck.slackmacgap", 0.41, 1],
    ["com.apple.python", "Library/Caches/com.apple.python", 0.12, 40],
  ]),
  target("logs", "system", "Logs and crash reports", "Diagnostic text nobody reads after the fact.", "safe", [
    ["DiagnosticReports", "Library/Logs/DiagnosticReports", 0.21, 2],
    ["JetBrains", "Library/Logs/JetBrains", 0.09, 12],
  ]),
  target("installers", "system", "Installers in Downloads", "Disk images and packages, usually already installed.", "review", [
    ["Xcode_27.xip", "Downloads/Xcode_27.xip", 3.9, 61],
    ["Docker.dmg", "Downloads/Docker.dmg", 0.71, 210],
  ]),
  { ...target("trash", "system", "Trash", "", "review", []), locked: true },
  target("chrome-cache", "browsers", "Chrome cache", "Cached pages and compiled scripts, per profile.", "safe", [
    ["Default", "Library/Caches/Google/Chrome/Default", 1.3, 0],
    ["Profile 1", "Library/Caches/Google/Chrome/Profile 1", 0.44, 9],
  ]),
  target("firefox-cache", "browsers", "Firefox cache", "Cached pages and media, per profile.", "safe", [
    ["k2x9.default-release", "Library/Caches/Firefox/Profiles/k2x9.default-release", 1.12, 4],
  ]),
  target(
    "dead-simulators",
    "xcode",
    "Old simulators that can’t boot",
    "Their OS runtime is not installed and nobody has opened them in three months. Xcode makes fresh ones when you need them.",
    "safe",
    sims([
      ["iPhone 17 Pro Max · iOS 26.4", 7.2, 127],
      ["iPhone 16e · iOS 26.2", 5.4, 190],
      ["iPhone Air · iOS 26.2", 5.1, 201],
      ["Apple Watch Ultra 3 · watchOS 26.2", 3.9, 233],
      ["iPhone 16 Pro · iOS 18.5", 4.4, 400],
    ]),
  ),
  target(
    "stranded-simulators",
    "xcode",
    "Simulators missing their runtime",
    "Used in the last three months, but their OS runtime is not installed right now. Installing it again in Xcode brings them back with their apps and data.",
    "review",
    sims([
      ["iPhone 17 Pro · iOS 26.4", 7.3, 19],
      ["iPhone 17 · iOS 26.4", 6.8, 45],
      ["iPad Pro 13-inch (M5) · iOS 26.4", 6.1, 80],
    ]),
  ),
  target("derived-data", "xcode", "Derived Data", "Build products and indexes. Xcode rebuilds them on the next build.", "safe", [
    ["Storefront", "Library/Developer/Xcode/DerivedData/Storefront-bqkz", 4.2, 0],
    ["FieldNotes", "Library/Developer/Xcode/DerivedData/FieldNotes-hwjv", 3.1, 6],
    ["ModuleCache.noindex", "Library/Developer/Xcode/DerivedData/ModuleCache.noindex", 1.9, 0],
    ["Sandbox", "Library/Developer/Xcode/DerivedData/Sandbox-xlpm", 1.27, 88],
  ]),
  target("device-support", "xcode", "Device support files", "Debug symbols per OS version. Re-copied when a device connects.", "safe", [
    ["iPhone18,2 26.4 (23E246)", "Library/Developer/Xcode/iOS DeviceSupport/iPhone18,2 26.4", 3.9, 30],
    ["iPhone17,1 26.2 (23C55)", "Library/Developer/Xcode/iOS DeviceSupport/iPhone17,1 26.2", 3.58, 140],
  ]),
  target("xcode-archives", "xcode", "Archives", "Past release builds with their dSYMs. Needed to symbolicate old crashes.", "review", [
    ["Storefront 2026-11-02.xcarchive", "Library/Developer/Xcode/Archives/2026-11-02/Storefront.xcarchive", 0.9, 53],
  ]),
  target("go-build", "packages", "Go build cache", "Compiled package objects.", "safe", [["Caches/go-build", "Library/Caches/go-build", 38.7, 2]]),
  target("npm", "packages", "npm cache", "Downloaded packages. npm fetches them again when needed.", "safe", [
    [".npm/_cacache", ".npm/_cacache", 18.6, 0],
    [".npm/_npx", ".npm/_npx", 0.9, 14],
  ]),
  target("gradle", "packages", "Gradle caches", "Dependency and build caches, plus daemon logs.", "safe", [[".gradle/caches", ".gradle/caches", 1.86, 33]]),
  target("android-avd", "packages", "Android emulators", "Virtual devices and their data.", "review", [
    ["Pixel_9_API_36.avd", ".android/avd/Pixel_9_API_36.avd", 8.9, 75],
    ["Pixel_Tablet_API_35.avd", ".android/avd/Pixel_Tablet_API_35.avd", 4.84, 301],
  ]),
  target("test-browsers", "packages", "Test browser downloads", "Chromium, Firefox and WebKit builds for Playwright, Puppeteer and Cypress.", "review", [
    ["Caches/ms-playwright", "Library/Caches/ms-playwright", 2.24, 120],
  ]),
];

const report = () => ({ targets: junk, total: junk.reduce((n, t) => n + t.size, 0) });

async function scanJunk() {
  const scan = pretendToScan("junk", junk.flatMap((t) => t.items.map((i) => i.path.slice(HOME.length + 1))), 1500);
  for (const t of [...junk].sort(() => Math.random() - 0.5)) {
    await wait(1500 / junk.length);
    emit("junk:target", t);
  }
  await scan;
  return report();
}

async function cleanJunk({ ids }) {
  const wanted = new Set(ids);
  let freed = 0;
  let done = 0;
  await pretendToClean(ids.length);
  junk = junk
    .map((t) => {
      const items = t.items.filter((i) => {
        if (!wanted.has(i.id)) return true;
        freed += i.size;
        done += 1;
        return false;
      });
      return { ...t, items, size: items.reduce((n, i) => n + i.size, 0) };
    })
    .filter((t) => t.items.length || t.locked);
  credit(freed);
  return { outcome: { freed, done, failures: [] }, remaining: report() };
}

// ── Simulators ──────────────────────────────────────────────────────────

let devices = [
  ["iPhone 17 Pro", "iOS 27.1", "Booted", true, 6.9, 0],
  ["iPhone 17", "iOS 27.1", "Shutdown", true, 4.2, 3],
  ["iPad Air 13-inch (M4)", "iOS 27.1", "Shutdown", true, 3.8, 21],
  ["iPhone Air", "iOS 27.1", "Shutdown", true, 0.31, null],
  ["Apple Watch Series 11 (46mm)", "watchOS 27.1", "Shutdown", true, 2.6, 131],
  ["Apple Vision Pro", "visionOS 27.1", "Shutdown", true, 5.5, 164],
  ["iPhone 17 Pro", "iOS 26.4", "Shutdown", false, 7.3, 19],
  ["iPhone 17 Pro Max", "iOS 26.4", "Shutdown", false, 7.2, 127],
  ["iPhone 17", "iOS 26.4", "Shutdown", false, 6.8, 45],
  ["iPad Pro 13-inch (M5)", "iOS 26.4", "Shutdown", false, 6.1, 80],
  ["iPhone 16e", "iOS 26.2", "Shutdown", false, 5.4, 190],
  ["iPhone Air", "iOS 26.2", "Shutdown", false, 5.1, 201],
  ["Apple Watch Ultra 3 (49mm)", "watchOS 26.2", "Shutdown", false, 3.9, 233],
  ["iPhone 16 Pro", "iOS 18.5", "Shutdown", false, 4.4, 400],
].map(([name, runtime, state, available, gb, age], i) => ({
  udid: `0000000${i.toString(16)}-AAAA-4BBB-8CCC-DDDDDDDDDDDD`.slice(-36),
  name,
  runtime,
  state,
  available,
  size: gb * GB,
  lastUsed: age == null ? null : daysAgo(age),
  path: `${HOME}/Library/Developer/CoreSimulator/Devices/${i}`,
}));

async function deleteSimulators({ udids }) {
  const wanted = new Set(udids);
  await pretendToClean(udids.length);
  const freed = devices.filter((d) => wanted.has(d.udid)).reduce((n, d) => n + d.size, 0);
  devices = devices.filter((d) => !wanted.has(d.udid));
  credit(freed);
  return { outcome: { freed, done: udids.length, failures: [] }, remaining: { xcode: true, devices } };
}

// ── Project builds ──────────────────────────────────────────────────────

let nextArtifact = 0;
let projects = [
  ["storefront-web", "code/storefront-web", 2, [["node_modules", "Node", 1.42], [".next", "Next.js", 0.61], [".turbo", "Turborepo", 0.18]]],
  ["ledger-api", "code/ledger-api", 9, [["target", "Cargo", 6.8]]],
  ["FieldNotes", "code/ios/FieldNotes", 34, [["Pods", "CocoaPods", 0.92], ["DerivedData", "Xcode", 2.3]]],
  ["blog", "Sites/blog", 96, [["vendor", "Composer", 0.21], ["node_modules", "Node", 0.48]]],
  ["render-farm", "code/experiments/render-farm", 212, [["target", "Cargo", 11.4]]],
  ["conference-app", "code/archive/conference-app", 431, [["node_modules", "Node", 0.97], [".expo", "Expo", 0.05]]],
  ["pixel-tracker", "code/android/pixel-tracker", 150, [["build", "Gradle", 1.31], [".gradle", "Gradle", 0.44]]],
  ["notes-cli", "code/notes-cli", 5, [[".build", "SwiftPM", 0.39]]],
  ["docs-site", "code/docs-site", 61, [["node_modules", "Node", 0.74], [".svelte-kit", "SvelteKit", 0.09]]],
]
  .map(([name, path, age, parts]) => {
    const artifacts = parts
      .map(([dir, tool, gb]) => ({ id: `artifact#${nextArtifact++}`, dir, tool, path: `${HOME}/${path}/${dir}`, size: gb * GB }))
      .sort((a, b) => b.size - a.size);
    return { name, path: `${HOME}/${path}`, lastTouched: daysAgo(age), size: artifacts.reduce((n, a) => n + a.size, 0), artifacts };
  })
  .sort((a, b) => b.size - a.size);

async function cleanProjects({ ids }) {
  const wanted = new Set(ids);
  await pretendToClean(ids.length);
  let freed = 0;
  projects = projects
    .map((p) => {
      const artifacts = p.artifacts.filter((a) => {
        if (!wanted.has(a.id)) return true;
        freed += a.size;
        return false;
      });
      return { ...p, artifacts, size: artifacts.reduce((n, a) => n + a.size, 0) };
    })
    .filter((p) => p.artifacts.length);
  credit(freed);
  return { outcome: { freed, done: ids.length, failures: [] }, remaining: projects };
}

// ── Large files and duplicates ──────────────────────────────────────────

const bigFiles = [
  ["Ubuntu 26.04.utm", "Virtual Machines", 41.2, 88, "vm", true],
  ["Docker.raw", "Library/Containers/com.docker.docker/Data/vms/0/data", 28.6, 1, "other", false],
  ["wedding-final-export.mov", "Movies/Exports", 17.9, 302, "video", false],
  ["Photos Library.photoslibrary", "Pictures", 14.3, 4, "library", true],
  ["llama-3-70b-q4.gguf", "models", 12.8, 140, "model", false],
  ["Xcode_27.xip", "Downloads", 3.9, 61, "archive", false],
  ["screen-recording-2026-03-14.mov", "Desktop", 3.1, 286, "video", false],
  ["client-backup-2025.zip", "Documents/Archive", 2.7, 512, "archive", false],
  ["macOS-27-restore.ipsw", "Downloads", 2.4, 97, "installer", false],
  ["production-dump.sql", "code/ledger-api/tmp", 1.6, 73, "database", false],
  ["talk-rehearsal.mp4", "Movies", 0.94, 199, "video", false],
  ["Docker.dmg", "Downloads", 0.71, 210, "disk-image", false],
  ["design-system-v4.fig", "Documents/Design", 0.33, 45, "other", false],
  ["podcast-ep12-raw.wav", "Music/Recordings", 0.21, 160, "audio", false],
].map(([name, dir, gb, age, kind, pkg]) => ({
  path: `${HOME}/${dir}/${name}`,
  name,
  size: gb * GB,
  modified: daysAgo(age),
  accessed: daysAgo(Math.max(0, age - 3)),
  kind,
  package: pkg,
}));

const dupGroups = [
  ["wedding-final-export.mov", "video", 17.9, [["Movies/Exports", 302], ["Desktop/to send", 290]]],
  ["client-backup-2025.zip", "archive", 2.7, [["Documents/Archive", 512], ["Downloads", 498], ["Desktop", 495]]],
  ["IMG_4471.heic", "image", 0.006, [["Pictures/Imports/2026-08", 120], ["Downloads", 119], ["Documents/Scans", 80]]],
  ["invoice-template.key", "document", 0.048, [["Documents/Templates", 700], ["Documents/Clients/Acme", 320]]],
  ["podcast-ep12-raw.wav", "audio", 0.21, [["Music/Recordings", 160], ["Downloads", 158]]],
].map(([name, kind, gb, copies], i) => ({
  id: `dup${i}`,
  size: gb * GB,
  wasted: gb * GB * (copies.length - 1),
  kind,
  files: copies.map(([dir, age], n) => ({
    path: `${HOME}/${dir}/${n === 0 ? name : name.replace(/(\.\w+)$/, n === 1 ? " copy$1" : ` (${n})$1`)}`,
    name: n === 0 ? name : name.replace(/(\.\w+)$/, n === 1 ? " copy$1" : ` (${n})$1`),
    modified: daysAgo(age),
  })),
}));

async function trashPaths({ paths }) {
  await pretendToClean(paths.length);
  const sizes = new Map([...bigFiles.map((f) => [f.path, f.size]), ...dupGroups.flatMap((g) => g.files.map((f) => [f.path, g.size]))]);
  const freed = paths.reduce((n, p) => n + (sizes.get(p) || 0), 0);
  credit(freed, true);
  return { freed, done: paths.length, failures: [] };
}

// ── Disk map ────────────────────────────────────────────────────────────

const dir = (name, children, junk = false) => ({ name, kind: "dir", junk, children });
const file = (name, gb) => ({ name, kind: "file", size: gb * GB, files: 1, children: [] });
const pkg = (name, gb) => ({ name, kind: "package", size: gb * GB, files: 1, children: [] });
const rest = (gb, files) => ({ name: "", kind: "rest", size: gb * GB, files, children: [] });

const tree = dir("sam", [
  dir("Library", [
    dir("Developer", [
      dir(
        "CoreSimulator",
        [dir("Devices", [dir("7A81A4C2", [rest(7.3, 81200)]), dir("B79D7BC7", [rest(7.2, 80100)]), dir("3B5FE4DE", [rest(6.8, 77400)]), dir("33C905E9", [rest(6.1, 70300)]), rest(118.4, 1_204_000)])],
        true,
      ),
      dir("Xcode", [dir("DerivedData", [dir("Storefront-bqkz", [rest(4.2, 31000)]), dir("FieldNotes-hwjv", [rest(3.1, 22000)]), rest(3.2, 18000)], true), dir("iOS DeviceSupport", [rest(7.48, 9200)], true), rest(0.4, 800)]),
    ]),
    dir("Caches", [dir("go-build", [rest(38.7, 412000)]), dir("com.spotify.client", [rest(2.4, 5100)]), dir("ms-playwright", [rest(2.24, 9000)]), rest(2.9, 40100)], true),
    dir("Containers", [dir("com.docker.docker", [file("Docker.raw", 28.6), rest(0.3, 120)]), rest(6.2, 88000)]),
    dir("Application Support", [dir("Figma", [rest(3.2, 2100)]), dir("Code", [rest(2.1, 30200)]), dir("Slack", [rest(1.4, 9100)]), rest(7.7, 61000)]),
    rest(4.1, 20400),
  ]),
  dir("code", [
    dir("experiments", [dir("render-farm", [dir("target", [rest(11.4, 44100)]), rest(0.2, 310)]), rest(1.1, 7000)]),
    dir("ledger-api", [dir("target", [rest(6.8, 30100)]), file("production-dump.sql", 1.6), rest(0.3, 900)]),
    dir("storefront-web", [dir("node_modules", [rest(1.42, 61200)], true), dir(".next", [rest(0.61, 2400)]), rest(0.2, 1400)]),
    dir("ios", [dir("FieldNotes", [dir("DerivedData", [rest(2.3, 14000)], true), dir("Pods", [rest(0.92, 5200)], true), rest(0.4, 1100)])]),
    rest(3.4, 51000),
  ]),
  dir("Virtual Machines", [pkg("Ubuntu 26.04.utm", 41.2)]),
  dir("Movies", [dir("Exports", [file("wedding-final-export.mov", 17.9), rest(1.2, 14)]), file("talk-rehearsal.mp4", 0.94), rest(2.6, 41)]),
  dir("Pictures", [pkg("Photos Library.photoslibrary", 14.3), rest(1.9, 3400)]),
  dir("models", [file("llama-3-70b-q4.gguf", 12.8), rest(0.6, 9)]),
  dir(".npm", [dir("_cacache", [rest(18.6, 240000)]), rest(0.9, 4000)], true),
  dir("Downloads", [file("Xcode_27.xip", 3.9), file("macOS-27-restore.ipsw", 2.4), file("Docker.dmg", 0.71), rest(3.3, 610)]),
  dir("Documents", [dir("Archive", [file("client-backup-2025.zip", 2.7), rest(0.8, 320)]), rest(4.6, 5200)]),
  dir(".android", [dir("avd", [rest(13.74, 190)])]),
  dir("Desktop", [file("screen-recording-2026-03-14.mov", 3.1), rest(0.9, 140)]),
  rest(6.4, 30100),
]);

function weigh(node) {
  if (node.kind === "dir") {
    node.children.forEach(weigh);
    node.children.sort((a, b) => b.size - a.size);
    node.size = node.children.reduce((n, c) => n + c.size, 0);
    node.files = node.children.reduce((n, c) => n + c.files, 0);
  }
  return node;
}
weigh(tree);

function viewOf(node, path, depth) {
  return {
    name: node.name,
    path,
    size: node.size,
    files: node.files,
    kind: node.kind,
    junk: Boolean(node.junk),
    children: depth > 0 ? node.children.map((c) => viewOf(c, c.name ? `${path}/${c.name}` : path, depth - 1)) : [],
  };
}

function treeView({ rel }) {
  let node = tree;
  for (const name of rel) {
    node = node.children.find((c) => c.name === name);
    if (!node) throw "that folder is no longer in the map";
  }
  return viewOf(node, [HOME, ...rel].join("/"), 2);
}

async function treeTrash({ rel }) {
  const parent = rel.slice(0, -1).reduce((n, name) => n.children.find((c) => c.name === name), tree);
  const gone = parent.children.find((c) => c.name === rel[rel.length - 1]);
  parent.children = parent.children.filter((c) => c !== gone);
  weigh(tree);
  credit(gone.size, true);
  return { freed: gone.size, done: 1, failures: [] };
}

// ── Applications ────────────────────────────────────────────────────────

let installed = [
  ["Xcode", "com.apple.dt.Xcode", "27.1", 12.4, 0, true, true],
  ["Blender", "org.blenderfoundation.blender", "5.1", 1.0, 240, false, false],
  ["Figma", "com.figma.Desktop", "126.3", 0.48, 2, false, true],
  ["Docker", "com.docker.docker", "5.2.0", 2.1, 1, false, false],
  ["Slack", "com.tinyspeck.slackmacgap", "4.48", 0.52, 0, true, true],
  ["Android Studio", "com.google.android.studio", "2026.2", 3.6, 75, false, false],
  ["Logic Pro", "com.apple.logic10", "12.1", 7.9, 410, true, false],
  ["Unity Hub", "com.unity3d.unityhub", "3.14", 0.61, 520, false, false],
  ["Zoom", "us.zoom.xos", "7.2", 0.34, 33, false, false],
  ["Sketchbook", "com.autodesk.sketchbook", "9.0", 0.29, null, true, false],
  ["Postgres", "com.postgresapp.Postgres2", "2.8", 0.88, 12, false, false],
  ["Transmit", "com.panic.Transmit", "5.11", 0.11, 301, false, false],
].map(([name, bundleId, version, gb, age, store, running]) => ({
  path: `/Applications/${name}.app`,
  name,
  bundleId,
  version,
  size: gb * GB,
  lastUsed: age == null ? null : daysAgo(age),
  fromAppStore: store,
  running,
}));

// A background service only some apps install, and a folder that merely
// shares the app's name: [privileged helper, look-alike in the home folder].
const EXTRAS = {
  Docker: ["com.docker.vmnetd", ".docker"],
  Figma: ["com.figma.agent", null],
  Postgres: [null, ".postgres"],
  "Android Studio": [null, ".android"],
};

function leftoversOf({ path }) {
  const a = installed.find((x) => x.path === path);
  const id = a.bundleId;
  const lib = `${HOME}/Library`;
  const host = "7689708D-2C7B-53A1-AD37-2263D1A679A3";
  const [helper, lookalike] = EXTRAS[a.name] || [];
  const spots = [
    ["data", "Application Support", `${lib}/Application Support/${a.name}`, a.size * 0.31],
    ["caches", "Caches", `${lib}/Caches/${id}`, a.size * 0.12],
    ["caches", "HTTPStorages", `${lib}/HTTPStorages/${id}`, 0.004 * GB],
    ["caches", "HTTPStorages", `${lib}/HTTPStorages/${id}.binarycookies`, 0.00001 * GB],
    ["caches", "WebKit", `${lib}/WebKit/${id}`, 0.0006 * GB],
    ["preferences", "Preferences", `${lib}/Preferences/${id}.plist`, 0.00002 * GB],
    ["preferences", "Saved Application State", `${lib}/Saved Application State/${id}.savedState`, 0.0004 * GB],
    ["logs", "Crash reports", `${lib}/Application Support/CrashReporter/${a.name}_${host}.plist`, 0.000002 * GB],
  ];
  if (a.fromAppStore) {
    for (const part of ["", ".ShareExtension", ".QuickLook", ".Widget", ".Intents", ".FinderSync"]) {
      spots.push(["containers", "Containers", `${lib}/Containers/${id}${part}`, part ? 0.0001 * GB : a.size * 0.05]);
    }
    spots.push(["containers", "Group Containers", `${lib}/Group Containers/ABCDE12345.${id}`, 0.002 * GB]);
  }
  if (helper) {
    spots.push(["background", "LaunchAgents", `${lib}/LaunchAgents/${helper}.plist`, 0.000001 * GB]);
    spots.push(["background", "/Library/PrivilegedHelperTools", `/Library/PrivilegedHelperTools/${helper}`, 0.0025 * GB, true, true]);
    spots.push(["background", "/Library/LaunchDaemons", `/Library/LaunchDaemons/${helper}.plist`, 0.000001 * GB, true, true]);
  }
  if (lookalike) spots.push(["data", "Home folder", `${HOME}/${lookalike}`, a.size * 0.4, false]);
  if (a.name.length % 3 === 0) spots.push(["data", "Application Support", `${lib}/Application Support/${a.name} Helper`, 0.012 * GB, false]);

  const order = ["data", "containers", "caches", "preferences", "logs", "background"];
  // Full Disk Access is off in this pretend Mac (see `overview`), so macOS
  // keeps the containers shut: listed, but neither measured nor movable.
  const sealed = ["Containers", "Group Containers"];
  return spots
    .map(([kind, place, path, size, certain = true, admin = false]) => {
      const locked = sealed.includes(place);
      return { kind, place, path, size: locked ? 0 : size, certain, admin, locked };
    })
    .sort((x, y) => y.certain - x.certain || order.indexOf(x.kind) - order.indexOf(y.kind) || y.size - x.size)
    .map((left, i) => ({ id: `leftover#${i}`, ...left }));
}

async function uninstallApp({ path, leftoverIds, quit = false }) {
  const a = installed.find((x) => x.path === path);
  if (a.running && !quit) {
    return { freed: 0, done: 0, failures: [{ label: a.name, path, error: "the app is running — quit it first" }] };
  }
  await wait(a.running ? 1400 : 500);
  const picked = leftoversOf({ path }).filter((l) => leftoverIds.includes(l.id));
  const moved = picked.filter((l) => !l.locked);
  const freed = a.size + moved.reduce((n, l) => n + l.size, 0);
  installed = installed.filter((x) => x.path !== path);
  credit(freed, true);
  const failures = picked
    .filter((l) => l.locked)
    .map((l) => ({ label: l.place, path: l.path, error: "locked by macOS — turn on Full Disk Access to remove it" }));
  return { freed, done: 1 + moved.length, failures };
}

// ── Dispatch ────────────────────────────────────────────────────────────

const SCAN_PATHS = ["code/storefront-web/src", "Documents/Archive", "Library/Application Support/Figma", "Movies/Exports", "Downloads", "code/ledger-api/target/debug/deps"];

const COMMANDS = {
  overview: async () => ({ volume: { ...volume }, fullDiskAccess: false, history: { ...history }, home: HOME }),
  cancel_scan: async () => {},
  scan_junk: scanJunk,
  clean_junk: cleanJunk,
  list_simulators: async () => (await wait(400), { xcode: true, devices }),
  delete_simulators: deleteSimulators,
  scan_projects: async () => (await pretendToScan("projects", SCAN_PATHS, 1400), projects),
  clean_projects: cleanProjects,
  scan_large: async () => (await pretendToScan("large", SCAN_PATHS, 1400), bigFiles),
  scan_duplicates: async () => {
    for (const stage of ["listing", "comparing", "verifying"]) {
      emit("scan:stage", ["duplicates", stage]);
      await pretendToScan("duplicates", SCAN_PATHS, 600);
    }
    return dupGroups;
  },
  trash_paths: trashPaths,
  scan_tree: async () => (await pretendToScan("tree", SCAN_PATHS, 1600), treeView({ rel: [] })),
  tree_view: async (args) => treeView(args),
  tree_trash: treeTrash,
  list_apps: async () => (await pretendToScan("apps", ["../../Applications/Xcode.app", "../../Applications/Logic Pro.app"], 700), installed),
  app_icon: async () => null,
  app_running: async ({ path }) => installed.find((x) => x.path === path)?.running ?? false,
  app_leftovers: async (args) => (await wait(350), leftoversOf(args)),
  uninstall_app: uninstallApp,
  reveal: async () => {},
  open_privacy_settings: async () => {},
};

export function call(command, args) {
  const run = COMMANDS[command];
  if (!run) return Promise.reject(`unknown command: ${command}`);
  return run(args || {});
}
