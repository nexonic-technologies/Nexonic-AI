import { Suspense, lazy, useCallback, useRef, useState } from "react";
import { Icon } from "./Icon";
import type { PendingContext } from "./ContextSheet";
import {
  checkContextPermission,
  CONTEXT_FILE_ACCEPT,
  CONTEXT_MENU_ITEMS,
  contextFromCamera,
  contextFromScreen,
  contextFromText,
  type ContextAction,
  type ContextKind,
  type ContextMenuChoice,
  type ContextNotice,
} from "../lib/contextTools";
import { inDesktop, ipc, type BrainStatus, type Capability, type FoundFile, type PermissionsView } from "../lib/ipc";
import { ai } from "../lib/assistant";

const ContextSheet = lazy(() => import("./ContextSheet").then((m) => ({ default: m.ContextSheet })));
const SearchSheet = lazy(() => import("./ContextSheet").then((m) => ({ default: m.SearchSheet })));
const WebsiteSheet = lazy(() => import("./ContextSheet").then((m) => ({ default: m.WebsiteSheet })));

export interface UseContextCaptureOptions {
  perms: PermissionsView | null;
  onPerms: (next: PermissionsView | null) => void;
  onNotice: (notice: ContextNotice | null) => void;
}

/** Shared Phase D / M14 context-capture state and actions for main & Ambient windows. */
export function useContextCapture({ perms, onPerms, onNotice }: UseContextCaptureOptions) {
  const [ctx, setCtx] = useState<PendingContext | null>(null);
  const [reading, setReading] = useState<ContextKind | null>(null);
  const [searchOpen, setSearchOpen] = useState(false);
  const [webOpen, setWebOpen] = useState(false);
  const fileRef = useRef<HTMLInputElement>(null);

  const permsRef = useRef(perms);
  permsRef.current = perms;

  const need = useCallback((cap: Capability, name: string, retry: () => void): boolean => {
    onNotice(null);
    const gate = checkContextPermission(inDesktop(), permsRef.current, cap);
    if (gate === "ok") return true;
    if (gate === "not_desktop") {
      onNotice({ text: "This works in the desktop app." });
      return false;
    }
    if (gate === "stopped") {
      onNotice({ text: "Emergency stop is on. Resume in Awareness & System first." });
      return false;
    }
    onNotice({
      text: `${name} is off in Nexonic AI. It is used only when you ask.`,
      action: {
        label: `Turn on ${name}`,
        run: () => {
          void ipc.setPermission(cap, true).then((p) => {
            onPerms(p);
            onNotice(null);
            window.setTimeout(retry, 0);
          });
        },
      },
    });
    return false;
  }, [onNotice, onPerms]);

  const readAs = useCallback(async (kind: ContextKind, get: () => Promise<PendingContext | null>) => {
    setReading(kind);
    try {
      const next = await get();
      if (next) setCtx(next);
      return true;
    } catch (err) {
      onNotice({ text: String(err) });
      return false;
    } finally {
      setReading(null);
    }
  }, [onNotice]);

  const actionsRef = useRef<Record<ContextAction, () => void>>({
    look: () => {},
    selection: () => {},
    camera: () => {},
    search: () => {},
    website: () => {},
  });

  actionsRef.current = {
    look: () => {
      if (!need("Screen", "Screen", () => actionsRef.current.look())) return;
      void readAs("screen", async () => {
        const s = await ipc.seeScreen();
        return s && contextFromScreen(s);
      });
    },
    selection: () => {
      if (!need("Applications", "Applications", () => actionsRef.current.selection())) return;
      void readAs("selection", async () => {
        const c = await ipc.contextSelection();
        return c && contextFromText("apps", "Selected text", c);
      });
    },
    camera: () => {
      if (!need("Camera", "Camera", () => actionsRef.current.camera())) return;
      void readAs("camera", async () => {
        try {
          const c = await ipc.contextCamera();
          if (c) return contextFromCamera(c);
        } catch {
          /* Fall through to cross-platform WebView camera detection on Windows/Linux/Android/Dev */
        }
        const { detectCameraSnapshotWeb } = await import("../lib/sensors");
        const det = await detectCameraSnapshotWeb();
        return contextFromCamera({
          label: "Camera · detection",
          text: det.text,
          truncated: det.truncated,
          preview: det.preview,
        });
      });
    },
    search: () => {
      if (need("FilesAndFolders", "Files & Folders", () => actionsRef.current.search())) setSearchOpen(true);
    },
    website: () => {
      if (need("WebsiteContext", "Website context", () => actionsRef.current.website())) setWebOpen(true);
    },
  };

  const trigger = useCallback((action: ContextAction) => {
    actionsRef.current[action]();
  }, []);

  const openFile = useCallback((file: File) => {
    if (!need("FilesAndFolders", "Files & Folders", () => undefined)) return;
    void readAs("file", async () => {
      const c = await ipc.contextFile(file);
      return c && contextFromText("file", "A file", c);
    });
  }, [need, readAs]);

  const openFoundFile = useCallback((f: FoundFile) => {
    setSearchOpen(false);
    void readAs("file", async () => {
      const c = await ipc.contextOpenFound(f.path);
      return c && contextFromText("file", "A file", c);
    });
  }, [readAs]);

  const readWebsite = useCallback(async (url: string) => {
    setReading("website");
    try {
      const c = await ipc.contextWebsite(url);
      if (c) {
        setWebOpen(false);
        setCtx(contextFromText("world", "A website", c));
      }
    } finally {
      setReading(null);
    }
  }, []);

  const pickFile = useCallback(() => {
    if (!need("FilesAndFolders", "Files & Folders", () => fileRef.current?.click())) return;
    fileRef.current?.click();
  }, [need]);

  const pickMenu = useCallback((choice: ContextMenuChoice) => {
    if (choice === "file") {
      pickFile();
      return;
    }
    trigger(choice);
  }, [pickFile, trigger]);

  const closeAnyModal = useCallback((): boolean => {
    if (ctx) { setCtx(null); return true; }
    if (searchOpen) { setSearchOpen(false); return true; }
    if (webOpen) { setWebOpen(false); return true; }
    return false;
  }, [ctx, searchOpen, webOpen]);

  return {
    ctx,
    setCtx,
    reading,
    searchOpen,
    setSearchOpen,
    webOpen,
    setWebOpen,
    fileRef,
    trigger,
    pickMenu,
    openFile,
    openFoundFile,
    readWebsite,
    closeAnyModal,
  };
}

