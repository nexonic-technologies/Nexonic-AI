import { Suspense, StrictMode, lazy } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { Ambient } from "./Ambient";
import { inDesktop, ipc } from "./lib/ipc";
import "./styles/app.css";
import "./styles/motion.css";
import "./styles/skin.css";

// M92: glassmorphism skin. Attribute scope lets it outrank lazy screen CSS.
document.documentElement.dataset.skin = "glass";

const MascotWindow = lazy(() => import("./components/NexoMascot").then((m) => ({ default: m.NexoMascot })));

const PointerWindow = lazy(() => import("./Pointer").then((m) => ({ default: m.Pointer })));

// Links open in your own browser. Without this they do nothing on a Mac and on Linux, and one in a
// reply could put another page in place of the app.
document.addEventListener("click", (e) => {
  const a = e.target instanceof Element ? e.target.closest<HTMLAnchorElement>("a[href]") : null;
  if (!a || !/^https?:/i.test(a.getAttribute("href") ?? "") || !inDesktop()) return;
  e.preventDefault();
  void ipc.openLink(a.href).catch(() => undefined);
});

// Floating companion windows share the bundle cleanly via query params (?ambient=1, ?mascot=1 or ?pointer=1).
const params = new URLSearchParams(location.search);
const ambient = params.has("ambient");
const mascot = params.has("mascot");
const pointer = params.has("pointer");

if (mascot) {
  document.documentElement.classList.add("mascot-mode");
  document.body.classList.add("mascot-body");
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {pointer ? (
      <Suspense fallback={null}>
        <PointerWindow />
      </Suspense>
    ) : mascot ? (
      <Suspense fallback={null}>
        <MascotWindow standalone />
      </Suspense>
    ) : ambient ? (
      <Ambient />
    ) : (
      <App />
    )}
  </StrictMode>,
);
