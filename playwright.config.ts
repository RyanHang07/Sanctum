import { defineConfig } from "@playwright/test";

// End-to-end tests of the window in a real browser, on the mock backend (src/lib/mockBackend.ts):
// outside Tauri every native call goes there. They run on the installed Edge, so no browser
// download is needed.  npx playwright test
export default defineConfig({
  testDir: "e2e",
  fullyParallel: true,
  retries: 0,
  reporter: [["list"]],
  use: {
    baseURL: "http://localhost:1430",
    channel: "msedge",
    viewport: { width: 1120, height: 720 },
    // Moments land on their end state, so assertions don't race GSAP.
    reducedMotion: "reduce",
    trace: "retain-on-failure",
  },
  // Its own port: the app's dev server (1420) hot-reloads for hours while you work, and a test
  // that imports a module after a reload gets a second copy of the store.
  webServer: {
    command: "npx vite --port 1430 --strictPort",
    url: "http://localhost:1430",
    reuseExistingServer: true,
    timeout: 120_000,
  },
});
