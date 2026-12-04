import { useLayoutEffect, useRef, type ReactNode } from "react";
import { DUR, EASE, gsap } from "./gsap";

// Overlays leave the way they came (viewport and motion audit, 2026-12-03). Dialogs and toasts
// rise in over `enter`; before this they vanished in one frame. They still unmount at once, so
// focus, state and tests see no difference: a copy of their last frame, inert and hidden from
// assistive tech, fades over `ui` on the exit curve and is removed. Reduced motion and a hidden
// window skip it.

const quiet = () =>
  (typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches) ||
  document.hidden ||
  document.documentElement.hasAttribute("data-window-hidden");

function fadeOut(el: Element | null | undefined) {
  if (!(el instanceof HTMLElement) || !el.isConnected || quiet()) return;
  const box = el.getBoundingClientRect();
  if (!box.width || !box.height) return;
  const ghost = el.cloneNode(true) as HTMLElement;
  for (const n of [ghost, ...ghost.querySelectorAll("[id]")]) n.removeAttribute("id");
  ghost.setAttribute("aria-hidden", "true");
  ghost.inert = true;
  // .exit-ghost (styles.css) stops the copy replaying its own rise-in.
  ghost.classList.add("exit-ghost");
  const css = getComputedStyle(el);
  // The copy sits at the box it measured, so every offset the original wore goes: margins and
  // transform, and Tailwind 4's separate translate, rotate and scale. Centered notices carry
  // -translate-x-1/2, which kept the copy half its width to the left of where the card was.
  Object.assign(ghost.style, {
    position: "fixed",
    left: `${box.left}px`,
    top: `${box.top}px`,
    right: "auto",
    bottom: "auto",
    width: `${box.width}px`,
    height: `${box.height}px`,
    margin: "0",
    transform: "none",
    translate: "none",
    rotate: "none",
    scale: "none",
    zIndex: "60",
    color: css.color,
    fontFamily: css.fontFamily,
  });
  // Measured and copied now, while it's in the page; shown once React has really taken it out.
  // StrictMode's dev-only rehearsal runs this cleanup on a card that stays, which put a copy
  // over every notice as it opened.
  queueMicrotask(() => {
    if (el.isConnected) return;
    document.body.appendChild(ghost);
    gsap.to(ghost, { opacity: 0, duration: DUR.ui, ease: EASE.exit, onComplete: () => ghost.remove(), onInterrupt: () => ghost.remove() });
  });
}

/** Wraps one overlay element; when it unmounts, its last frame fades out. Adds no box. */
export function ExitFade({ children }: { children: ReactNode }) {
  const wrap = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = wrap.current;
    // Read at unmount: the child may have been swapped since mount. It is still in the page here.
    return () => fadeOut(el?.firstElementChild);
  }, []);
  return (
    <div ref={wrap} className="contents">
      {children}
    </div>
  );
}
