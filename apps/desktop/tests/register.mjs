import { existsSync } from "node:fs";
import * as moduleNs from "node:module";
import { fileURLToPath } from "node:url";

if (typeof moduleNs.registerHooks === "function") {
  const TS_EXTS = [".ts", ".tsx", "/index.ts", "/index.tsx"];
  moduleNs.registerHooks({
    resolve(specifier, context, nextResolve) {
      if (
        (specifier.startsWith("./") || specifier.startsWith("../")) &&
        context.parentURL &&
        !/\.(ts|tsx|js|mjs|json)$/.test(specifier)
      ) {
        for (const ext of TS_EXTS) {
          const candidate = new URL(specifier + ext, context.parentURL);
          if (existsSync(fileURLToPath(candidate))) {
            return nextResolve(candidate.href, context);
          }
        }
      }
      return nextResolve(specifier, context);
    },
  });
} else {
  moduleNs.register("./ts-loader.mjs", import.meta.url);
}
