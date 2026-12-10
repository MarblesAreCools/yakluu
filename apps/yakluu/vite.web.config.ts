// The phone web app: the same UI, talking to its computer instead of Tauri.
import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { fileURLToPath } from "node:url";

const here = (p: string) => fileURLToPath(new URL(p, import.meta.url));

export default defineConfig({
  root: here("./src/web"),
  base: "./",
  publicDir: here("./src/web/public"),
  plugins: [svelte({ configFile: here("./svelte.config.js") })],
  define: { "import.meta.env.VITE_TARGET": JSON.stringify("web") },
  clearScreen: false,
  server: { port: 1422, strictPort: true },
  preview: { port: 4174, strictPort: true },
  build: { target: "es2022", outDir: here("./dist-web"), emptyOutDir: true },
});
