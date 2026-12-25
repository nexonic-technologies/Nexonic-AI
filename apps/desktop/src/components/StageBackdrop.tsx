import { drawNow, elsewhere } from "../lib/pace";
import { useEffect, useRef } from "react";
import * as THREE from "three";
import type { MotionLevel, Theme } from "@nexonic/design-system";
import { levels } from "../lib/levels";

/**
 * Interactive Three.js fluid silk wave backdrop + 5 subtle corner intelligence wisps
 * strictly behind Core. Reads active `--core-rgb`, `--core-glow-rgb`, and
 * `--intelligence` tokens so Light/Dark modes and all 4 accent palettes harmonize
 * automatically while keeping the 3D Core and cognitive node labels razor-sharp.
 * Never fakes voice activity: motion stays calm until real audio or speech wakes it.
 *
 * M109: a living neural web behind the core. Drifting nodes link up into a
 * constellation, tinted like the ring sector they sit behind; near the cursor
 * the links light up and lean toward it, and a click sends a wave through the
 * web. When a faculty's real work reaches the core, a wave in that faculty's
 * colour runs out from the core across the web. The web grows a little
 * brighter as the core holds more memories.
 */

const NODE_HEX: Record<string, string> = {
  Reasoning: "#9d7bff",
  Perception: "#3fc8ff",
  Memory: "#ff5fa8",
  Planning: "#9ef05a",
  Learning: "#ffd24a",
  Action: "#ff7a45",
};

const NODE_ORDER = ["Reasoning", "Perception", "Memory", "Planning", "Learning", "Action"] as const;
/** Screen angles of each faculty's sector (match the ring in NeuralCore). */
const NODE_ANGLES: Record<string, number> = {
  Reasoning: 2.35, Perception: 0.8, Memory: 2.95, Planning: 0.2, Learning: 3.75, Action: -0.6,
};

const SPEED_SCALE: Record<MotionLevel, number> = {
  off: 0,
  minimal: 0.35,
  balanced: 1,
  cinematic: 1.45,
};

function clamp01(n: number): number {
  return Math.min(1, Math.max(0, n));
}

function readRgbTriplet(style: CSSStyleDeclaration, prop: string, fallback: [number, number, number]): THREE.Color {
  const raw = style.getPropertyValue(prop).trim();
  const parts = raw.split(/\s+/).map(Number);
  if (parts.length === 3 && parts.every((v) => Number.isFinite(v))) {
    return new THREE.Color(parts[0]! / 255, parts[1]! / 255, parts[2]! / 255);
  }
  return new THREE.Color(fallback[0], fallback[1], fallback[2]);
}

function readCssColor(style: CSSStyleDeclaration, prop: string, fallback: string): THREE.Color {
  const raw = style.getPropertyValue(prop).trim();
  if (raw) {
    try {
      return new THREE.Color(raw);
    } catch {
      // fall through
    }
  }
  return new THREE.Color(fallback);
}

const VERT = /* glsl */ `
  varying vec2 vUv;
  void main() {
    vUv = uv;
    gl_Position = vec4(position.xy, 0.0, 1.0);
  }
`;

