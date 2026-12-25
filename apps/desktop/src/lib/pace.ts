/** How often the 3D pictures are drawn. Full speed while the computer keeps up; on one that is slow
 *  at it (no graphics card, an old PC, a virtual machine) most of the time stays free for typing,
 *  clicking and answers. All pictures of a window are drawn in the same frames. */

/** Slower than this per frame is noticed (about 30 pictures a second). */
const FINE_MS = 34;
/** With animations off, or while you work somewhere else, ten pictures a second are plenty. */
const CALM_MS = 100;

export class Pacer {
  private now = -1;
  private cost = 0;
  private drew = false;
  private last = { full: -1e9, calm: -1e9 };
  private yes = { full: true, calm: true };

  /** Whether to draw in the frame of this time stamp. */
  due(now: number, calm: boolean): boolean {
    if (now !== this.now) {
      const took = now - this.now;
      // Longer pauses are a hidden window, not work.
      if (this.drew && took < 2500) this.cost += (took - this.cost) * (this.cost ? 0.25 : 1);
      this.drew = false;
      this.now = now;
      const gap = this.gap;
      this.yes.full = now - this.last.full >= gap;
      this.yes.calm = now - this.last.calm >= Math.max(gap, CALM_MS) - 4;
      if (this.yes.full) this.last.full = now;
      if (this.yes.calm) this.last.calm = now;
    }
    const yes = calm ? this.yes.calm : this.yes.full;
    if (yes) this.drew = true;
    return yes;
  }

  /** The least time between two pictures, in ms. */
  get gap(): number {
    return this.cost > FINE_MS ? Math.min(4000, (this.cost - 20) * 4) : 0;
  }

  /** Every picture takes a fifth of a second or more: this computer has no graphics card for them. */
  get heavy(): boolean {
    return this.cost > 200;
  }
}

const shared = new Pacer();
let heavySince = 0;
export function drawNow(now: number, calm = false): boolean {
  const yes = shared.due(now, calm);
  // Then the blur and the glowing edges go too: they cost as much with every letter you type.
  if (!shared.heavy) heavySince = 0;
  else if (!heavySince) heavySince = now;
  else if (now - heavySince > 2500 && typeof document !== "undefined") document.documentElement.dataset.light = "on";
  return yes;
}
/** You are looking at another window. */
export const elsewhere = (): boolean => typeof document !== "undefined" && !document.hasFocus();
