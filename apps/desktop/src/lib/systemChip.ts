import type { SystemInfo } from "./ipc";

/** True only on Apple macOS / Darwin hosts where SF Pro Apple glyph renders cleanly. */
export function isAppleOs(osName?: string): boolean {
  return /mac|darwin/i.test(osName ?? "");
}

/** Short hardware chip label suitable for compact sidebar cards and capability rows. */
export function chipShort(brand: string, osName?: string): string {
  const clean = brand.trim();
  const apple = clean.match(/Apple\s+(M\d+(?:\s+(?:Pro|Max|Ultra))?)/i);
  if (apple?.[1]) return apple[1];
  const snap = clean.match(/(Snapdragon\s*\w*|Tensor\s*\w*|Exynos\s*\w*)/i);
  if (snap?.[1]) return snap[1].trim();
  const ryzen = clean.match(/Ryzen\s*(\d+)/i);
  if (ryzen?.[1]) return `Ryzen ${ryzen[1]}`;
  const core = clean.match(/i([3579])-/i);
  if (core?.[1]) return `Core i${core[1]}`;

  if (/android/i.test(osName ?? "")) return "Android";
  if (/win/i.test(osName ?? "")) return "Win";
  if (/linux|ubuntu|fedora|debian/i.test(osName ?? "")) return "Linux";

  if (!clean || /^unknown\b/i.test(clean)) return "CPU";
  const last = clean.split(/\s+/).slice(-1)[0];
  return last && !/^processor$/i.test(last) ? last.slice(0, 10) : "CPU";
}

export function systemTooltip(sys: SystemInfo | null, gbText: string): string | undefined {
  if (!sys) return undefined;
  const memLabel = isAppleOs(sys.osName) ? "unified memory" : "memory";
  return `${sys.chip} · ${gbText} ${memLabel} · ${sys.cpuCores} cores · ${sys.osName} ${sys.osVersion}`.trim();
}
