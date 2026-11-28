/** The user's own avatar clips (Settings → Avatars), loaded from the app's
 *  data folder. Without one, the bundled clip plays. */

import { useCallback, useEffect, useRef, useState } from "react";
import { ipc, type AvatarStatus } from "./ipc";

export type AgentKey = "sharee" | "nexa";
export type CustomClip = { url: string; face: { cx: number; cy: number; w: number } };

export function useCustomAvatars() {
  const [status, setStatus] = useState<AvatarStatus | null>(null);
  const [clips, setClips] = useState<Partial<Record<AgentKey, CustomClip>>>({});
  const urls = useRef<string[]>([]);

  const refresh = useCallback(async () => {
    const s = await ipc.avatarStatus().catch(() => null);
    setStatus(s);
    const next: Partial<Record<AgentKey, CustomClip>> = {};
    for (const key of ["sharee", "nexa"] as AgentKey[]) {
      const meta = s?.[key];
      if (!meta) continue;
      const bytes = await ipc.avatarClip(key).catch(() => null);
      if (!bytes) continue;
      const url = URL.createObjectURL(new Blob([bytes], { type: "video/mp4" }));
      next[key] = { url, face: meta.face };
    }
    for (const u of urls.current) URL.revokeObjectURL(u);
    urls.current = Object.values(next).map((c) => c!.url);
    setClips(next);
  }, []);

  useEffect(() => {
    void refresh();
    return () => { for (const u of urls.current) URL.revokeObjectURL(u); };
  }, [refresh]);

  return { status, clips, refresh };
}