const FRAG = /* glsl */ `
  precision highp float;
  varying vec2 vUv;

  uniform float uTime;
  uniform float uLight;
  uniform float uActivity;
  uniform vec2 uRes;
  uniform vec2 uPointer;
  uniform vec3 uRipple; // xy = norm pos, z = age [0..1]
  uniform vec3 uCorePrimary;
  uniform vec3 uCoreGlow;
  uniform vec3 uCore;
  uniform vec3 uFocusCol;
  uniform float uFocusK;
  uniform vec3 uNodeCol[6];
  uniform float uNodeAng[6];
  uniform vec3 uFeedCol;
  uniform float uFeedAge; // 0..1 while a feed wave runs, else 0
  uniform float uMass;
  uniform float uWeb;     // 0 = web off (motion off)

  float hash(vec2 p) {
    p = fract(p * vec2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
  }

  float noise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    float a = hash(i);
    float b = hash(i + vec2(1.0, 0.0));
    float c = hash(i + vec2(0.0, 1.0));
    float d = hash(i + vec2(1.0, 1.0));
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
  }

  float fbm(vec2 p) {
    float v = 0.0;
    float a = 0.5;
    mat2 rot = mat2(0.82, -0.57, 0.57, 0.82);
    for (int i = 0; i < 4; i++) {
      v += a * noise(p);
      p = rot * p * 1.92;
      a *= 0.5;
    }
    return v;
  }

  // the ring's colour at an angle around the core
  vec3 sectorCol(float th) {
    vec3 acc = vec3(0.0); float ws = 0.0;
    for (int i = 0; i < 6; i++) {
      float d = atan(sin(th - uNodeAng[i]), cos(th - uNodeAng[i]));
      float w = exp(-pow(d / 0.7, 2.0));
      acc += uNodeCol[i] * w; ws += w;
    }
    return acc / max(ws, 1e-3);
  }

  vec2 cellPt(vec2 c) {
    float h = hash(c);
    float h2 = hash(c + 17.31);
    float sp = 0.18 + 0.22 * h;
    return c + 0.5 + 0.36 * vec2(sin(uTime * sp + h * 6.283), cos(uTime * sp * 0.9 + h2 * 6.283));
  }

  float segDist(vec2 p, vec2 a, vec2 b) {
    vec2 pa = p - a, ba = b - a;
    float h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-5), 0.0, 1.0);
    return length(pa - ba * h);
  }

  // Constellation web: returns x = link light, y = node light.
  vec2 web(vec2 g, vec2 gPtr, float ptrK, float scale) {
    vec2 id = floor(g);
    vec2 pts[9];
    for (int y = -1; y <= 1; y++) {
      for (int x = -1; x <= 1; x++) {
        vec2 c = id + vec2(float(x), float(y));
        vec2 p = cellPt(c);
        // nodes lean toward the cursor
        vec2 tp = gPtr - p;
        p += tp * 0.16 * ptrK * exp(-dot(tp, tp) / 6.0);
        pts[(y + 1) * 3 + (x + 1)] = p;
      }
    }
    float links = 0.0;
    float nodes = 0.0;
    for (int i = 0; i < 9; i++) {
      float d = length(g - pts[i]);
      float tw = 0.55 + 0.45 * sin(uTime * (1.3 + hash(floor(pts[i])) * 2.0) + hash(floor(pts[i]) + 3.1) * 6.283);
      nodes += smoothstep(0.075, 0.0, d) * tw + exp(-d * d * 60.0) * 0.25 * tw;
      if (i != 4) {
        vec2 a = pts[4];
        vec2 b = pts[i];
        float len = length(b - a);
        float fade = smoothstep(1.55, 0.7, len);
        float near = exp(-dot((a + b) * 0.5 - gPtr, (a + b) * 0.5 - gPtr) / 5.5) * ptrK;
        float w = 0.02 + near * 0.016;
        links += smoothstep(w, 0.0, segDist(g, a, b)) * fade * (0.45 + near * 2.2);
      }
    }
    return vec2(links, nodes);
  }

  float wisp(vec2 uv, vec2 center, float aspect, float r) {
    vec2 d = uv - center;
    d.x *= aspect;
    float dist = length(d);
    return exp(-dist * dist / max(0.0001, r * r));
  }

  void main() {
    vec2 uv = vUv;
    float aspect = max(0.5, uRes.x / max(1.0, uRes.y));

    // Gentle pointer parallax + click ripple distortion
    vec2 par = (uPointer - 0.5) * vec2(0.045, 0.032);
    vec2 q = uv + par * 0.5;
    if (uRipple.z > 0.001 && uRipple.z < 1.0) {
      vec2 rd = uv - uRipple.xy;
      rd.x *= aspect;
      float rDist = length(rd);
      float ring = exp(-pow((rDist - uRipple.z * 0.85) * 8.5, 2.0)) * (1.0 - uRipple.z);
      q += normalize(rd + 1e-4) * ring * 0.022;
    }

    // Dual-layer silk wave folds gliding symmetrically through Core
    float t = uTime;
    float n1 = fbm(vec2(q.x * 2.1 + t * 0.08, q.y * 2.4 - t * 0.05));
    float n2 = fbm(vec2(q.x * 3.1 - t * 0.06 + n1 * 0.85, q.y * 2.0 + t * 0.04));

    float foldA = sin((q.y - 0.52 + (q.x - 0.5) * 0.14) * 7.5 + n1 * 4.4 - t * 0.28);
    float foldB = cos((q.y - 0.44 - (q.x - 0.5) * 0.12) * 6.0 + n2 * 4.0 + t * 0.22);
    float silkA = smoothstep(-0.35, 0.92, foldA) * (0.45 + 0.55 * n2);
    float silkB = smoothstep(-0.25, 0.95, foldB) * (0.40 + 0.60 * n1);

    // Subtle spectral horizontal blend across stage
    float leftW = smoothstep(0.68, 0.08, q.x);
    float rightW = smoothstep(0.32, 0.92, q.x);
    float midW = exp(-pow((q.x - 0.5) * 3.2, 2.0));

    vec3 centerCol = mix(uCore, uFocusCol, uFocusK * 0.72);
    vec3 silkCol = (uCorePrimary * leftW + centerCol * midW * 0.9 + uCoreGlow * rightW) / max(0.6, leftW + midW * 0.9 + rightW);

    // Keep foreground crisp behind the centred 3D Core
    float clearCore = smoothstep(0.08, 0.36, length((uv - vec2(0.5, 0.44)) * vec2(aspect * 0.82, 1.0)));
    float clearMask = 0.28 + 0.72 * clearCore;

    // Vignette towards stage borders so backdrop breathes into chrome cleanly
    float vigX = smoothstep(0.0, 0.16, uv.x) * smoothstep(1.0, 0.84, uv.x);
    float vigY = smoothstep(0.0, 0.18, uv.y) * smoothstep(1.0, 0.80, uv.y);
    float edgeMask = vigX * vigY;

    float silkEnergy = (silkA * 0.56 + silkB * 0.44) * clearMask * edgeMask;
    float baseGain = uLight > 0.5 ? 0.115 : 0.165;
    float liveGain = 1.0 + uActivity * 0.42;

    // 5 subtle drifting corner & crown intelligence wisps
    float w1 = wisp(uv, vec2(0.09 + 0.025 * sin(t * 0.31), 0.15 + 0.02 * cos(t * 0.27)), aspect, 0.14);
    float w2 = wisp(uv, vec2(0.13 + 0.02 * cos(t * 0.24), 0.82 + 0.025 * sin(t * 0.29)), aspect, 0.16);
    float w3 = wisp(uv, vec2(0.91 + 0.025 * cos(t * 0.28), 0.16 + 0.02 * sin(t * 0.25)), aspect, 0.14);
    float w4 = wisp(uv, vec2(0.87 + 0.02 * sin(t * 0.23), 0.81 + 0.025 * cos(t * 0.30)), aspect, 0.16);
    float w5 = wisp(uv, vec2(0.50 + 0.03 * sin(t * 0.19), 0.10 + 0.015 * cos(t * 0.26)), aspect, 0.13);

    vec3 wispGlow =
      (w1 + w2) * uCorePrimary * (uLight > 0.5 ? 0.09 : 0.13) +
      (w3 + w4) * uCoreGlow * (uLight > 0.5 ? 0.09 : 0.13) +
      w5 * centerCol * (uLight > 0.5 ? 0.075 : 0.11);

    // Subtle pointer sheen along silk ridges
    vec2 pDiff = (uv - uPointer) * vec2(aspect, 1.0);
    float ptrGlow = exp(-dot(pDiff, pDiff) * 7.5) * 0.075 * (0.5 + 0.5 * silkA);

    // M109: neural web
    vec2 cen = vec2(0.5, 0.46);
    vec2 rel = (uv - cen) * vec2(aspect, 1.0);
    float rr = length(rel);
    float th = atan(rel.y, rel.x);
    float scale = 9.0;
    vec2 g = vec2(q.x * aspect, q.y) * scale;
    vec2 gPtr = vec2(uPointer.x * aspect, uPointer.y) * scale;
    vec2 pd2 = (uv - uPointer) * vec2(aspect, 1.0);
    float ptrNear = exp(-dot(pd2, pd2) * 9.0);
    vec2 wb = uWeb > 0.5 ? web(g, gPtr, 1.0, scale) : vec2(0.0);
    // a wave from the core when a faculty's work arrives
    float feedFront = uFeedAge > 0.0 ? exp(-pow((rr - uFeedAge * 0.95) * 9.0, 2.0)) * (1.0 - uFeedAge) : 0.0;
    // click ripple also lights the web
    float clickFront = 0.0;
    if (uRipple.z > 0.001 && uRipple.z < 1.0) {
      vec2 rd2 = (uv - uRipple.xy) * vec2(aspect, 1.0);
      clickFront = exp(-pow((length(rd2) - uRipple.z * 0.85) * 10.0, 2.0)) * (1.0 - uRipple.z);
    }
    vec3 webCol = mix(sectorCol(th), uFeedCol, clamp(feedFront * 1.4, 0.0, 1.0));
    float ring = smoothstep(0.17, 0.42, rr);              // keep the core itself clean
    float webK = ring * edgeMask * (0.55 + uMass * 0.45 + uActivity * 0.5 + ptrNear * 1.2 + feedFront * 3.0 + clickFront * 2.0);
    float webL = (wb.x * 0.55 + wb.y * 0.9) * webK;

    vec3 darkCol = silkCol * silkEnergy * baseGain * liveGain + wispGlow * liveGain + silkCol * ptrGlow + webCol * webL * 0.95;
    float darkAlpha = clamp(silkEnergy * 0.62 + (w1 + w2 + w3 + w4 + w5) * 0.16 + ptrGlow + webL * 0.8, 0.0, 0.92);

    // Light mode: avoid low-RGB alpha (which draws grey/soot corners) and paint airy luminous color washes instead.
    vec3 lightSilk = mix(vec3(0.98), min(vec3(1.0), silkCol * 1.18 + vec3(0.18)), 0.78);
    float lightAlpha = clamp(silkEnergy * 0.14 + (w1 + w2 + w3 + w4 + w5) * 0.11 + ptrGlow * 0.45, 0.0, 0.24);
    // light mode: the web is drawn as soft ink in the sector colours
    vec3 lightWeb = webCol * 0.75;
    float lw = clamp(webL * 0.5, 0.0, 0.5);
    lightSilk = mix(lightSilk, lightWeb, lw / max(lightAlpha + lw, 1e-3));
    lightAlpha = clamp(lightAlpha + lw, 0.0, 0.6);

    vec3 col = mix(darkCol, lightSilk, step(0.5, uLight));
    float alpha = mix(darkAlpha, lightAlpha, step(0.5, uLight));

    gl_FragColor = vec4(col, alpha);
  }
`;

