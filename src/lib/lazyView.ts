import { lazy, type ComponentType } from "react";

/**
 * A screen in its own chunk, loaded the first time it shows (React.lazy), with a preload for
 * the moment you ask for it. Once loaded it renders at once: lazy gets an already-settled
 * thenable, so a page that preloaded during the swap's fade never shows the empty fallback,
 * and the swap's rise animates the page, not a blank.
 */
export function lazyView<P extends object>(load: () => Promise<ComponentType<P>>) {
  let loaded: ComponentType<P> | undefined;
  let pending: Promise<ComponentType<P>> | undefined;
  const preload = () =>
    (pending ??= load().then(
      (c) => (loaded = c),
      (e: unknown) => {
        // A failed load isn't kept: the next preload tries again.
        pending = undefined;
        throw e;
      },
    ));
  const View = lazy(() =>
    loaded
      ? // A settled thenable: React reads it in the same render, without suspending.
        ({ then: (done: (m: { default: ComponentType<P> }) => void) => done({ default: loaded! }) } as unknown as Promise<{ default: ComponentType<P> }>)
      : preload().then((c) => ({ default: c })),
  );
  return Object.assign(View, { preload: () => void preload().catch(() => undefined) });
}
