import fs from "node:fs";
import path from "node:path";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";

const host = process.env.TAURI_DEV_HOST;

function devPreviewMockPlugin(): Plugin {
  return {
    name: "minivi-dev-preview-mock",
    apply: "serve",
    transformIndexHtml() {
      const mockPath = path.resolve(__dirname, "scripts/dev-preview-mock.js");
      if (!fs.existsSync(mockPath)) return [];
      return [
        {
          tag: "script",
          attrs: { type: "text/javascript" },
          children: fs.readFileSync(mockPath, "utf-8"),
          injectTo: "head-prepend",
        },
      ];
    },
  };
}

export default defineConfig({
  plugins: [react(), devPreviewMockPlugin()],
  clearScreen: false,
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
      ignored: ["**/src-tauri/**"],
    },
  },
});
