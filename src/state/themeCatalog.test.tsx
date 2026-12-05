import { act } from "@testing-library/react";
import { native } from "../lib/native";
import { resetMockBackend } from "../lib/mockBackend";
import { currentThemes, themesLoaded } from "../theme/core";
import { themeReady, useTheme } from "./theme";

// The theme catalog on demand (debloat plan, Phase A, 2026-12-04): every window starts with
// Sanctum's own two themes; a saved theme from the catalog loads it before it is read, so the
// choice is kept and nothing else shows in between. Nothing here imports the catalog itself.

beforeEach(() => {
  resetMockBackend();
  localStorage.clear();
});

describe("the theme catalog", () => {
  it("starts with Sanctum's own themes, and the default needs nothing more", () => {
    expect(themesLoaded()).toBe(false);
    expect(currentThemes().map((t) => t.id)).toEqual(["sanctum-dark", "sanctum-light"]);
    localStorage.setItem("sanctum-theme", JSON.stringify({ follow: true, dark: "sanctum-dark", light: "sanctum-light", fixed: "sanctum-dark" }));
    expect(themeReady()).toBeNull();
  });

  it("keeps a saved theme from the catalog, loading it first", async () => {
    await native.setSetting("theme", JSON.stringify({ follow: false, dark: "sanctum-dark", light: "sanctum-light", fixed: "nord" }));
    await act(() => useTheme.getState().load());
    expect(themesLoaded()).toBe(true);
    expect(useTheme.getState().prefs.fixed).toBe("nord");
    expect(useTheme.getState().theme.id).toBe("nord");
    expect(document.documentElement.dataset.theme).toBe("nord");
    expect(currentThemes().length).toBeGreaterThan(13);
  });
});
