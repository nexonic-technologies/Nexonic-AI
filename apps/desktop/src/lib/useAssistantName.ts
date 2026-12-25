import { useEffect, useState } from "react";
import { setAssistantName } from "./assistant";
import { inDesktop, ipc, type Personalization } from "./ipc";

/** Keeps the assistant's chosen name in step in the windows beside the main one. */
export function useAssistantName(on = true): void {
  const [, tick] = useState(0);
  useEffect(() => {
    if (!on || !inDesktop()) return;
    let alive = true;
    let unlisten: (() => void) | undefined;
    const apply = (p: Personalization | null | undefined) => {
      if (alive && p && setAssistantName(p.assistantName)) tick((n) => n + 1);
    };
    void ipc.personalizationGet().then(apply).catch(() => {});
    void import("@tauri-apps/api/event").then(async ({ listen }) => {
      const u = await listen<Personalization>("personalization-changed", (e) => apply(e.payload));
      if (alive) unlisten = u;
      else u();
    });
    return () => { alive = false; unlisten?.(); };
  }, [on]);
}
