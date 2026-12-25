import { useCallback, useEffect, useState } from "react";

/** Small persisted value for UI preferences and the local focus list.
 *  Storage can be unavailable; the value then lives in memory only. */
export function usePersisted<T>(key: string, initial: T): [T, (v: T | ((p: T) => T)) => void] {
  const [value, setValue] = useState<T>(() => {
    try {
      const raw = localStorage.getItem(`nexonic:${key}`);
      return raw ? (JSON.parse(raw) as T) : initial;
    } catch {
      return initial;
    }
  });
  useEffect(() => {
    try {
      localStorage.setItem(`nexonic:${key}`, JSON.stringify(value));
    } catch {
      /* storage unavailable: keep in memory */
    }
  }, [key, value]);
  // The main window, the orb and the small assistant window share these settings:
  // a change in one (voice off, another voice, the theme) reaches the others at once.
  useEffect(() => {
    const id = `nexonic:${key}`;
    const take = (raw: string | null) => {
      if (raw === null) return;
      setValue((cur) => {
        if (JSON.stringify(cur) === raw) return cur;
        try {
          return JSON.parse(raw) as T;
        } catch {
          return cur;
        }
      });
    };
    const onStorage = (e: StorageEvent) => { if (e.key === id) take(e.newValue); };
    window.addEventListener("storage", onStorage);
    return () => window.removeEventListener("storage", onStorage);
  }, [key]);
  const set = useCallback((v: T | ((p: T) => T)) => setValue(v), []);
  return [value, set];
}

export function useReducedMotion(): boolean {
  const q = "(prefers-reduced-motion: reduce)";
  const [reduced, setReduced] = useState(() => matchMedia(q).matches);
  useEffect(() => {
    const m = matchMedia(q);
    const on = () => setReduced(m.matches);
    m.addEventListener("change", on);
    return () => m.removeEventListener("change", on);
  }, []);
  return reduced;
}
