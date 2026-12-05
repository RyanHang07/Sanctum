import { StrictMode, Suspense, lazy } from "react";
import { createRoot } from "react-dom/client";
import "./styles.css";
import { AppShell } from "./components/AppShell";
import { TrayPanel } from "./windows/TrayPanel";
import { noteIdFromView } from "./lib/noteWindows";
import { startTheme, themeReady } from "./state/theme";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { lazyView } from "./lib/lazyView";

// The main window and the tray panel open from the first chunk. The other windows load their
// own view (a note window brings the editor); the dev tools never ship.
const NoteWindow = lazyView(() => import("./windows/NoteWindow").then((m) => m.NoteWindow));
const CompactTimer = lazyView(() => import("./windows/CompactTimer").then((m) => m.CompactTimer));
const InterceptWindow = lazyView(() => import("./windows/Intercept").then((m) => m.InterceptWindow));
const DevStateToggle = import.meta.env.DEV ? lazy(() => import("./components/DevStateToggle").then((m) => ({ default: m.DevStateToggle }))) : null;

// One bundle serves every window; the Tauri window config picks the view by hash. A note in its
// own window (2026-11-20) is #/note/<id>.
const view = window.location.hash.replace(/^#\/?/, "");
const noteId = noteIdFromView(view);

// Every window's root sits in a boundary: a render error shows a way to reload, never a blank window.
function Root() {
  if (view === "tray")
    return (
      <ErrorBoundary kind="window">
        <TrayPanel />
      </ErrorBoundary>
    );
  if (view === "compact")
    return (
      <ErrorBoundary kind="compact">
        <Suspense fallback={null}>
          <CompactTimer />
        </Suspense>
      </ErrorBoundary>
    );
  if (view === "intercept")
    return (
      <ErrorBoundary kind="window">
        <Suspense fallback={null}>
          <InterceptWindow />
        </Suspense>
      </ErrorBoundary>
    );
  if (noteId)
    return (
      <ErrorBoundary kind="window">
        <Suspense fallback={null}>
          <NoteWindow id={noteId} />
        </Suspense>
      </ErrorBoundary>
    );
  // The dev tools sit beside the app, not in it, so they stay mounted (and the mini timer keeps
  // listening) while the held page or onboarding takes over the shell.
  return (
    <>
      <ErrorBoundary kind="window" main>
        <AppShell />
      </ErrorBoundary>
      {DevStateToggle ? (
        <ErrorBoundary kind="silent">
          <Suspense fallback={null}>
            <DevStateToggle />
          </Suspense>
        </ErrorBoundary>
      ) : null}
    </>
  );
}

// Stub windows are transparent so their rounded corners show.
if (view === "tray" || view === "compact" || view === "intercept") document.body.style.background = "transparent";

// Every color is a theme variable (src/theme/palette.ts): the chosen theme is set before the
// first paint, in every window, and follows Windows and other windows from then on. A theme from
// the full catalog waits for it to load (a local file), so no other theme flashes first.
function boot() {
  startTheme();
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <Root />
    </StrictMode>,
  );
}
const ready = themeReady();
if (ready) void ready.then(boot, boot);
else boot();
