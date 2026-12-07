/// <reference types="vitest/config" />
import { fileURLToPath } from "node:url";
import { defineConfig, normalizePath, type Plugin } from "vite";
import { configDefaults } from "vitest/config";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

const host = process.env.TAURI_DEV_HOST;

/**
 * The installed app ships without the browser preview's backend: a build resolves the mock
 * and the dev seed to small stubs (src/lib/stubs). `npm run dev`, Vitest and Playwright (a dev
 * server) keep the real ones. scripts/bundle-check.mjs fails if the mock comes back.
 */
function stubMocks(): Plugin {
  const at = (p: string) => normalizePath(fileURLToPath(new URL(p, import.meta.url)));
  return {
    name: "sanctum-stub-mocks",
    apply: "build",
    config: () => ({
      resolve: {
        alias: [
          { find: /^(\.{1,2}\/)+(lib\/)?mockBackend$/, replacement: at("./src/lib/stubs/mockBackend.ts") },
          { find: /^(\.{1,2}\/)+(lib\/)?devSeed$/, replacement: at("./src/lib/stubs/devSeed.ts") },
        ],
      },
    }),
  };
}

export default defineConfig({
  plugins: [react(), tailwindcss(), stubMocks()],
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
    // WebView2 on Windows, WKWebView on a Mac (macOS 13+, Safari 16+). With Chrome alone the CSS
    // minifier drops the -webkit- prefixes Safari needs, -webkit-user-select first.
    target: ["chrome105", "safari16"],
    minify: !process.env.TAURI_ENV_DEBUG,
    sourcemap: !!process.env.TAURI_ENV_DEBUG,
    // The note editor (Tiptap) is one ~520 kB chunk that loads only with Notes, the journal or a
    // note window. The first chunk has its own, tighter budget: scripts/bundle-check.mjs.
    chunkSizeWarningLimit: 600,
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
