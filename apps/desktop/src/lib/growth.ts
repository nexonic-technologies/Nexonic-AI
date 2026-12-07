import { useEffect, useState } from "react";
import { inDesktop, ipc } from "./ipc";

/** What Nexo has really built up on this device. Drives the orb's colour and inner sparks. */
export interface Growth {
  /** Memories the user can see in Memory Studio. */
  memories: number;
  /** Things Nexo learned about you plus active skills. */
  learned: number;
  skills: number;
  /** Tools and actions Nexo has completed successfully. */
  experience: number;
  /** 0–1 levels on a log scale, so early growth is visible and it never saturates quickly. */
  memoryK: number;
  knowledgeK: number;
  experienceK: number;
}

export const EMPTY_GROWTH: Growth = { memories: 0, learned: 0, skills: 0, experience: 0, memoryK: 0, knowledgeK: 0, experienceK: 0 };

const level = (n: number, full: number) => Math.min(1, Math.log1p(Math.max(0, n)) / Math.log1p(full));

export function growthFrom(memories: number, learned: number, skills: number, experience: number): Growth {
  return {
    memories,
    learned,
    skills,
    experience,
    memoryK: level(memories, 400),
    knowledgeK: level(learned + skills * 3, 120),
    experienceK: level(experience, 300),
  };
}

async function readGrowth(): Promise<Growth> {
  const [mem, learned, skills, outcomes] = await Promise.all([
    ipc.memorySummary().catch(() => null),
    ipc.learnedList().catch(() => null),
    ipc.skillsState().catch(() => null),
    ipc.outcomeList().catch(() => null),
  ]);
  const ok = (outcomes ?? []).filter((o) => o.status === "done").length;
  return growthFrom(mem?.userVisible ?? 0, learned?.length ?? 0, skills?.active.filter((s) => s.enabled !== false).length ?? 0, ok);
}

/** Reads real growth on mount, whenever `bump` changes (e.g. after a reply), and once a minute. */
export function useGrowth(bump: unknown): Growth {
  const [g, setG] = useState<Growth>(EMPTY_GROWTH);
  useEffect(() => {
    if (!inDesktop()) return;
    let gone = false;
    const load = () => void readGrowth().then((v) => { if (!gone) setG(v); }).catch(() => undefined);
    load();
    const id = window.setInterval(load, 60_000);
    return () => { gone = true; window.clearInterval(id); };
  }, [bump]);
  return g;
}

/** One-line plain description, used as the orb's label. */
export function describeGrowth(g: Growth): string {
  return `${g.memories} memories · ${g.learned} things learned · ${g.skills} skills · ${g.experience} tasks done`;
}
