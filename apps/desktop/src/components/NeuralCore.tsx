import { drawNow, elsewhere } from "../lib/pace";
import { useEffect, useRef } from "react";
import * as THREE from "three";
import type { MotionLevel, PresenceState } from "@nexonic/design-system";
import { levels } from "../lib/levels";

/**
 * Core Intelligence Engine.
 *
 * A slowly tumbling torus woven from thousands of streamlines. Energy pulses
 * flow along every filament. Two energy bands orbit the rim in opposite phase
 * and push out radial spikes where they pass. The torus leans toward the
 * cursor; hovering a cognitive node steers the bands to that node's sector.
 *
 * Cursor interaction (direct response to the user's pointer, never reported
 * as activity): filaments bend toward the cursor like a magnetic field, rim
 * needles turn to point at it, sparks swirl around it, and a click sends a
 * shockwave through the whole weave. Dragging anywhere on the stage spins the
 * torus in 3D with momentum while Core's energy band follows the hand; on
 * release it glides and settles back to its resting pose.
 *
 * Living layer: the core breathes slowly at rest, three comet orbits circle
 * the orb at a pace set by Nexo's real state, and every real state change
 * fires a flash and a shockwave from the centre.
 *
 * `activity` (0–1) must come from real events. At 0 only the slow idle drift
 * runs, which is decorative.
 */

const NODE_ANGLES: Record<string, number> = {
  Reasoning: 2.35, Perception: 0.8, Memory: 2.95, Planning: 0.2, Learning: 3.75, Action: -0.6,
};

/** Each node has its own colour; the core is painted with them around the ring. */
export const NODE_COLORS: Record<string, string> = {
  Reasoning: "#9d7bff", Perception: "#3fc8ff", Memory: "#ff5fa8", Planning: "#9ef05a", Learning: "#ffd24a", Action: "#ff7a45",
};
const NODE_ORDER = ["Reasoning", "Perception", "Memory", "Planning", "Learning", "Action"] as const;

const BUDGET: Record<MotionLevel, { lines: number; seg: number; spikes: number; dust: number; nucleus: number }> = {
  off: { lines: 0, seg: 0, spikes: 0, dust: 0, nucleus: 0 },
  // nucleus = latitude rings of the dotted orb in the middle
  minimal: { lines: 260, seg: 48, spikes: 500, dust: 600, nucleus: 18 },
  balanced: { lines: 620, seg: 64, spikes: 1100, dust: 1500, nucleus: 24 },
  cinematic: { lines: 1100, seg: 80, spikes: 1800, dust: 2600, nucleus: 30 },
};

const R = 1.72; // major radius
const r = 0.56; // tube radius

