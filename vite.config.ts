import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
// @ts-expect-error node:process is provided at Vite config runtime without @types/node
import process from "node:process";

const host = process.env.TAURI_DEV_HOST;

export default defineConfig(() => ({
  plugins: [react()],
  clearScreen: false,
  // Restrict Vite's dependency pre-bundler to the app entry so it never crawls _refs/.
  optimizeDeps: {
    entries: ["index.html"],
  },
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      ignored: ["**/src-tauri/**", "**/_refs/**"],
    },
  },
}));
