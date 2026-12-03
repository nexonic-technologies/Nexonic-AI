import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const DESKTOP_SRC = resolve(import.meta.dirname, "../src");

test("every modal scrim dialog declares aria-modal and Escape close handling", () => {
  const modalFiles = [
    {
      file: "components/ContextSheet.tsx",
      expectedDialogs: 3,
      hasEscape: (src: string) => (src.match(/e\.key === "Escape"/g) ?? []).length >= 3,
    },
    {
      file: "components/VoiceSettings.tsx",
      expectedDialogs: 1,
      hasEscape: (src: string) => src.includes('e.key === "Escape"'),
    },
    {
      file: "components/MemoryReview.tsx",
      expectedDialogs: 1,
      hasEscape: (src: string) => src.includes('e.key === "Escape"'),
    },
  ];

  for (const item of modalFiles) {
    const src = readFileSync(resolve(DESKTOP_SRC, item.file), "utf8");
    const dialogs = (src.match(/role="dialog"/g) ?? []).length;
    const modals = (src.match(/aria-modal="true"/g) ?? []).length;
    assert.equal(dialogs, item.expectedDialogs, `${item.file} dialog count`);
    assert.equal(modals, item.expectedDialogs, `${item.file} aria-modal count`);
    assert.ok(item.hasEscape(src), `${item.file} Escape handler`);
  }

  const appSrc = readFileSync(resolve(DESKTOP_SRC, "App.tsx"), "utf8");
  const appModals = (appSrc.match(/aria-modal="true"/g) ?? []).length;
  assert.ok(appModals >= 4, `Expected >=4 modal dialogs in App.tsx, saw ${appModals}`);
  assert.ok(appSrc.includes('e.key === "Escape"'), "Global Escape close in App.tsx");
});
