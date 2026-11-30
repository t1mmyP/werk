import { openUrl } from "@tauri-apps/plugin-opener";
import DOMPurify from "dompurify";
import { marked } from "marked";

/** GitHub-flavoured markdown as sanitised HTML. */
export function renderMarkdown(md: string): string {
  const raw = marked.parse(md, { async: false, gfm: true, breaks: true }) as string;
  return DOMPurify.sanitize(raw);
}

/**
 * Svelte action for rendered markdown: links open in the system browser
 * (never inside the app) and relative images, which cannot load, are hidden.
 */
export function externalLinks(node: HTMLElement) {
  const onClick = (e: MouseEvent) => {
    const a = (e.target as HTMLElement).closest("a");
    if (!a) return;
    e.preventDefault();
    const href = a.getAttribute("href") ?? "";
    if (/^(https?|mailto):/i.test(href)) openUrl(href).catch(() => {});
  };
  const hideBroken = () => {
    for (const img of node.querySelectorAll<HTMLImageElement>("img")) {
      const src = img.getAttribute("src") ?? "";
      if (!/^(https?:|data:)/i.test(src)) img.style.display = "none";
    }
  };
  hideBroken();
  node.addEventListener("click", onClick);
  const obs = new MutationObserver(hideBroken);
  obs.observe(node, { childList: true, subtree: true });
  return {
    destroy() {
      node.removeEventListener("click", onClick);
      obs.disconnect();
    },
  };
}