export function NeuralCore({
  activity = 0,
  motion = "balanced",
  reduced = false,
  focus = null,
  state = "idle",
  feed = null,
  mass = 0,
}: {
  activity?: number;
  motion?: MotionLevel;
  reduced?: boolean;
  focus?: string | null;
  /** Nexo's real presence state: shapes the orb and drives the heartbeat. */
  state?: PresenceState;
  /** M109: a faculty's work arriving in the core (bump `at`). Real events only. */
  feed?: { id: string; at: number } | null;
  /** M109: 0–1, how much the core holds (from the real memory count). */
  mass?: number;
}) {
  const host = useRef<HTMLDivElement>(null);
  const activityRef = useRef(activity);
  const focusRef = useRef<string | null>(focus);
  const stateRef = useRef<PresenceState>(state);
  activityRef.current = activity;
  focusRef.current = focus;
  stateRef.current = state;
  const feedRef = useRef(feed);
  const massRef = useRef(mass);
  feedRef.current = feed;
  massRef.current = mass;

  useEffect(() => {
    const el = host.current;
    if (!el) return;
    const level: MotionLevel = reduced && motion !== "off" ? "minimal" : motion;
    const B = BUDGET[level];
    if (B.lines === 0) return;

    let renderer: THREE.WebGLRenderer;
    try {
      renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, powerPreference: "high-performance" });
    } catch {
      el.dataset.fallback = "true";
      return;
    }
    const dpr = Math.min(window.devicePixelRatio, 2);
    renderer.setPixelRatio(dpr);
    renderer.setClearColor(0x000000, 0);
    el.appendChild(renderer.domElement);

    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(34, 1, 0.1, 50);
    camera.position.set(0, 0, 7.4);
    const rig = new THREE.Group(); // tilt + tumble
    scene.add(rig);

    const shared = {
      uTime: { value: 0 },
      uActivity: { value: 0 },
      uBand: { value: 0 },
      uCore: { value: new THREE.Color("#00dec6") },
      uCoreGlow: { value: new THREE.Color("#ffb568") },
      uBase: { value: new THREE.Color("#a9c6ff") },
      uPixel: { value: dpr },
      uLight: { value: 0 },
      uClock: { value: 0 },
      uPtr: { value: new THREE.Vector3(9, 9, 0) },
      uPtrK: { value: 0 },
      uPtrVel: { value: new THREE.Vector2(0, 0) },
      uRip: { value: [0, 1, 2, 3].map(() => new THREE.Vector4(0, 0, -99, 0)) },
      uNode: { value: NODE_ORDER.map((n) => new THREE.Color(NODE_COLORS[n])) },
      uNodeA: { value: NODE_ORDER.map((n) => NODE_ANGLES[n]!) },
      // Slow automatic drift of the colours around the ring (decorative).
      uSpin: { value: 0 },
      // A hovered node floods the core with its colour.
      uFocusCol: { value: new THREE.Color("#ffffff") },
      uFocusK: { value: 0 },
      // Real-time voice heartbeat driven strictly by live audio levels (0 in rest/text chat).
      uBeat: { value: 0 },
      // Heartbeat (lub-dub) while Nexo is engaged: listening, thinking, speaking or acting.
      uHeart: { value: 0 },
      // Orb state mix (smoothed): thinking, speaking, listening, working, cube morph, dim.
      uThink: { value: 0 },
      uSpeak: { value: 0 },
      uListen: { value: 0 },
      uWork: { value: 0 },
      uMorph: { value: 0 },
      uDim: { value: 0 },
      uVoice: { value: 0 },
      // Tethers between the orb and the ring: the ring's world matrix and the orb's live scale.
      uRig: { value: new THREE.Matrix4() },
      uOrb: { value: 1 },
      uVoiceMix: { value: new THREE.Vector3(0, 0, 0) },
      // Living layer (M93): slow idle breath, and a flash that fires when Nexo's state changes.
      uBreath: { value: 0 },
      uPulse: { value: 0 },
      // M109: work fed in by each faculty charges its sector of the ring (decays),
      // and the nucleus grows denser and brighter with what the core holds.
      uCharge: { value: [0, 0, 0, 0, 0, 0] },
      uChargeA: { value: NODE_ORDER.map((n) => NODE_ANGLES[n]!) },
      uMass: { value: 0 },
    };

    const bandGLSL = /* glsl */ `
      uniform float uTime, uActivity, uBand, uLight, uBeat;
      uniform vec3 uCore, uCoreGlow, uBase, uVoiceMix;
      vec3 heartbeat(vec3 p){
        if (uBeat <= 0.001) return vec3(0.0);
        float rLen = length(p);
        float wave = 1.0 + 0.14 * sin(rLen * 2.2 - uBeat * 3.14159);
        return p * (uBeat * 0.2 * wave);
      }
      float wrapd(float a, float b){ float d = mod(a - b + 3.14159265, 6.2831853) - 3.14159265; return abs(d); }
      uniform float uCharge[6];
      uniform float uChargeA[6];
      uniform float uMass;
      // M109: a sector flares (brighter, longer spikes) while its faculty feeds the core.
      float charge(float theta){
        float c = 0.0;
        for (int i = 0; i < 6; i++) c += uCharge[i] * exp(-pow(wrapd(theta, uChargeA[i]) / 0.42, 2.0));
        return c;
      }
      vec2 bands(float theta){
        float w = 0.55 + uActivity * 0.25;
        float s = exp(-pow(wrapd(theta, uBand) / w, 2.0)) + charge(theta) * 1.25;
        float n = exp(-pow(wrapd(theta, uBand + 3.14159265) / w, 2.0));
        return vec2(s, n);
      }
      uniform float uClock, uPtrK;
      uniform vec3 uPtr;
      uniform vec2 uPtrVel;
      uniform vec4 uRip[4];
      // Pointer field in rig space: magnetic pull + swirl + wake, plus click shockwaves.
      vec3 field(vec3 p, out float glow){
        vec3 d = uPtr - p;
        float dist = length(d);
        float f = uPtrK * exp(-dist * dist / 0.9);
        vec3 dir = d / max(dist, 1e-3);
        vec3 disp = dir * f * 0.22 * smoothstep(0.0, 0.6, dist);
        disp += vec3(-d.y, d.x, 0.0) * f * 0.16;
        disp += vec3(uPtrVel, 0.0) * f * 0.35;
        glow = f * 0.7;
        for (int i = 0; i < 4; i++) {
          float age = uClock - uRip[i].z;
          if (age > 0.0 && age < 2.4) {
            vec2 rv = p.xy - uRip[i].xy;
            float rd = length(rv);
            float w = exp(-pow((rd - age * 2.4) / 0.16, 2.0)) * pow(1.0 - age / 2.4, 1.5) * uRip[i].w;
            disp += vec3(rv / max(rd, 1e-3), 0.35) * w * 0.22;
            glow += w * 0.5;
          }
        }
        return disp;
      }
      uniform vec3 uNode[6];
      uniform float uNodeA[6];
      uniform float uSpin, uFocusK;
      uniform vec3 uFocusCol;
      // Colour of the ring at angle th: a soft blend of the six node colours.
      vec3 palette(float th){
        vec3 acc = vec3(0.0); float ws = 0.0;
        for (int i = 0; i < 6; i++) {
          float w = exp(-pow(wrapd(th, uNodeA[i] + uSpin) / 0.62, 2.0));
          acc += uNode[i] * w; ws += w;
        }
        return acc / max(ws, 1e-3);
      }
      vec3 tint(vec2 b, float th){
        vec3 c = palette(th) * 1.08;
        // the sector under the cursor flares in its own colour
        float pa = atan(uPtr.y, uPtr.x);
        float near = uPtrK * exp(-pow(wrapd(th, pa) / 0.5, 2.0));
        c = mix(c, palette(pa) * 1.6, near * 0.75);
        c = mix(c, uFocusCol * 1.4, uFocusK * 0.7);
        // Core's dual energy bands orbit continuously around the torus
        c = mix(c, uCore * 1.3, clamp(b.x * 0.5, 0.0, 1.0));
        c = mix(c, uCoreGlow * 1.3, clamp(b.y * 0.5, 0.0, 1.0));
        // Real-time voice speaker glow on live speech only
        c = mix(c, uCore * 1.45, clamp(uVoiceMix.x * 0.6, 0.0, 0.75));
        c = mix(c, vec3(0.68, 0.45, 1.0) * 1.45, clamp(uVoiceMix.z * 0.6, 0.0, 0.75));
        return c;
      }
    `;

    // ---------- Streamlines ----------
    const segs = B.seg;
    const lineCount = B.lines;
    const vCount = lineCount * segs * 2;
    const pos = new Float32Array(vCount * 3);
    const aTheta = new Float32Array(vCount);
    const aU = new Float32Array(vCount);
    const aSeed = new Float32Array(vCount);
    let vi = 0;
    const p3 = (theta: number, phi: number, rr: number): [number, number, number] => [
      (R + rr * Math.cos(phi)) * Math.cos(theta),
      (R + rr * Math.cos(phi)) * Math.sin(theta),
      rr * Math.sin(phi),
    ];
    for (let l = 0; l < lineCount; l++) {
      const t0 = Math.random() * Math.PI * 2;
      const span = 0.9 + Math.random() * 2.6;
      const wind = (Math.random() < 0.5 ? -1 : 1) * (0.6 + Math.random() * 2.4);
      const p0 = Math.random() * Math.PI * 2;
      const rr = r * (0.55 + Math.random() * 0.5);
      const seed = Math.random();
      let prev = p3(t0, p0, rr);
      for (let s = 1; s <= segs; s++) {
        const u = s / segs;
        const th = t0 + span * u;
        const ph = p0 + span * wind * u + Math.sin(u * 9 + seed * 6) * 0.15;
        const cur = p3(th, ph, rr * (1 + Math.sin(u * 5 + seed * 3) * 0.08));
        const pair: [[number, number, number], number][] = [[prev, u - 1 / segs], [cur, u]];
        for (const [pt, uu] of pair) {
          pos.set(pt, vi * 3);
          aTheta[vi] = Math.atan2(pt[1], pt[0]);
          aU[vi] = uu;
          aSeed[vi] = seed;
          vi++;
        }
        prev = cur;
      }
    }
    const lineGeo = new THREE.BufferGeometry();
    lineGeo.setAttribute("position", new THREE.BufferAttribute(pos, 3));
    lineGeo.setAttribute("aTheta", new THREE.BufferAttribute(aTheta, 1));
    lineGeo.setAttribute("aU", new THREE.BufferAttribute(aU, 1));
    lineGeo.setAttribute("aSeed", new THREE.BufferAttribute(aSeed, 1));
    const lineMat = new THREE.ShaderMaterial({
      uniforms: shared,
      transparent: true,
      depthWrite: false,
      blending: THREE.AdditiveBlending,
      vertexShader: /* glsl */ `
        ${bandGLSL}
        attribute float aTheta, aU, aSeed;
        varying vec3 vCol; varying float vA;
        void main(){
          vec2 b = bands(aTheta);
          float speed = 0.18 + aSeed * 0.25 + uActivity * 0.9 + uBeat * 0.85;
          float pulse = pow(0.5 + 0.5 * sin((aU * 6.0 - uTime * speed * 6.0 + aSeed * 40.0)), 8.0);
          float g;
          vec3 p = position + heartbeat(position) + field(position, g);
          vCol = tint(b, aTheta) + vec3(0.35, 0.45, 0.6) * g + vec3(0.24, 0.34, 0.55) * uBeat;
          float edge = smoothstep(0.0, 0.08, aU) * smoothstep(1.0, 0.92, aU);
          vA = edge * (0.07 + 0.22 * pulse + 0.32 * (b.x + b.y) + 0.55 * g + 0.65 * uBeat) * (1.0 + uActivity * 0.5 + uBeat * 0.55) * mix(1.0, 1.6, uLight);
          gl_Position = projectionMatrix * modelViewMatrix * vec4(p, 1.0);
        }`,
      fragmentShader: /* glsl */ `
        uniform float uLight;
        varying vec3 vCol; varying float vA;
        void main(){
          vec3 lightC = pow(clamp(vCol, 0.0, 1.0), vec3(1.65)) * 0.86;
          vec3 c = mix(vCol, lightC, uLight);
          float a = clamp(vA * mix(1.0, 1.45, uLight), 0.0, 1.0);
          gl_FragColor = vec4(c, a);
        }`,
    });
    rig.add(new THREE.LineSegments(lineGeo, lineMat));

    // ---------- Radial spikes on the outer rim ----------
    const sCount = B.spikes;
    const sPos = new Float32Array(sCount * 2 * 3);
    const sTheta = new Float32Array(sCount * 2);
    const sTip = new Float32Array(sCount * 2);
    const sLen = new Float32Array(sCount * 2);
    for (let i = 0; i < sCount; i++) {
      const th = Math.random() * Math.PI * 2;
      const ph = (Math.random() - 0.5) * 1.3;
      const base = p3(th, ph, r * 0.98);
      const len = 0.05 + Math.random() ** 2 * 0.55;
      for (let k = 0; k < 2; k++) {
        sPos.set(base, (i * 2 + k) * 3);
        sTheta[i * 2 + k] = th;
        sTip[i * 2 + k] = k;
        sLen[i * 2 + k] = len;
      }
    }
    const spikeGeo = new THREE.BufferGeometry();
    spikeGeo.setAttribute("position", new THREE.BufferAttribute(sPos, 3));
    spikeGeo.setAttribute("aTheta", new THREE.BufferAttribute(sTheta, 1));
    spikeGeo.setAttribute("aTip", new THREE.BufferAttribute(sTip, 1));
    spikeGeo.setAttribute("aLen", new THREE.BufferAttribute(sLen, 1));
    const spikeMat = new THREE.ShaderMaterial({
      uniforms: shared,
      transparent: true,
      depthWrite: false,
      blending: THREE.AdditiveBlending,
      vertexShader: /* glsl */ `
        ${bandGLSL}
        attribute float aTheta, aTip, aLen;
        varying vec3 vCol; varying float vA;
        void main(){
          vec2 b = bands(aTheta);
          float k = b.x + b.y;
          vec3 c = vec3(cos(aTheta), sin(aTheta), 0.0);
          vec3 n = normalize(position - c * ${R.toFixed(2)});
          float g;
          vec3 base = position + heartbeat(position) + field(position, g);
          vec3 toPtr = normalize(uPtr - base + vec3(1e-4));
          vec3 dirN = normalize(mix(n, toPtr, clamp(g * 1.6, 0.0, 0.9)));
          float grow = aLen * (0.18 + 1.6 * k + uActivity * 0.4 + uBeat * 1.25 + 1.4 * g);
          vec3 p = base + dirN * grow * aTip;
          vCol = tint(b, aTheta) + vec3(0.3, 0.4, 0.55) * g + vec3(0.24, 0.32, 0.52) * uBeat;
          vA = mix(0.5, 0.0, aTip) * (0.15 + 0.85 * k + 0.72 * uBeat + 0.9 * g);
          gl_Position = projectionMatrix * modelViewMatrix * vec4(p, 1.0);
        }`,
      fragmentShader: /* glsl */ `
        uniform float uLight;
        varying vec3 vCol; varying float vA;
        void main(){
          vec3 lightC = pow(clamp(vCol, 0.0, 1.0), vec3(1.65)) * 0.86;
          vec3 c = mix(vCol, lightC, uLight);
          float a = clamp(vA * mix(1.0, 1.4, uLight), 0.0, 1.0);
          gl_FragColor = vec4(c, a);
        }`,
    });
    rig.add(new THREE.LineSegments(spikeGeo, spikeMat));

    // ---------- Sparks riding the tube ----------
    const dCount = B.dust;
    const dPos = new Float32Array(dCount * 3);
    const dSeed = new Float32Array(dCount * 3);
    for (let i = 0; i < dCount; i++) {
      dSeed.set([Math.random() * Math.PI * 2, Math.random() * Math.PI * 2, Math.random()], i * 3);
    }
    const dustGeo = new THREE.BufferGeometry();
    dustGeo.setAttribute("position", new THREE.BufferAttribute(dPos, 3));
    dustGeo.setAttribute("aSeed", new THREE.BufferAttribute(dSeed, 3));
    const dustMat = new THREE.ShaderMaterial({
      uniforms: shared,
      transparent: true,
      depthWrite: false,
      blending: THREE.AdditiveBlending,
      vertexShader: /* glsl */ `
        ${bandGLSL}
        uniform float uPixel;
        attribute vec3 aSeed;
        varying vec3 vCol; varying float vA;
        void main(){
          float th = aSeed.x + uTime * (0.05 + aSeed.z * 0.08) * (1.0 + uActivity * 1.6 + uBeat * 1.2);
          float ph = aSeed.y + uTime * (0.3 + aSeed.z * 0.5);
          float rr = ${r.toFixed(2)} * (0.9 + aSeed.z * 0.35);
          vec3 p = vec3((${R.toFixed(2)} + rr * cos(ph)) * cos(th), (${R.toFixed(2)} + rr * cos(ph)) * sin(th), rr * sin(ph));
          vec2 b = bands(th);
          float g;
          p += heartbeat(p) * 1.1 + field(p, g) * 1.6;
          vCol = tint(b, th) + vec3(0.2) + vec3(0.3, 0.4, 0.5) * g + vec3(0.2, 0.28, 0.45) * uBeat;
          vA = (0.25 + 0.75 * (b.x + b.y) + 0.75 * uBeat + g) * (0.4 + aSeed.z * 0.6);
          vec4 mv = modelViewMatrix * vec4(p, 1.0);
          gl_PointSize = (1.0 + aSeed.z * 2.2 + (b.x + b.y) * 1.5 + uBeat * 2.4) * uPixel * (7.4 / -mv.z);
          gl_Position = projectionMatrix * mv;
        }`,
      fragmentShader: /* glsl */ `
        uniform float uLight;
        varying vec3 vCol; varying float vA;
        void main(){
          float d = length(gl_PointCoord - 0.5);
          vec3 lightC = pow(clamp(vCol, 0.0, 1.0), vec3(1.75)) * 0.82;
          vec3 c = mix(vCol, lightC, uLight);
          float a = clamp(vA * mix(1.0, 1.25, uLight), 0.0, 1.0) * smoothstep(0.5, 0.0, d);
          gl_FragColor = vec4(c, a);
        }`,
    });
    rig.add(new THREE.Points(dustGeo, dustMat));

    // ---------- Orb: a dotted sphere in the middle (rings of dots, depth-shaded) ----------
    // Sits upright in its own group (not the tumbling ring) and changes shape
    // with Nexo's real state; folds into a cube while an action awaits approval.
    const ORB = 0.8; // orb radius, well inside the ring's hole (R - r = 1.16)
    const rings = B.nucleus;
    const dirs: number[] = [];
    const cube: number[] = [];
    const ring: number[] = [];
    for (let i = 0; i < rings; i++) {
      const phi = (Math.PI * (i + 0.5)) / rings;
      const count = Math.max(4, Math.round(rings * 2 * Math.sin(phi) * 0.95));
      for (let j = 0; j < count; j++) {
        const th = (Math.PI * 2 * (j + (i % 2) * 0.5)) / count;
        const x = Math.sin(phi) * Math.cos(th), y = Math.cos(phi), z = Math.sin(phi) * Math.sin(th);
        dirs.push(x, y, z);
        const m = Math.max(Math.abs(x), Math.abs(y), Math.abs(z));
        cube.push((x / m) * 0.74, (y / m) * 0.74, (z / m) * 0.74);
        ring.push(phi / Math.PI, th);
      }
    }
    const orbGeo = new THREE.BufferGeometry();
    orbGeo.setAttribute("position", new THREE.BufferAttribute(new Float32Array(dirs), 3));
    orbGeo.setAttribute("aCube", new THREE.BufferAttribute(new Float32Array(cube), 3));
    orbGeo.setAttribute("aRing", new THREE.BufferAttribute(new Float32Array(ring), 2));
    const orbMat = new THREE.ShaderMaterial({
      uniforms: shared,
      transparent: true,
      depthWrite: false,
      vertexShader: /* glsl */ `
        ${bandGLSL}
        uniform float uPixel, uHeart, uThink, uSpeak, uListen, uWork, uMorph, uDim, uVoice, uBreath, uPulse;
        attribute vec3 aCube; attribute vec2 aRing;
        varying vec3 vCol; varying float vA;
        void main(){
          vec3 d = position;
          float ph = aRing.x * 3.14159265;
          // thinking: each latitude ring sways around the axis in a travelling wave
          float sway = sin(uTime * 2.4 - ph * 5.0) * 0.42 * uThink;
          float cs = cos(sway), sn = sin(sway);
          d = vec3(d.x * cs - d.z * sn, d.y, d.x * sn + d.z * cs);
          // speaking: rings breathe with Nexo's voice; listening: a soft ripple with yours
          float rad = 1.0
            + uHeart * 0.09
            + uBreath * 0.022
            + uPulse * 0.07 * sin(ph * 4.0 + uTime * 9.0)
            + uSpeak * (0.03 + uVoice * 0.11) * sin(ph * 9.0 - uTime * 7.0)
            + uListen * (0.025 + uVoice * 0.08) * sin(aRing.y * 6.0 + uTime * 3.2);
          vec3 p = mix(d * rad, aCube * (1.0 + uHeart * 0.05), smoothstep(0.0, 1.0, uMorph)) * ${ORB.toFixed(2)};
          // working: a bright spiral sweeps over the surface
          float hi = smoothstep(0.55, 1.0, sin(ph * 7.0 + aRing.y * 2.0 - uTime * 3.4)) * uWork;
          // Integrated with the ring: the same pointer field (pull, swirl, click
          // shockwaves) moves the dots, in the stage's own space.
          vec3 wp = (modelMatrix * vec4(p, 1.0)).xyz;
          float g;
          wp += field(wp, g) * 0.9;
          vec3 wn = normalize(mat3(modelMatrix) * d);
          float front = clamp(wn.z * 0.5 + 0.5, 0.0, 1.0);
          float f2 = front * front;
          // Matching colours: each dot takes the ring's colour at its angle
          // (node palette, drifting bands, hovered-node flood, voice glow).
          float pth = atan(wp.y, wp.x);
          vec3 c = tint(bands(pth), pth);
          vec3 darkCol = c * (0.42 + 0.78 * front) + vec3(0.92, 0.96, 1.0) * pow(front, 6.0) * 0.22
               + c * (hi * 0.7 + uHeart * 0.3) + vec3(0.35, 0.45, 0.6) * g;
          vec3 lightCol = pow(clamp(c * (0.55 + 0.52 * front), 0.0, 1.0), vec3(1.6)) * 0.84
               + c * (hi * 0.45 + uHeart * 0.2) + vec3(0.15, 0.22, 0.35) * g;
          vCol = mix(darkCol, lightCol, uLight);
          vA = clamp((0.22 + uMass * 0.18 + 0.78 * pow(front, 1.2) + hi * 0.4 + g * 0.6) * (1.0 - uDim * 0.55) * mix(1.0, 1.22, uLight), 0.0, 1.0);
          vec4 mv = viewMatrix * vec4(wp, 1.0);
          gl_PointSize = (1.7 + 4.4 * f2 + hi * 2.6 + uHeart * 1.8 + g * 3.0 + uPulse * 1.6) * (1.0 + uMass * 0.35) * uPixel * (7.4 / -mv.z);
          gl_Position = projectionMatrix * mv;
        }`,
      fragmentShader: /* glsl */ `
        varying vec3 vCol; varying float vA;
        void main(){
          float d = length(gl_PointCoord - 0.5);
          gl_FragColor = vec4(vCol, vA * smoothstep(0.5, 0.36, d));
        }`,
    });
    const orb = new THREE.Group();
    orb.add(new THREE.Points(orbGeo, orbMat));
    // soft glow behind the orb; it swells with each heartbeat
    const glowGeo = new THREE.PlaneGeometry(ORB * 5, ORB * 5);
    const glowMat = new THREE.ShaderMaterial({
      uniforms: shared,
      transparent: true,
      depthWrite: false,
      blending: THREE.AdditiveBlending,
      vertexShader: /* glsl */ `varying vec2 vUv; void main(){ vUv = uv; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }`,
      fragmentShader: /* glsl */ `
        uniform vec3 uCore, uFocusCol; uniform float uHeart, uDim, uThink, uSpeak, uFocusK, uLight, uBreath, uPulse, uMass;
        varying vec2 vUv;
        void main(){
          float r = length(vUv - 0.5) * 2.0;
          float g = exp(-r * r * 6.0) * (0.26 + 0.2 * uMass + 0.38 * uHeart + 0.08 * (uThink + uSpeak) + 0.07 * uBreath + 0.45 * uPulse) * (1.0 - uDim * 0.6);
          // cool white-violet glow in dark mode; soft vivid halo in light mode
          vec3 col = mix(mix(uCore, vec3(0.62, 0.74, 1.0), 0.55), uFocusCol, uFocusK * 0.6);
          vec3 lightHalo = mix(uCore, uFocusCol, uFocusK * 0.65);
          float lightG = exp(-r * r * 5.0) * (0.14 + 0.22 * uHeart + 0.05 * (uThink + uSpeak) + 0.04 * uBreath + 0.25 * uPulse) * (1.0 - uDim * 0.6);
          gl_FragColor = mix(vec4(col * g, g), vec4(lightHalo, lightG), uLight);
        }`,
    });
    // ---------- Tethers: synapse filaments from the orb to the ring's inner rim ----------
    // One body: each filament starts on the orb and ends on the (tilting) ring at
    // the same angle, in the ring's colour there. Signals run outward while
    // Nexo thinks or speaks and inward while you talk; every heartbeat flashes
    // them; filaments near the cursor light up.
    const TETHERS = Math.round(rings * 2.5);
    const SEG = 14;
    const tCount = TETHERS * SEG * 2;
    const tT = new Float32Array(tCount);
    const tAng = new Float32Array(tCount);
    const tSeed = new Float32Array(tCount);
    for (let k = 0, o = 0; k < TETHERS; k++) {
      const ang = (Math.PI * 2 * (k + Math.random() * 0.35)) / TETHERS;
      const seed = Math.random();
      for (let sgm = 0; sgm < SEG; sgm++) {
        for (const e of [0, 1]) {
          tT[o] = (sgm + e) / SEG; tAng[o] = ang; tSeed[o] = seed; o++;
        }
      }
    }
    const tethGeo = new THREE.BufferGeometry();
    tethGeo.setAttribute("position", new THREE.BufferAttribute(new Float32Array(tCount * 3), 3));
    tethGeo.setAttribute("aT", new THREE.BufferAttribute(tT, 1));
    tethGeo.setAttribute("aAng", new THREE.BufferAttribute(tAng, 1));
    tethGeo.setAttribute("aTSeed", new THREE.BufferAttribute(tSeed, 1));
    const tethMat = new THREE.ShaderMaterial({
      uniforms: shared,
      transparent: true,
      depthWrite: false,
      blending: THREE.AdditiveBlending,
      vertexShader: /* glsl */ `
        ${bandGLSL}
        uniform mat4 uRig;
        uniform float uOrb, uHeart, uThink, uSpeak, uListen, uWork;
        attribute float aT, aAng, aTSeed;
        varying vec3 vCol; varying float vA;
        void main(){
          vec2 dir = vec2(cos(aAng), sin(aAng));
          vec3 a = vec3(dir * ${ORB.toFixed(2)} * uOrb * 1.03, 0.0);
          vec3 b = (uRig * vec4(dir * ${(R - r * 0.55).toFixed(3)}, 0.0, 1.0)).xyz;
          // a gentle swirl so the filaments read as living fibres, not spokes
          float sw = 0.22 * sin(uTime * 0.55 + aTSeed * 6.2831) + 0.12 * uThink * sin(uTime * 2.1 + aAng * 3.0);
          vec3 c = mix(a, b, 0.5) + vec3(-dir.y, dir.x, 0.0) * sw;
          float t = aT;
          vec3 p = mix(mix(a, c, t), mix(c, b, t), t);
          float g;
          p += field(p, g) * 0.6;
          // signals: outward while thinking/speaking, inward while you talk
          float speed = 0.28 + uActivity * 0.5 + uThink * 0.35 + uSpeak * 0.3;
          float tt = mix(aT, 1.0 - aT, uListen);
          float ph = fract(uTime * speed + aTSeed);
          float sig = exp(-pow((tt - ph) / 0.11, 2.0));
          float energy = 0.18 + uActivity * 0.5 + uThink * 0.45 + uSpeak * 0.5 + uListen * 0.5 + uWork * 0.4 + uHeart * 0.9 + uFocusK * 0.4;
          // the cursor lights the filaments nearest it
          float pa = atan(uPtr.y, uPtr.x);
          float near = uPtrK * exp(-pow(wrapd(aAng, pa) / 0.45, 2.0));
          float ends = smoothstep(0.0, 0.08, aT) * smoothstep(1.0, 0.9, aT);
          vA = ends * (0.2 + 0.2 * energy + sig * (0.45 + 0.9 * energy) + near * (0.45 + sig * 0.6) + g * 0.6);
          vCol = tint(bands(aAng), aAng) * (1.0 + sig * 0.8 + near * 0.6);
          gl_Position = projectionMatrix * viewMatrix * vec4(p, 1.0);
        }`,
      fragmentShader: /* glsl */ `
        uniform float uLight;
        varying vec3 vCol; varying float vA;
        void main(){
          vec3 lightC = pow(clamp(vCol, 0.0, 1.0), vec3(1.6)) * 0.84;
          vec3 c = mix(vCol, lightC, uLight);
          float a = clamp(vA * mix(1.0, 1.35, uLight), 0.0, 1.0);
          gl_FragColor = mix(vec4(c * a, a), vec4(c, a), uLight);
        }`,
    });
    const tethers = new THREE.LineSegments(tethGeo, tethMat);
    tethers.frustumCulled = false;
    scene.add(tethers);


    // ---------- Aura (M93): three tilted electron-like orbits of comet trails ----------
    // Speed, radius and brightness follow Nexo's real state: a slow faint drift at
    // rest, fast bright orbits while thinking, pulled in tight while listening,
    // pulsing with the voice while speaking, long streaks while acting.
    const ORBITS = 3;
    const COMETS = level === "cinematic" ? 9 : level === "balanced" ? 6 : 3;
    const TAIL = 36;
    const aN = ORBITS * COMETS * TAIL;
    const aOrbit = new Float32Array(aN);
    const aPhase = new Float32Array(aN);
    const aTail = new Float32Array(aN);
    for (let o = 0, k = 0; o < ORBITS; o++) {
      for (let c = 0; c < COMETS; c++) {
        const ph = (Math.PI * 2 * (c + Math.random() * 0.4)) / COMETS;
        for (let t = 0; t < TAIL; t++, k++) { aOrbit[k] = o; aPhase[k] = ph; aTail[k] = t / (TAIL - 1); }
      }
    }
    const auraGeo = new THREE.BufferGeometry();
    auraGeo.setAttribute("position", new THREE.BufferAttribute(new Float32Array(aN * 3), 3));
    auraGeo.setAttribute("aOrbit", new THREE.BufferAttribute(aOrbit, 1));
    auraGeo.setAttribute("aPhase", new THREE.BufferAttribute(aPhase, 1));
    auraGeo.setAttribute("aTail", new THREE.BufferAttribute(aTail, 1));
    const auraMat = new THREE.ShaderMaterial({
      uniforms: { ...shared, uAuraT: { value: 0 } },
      transparent: true,
      depthWrite: false,
      blending: THREE.AdditiveBlending,
      vertexShader: /* glsl */ `
        ${bandGLSL}
        uniform float uPixel, uOrb, uHeart, uThink, uSpeak, uListen, uWork, uDim, uVoice, uBreath, uPulse, uAuraT;
        attribute float aOrbit, aPhase, aTail;
        varying vec3 vCol; varying float vA;
        mat3 rotX(float a){ float c = cos(a), s = sin(a); return mat3(1.0,0.0,0.0, 0.0,c,s, 0.0,-s,c); }
        mat3 rotZ(float a){ float c = cos(a), s = sin(a); return mat3(c,s,0.0, -s,c,0.0, 0.0,0.0,1.0); }
        void main(){
          float trail = 0.95 + uThink * 0.45 + uWork * 1.1 + uSpeak * 0.25;
          float dirn = mod(aOrbit, 2.0) < 0.5 ? 1.0 : -1.0;
          float ang = aPhase + dirn * (uAuraT * (1.0 + aOrbit * 0.23) - aTail * trail);
          float rad = ${ORB.toFixed(2)} * uOrb * (1.2 + 0.07 * aOrbit
            - uListen * (0.1 + uVoice * 0.05)
            + uSpeak * uVoice * 0.16 * sin(ang * 3.0 + uTime * 6.0)
            + uBreath * 0.03 + uPulse * 0.25);
          vec3 p = vec3(cos(ang), sin(ang), 0.0) * rad;
          p = rotZ(aOrbit * 2.094 + uTime * 0.05) * (rotX(1.15 + aOrbit * 0.17) * p);
          float g;
          p += field(p, g) * 0.5;
          float th = atan(p.y, p.x);
          vec3 c = tint(bands(th), th);
          float head = pow(1.0 - aTail, 1.5);
          float energy = 0.6 + uThink * 0.55 + uSpeak * (0.35 + uVoice * 0.6) + uListen * 0.45 + uWork * 0.6 + uHeart * 0.5 + uPulse * 0.9 + g * 0.4;
          vCol = c * (1.0 + head * 0.9) + vec3(1.0) * head * 0.55 * energy;
          vA = (0.12 + 0.88 * head) * clamp(energy, 0.0, 1.5) * (1.0 - uDim * 0.5);
          vec4 mv = viewMatrix * vec4(p, 1.0);
          gl_PointSize = (1.4 + head * 5.0 * (0.6 + energy * 0.5)) * uPixel * (7.4 / -mv.z);
          gl_Position = projectionMatrix * mv;
        }`,
      fragmentShader: /* glsl */ `
        uniform float uLight;
        varying vec3 vCol; varying float vA;
        void main(){
          float d = length(gl_PointCoord - 0.5);
          float a = vA * smoothstep(0.5, 0.1, d);
          vec3 lightC = pow(clamp(vCol, 0.0, 1.0), vec3(1.6)) * 0.84;
          gl_FragColor = mix(vec4(vCol * a, a), vec4(lightC, clamp(a * 1.3, 0.0, 1.0)), uLight);
        }`,
    });
    const aura = new THREE.Points(auraGeo, auraMat);
    aura.frustumCulled = false;
    scene.add(aura);

    const glow = new THREE.Mesh(glowGeo, glowMat);
    glow.position.z = -0.6;
    scene.add(glow);
    scene.add(orb);

    const resize = () => {
      const { width, height } = el.getBoundingClientRect();
      renderer.setSize(width, height, false);
      camera.aspect = width / Math.max(height, 1);
      camera.position.z = 8.8 * Math.max(1, 1.06 / camera.aspect);
      camera.updateProjectionMatrix();
    };
    const ro = new ResizeObserver(resize);
    ro.observe(el);
    resize();

    const target = new THREE.Vector2(0, 0);
    const lean = new THREE.Vector2(0, 0);
    // cursor in normalised device coords of this canvas (null when outside the window)
    const ndc = new THREE.Vector2(9, 9);
    let ptrInside = false;
    const ray = new THREE.Raycaster();
    const plane = new THREE.Plane();
    const hit = new THREE.Vector3();
    const local = new THREE.Vector3();
    const prevLocal = new THREE.Vector3();
    const normal = new THREE.Vector3();
    let ripIndex = 0;
    const toNdc = (e: PointerEvent) => {
      const rc = el.getBoundingClientRect();
      return [((e.clientX - rc.left) / rc.width) * 2 - 1, -(((e.clientY - rc.top) / rc.height) * 2 - 1)] as const;
    };
    const onMove = (e: PointerEvent) => {
      const rc = el.getBoundingClientRect();
      target.set(((e.clientX - rc.left) / rc.width) * 2 - 1, ((e.clientY - rc.top) / rc.height) * 2 - 1);
      target.clampScalar(-1.2, 1.2);
      const [x, y] = toNdc(e);
      ndc.set(x, y);
      ptrInside = true;
    };
    const onLeave = () => { ptrInside = false; };
    const pointerLocal = (out: THREE.Vector3) => {
      ray.setFromCamera(ndc, camera);
      normal.set(0, 0, 1).applyQuaternion(rig.quaternion);
      plane.setFromNormalAndCoplanarPoint(normal, rig.position);
      if (!ray.ray.intersectPlane(plane, hit)) return false;
      out.copy(hit);
      rig.worldToLocal(out);
      return true;
    };
    // drag-to-spin: works anywhere on the stage except on controls
    const stage = el.closest<HTMLElement>(".stage") ?? el;
    const spin = new THREE.Vector2(0, 0); // accumulated drag rotation (radians)
    const spinVel = new THREE.Vector2(0, 0);
    let drag: { x: number; y: number; moved: number; t: number } | null = null;
    let bandFollow: number | null = null;
    const ripple = (e: PointerEvent) => {
      const rc = el.getBoundingClientRect();
      if (e.clientX < rc.left || e.clientX > rc.right || e.clientY < rc.top || e.clientY > rc.bottom) return;
      const [x, y] = toNdc(e);
      ndc.set(x, y);
      const p = new THREE.Vector3();
      if (!pointerLocal(p) || p.length() > R + r * 3) return;
      shared.uRip.value[ripIndex % 4]!.set(p.x, p.y, shared.uClock.value, 1);
      ripIndex++;
    };
    const onDown = (e: PointerEvent) => {
      if (reduced || e.button !== 0) return;
      const t = e.target as HTMLElement | null;
      if (!t || !stage.contains(t) || t.closest("button, a, input, textarea, select, .presence")) return;
      drag = { x: e.clientX, y: e.clientY, moved: 0, t: performance.now() };
      spinVel.set(0, 0);
      stage.dataset.dragging = "true";
    };
    const onDragMove = (e: PointerEvent) => {
      if (!drag) return;
      const dx = e.clientX - drag.x;
      const dy = e.clientY - drag.y;
      const now = performance.now();
      const dt = Math.max((now - drag.t) / 1000, 1 / 240);
      drag = { x: e.clientX, y: e.clientY, moved: drag.moved + Math.hypot(dx, dy), t: now };
      const k = 0.0065;
      spin.x += dy * k;
      spin.y += dx * k;
      spinVel.set((dy * k) / dt, (dx * k) / dt).clampScalar(-9, 9);
      if (drag.moved > 6 && pointerLocal(local)) bandFollow = Math.atan2(local.y, local.x);
    };
    const onUp = (e: PointerEvent) => {
      if (!drag) return;
      if (drag.moved < 6) ripple(e);
      drag = null;
      bandFollow = null;
      delete stage.dataset.dragging;
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointermove", onDragMove);
    window.addEventListener("pointerdown", onDown);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
    document.documentElement.addEventListener("pointerleave", onLeave);

    // Switch shader blending per theme: AdditiveBlending shines on dark obsidian
    // whereas NormalBlending with deep saturated pigments preserves razor-sharp intensity on light surfaces.
    const scope = el.closest<HTMLElement>("[data-theme]") ?? document.documentElement;
    const readTheme = () => {
      const isLight = scope.dataset.theme === "light";
      shared.uLight.value = isLight ? 1 : 0;
      const mode = isLight ? THREE.NormalBlending : THREE.AdditiveBlending;
      for (const m of [lineMat, spikeMat, dustMat, glowMat, tethMat, auraMat]) {
        if (m.blending !== mode) {
          m.blending = mode;
          m.needsUpdate = true;
        }
      }
    };
    readTheme();
    const themeObs = new MutationObserver(readTheme);
    themeObs.observe(scope, { attributes: true, attributeFilter: ["data-theme"] });

    let raf = 0;
    let last = performance.now();
    let visible = document.visibilityState === "visible";
    const onVis = () => { visible = document.visibilityState === "visible"; last = performance.now(); };
    document.addEventListener("visibilitychange", onVis);
    let band = 1.2;
    let heartPhase = 0;
    let heartAmp = 0;
    let orbSpin = 0;
    let voiceEnv = 0;
    const focusColor = new THREE.Color();
    const voiceTarget = new THREE.Vector3();
    const ptrVelTarget = new THREE.Vector2();
    let auraT = 0;
    let lastState: PresenceState = stateRef.current;
    let pulse = 0;
    let lastFeed = feedRef.current?.at ?? 0;
    const charge = shared.uCharge.value as number[];

    const frame = (now: number) => {
      raf = requestAnimationFrame(frame);
      if (!visible) return;
      const resting = activityRef.current === 0 && (stateRef.current === "idle" || stateRef.current === "offline");
      if (!drawNow(now, reduced || motion === "off" || (resting && elsewhere()))) return;
      const dt = Math.min((now - last) / 1000, 0.05);
      last = now;
      const t = (shared.uTime.value += reduced ? dt * 0.15 : dt);
      shared.uActivity.value += (activityRef.current - shared.uActivity.value) * Math.min(dt * 2.5, 1);

      // Real-time speech heartbeat envelope strictly coupled to live voice levels (0 in rest/text mode).
      const rawC = levels.core;
      const rawU = levels.user;
      const rawVoice = Math.min(1, Math.max(rawC, rawU));
      const voiceRate = rawVoice > voiceEnv ? Math.min(1, dt * 28) : Math.min(1, dt * 9.5);
      voiceEnv += (rawVoice - voiceEnv) * voiceRate;
      if (voiceEnv < 0.002 && rawVoice === 0) voiceEnv = 0;
      const beat = voiceEnv > 0 ? Math.pow(voiceEnv, 0.72) : 0;

      // Orb shape follows Nexo's real state (smoothed).
      const st = stateRef.current;
      const ease = Math.min(dt * 3, 1);
      const to = (u: { value: number }, v: number) => { u.value += (v - u.value) * ease; };
      to(shared.uThink, st === "thinking" ? 1 : 0);
      to(shared.uSpeak, st === "speaking" ? 1 : 0);
      to(shared.uListen, st === "listening" ? 1 : 0);
      to(shared.uWork, st === "executing" || st === "learning" ? 1 : 0);
      to(shared.uMorph, st === "attention" ? 1 : 0);
      to(shared.uDim, st === "offline" ? 1 : 0);
      shared.uVoice.value = voiceEnv;

      // Alive at rest: a slow breath (~6 per minute), and a flash + shockwave from
      // the centre whenever the real presence state changes.
      shared.uBreath.value = Math.sin(t * 0.65) * (1 - shared.uDim.value * 0.7);
      if (st !== lastState) {
        lastState = st;
        if (st !== "idle" && st !== "offline") {
          pulse = reduced ? 0.35 : 1;
          shared.uRip.value[ripIndex % 4]!.set(0, 0, shared.uClock.value, reduced ? 0.3 : 0.8);
          ripIndex++;
        }
      }
      // M109: work arriving from a faculty: its sector flares, a wave runs out
      // from where it entered, and the nucleus takes a beat.
      const fd = feedRef.current;
      if (fd && fd.at !== lastFeed) {
        lastFeed = fd.at;
        const i = NODE_ORDER.indexOf(fd.id as (typeof NODE_ORDER)[number]);
        if (i >= 0) {
          charge[i] = Math.min(1.6, charge[i]! + (reduced ? 0.4 : 1));
          const a = NODE_ANGLES[fd.id]!;
          shared.uRip.value[ripIndex % 4]!.set(Math.cos(a) * R, Math.sin(a) * R, shared.uClock.value, reduced ? 0.25 : 0.7);
          ripIndex++;
          pulse = Math.max(pulse, reduced ? 0.25 : 0.65);
        }
      }
      for (let i = 0; i < 6; i++) charge[i] = charge[i]! * Math.exp(-dt * 1.1);
      shared.uMass.value += (Math.min(Math.max(massRef.current, 0), 1) - shared.uMass.value) * Math.min(dt * 1.5, 1);
      pulse *= Math.exp(-dt * 3.2);
      shared.uPulse.value = pulse;
      const auraSpeed = 0.35 + shared.uThink.value * 1.5 + shared.uWork.value * 1.1 + shared.uSpeak.value * (0.5 + voiceEnv) + shared.uListen.value * 0.6 + pulse * 2;
      auraT += dt * auraSpeed * (reduced ? 0.2 : 1) * (1 - shared.uDim.value * 0.8);
      auraMat.uniforms.uAuraT!.value = auraT;

      // Heartbeat (lub-dub) for the whole core while you talk or chat with Nexo.
      const engaged = st === "listening" || st === "thinking" || st === "speaking" || st === "executing" || st === "attention" || voiceEnv > 0.02;
      const bpm = st === "speaking" ? 84 : st === "listening" ? 78 : 68;
      heartPhase = (heartPhase + dt * (bpm / 60)) % 1;
      heartAmp += ((engaged ? 0.6 + 0.4 * voiceEnv : 0) - heartAmp) * Math.min(dt * 2.2, 1);
      const pd = (c: number, w: number) => { const x = Math.min(Math.abs(heartPhase - c), 1 - Math.abs(heartPhase - c)); return Math.exp(-((x / w) ** 2)); };
      const heart = heartAmp * (pd(0, 0.045) + 0.55 * pd(0.2, 0.05)) * (reduced ? 0.3 : 1);
      shared.uHeart.value = heart;
      shared.uBeat.value = Math.max(reduced ? beat * 0.35 : beat, heart * 0.5);
      shared.uVoiceMix.value.lerp(voiceTarget.set(rawC, 0, rawU), Math.min(1, dt * 16));
      if (rawVoice === 0 && shared.uVoiceMix.value.lengthSq() < 1e-4) shared.uVoiceMix.value.set(0, 0, 0);

      const want = bandFollow ?? (focusRef.current ? NODE_ANGLES[focusRef.current] : undefined);
      if (want !== undefined) {
        const d = Math.atan2(Math.sin(want - band), Math.cos(want - band));
        band += d * Math.min(dt * 4, 1);
      } else {
        band += dt * (0.32 + shared.uActivity.value * 1.4) * (reduced ? 0.2 : 1);
      }
      shared.uBand.value = band;

      // colours drift by themselves; faster while the cursor plays with the core
      shared.uSpin.value += dt * (0.09 + shared.uPtrK.value * 0.35) * (reduced ? 0.15 : 1);
      const f = focusRef.current;
      const fc = f ? NODE_COLORS[f] : undefined;
      if (fc) shared.uFocusCol.value.lerp(focusColor.set(fc), Math.min(dt * 8, 1));
      shared.uFocusK.value += ((fc ? 1 : 0) - shared.uFocusK.value) * Math.min(dt * 5, 1);

      shared.uClock.value += dt;
      // pointer field strength fades in near the core and out when the cursor leaves
      let wantK = 0;
      if (ptrInside && !reduced && pointerLocal(local)) {
        const dist = Math.hypot(local.x, local.y);
        wantK = 1 - THREE.MathUtils.smoothstep(dist, R + r * 1.2, R + r * 4.5);
        const vx = (local.x - prevLocal.x) / Math.max(dt, 1e-3);
        const vy = (local.y - prevLocal.y) / Math.max(dt, 1e-3);
        shared.uPtrVel.value.lerp(ptrVelTarget.set(THREE.MathUtils.clamp(vx * 0.08, -0.6, 0.6), THREE.MathUtils.clamp(vy * 0.08, -0.6, 0.6)), Math.min(dt * 6, 1));
        prevLocal.copy(local);
        shared.uPtr.value.lerp(local, Math.min(dt * 10, 1));
      } else {
        shared.uPtrVel.value.multiplyScalar(0.9);
      }
      shared.uPtrK.value += (wantK - shared.uPtrK.value) * Math.min(dt * 4, 1);

      // momentum after release, then a soft spring back to the resting pose
      if (!drag) {
        spin.x += spinVel.x * dt;
        spin.y += spinVel.y * dt;
        spinVel.multiplyScalar(Math.exp(-dt * 2.2));
        spin.multiplyScalar(Math.exp(-dt * 0.9));
      }
      // wake: the weave stretches along the drag direction
      if (drag) shared.uPtrVel.value.set(THREE.MathUtils.clamp(spinVel.y * 0.08, -0.6, 0.6), THREE.MathUtils.clamp(-spinVel.x * 0.08, -0.6, 0.6));

      lean.lerp(target, Math.min(dt * 3, 1));
      // near face-on so the label sits in the ring; slow tumble + cursor lean + drag spin
      rig.rotation.x = -0.32 + Math.sin(t * 0.11) * 0.1 + lean.y * 0.18 + spin.x;
      rig.rotation.y = 0.18 + Math.sin(t * 0.07) * 0.14 + lean.x * 0.24 + spin.y;
      rig.rotation.z = t * 0.035;
      rig.scale.setScalar(1 + heart * 0.025);
      // orb: upright, turning on its own axis (faster while thinking), leaning with the cursor and drag
      orbSpin += dt * (0.32 + shared.uThink.value * 0.6 + shared.uWork.value * 0.4) * (reduced ? 0.2 : 1);
      // integrated with the ring: it tilts with it and turns to look at the cursor
      orbSpin += dt * shared.uPtrK.value * 0.5 * (reduced ? 0.2 : 1);
      orb.rotation.set(
        -0.18 + (rig.rotation.x + 0.32) * 0.55 + lean.y * 0.4 + spin.x * 0.6,
        orbSpin + (rig.rotation.y - 0.18) * 0.55 + lean.x * 0.5 + spin.y * 0.6,
        Math.sin(t * 0.2) * 0.04,
      );
      const orbScale = 1 + heart * 0.07 + shared.uPtrK.value * 0.025;
      orb.scale.setScalar(orbScale);
      shared.uOrb.value = orbScale;
      rig.updateMatrixWorld();
      shared.uRig.value.copy(rig.matrixWorld);
      glow.scale.setScalar(1 + heart * 0.12);
      renderer.render(scene, camera);
    };
    raf = requestAnimationFrame(frame);

    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
      themeObs.disconnect();
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerdown", onDown);
      window.removeEventListener("pointermove", onDragMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
      document.documentElement.removeEventListener("pointerleave", onLeave);
      document.removeEventListener("visibilitychange", onVis);
      [lineGeo, spikeGeo, dustGeo, orbGeo, glowGeo, tethGeo, auraGeo].forEach((g) => g.dispose());
      [lineMat, spikeMat, dustMat, orbMat, glowMat, tethMat, auraMat].forEach((m) => m.dispose());
      renderer.dispose();
      renderer.domElement.remove();
    };
  }, [motion, reduced]);

  return <div ref={host} className="core-canvas" aria-hidden="true" />;
}
