/** Live sound levels (0–1), written by real audio only: Sharee's and Nexa's
 *  voices while they speak, and the user's microphone while they talk.
 *  Read every frame by the stage background; no React re-render. */
export const levels = { sharee: 0, nexa: 0, user: 0 };
export type LevelSource = keyof typeof levels;
export function setLevel(source: LevelSource, value: number): void {
  levels[source] = Math.max(0, Math.min(1, value));
}
