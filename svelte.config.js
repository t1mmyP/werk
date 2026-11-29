import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";

// File lists are mouse-driven list rows for now; keyboard navigation comes later.
const IGNORED = new Set(["a11y_click_events_have_key_events", "a11y_no_noninteractive_element_interactions"]);

export default {
  preprocess: vitePreprocess(),
  compilerOptions: { warningFilter: (w) => !IGNORED.has(w.code) },
};
