import { StrictMode } from "react";
import { describe, expect, it, vi } from "vitest";
import { render } from "@testing-library/react";
import { ExitFade } from "./exitFade";
import { setReducedMotion } from "../test/motion";

const rect = { x: 400, y: 600, left: 400, top: 600, right: 840, bottom: 664, width: 440, height: 64, toJSON: () => ({}) } as DOMRect;

describe("ExitFade", () => {
  // Fixed 2026-12-03 (was: a centered notice jumped left by half its width as it faded, because
  // the copy kept Tailwind 4's -translate-x-1/2, which is the translate property, not transform).
  it("fades a copy from where the card was, with no offset left on it", async () => {
    setReducedMotion(false);
    const { unmount } = render(
      <ExitFade>
        <div data-testid="card" className="absolute bottom-7 left-1/2 -translate-x-1/2 animate-rise-in">
          Interview Prep starts now.
        </div>
      </ExitFade>,
    );
    const card = document.querySelector<HTMLElement>("[data-testid=card]")!;
    vi.spyOn(card, "getBoundingClientRect").mockReturnValue(rect);
    unmount();
    await Promise.resolve();
    const ghost = document.body.querySelector<HTMLElement>(".exit-ghost")!;
    expect(ghost).not.toBeNull();
    expect(ghost).toHaveAttribute("aria-hidden", "true");
    expect(ghost.style.left).toBe("400px");
    expect(ghost.style.top).toBe("600px");
    const style = ghost.style as CSSStyleDeclaration & Record<"translate" | "rotate" | "scale", string>;
    expect(style.transform).toBe("none");
    expect(style.translate).toBe("none");
    expect(style.rotate).toBe("none");
    expect(style.scale).toBe("none");
    ghost.remove();
  });

  // StrictMode runs effect cleanups once on mount in dev; the card stays, so no copy belongs.
  it("makes no copy for a card that stays, as under StrictMode", async () => {
    setReducedMotion(false);
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue(rect);
    const { unmount } = render(
      <StrictMode>
        <ExitFade>
          <div data-testid="card">Interview Prep starts now.</div>
        </ExitFade>
      </StrictMode>,
    );
    await Promise.resolve();
    expect(document.querySelector("[data-testid=card]")).not.toBeNull();
    expect(document.body.querySelector(".exit-ghost")).toBeNull();
    unmount();
    await Promise.resolve();
    expect(document.body.querySelectorAll(".exit-ghost")).toHaveLength(1);
    document.body.querySelector(".exit-ghost")!.remove();
    vi.restoreAllMocks();
  });

  it("leaves no copy under reduced motion", async () => {
    const { unmount } = render(
      <ExitFade>
        <div data-testid="card">Saved.</div>
      </ExitFade>,
    );
    vi.spyOn(document.querySelector<HTMLElement>("[data-testid=card]")!, "getBoundingClientRect").mockReturnValue(rect);
    unmount();
    await Promise.resolve();
    expect(document.body.querySelector(".exit-ghost")).toBeNull();
  });
});
