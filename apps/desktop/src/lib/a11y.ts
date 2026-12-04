/** Accessibility helpers: modal keyboard Tab focus-trapping and focus restoration (Phase K). */

import { useEffect, type RefObject } from "react";

const FOCUSABLE_SELECTOR =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

export function listFocusable(container: HTMLElement): HTMLElement[] {
  return Array.from(container.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR)).filter(
    (el) => el.offsetParent !== null || el === document.activeElement,
  );
}

/** Keeps Tab / Shift+Tab cycling within an active aria-modal dialog. */
export function trapDialogTabKey(e: KeyboardEvent, container: HTMLElement | null): void {
  if (e.key !== "Tab" || !container) return;
  const items = listFocusable(container);
  if (items.length === 0) return;
  const first = items[0]!;
  const last = items[items.length - 1]!;
  const active = document.activeElement as HTMLElement | null;
  if (e.shiftKey) {
    if (!active || active === first || !container.contains(active)) {
      e.preventDefault();
      last.focus();
    }
  } else if (!active || active === last || !container.contains(active)) {
    e.preventDefault();
    first.focus();
  }
}

export function useDialogFocusTrap(active: boolean, containerRef: RefObject<HTMLElement | null>): void {
  useEffect(() => {
    if (!active) return;
    const prev = document.activeElement as HTMLElement | null;
    const node = containerRef.current;
    const onKey = (e: KeyboardEvent) => trapDialogTabKey(e, containerRef.current);
    document.addEventListener("keydown", onKey);
    if (node) {
      const items = listFocusable(node);
      if (items[0] && !node.contains(document.activeElement)) items[0].focus();
    }
    return () => {
      document.removeEventListener("keydown", onKey);
      prev?.focus?.();
    };
  }, [active, containerRef]);
}