export function StageBackdrop({
  motion = "balanced",
  reduced = false,
  activity = 0,
  focus = null,
  theme = "dark",
  feed = null,
  mass = 0,
}: {
  motion?: MotionLevel;
  reduced?: boolean;
  activity?: number;
  focus?: string | null;
  theme?: Theme;
  /** M109: a faculty's real work arriving in the core (bump `at`). */
  feed?: { id: string; at: number } | null;
  /** M109: 0–1, how much the core holds. */
  mass?: number;
}) {
  const hostRef = useRef<HTMLDivElement>(null);
  const activityRef = useRef(activity);
  const focusRef = useRef<string | null>(focus);
  const themeRef = useRef<Theme>(theme);
  activityRef.current = activity;
  focusRef.current = focus;
  themeRef.current = theme;
  const feedRef = useRef(feed);
  const massRef = useRef(mass);
  feedRef.current = feed;
  massRef.current = mass;

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;

    const speed = reduced && motion !== "off" ? SPEED_SCALE.minimal : SPEED_SCALE[motion];
    const pointer = { x: 0.5, y: 0.46, tx: 0.5, ty: 0.46 };
    let rippleStart = -1;

    let renderer: THREE.WebGLRenderer | null = null;
    try {
      renderer = new THREE.WebGLRenderer({ alpha: true, antialias: false, powerPreference: "low-power" });
    } catch {
      return;
    }

    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, motion === "minimal" ? 1 : 1.5));
    renderer.setClearColor(0x000000, 0);
    host.appendChild(renderer.domElement);

    const scene = new THREE.Scene();
    const camera = new THREE.OrthographicCamera(-1, 1, 1, -1, 0, 1);
    const geom = new THREE.PlaneGeometry(2, 2);

    const uniforms = {
      uTime: { value: 0 },
      uLight: { value: themeRef.current === "light" ? 1 : 0 },
      uActivity: { value: 0 },
      uRes: { value: new THREE.Vector2(1, 1) },
      uPointer: { value: new THREE.Vector2(0.5, 0.46) },
      uRipple: { value: new THREE.Vector3(0.5, 0.5, 0) },
      uCorePrimary: { value: new THREE.Color(0x00dec6) },
      uCoreGlow: { value: new THREE.Color(0xffb568) },
      uCore: { value: new THREE.Color(0xa78bfa) },
      uFocusCol: { value: new THREE.Color(0x9d7bff) },
      uFocusK: { value: 0 },
      uNodeCol: { value: NODE_ORDER.map((n) => new THREE.Color(NODE_HEX[n]!)) },
      uNodeAng: { value: NODE_ORDER.map((n) => NODE_ANGLES[n]!) },
      uFeedCol: { value: new THREE.Color(0xffffff) },
      uFeedAge: { value: 0 },
      uMass: { value: 0 },
      uWeb: { value: motion === "off" ? 0 : 1 },
    };
    let feedStart = -1;
    let lastFeed = feedRef.current?.at ?? 0;

    const mat = new THREE.ShaderMaterial({
      uniforms,
      vertexShader: VERT,
      fragmentShader: FRAG,
      transparent: true,
      depthWrite: false,
      depthTest: false,
    });
    const mesh = new THREE.Mesh(geom, mat);
    scene.add(mesh);

    const syncPalette = () => {
      const style = getComputedStyle(document.documentElement);
      const isLight = themeRef.current === "light";
      uniforms.uLight.value = isLight ? 1 : 0;
      uniforms.uCorePrimary.value.copy(readRgbTriplet(style, "--core-rgb", isLight ? [14 / 255, 165 / 255, 233 / 255] : [0, 222 / 255, 198 / 255]));
      uniforms.uCoreGlow.value.copy(readRgbTriplet(style, "--core-glow-rgb", isLight ? [245 / 255, 158 / 255, 11 / 255] : [1, 181 / 255, 104 / 255]));
      uniforms.uCore.value.copy(readCssColor(style, "--intelligence", isLight ? "#8b5cf6" : "#a78bfa"));
    };
    syncPalette();

    const attrObs = new MutationObserver(syncPalette);
    attrObs.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "data-accent"] });

    const fit = () => {
      if (!renderer) return;
      const rect = host.getBoundingClientRect();
      const w = Math.max(1, Math.round(rect.width));
      const h = Math.max(1, Math.round(rect.height));
      renderer.setSize(w, h, false);
      uniforms.uRes.value.set(w, h);
    };
    const ro = new ResizeObserver(fit);
    ro.observe(host);
    fit();

    const onMove = (e: PointerEvent) => {
      const rect = host.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return;
      pointer.tx = clamp01((e.clientX - rect.left) / rect.width);
      pointer.ty = clamp01(1 - (e.clientY - rect.top) / rect.height);
    };
    const onDown = (e: PointerEvent) => {
      const rect = host.getBoundingClientRect();
      if (e.clientX < rect.left || e.clientX > rect.right || e.clientY < rect.top || e.clientY > rect.bottom) return;
      uniforms.uRipple.value.set(
        clamp01((e.clientX - rect.left) / Math.max(1, rect.width)),
        clamp01(1 - (e.clientY - rect.top) / Math.max(1, rect.height)),
        0.002,
      );
      rippleStart = performance.now();
    };
    window.addEventListener("pointermove", onMove, { passive: true });
    window.addEventListener("pointerdown", onDown, { passive: true });

    let raf = 0;
    let last = performance.now();
    let prevDraw = 0;
    const targetFocusCol = new THREE.Color();

    const renderOnce = (now: number) => {
      if (!renderer) return;
      const dt = Math.min(0.06, Math.max(0, (now - last) / 1000));
      last = now;

      const isLight = themeRef.current === "light";
      uniforms.uLight.value = isLight ? 1 : 0;

      const liveLevel = Math.min(1, Math.max(levels.core, levels.user));
      const actTarget = liveLevel > 0 ? Math.max(activityRef.current, liveLevel) : activityRef.current * 0.25;
      uniforms.uActivity.value += (actTarget - uniforms.uActivity.value) * Math.min(1, dt * 6 + 0.08);

      uniforms.uTime.value += dt * speed * (1 + uniforms.uActivity.value * 0.9);
      pointer.x += (pointer.tx - pointer.x) * 0.06;
      pointer.y += (pointer.ty - pointer.y) * 0.06;
      uniforms.uPointer.value.set(pointer.x, pointer.y);

      const f = focusRef.current;
      const hex = f ? NODE_HEX[f] : undefined;
      if (hex) {
        targetFocusCol.set(hex);
        uniforms.uFocusCol.value.lerp(targetFocusCol, Math.min(1, dt * 7 + 0.15));
      }
      uniforms.uFocusK.value += ((hex ? 1 : 0) - uniforms.uFocusK.value) * Math.min(1, dt * 6 + 0.1);

      const fd = feedRef.current;
      if (fd && fd.at !== lastFeed) {
        lastFeed = fd.at;
        const hexF = NODE_HEX[fd.id];
        if (hexF) {
          uniforms.uFeedCol.value.set(hexF);
          feedStart = now;
        }
      }
      if (feedStart > 0) {
        const fa = (now - feedStart) / (reduced ? 900 : 1700);
        if (fa >= 1) {
          feedStart = -1;
          uniforms.uFeedAge.value = 0;
        } else uniforms.uFeedAge.value = Math.max(0.001, fa);
      }
      uniforms.uMass.value += (Math.min(1, Math.max(0, massRef.current)) - uniforms.uMass.value) * Math.min(1, dt * 1.5);

      if (rippleStart > 0) {
        const age = (now - rippleStart) / 1400;
        if (age >= 1) {
          rippleStart = -1;
          uniforms.uRipple.value.z = 0;
        } else {
          uniforms.uRipple.value.z = Math.max(0.002, age);
        }
      }

      renderer.render(scene, camera);
    };

    const frame = (now: number) => {
      raf = requestAnimationFrame(frame);
      if (document.visibilityState !== "visible") return;
      if (now - prevDraw < 28 || !drawNow(now, reduced || (activityRef.current === 0 && elsewhere()))) return;
      prevDraw = now;
      renderOnce(now);
    };

    if (motion === "off") {
      renderOnce(performance.now());
    } else {
      raf = requestAnimationFrame(frame);
    }

    return () => {
      cancelAnimationFrame(raf);
      attrObs.disconnect();
      ro.disconnect();
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerdown", onDown);
      geom.dispose();
      mat.dispose();
      renderer?.dispose();
      renderer?.domElement.remove();
    };
  }, [motion, reduced]);

  return <div ref={hostRef} className="stage-backdrop" aria-hidden="true" />;
}
