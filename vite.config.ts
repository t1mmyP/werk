import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { fileURLToPath } from "node:url";

const page = (file: string) => fileURLToPath(new URL(`./ui/${file}`, import.meta.url));

// https://v2.tauri.app/start/frontend/vite/
export default defineConfig({
  root: "ui",
  plugins: [svelte({ configFile: "../svelte.config.js" })],
  clearScreen: false,
  build: {
    outDir: "../dist",
    emptyOutDir: true,
    target: "es2022",
    // Main window + the separate settings, clone and file history windows.
    rollupOptions: {
      input: {
        main: page("index.html"),
        settings: page("settings.html"),
        clone: page("clone.html"),
        history: page("history.html"),
      },
    },
  },
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/app/**", "**/target/**", "**/crates/**"] },
  },
});
