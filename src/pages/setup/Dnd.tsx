import { useEffect, useState } from "react";
import { Switch } from "../../components/controls";
import { Row } from "./parts";
import { errorText, native } from "../../lib/native";
import { useStore } from "../../state/store";
import type { DndStatus } from "../../lib/types";
import { osCopy } from "../../lib/platformCopy";

// Setup › Sound and Alerts: Windows Do Not Disturb while sealed. Windows has no public switch,
// so Sanctum uses the internal one; the hint says plainly when this Windows won't allow it.

/** Also during quiet hours (off to start): batching notifications helped well-being and
 *  felt more productive (Fitz et al. 2019). */
export function DndQuietRow() {
  const [s, setS] = useState<DndStatus | null>(null);
  useEffect(() => void native.dndStatus().then(setS, () => undefined), []);
  if (!s?.supported) return null;
  const toggle = async (on: boolean) => {
    try {
      setS(await native.dndSetQuiet(on));
    } catch (e) {
      useStore.getState().showNotice({ lead: errorText(e) });
    }
  };
  return (
    <Row label="Do not disturb in quiet hours" hint="Holds notifications; alarms still ring">
      <Switch label="Do not disturb in quiet hours" checked={!!s.quiet} onChange={(v) => void toggle(v)} />
    </Row>
  );
}

export function DndRow() {
  const [s, setS] = useState<DndStatus | null>(null);
  const sealed = useStore((st) => st.appState === "sealed");
  useEffect(() => {
    let live = true;
    void native
      .dndStatus()
      .then((v) => live && setS(v))
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [sealed]);
  const toggle = async (on: boolean) => {
    try {
      setS(await native.dndSetEnabled(on));
    } catch (e) {
      useStore.getState().showNotice({ lead: errorText(e) });
    }
  };
  const hint = !s
    ? undefined
    : !s.supported
      ? osCopy().dndUnsupported
      : s.active
        ? "On now. Alarms still ring."
        : "Holds notifications; alarms still ring";
  return (
    <Row label="Do not disturb while sealed" hint={hint}>
      <Switch label="Do not disturb while sealed" checked={s?.enabled ?? true} onChange={(v) => void toggle(v)} />
    </Row>
  );
}
