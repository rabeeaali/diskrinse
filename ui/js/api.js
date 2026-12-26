// The bridge to Rust. Opened in a plain browser (no Tauri), the same calls
// are answered by demo data so the interface can be worked on by itself.

const tauri = window.__TAURI__;

export const live = Boolean(tauri);

let demo;
function loadDemo() {
  return (demo ??= import("./mock.js"));
}

export async function call(command, args) {
  if (live) return tauri.core.invoke(command, args);
  return (await loadDemo()).call(command, args);
}

/** Subscribe to a backend event. Resolves to an unsubscribe function. */
export async function on(event, handler) {
  if (live) return tauri.event.listen(event, (e) => handler(e.payload));
  return (await loadDemo()).on(event, handler);
}
