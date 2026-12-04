/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import { configDefaults } from "vitest/config";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [react(), tailwindcss()],
  // Tauri expects a fixed port and fails if it is taken.
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
    fs: { allow: ["."] },
  },
  envPrefix: ["VITE_", "TAURI_ENV_*"],
  build: {
    target: "chrome105",
    minify: !process.env.TAURI_ENV_DEBUG,
    sourcemap: !!process.env.TAURI_ENV_DEBUG,
  },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test/setup.ts"],
    css: false,
    // Agent worktrees live under .claude/worktrees; their copies of the tests are not ours to run.
    // e2e/ is Playwright's (npx playwright test).
    exclude: [...configDefaults.exclude, ".claude/**", "e2e/**"],
    // The site's components (partner/) are tested here too: one React for both.
    alias: [{ find: /^react(\/.*)?$/, replacement: `${process.cwd()}/node_modules/react$1` }, { find: /^react-dom(\/.*)?$/, replacement: `${process.cwd()}/node_modules/react-dom$1` }],
  },
});
