// Frameless windows: dragging, double-click to maximise and the platform check
// the custom title bars need.
import { getCurrentWindow } from "@tauri-apps/api/window";

/** macOS keeps its native traffic lights (overlay title bar); others get our buttons. */
export const isMac = /Mac/i.test(navigator.userAgent);

const INTERACTIVE = "button, a, input, select, textarea, label, [role=tab], [role=button], [data-no-drag]";

/**
 * Svelte action: makes the empty parts of an element move the window, unlike
 * `data-tauri-drag-region` which only works on the element itself, not its children.
 */
export function dragRegion(node: HTMLElement) {
  const down = (e: MouseEvent) => {
    if (e.button !== 0 || (e.target as HTMLElement).closest(INTERACTIVE)) return;
    e.preventDefault();
    const win = getCurrentWindow();
    if (e.detail === 2) win.toggleMaximize();
    else win.startDragging();
  };
  node.addEventListener("mousedown", down);
  return { destroy: () => node.removeEventListener("mousedown", down) };
}
