import { describe, expect, it } from "vitest";
import { act, renderHook } from "@testing-library/react";
import { isEditableTarget, isPressTarget } from "./keys";
import { useSingleFlight } from "./useSingleFlight";

const el = (html: string) => {
  const box = document.createElement("div");
  box.innerHTML = html;
  document.body.append(box);
  return box.firstElementChild as HTMLElement;
};

describe("window key helpers", () => {
  it("knows what you type in", () => {
    expect(isEditableTarget(el("<input>"))).toBe(true);
    expect(isEditableTarget(el("<textarea></textarea>"))).toBe(true);
    expect(isEditableTarget(el('<input type="checkbox">'))).toBe(false);
    expect(isEditableTarget(el("<button>x</button>"))).toBe(false);
  });

  it("knows what Enter already presses", () => {
    expect(isPressTarget(el("<button>x</button>"))).toBe(true);
    expect(isPressTarget(el('<div role="checkbox" tabindex="0"></div>'))).toBe(true);
    expect(isPressTarget(el("<div></div>"))).toBe(false);
    expect(isPressTarget(null)).toBe(false);
  });
});

describe("useSingleFlight", () => {
  it("drops a second call while the first runs, then runs again", async () => {
    let calls = 0;
    let finish = () => {};
    const { result } = renderHook(() =>
      useSingleFlight(() => {
        calls++;
        return new Promise<number>((r) => (finish = () => r(calls)));
      }),
    );
    let first!: Promise<number | undefined>;
    act(() => {
      first = result.current();
    });
    expect(await result.current()).toBeUndefined();
    finish();
    expect(await first).toBe(1);
    const again = result.current();
    finish();
    expect(await again).toBe(2);
    expect(calls).toBe(2);
  });
});
