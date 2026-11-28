/** The user's own avatar clips (Settings → Avatars), loaded from the app's
 *  data folder. Without them, the bundled clips play. `ready` turns true once
 *  the app knows which clips to show, so the original never flashes first. */

import { useCallback, useEffect, useRef, useState } from "react";
import { ipc, type AvatarKind, type AvatarStatus } from "./ipc";

export type AgentKey = "sharee" | "nexa";
export type CustomClip = { url: string; face: { cx: number; cy: number; w: number } };
export type CustomSet = Partial<Record<AvatarKind, CustomClip>>;

const KINDS: AvatarKind[] = ["idle", "chat", "talk"];

export function useCustomAvatars() {
  const [status, setStatus] = useState<AvatarStatus | null>(null);
  const [clips, setClips] = useState<Partial<Record<AgentKey, CustomSet>>>({});
  const [ready, setReady] = useState(false);
  const urls = useRef<string[]>([]);

  const refresh = useCallback(async () => {
    const s = await ipc.avatarStatus().catch(() => null);
    const next: Partial<Record<AgentKey, CustomSet>> = {};
    const made: string[] = [];
    for (const agent of ["sharee", "nexa"] as AgentKey[]) {
      for (const kind of KINDS) {
        const meta = s?.[agent]?.[kind];
        if (!meta) continue;
        const bytes = await ipc.avatarClip(agent, kind).catch(() => null);
        if (!bytes) continue;
        const url = URL.createObjectURL(new Blob([bytes], { type: "video/mp4" }));
        made.push(url);
        next[agent] = { ...next[agent], [kind]: { url, face: meta.face } };
      }
    }
    for (const u of urls.current) URL.revokeObjectURL(u);
    urls.current = made;
    setStatus(s);
    setClips(next);
    setReady(true);
  }, []);

  useEffect(() => {
    void refresh();
    return () => { for (const u of urls.current) URL.revokeObjectURL(u); };
  }, [refresh]);

  return { status, clips, ready, refresh };
}
