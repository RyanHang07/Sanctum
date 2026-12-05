import type * as Mock from "../mockBackend";

// The installed app's stand-in for mockBackend.ts: production builds resolve the mock to this
// file (vite.config.ts), so the browser preview's backend, seed and sample data never ship.
// The app always runs in Tauri, so native.ts never reaches mockInvoke; if it did, it fails loudly.

export const mockInvoke: typeof Mock.mockInvoke = (cmd) => Promise.reject(new Error(`No backend for ${cmd} outside Sanctum`));
export const mockNoteImageUrl: typeof Mock.mockNoteImageUrl = () => null;
export const onMockReset: typeof Mock.onMockReset = () => undefined;