/** Shared crosshair menu button used by Composer and Ambient. */
export function ContextTrigger({
  reading,
  onPick,
  buttonClassName = "focus-btn",
  iconSize = 20,
  menuOpen,
  onMenuOpen,
}: {
  reading: ContextKind | null;
  onPick: (choice: ContextMenuChoice) => void;
  buttonClassName?: string;
  iconSize?: number;
  menuOpen: boolean;
  onMenuOpen: (open: boolean) => void;
}) {
  return (
    <div className="focus-wrap">
      <button
        type="button"
        className={buttonClassName}
        data-state={reading ? "looking" : "idle"}
        onClick={() => onMenuOpen(!menuOpen)}
        disabled={reading !== null}
        aria-haspopup="menu"
        aria-expanded={menuOpen}
        title={reading ? "Reading…" : `Give ${ai()} something to look at`}
        aria-label={reading ? "Reading what you chose" : `Give ${ai()} something to look at`}
      >
        <Icon name="crosshair" size={iconSize} />
      </button>
      {menuOpen && (
        <div className="context-menu" role="menu" onMouseLeave={() => onMenuOpen(false)}>
          {CONTEXT_MENU_ITEMS.map((item) => (
            <button
              key={item.id}
              type="button"
              role="menuitem"
              onClick={() => {
                onMenuOpen(false);
                onPick(item.id);
              }}
            >
              <Icon name={item.icon} size={16} />
              <span><b>{item.title}</b><small>{item.subtitle}</small></span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/** Shared lazy-loaded ContextSheet / SearchSheet / WebsiteSheet overlay stack + file picker. */
export function ContextDialogs({
  ctx,
  searchOpen,
  webOpen,
  question,
  brain,
  brainLabel,
  cloud,
  fileRef,
  onFile,
  onCloseCtx,
  onCloseSearch,
  onCloseWeb,
  onAsk,
  onOpenFound,
  onReadWebsite,
}: {
  ctx: PendingContext | null;
  searchOpen: boolean;
  webOpen: boolean;
  question: string;
  brain: BrainStatus | null;
  brainLabel: string;
  cloud: boolean;
  fileRef: React.RefObject<HTMLInputElement | null>;
  onFile: (file: File) => void;
  onCloseCtx: () => void;
  onCloseSearch: () => void;
  onCloseWeb: () => void;
  onAsk: (question: string, text: string, image?: string) => void;
  onOpenFound: (f: FoundFile) => void;
  onReadWebsite: (url: string) => Promise<void>;
}) {
  return (
    <>
      <input
        ref={fileRef}
        type="file"
        hidden
        accept={CONTEXT_FILE_ACCEPT}
        onChange={(e) => {
          const f = e.target.files?.[0];
          e.target.value = "";
          if (f) onFile(f);
        }}
      />
      {ctx && (
        <Suspense fallback={null}>
          <ContextSheet
            ctx={ctx}
            question={question}
            brain={brainLabel}
            cloud={cloud}
            pictures={!!brain?.pictures}
            onClose={onCloseCtx}
            onAsk={onAsk}
          />
        </Suspense>
      )}
      {searchOpen && (
        <Suspense fallback={null}>
          <SearchSheet
            onClose={onCloseSearch}
            onSearch={(q) => ipc.contextSearch(q)}
            onOpen={onOpenFound}
          />
        </Suspense>
      )}
      {webOpen && (
        <Suspense fallback={null}>
          <WebsiteSheet
            onClose={onCloseWeb}
            onRead={onReadWebsite}
          />
        </Suspense>
      )}
    </>
  );
}
