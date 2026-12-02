/** Live sound levels (0–1), written by real audio only: Core's voice
 *  while speaking, and the user's microphone while talking.
 *  Read every frame by the stage background; no React re-render. */
export const levels = { core: 0, user: 0 };
export type LevelSource = keyof typeof levels;
export function setLevel(source: LevelSource, value: number): void {
  levels[source] = Math.max(0, Math.min(1, value));
}
