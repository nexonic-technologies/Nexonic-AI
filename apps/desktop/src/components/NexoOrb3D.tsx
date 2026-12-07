/** Nexo as a living glass orb (M94).
 *
 *  No robot body: a clear glass sphere holding a core of moving liquid light.
 *  Nexo's mood, listening and speaking show through light and motion: the
 *  core's flow and colour, two soft light eyes behind the glass, a gentle
 *  hover, squash on tap and lean while dragged. Real studio reflections
 *  (image-based lighting) and a soft contact shadow ground it.
 *  Drop-in replacement for the old robot renderer: same props and hit zones. */

import { useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { RoomEnvironment } from "three/examples/jsm/environments/RoomEnvironment.js";
import type { MascotActivity, MascotFace, MascotZone } from "../lib/mascot";
import { EMPTY_GROWTH, describeGrowth, type Growth } from "../lib/growth";

interface Props {
  face: MascotFace;
  activity: MascotActivity;
  gaze: { ex: number; ey: number; tilt: number };
  dragging: boolean;
  velocity: { vx: number; vy: number };
  tapPulse: number;
  speaking: boolean;
  /** Real memories, learning, skills and completed tasks: they colour the core and fill it with sparks. */
  growth?: Growth;
  onZoneTap: (zone: MascotZone) => void;
  onContextMenu: (e: React.MouseEvent) => void;
  onPointerDownDrag: (e: React.PointerEvent) => void;
}

class Spring {
  x: number;
  v = 0;
  t: number;
  constructor(initial = 0, private k = 120, private d = 18) {
    this.x = initial;
    this.t = initial;
  }
  step(dt: number): number {
    this.v += (this.k * (this.t - this.x) - this.d * this.v) * dt;
    this.x += this.v * dt;
    return this.x;
  }
}

const RADIUS = 0.62;
const CENTER_Y = 0.95;

/** Mood → core colours (deep, mid, highlight) and how lively the flow is. */
const MOODS: Record<MascotFace, { a: number; b: number; c: number; energy: number; swirl: number }> = {
  normal: { a: 0x241c8a, b: 0x6d5cf6, c: 0xff8a3d, energy: 0.35, swirl: 0.35 },
  happy: { a: 0x2a1e96, b: 0x8b6cff, c: 0xffa14a, energy: 0.55, swirl: 0.45 },
  thinking: { a: 0x15206e, b: 0x4f7bff, c: 0x7fe3ff, energy: 0.7, swirl: 1.1 },
  speaking: { a: 0x261b8e, b: 0x7c63ff, c: 0xffb067, energy: 0.65, swirl: 0.55 },
  listening: { a: 0x10306e, b: 0x3fa6ff, c: 0xa5f3ff, energy: 0.55, swirl: 0.3 },
  sleep: { a: 0x0f0e33, b: 0x2c2a6e, c: 0x5b56a8, energy: 0.08, swirl: 0.1 },
  wink: { a: 0x2a1e96, b: 0x8b6cff, c: 0xffa14a, energy: 0.5, swirl: 0.4 },
  love: { a: 0x4a1550, b: 0xd9468f, c: 0xffb3c8, energy: 0.6, swirl: 0.45 },
  shy: { a: 0x3a1a6a, b: 0xb05ad6, c: 0xffb0c0, energy: 0.3, swirl: 0.25 },
  dizzy: { a: 0x241c8a, b: 0x6d5cf6, c: 0xff8a3d, energy: 0.8, swirl: 2.4 },
};

const NOISE_GLSL = /* glsl */ `
  vec3 hash3(vec3 p){ p = vec3(dot(p,vec3(127.1,311.7,74.7)), dot(p,vec3(269.5,183.3,246.1)), dot(p,vec3(113.5,271.9,124.6))); return -1.0 + 2.0*fract(sin(p)*43758.5453123); }
  float noise(vec3 p){
    vec3 i = floor(p); vec3 f = fract(p); vec3 u = f*f*(3.0-2.0*f);
    return mix(mix(mix(dot(hash3(i+vec3(0,0,0)),f-vec3(0,0,0)), dot(hash3(i+vec3(1,0,0)),f-vec3(1,0,0)),u.x),
                   mix(dot(hash3(i+vec3(0,1,0)),f-vec3(0,1,0)), dot(hash3(i+vec3(1,1,0)),f-vec3(1,1,0)),u.x),u.y),
               mix(mix(dot(hash3(i+vec3(0,0,1)),f-vec3(0,0,1)), dot(hash3(i+vec3(1,0,1)),f-vec3(1,0,1)),u.x),
                   mix(dot(hash3(i+vec3(0,1,1)),f-vec3(0,1,1)), dot(hash3(i+vec3(1,1,1)),f-vec3(1,1,1)),u.x),u.y),u.z);
  }
  float fbm(vec3 p){ float s = 0.0, a = 0.5; for (int i = 0; i < 4; i++){ s += a*noise(p); p *= 2.03; a *= 0.5; } return s; }
`;

export function NexoOrb3D({
  face,
  activity,
  gaze,
  dragging,
  velocity,
  tapPulse,
  speaking,
  growth = EMPTY_GROWTH,
  onZoneTap,
  onContextMenu,
  onPointerDownDrag,
}: Props) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [webglFailed, setWebglFailed] = useState(false);
  const live = useRef({ face, activity, gaze, dragging, velocity, speaking, growth });
  live.current = { face, activity, gaze, dragging, velocity, speaking, growth };
  const lastPulse = useRef(tapPulse);
  const hop = useRef(0);

  useEffect(() => {
    if (tapPulse !== lastPulse.current) {
      lastPulse.current = tapPulse;
      hop.current = 1;
    }
  }, [tapPulse]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    let renderer: THREE.WebGLRenderer;
    try {
      renderer = new THREE.WebGLRenderer({ canvas, alpha: true, antialias: true, powerPreference: "high-performance" });
    } catch {
      setWebglFailed(true);
      return;
    }
    const reduced = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
    renderer.setClearColor(0x000000, 0);
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
    renderer.outputColorSpace = THREE.SRGBColorSpace;
    renderer.toneMapping = THREE.ACESFilmicToneMapping;
    renderer.toneMappingExposure = 1.0;

    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(24, 180 / 210, 0.1, 40);
    camera.position.set(0, 1.05, 6.2);
    camera.lookAt(0, 0.9, 0);

    // Studio reflections: a generated room environment, built once.
    const pmrem = new THREE.PMREMGenerator(renderer);
    const envTex = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
    scene.environment = envTex;
    scene.environmentIntensity = 0.9;
    // turn the studio so its light panels reflect off the shoulders of the glass, not the middle of the face
    scene.environmentRotation.set(0.55, 2.4, 0);
    const key = new THREE.DirectionalLight(0xfff3e6, 1.4);
    key.position.set(-3, 5, 5);
    scene.add(key);
    const rim = new THREE.DirectionalLight(0x9ab8ff, 1.1);
    rim.position.set(3, 2, -4);
    scene.add(rim);

    const root = new THREE.Group();
    scene.add(root);
    const body = new THREE.Group(); // hover + squash + lean
    body.position.y = CENTER_Y;
    root.add(body);

    // ---- Liquid-light core (rendered first; the glass refracts it) ----
    const coreUniforms = {
      uTime: { value: 0 },
      uEnergy: { value: 0.35 },
      uSwirl: { value: 0.35 },
      uVoice: { value: 0 },
      uDim: { value: 0 },
      uA: { value: new THREE.Color(MOODS.normal.a) },
      uB: { value: new THREE.Color(MOODS.normal.b) },
      uC: { value: new THREE.Color(MOODS.normal.c) },
      // Growth veins: memory (pink), knowledge (gold), experience (ember), 0–1 each.
      uMem: { value: 0 },
      uKnow: { value: 0 },
      uExp: { value: 0 },
      uHeart: { value: 0 },
      uHover: { value: 0 },
      uHoverDir: { value: new THREE.Vector3(0, 0, 1) },
    };
    const coreGeo = new THREE.IcosahedronGeometry(RADIUS * 0.6, 24);
    const coreMat = new THREE.ShaderMaterial({
      uniforms: coreUniforms,
      vertexShader: /* glsl */ `
        ${NOISE_GLSL}
        uniform float uTime, uEnergy, uSwirl, uVoice, uHeart, uHover;
        uniform vec3 uHoverDir;
        varying vec3 vN; varying vec3 vP; varying vec3 vView; varying float vF;
        void main(){
          vec3 p = position;
          // heartbeat swell, and a bulge reaching toward the cursor while hovered
          p *= 1.0 + uHeart * 0.06;
          p += normal * uHover * 0.06 * pow(max(dot(normalize(position), uHoverDir), 0.0), 3.0);
          float t = uTime * (0.25 + uSwirl * 0.5);
          float n = fbm(normalize(p) * 1.6 + vec3(t, t * 0.7, -t * 0.5));
          float disp = n * (0.05 + uEnergy * 0.07) + uVoice * 0.05 * sin(p.y * 14.0 - uTime * 10.0);
          p += normal * disp;
          vF = n;
          vP = position;
          vec4 wp = modelMatrix * vec4(p, 1.0);
          vN = normalize(mat3(modelMatrix) * normal);
          vView = normalize(cameraPosition - wp.xyz);
          gl_Position = projectionMatrix * viewMatrix * wp;
        }`,
      fragmentShader: /* glsl */ `
        ${NOISE_GLSL}
        uniform float uTime, uEnergy, uSwirl, uDim, uMem, uKnow, uExp, uHeart, uHover;
        uniform vec3 uA, uB, uC;
        varying vec3 vN; varying vec3 vP; varying vec3 vView; varying float vF;
        void main(){
          float t = uTime * (0.2 + uSwirl * 0.6);
          vec3 q = normalize(vP) * 2.2;
          // domain-warped flow: bands of light that curl through the core
          float w = fbm(q + vec3(0.0, t, t * 0.5));
          float f = fbm(q * 1.4 + w * 2.2 + vec3(t * 0.6, -t * 0.4, 0.0));
          // deep shadowed folds, luminous mid flow, thin hot filaments
          vec3 col = mix(uA * 0.18, uA, smoothstep(-0.45, -0.05, f));
          col = mix(col, uB, smoothstep(-0.05, 0.3, f));
          float fil = pow(smoothstep(0.18, 0.5, f + vF * 0.35), 3.0);
          col += uC * fil * (0.9 + uEnergy * 1.2);
          // growth veins: each kind of growth paints its own band of the flow
          float g1 = fbm(q * 1.9 + vec3(-t * 0.5, t * 0.3, 3.1));
          float g2 = fbm(q * 2.3 + vec3(t * 0.4, 5.7, -t * 0.35));
          float g3 = fbm(q * 1.6 + vec3(9.2, -t * 0.45, t * 0.3));
          col += vec3(1.0, 0.37, 0.66) * pow(smoothstep(0.05, 0.35, g1), 1.6) * uMem * 1.9;
          col += vec3(1.0, 0.82, 0.29) * pow(smoothstep(0.07, 0.37, g2), 1.6) * uKnow * 1.9;
          col += vec3(1.0, 0.48, 0.27) * pow(smoothstep(0.09, 0.39, g3), 1.6) * uExp * 1.7;
          col *= 1.0 + uHeart * 0.35 + uHover * 0.25 + uExp * 0.15;
          float fres = pow(1.0 - max(dot(normalize(vN), vView), 0.0), 3.0);
          col += uB * fres * 0.45;
          col *= (0.85 + uEnergy * 0.55) * (1.0 - uDim * 0.6);
          gl_FragColor = vec4(col, 1.0);
        }`,
    });
    const core = new THREE.Mesh(coreGeo, coreMat);
    body.add(core);

    // ---- Eyes: two soft lights floating just behind the front of the glass ----
    // Drawn after the glass, without depth testing, so the eyes stay crisp instead of going through the blurred refraction buffer.
    const eyeMat = new THREE.MeshBasicMaterial({ color: 0xf4f7ff, toneMapped: false, transparent: true, depthTest: false, depthWrite: false });
    const eyeGeo = new THREE.CapsuleGeometry(0.042, 0.08, 8, 20);
    const arcGeo = new THREE.TorusGeometry(0.056, 0.02, 12, 32, Math.PI);
    // soft bloom behind each eye so they read as light, not stickers
    const haloCanvas = document.createElement("canvas");
    haloCanvas.width = haloCanvas.height = 64;
    const hCtx = haloCanvas.getContext("2d")!;
    const hg = hCtx.createRadialGradient(32, 32, 0, 32, 32, 32);
    hg.addColorStop(0, "rgba(220,230,255,0.55)");
    hg.addColorStop(1, "rgba(220,230,255,0)");
    hCtx.fillStyle = hg;
    hCtx.fillRect(0, 0, 64, 64);
    const haloTex = new THREE.CanvasTexture(haloCanvas);
    const haloMat = new THREE.MeshBasicMaterial({ map: haloTex, transparent: true, blending: THREE.AdditiveBlending, depthWrite: false, depthTest: false, toneMapped: false });
    const haloGeo = new THREE.PlaneGeometry(0.22, 0.26);
    const eyesGroup = new THREE.Group();
    eyesGroup.position.set(0, 0.04, RADIUS * 0.66);
    body.add(eyesGroup);
    eyesGroup.renderOrder = 11;
    const eyes = [-1, 1].map((side) => {
      const g = new THREE.Group();
      g.position.x = side * 0.115;
      const open = new THREE.Mesh(eyeGeo, eyeMat);
      const arc = new THREE.Mesh(arcGeo, eyeMat);
      arc.position.y = -0.02;
      const halo = new THREE.Mesh(haloGeo, haloMat);
      halo.position.z = -0.01;
      halo.renderOrder = 9;
      g.add(halo, open, arc);
      eyesGroup.add(g);
      return { g, open, arc };
    });
    const mouthGeo = new THREE.CapsuleGeometry(0.014, 0.07, 6, 12);
    const mouth = new THREE.Mesh(mouthGeo, eyeMat);
    mouth.rotation.z = Math.PI / 2;
    mouth.position.y = -0.12;
    eyesGroup.add(mouth);
    const cheekMat = new THREE.MeshBasicMaterial({ color: 0xff7aa8, transparent: true, opacity: 0, toneMapped: false, depthWrite: false, depthTest: false });
    const cheekGeo = new THREE.CircleGeometry(0.04, 24);
    const cheeks = [-1, 1].map((side) => {
      const c = new THREE.Mesh(cheekGeo, cheekMat);
      c.position.set(side * 0.21, -0.07, 0.01);
      eyesGroup.add(c);
      return c;
    });

    // ---- Halo: soft light around the orb in its current colour; pulses with the heartbeat ----
    const haloOuterCanvas = document.createElement("canvas");
    haloOuterCanvas.width = haloOuterCanvas.height = 128;
    const hoCtx = haloOuterCanvas.getContext("2d")!;
    const hog = hoCtx.createRadialGradient(64, 64, 20, 64, 64, 64);
    hog.addColorStop(0, "rgba(255,255,255,0.9)");
    hog.addColorStop(0.35, "rgba(255,255,255,0.35)");
    hog.addColorStop(1, "rgba(255,255,255,0)");
    hoCtx.fillStyle = hog;
    hoCtx.fillRect(0, 0, 128, 128);
    const haloOuterTex = new THREE.CanvasTexture(haloOuterCanvas);
    const auraMat = new THREE.MeshBasicMaterial({ map: haloOuterTex, color: 0x6d5cf6, transparent: true, opacity: 0.35, blending: THREE.AdditiveBlending, depthWrite: false, toneMapped: false });
    const auraGeo = new THREE.PlaneGeometry(RADIUS * 3.4, RADIUS * 3.4);
    const aura = new THREE.Mesh(auraGeo, auraMat);
    aura.position.z = -RADIUS * 0.9;
    body.add(aura);

    // ---- Memory sparks: one drifting point of light per stored memory (up to 240) ----
    const MAX_SPARKS = 240;
    const sparkSeed = new Float32Array(MAX_SPARKS * 4);
    for (let i = 0; i < MAX_SPARKS; i++) {
      sparkSeed[i * 4] = Math.random() * Math.PI * 2; // angle
      sparkSeed[i * 4 + 1] = Math.acos(2 * Math.random() - 1); // polar
      sparkSeed[i * 4 + 2] = 0.66 + Math.random() * 0.26; // radius factor
      sparkSeed[i * 4 + 3] = Math.random(); // phase
    }
    const sparkGeo = new THREE.BufferGeometry();
    sparkGeo.setAttribute("position", new THREE.BufferAttribute(new Float32Array(MAX_SPARKS * 3), 3));
    sparkGeo.setAttribute("aSeed", new THREE.BufferAttribute(sparkSeed, 4));
    sparkGeo.setDrawRange(0, 0);
    const sparkMat = new THREE.ShaderMaterial({
      uniforms: { uTime: coreUniforms.uTime, uHeart: coreUniforms.uHeart, uHover: coreUniforms.uHover, uPx: { value: renderer.getPixelRatio() } },
      transparent: true,
      depthWrite: false,
      blending: THREE.AdditiveBlending,
      vertexShader: /* glsl */ `
        uniform float uTime, uHeart, uPx;
        attribute vec4 aSeed;
        varying float vA;
        void main(){
          float th = aSeed.x + uTime * (0.12 + aSeed.w * 0.2);
          float ph = aSeed.y + sin(uTime * 0.3 + aSeed.w * 6.28) * 0.2;
          float r = ${RADIUS.toFixed(2)} * aSeed.z * (1.0 + uHeart * 0.05);
          vec3 p = vec3(sin(ph) * cos(th), cos(ph), sin(ph) * sin(th)) * r;
          vec4 mv = modelViewMatrix * vec4(p, 1.0);
          float tw = 0.55 + 0.45 * sin(uTime * (1.5 + aSeed.w * 2.0) + aSeed.w * 20.0);
          vA = tw * (0.5 + uHeart * 0.5) * smoothstep(-0.2, 0.4, p.z / r + 0.3);
          gl_PointSize = (2.0 + tw * 2.2) * uPx;
          gl_Position = projectionMatrix * mv;
        }`,
      fragmentShader: /* glsl */ `
        varying float vA;
        void main(){
          float d = length(gl_PointCoord - 0.5);
          gl_FragColor = vec4(vec3(1.0, 0.86, 0.95) * vA, vA) * smoothstep(0.5, 0.0, d);
        }`,
    });
    // inside the glass: drawn after it without depth testing (the glass would hide them otherwise)
    sparkMat.depthTest = false;
    const sparks = new THREE.Points(sparkGeo, sparkMat);
    sparks.renderOrder = 10;
    sparks.frustumCulled = false;
    body.add(sparks);

    eyesGroup.traverse((o) => { if (o !== eyesGroup) o.renderOrder = (o as THREE.Mesh).material === haloMat ? 9 : 11; });

    // ---- Glass shell ----
    const glassGeo = new THREE.SphereGeometry(RADIUS, 96, 64);
    const glassMat = new THREE.MeshPhysicalMaterial({
      color: 0xffffff,
      roughness: 0.04,
      metalness: 0,
      transmission: 1,
      thickness: 0.55,
      ior: 1.45,
      attenuationColor: new THREE.Color(0xf2f3ff),
      attenuationDistance: 6,
      clearcoat: 1,
      clearcoatRoughness: 0.02,
      iridescence: 0.25,
      iridescenceIOR: 1.3,
      specularIntensity: 1,
      envMapIntensity: 1.1,
    });
    const glass = new THREE.Mesh(glassGeo, glassMat);
    body.add(glass);

    // ---- Soft contact shadow on the floor ----
    const shCanvas = document.createElement("canvas");
    shCanvas.width = shCanvas.height = 128;
    const shCtx = shCanvas.getContext("2d")!;
    const grad = shCtx.createRadialGradient(64, 64, 4, 64, 64, 62);
    grad.addColorStop(0, "rgba(6,8,24,0.55)");
    grad.addColorStop(0.5, "rgba(6,8,24,0.2)");
    grad.addColorStop(1, "rgba(6,8,24,0)");
    shCtx.fillStyle = grad;
    shCtx.fillRect(0, 0, 128, 128);
    const shTex = new THREE.CanvasTexture(shCanvas);
    const shadowGeo = new THREE.PlaneGeometry(1.5, 1.5);
    const shadowMat = new THREE.MeshBasicMaterial({ map: shTex, transparent: true, depthWrite: false });
    const shadow = new THREE.Mesh(shadowGeo, shadowMat);
    shadow.rotation.x = -Math.PI / 2;
    shadow.position.y = 0.02;
    root.add(shadow);
    // a faint glow pool of the core's colour under it
    const poolMat = new THREE.MeshBasicMaterial({ map: shTex, color: 0x6d5cf6, transparent: true, opacity: 0.25, blending: THREE.AdditiveBlending, depthWrite: false });
    const pool = new THREE.Mesh(shadowGeo, poolMat);
    pool.rotation.x = -Math.PI / 2;
    pool.position.y = 0.025;
    pool.scale.setScalar(0.8);
    root.add(pool);

    const sp = {
      yaw: new Spring(0, 60, 13),
      pitch: new Spring(0, 60, 13),
      lean: new Spring(0, 90, 14),
      squash: new Spring(1, 240, 13),
      hover: new Spring(0, 120, 15),
      eyeX: new Spring(0, 140, 16),
      eyeY: new Spring(0, 140, 16),
    };
    const targetA = new THREE.Color();
    const targetB = new THREE.Color();
    const targetC = new THREE.Color();

    let raf = 0;
    let prev = performance.now();
    let nextBlink = prev + 2400;
    let blinkT = -1;
    let voice = 0;
    let spin = 0;

    // Hover: the orb notices the cursor, leans toward it and looks at it.
    let hoverTarget = 0;
    let hoverX = 0;
    let hoverY = 0;
    const onMove = (e: PointerEvent) => {
      const r = canvas.getBoundingClientRect();
      const nx = ((e.clientX - r.left) / r.width) * 2 - 1;
      const ny = -(((e.clientY - r.top) / r.height) * 2 - 1);
      hoverX = nx;
      hoverY = ny + 0.05;
      hoverTarget = Math.hypot(nx, (ny - 0.05) * 1.1) < 0.75 ? 1 : 0.4;
    };
    const onLeave = () => { hoverTarget = 0; };
    canvas.addEventListener("pointermove", onMove);
    canvas.addEventListener("pointerleave", onLeave);
    let hover = 0;
    let wasHover = false;
    let heartPhase = 0;
    let heartAmp = 0.35;
    const growthCol = new THREE.Color();
    const tmpCol = new THREE.Color();
    const MEM_COL = new THREE.Color(0xff5fa8);
    const KNOW_COL = new THREE.Color(0xffd24a);
    const EXP_COL = new THREE.Color(0xff7a45);
    const part = new THREE.Color();

    const resize = () => {
      const rect = canvas.getBoundingClientRect();
      const w = Math.max(120, Math.round(rect.width));
      const h = Math.max(140, Math.round(rect.height));
      renderer.setSize(w, h, false);
      camera.aspect = w / h;
      camera.updateProjectionMatrix();
    };
    resize();
    const ro = new ResizeObserver(resize);
    ro.observe(canvas);

    const frame = (now: number) => {
      raf = requestAnimationFrame(frame);
      const dt = Math.min(0.05, (now - prev) / 1000);
      prev = now;
      const cur = live.current;
      const slow = reduced ? 0.3 : 1;
      coreUniforms.uTime.value += dt * slow;

      // Mood colours and liveliness ease toward the current face.
      const mood = MOODS[cur.face] ?? MOODS.normal;
      const k = Math.min(1, dt * 3);
      coreUniforms.uA.value.lerp(targetA.set(mood.a), k);
      coreUniforms.uB.value.lerp(targetB.set(mood.b), k);
      coreUniforms.uC.value.lerp(targetC.set(mood.c), k);
      const dancing = cur.activity === "dance";
      const riding = cur.activity === "ride";
      const sulking = cur.activity === "sulk";
      const wantEnergy = mood.energy + (dancing || riding ? 0.3 : 0) + (cur.dragging ? 0.2 : 0);
      coreUniforms.uEnergy.value += (wantEnergy - coreUniforms.uEnergy.value) * k;
      coreUniforms.uSwirl.value += (mood.swirl + (dancing ? 0.6 : 0) - coreUniforms.uSwirl.value) * k;
      coreUniforms.uDim.value += ((cur.face === "sleep" || sulking ? 1 : 0) - coreUniforms.uDim.value) * k;
      // Real growth paints the core and fills it with memory sparks.
      const gr = cur.growth;
      coreUniforms.uMem.value += (gr.memoryK - coreUniforms.uMem.value) * Math.min(1, dt);
      coreUniforms.uKnow.value += (gr.knowledgeK - coreUniforms.uKnow.value) * Math.min(1, dt);
      coreUniforms.uExp.value += (gr.experienceK - coreUniforms.uExp.value) * Math.min(1, dt);
      sparkGeo.setDrawRange(0, Math.min(MAX_SPARKS, gr.memories));
      const gsum = gr.memoryK + gr.knowledgeK + gr.experienceK;
      growthCol.copy(coreUniforms.uB.value);
      if (gsum > 0.01) {
        tmpCol.setRGB(0, 0, 0)
          .add(part.copy(MEM_COL).multiplyScalar(gr.memoryK / gsum))
          .add(part.copy(KNOW_COL).multiplyScalar(gr.knowledgeK / gsum))
          .add(part.copy(EXP_COL).multiplyScalar(gr.experienceK / gsum));
        growthCol.lerp(tmpCol, Math.min(0.6, gsum / 3));
      }
      poolMat.color.copy(growthCol);
      auraMat.color.copy(growthCol);

      // Heartbeat (lub-dub): calm at rest, quicker while thinking or talking.
      const engaged = cur.speaking || cur.face === "thinking" || cur.face === "listening" || cur.dragging || hover > 0.5;
      const bpm = cur.face === "sleep" ? 48 : cur.speaking ? 84 : cur.face === "thinking" ? 76 : engaged ? 72 : 60;
      heartPhase = (heartPhase + dt * (bpm / 60)) % 1;
      heartAmp += ((cur.face === "sleep" ? 0.15 : engaged ? 0.9 : 0.4) - heartAmp) * Math.min(1, dt * 2);
      const pd = (c: number, w: number) => { const x = Math.min(Math.abs(heartPhase - c), 1 - Math.abs(heartPhase - c)); return Math.exp(-((x / w) ** 2)); };
      const heart = heartAmp * (pd(0, 0.05) + 0.55 * pd(0.18, 0.055)) * (reduced ? 0.3 : 1);
      coreUniforms.uHeart.value = heart;

      // Hover easing; a little pop when the cursor first arrives.
      hover += (hoverTarget - hover) * Math.min(1, dt * 6);
      coreUniforms.uHover.value = hover;
      coreUniforms.uHoverDir.value.set(hoverX, hoverY - 0.05, 0.8).normalize();
      if (hoverTarget === 1 && !wasHover) sp.squash.v += 1.6;
      wasHover = hoverTarget === 1;
      auraMat.opacity = (0.22 + coreUniforms.uEnergy.value * 0.12 + heart * 0.35 + hover * 0.2 + gsum * 0.04) * (1 - coreUniforms.uDim.value * 0.6);
      aura.scale.setScalar(1 + heart * 0.08 + hover * 0.06);

      // Voice envelope while speaking (drives the core ripple and the mouth).
      const wantVoice = cur.speaking ? Math.max(0, Math.sin(now / 70) * 0.5 + Math.sin(now / 43) * 0.4) : 0;
      voice += (wantVoice - voice) * Math.min(1, dt * 18);
      coreUniforms.uVoice.value = voice * slow;

      // Hover (a floating orb, never still), hop on tap, livelier when riding/dancing.
      if (hop.current > 0.05) {
        sp.hover.t = Math.sin(hop.current * Math.PI) * 0.3;
        hop.current = Math.max(0, hop.current - dt * 2.4);
        if (hop.current < 0.06) sp.squash.v -= 3;
      } else {
        sp.hover.t = riding
          ? 0.18 + Math.sin(now / 200) * 0.05
          : dancing
            ? Math.abs(Math.sin(now / 160)) * 0.12
            : Math.sin(now / 900) * 0.04 * slow;
      }
      const hv = sp.hover.step(dt);
      body.position.y = CENTER_Y + hv;
      const sq = sp.squash.step(dt);
      const beat = 1 + coreUniforms.uHeart.value * 0.015;
      body.scale.set((1 + (1 - sq) * 0.6) * beat, sq * beat, (1 + (1 - sq) * 0.6) * beat);
      sp.lean.t = THREE.MathUtils.clamp(cur.velocity.vx / 900, -0.3, 0.3) + (cur.activity === "wave" ? Math.sin(now / 140) * 0.12 : 0);
      body.rotation.z = -sp.lean.step(dt) + (dancing ? Math.sin(now / 240) * 0.1 : 0);

      // The whole orb turns a little toward where Nexo is looking; away when sulking.
      const hk = hover > 0.5 ? hover : 0;
      sp.yaw.t = sulking ? 0.9 : THREE.MathUtils.clamp(cur.gaze.ex * 0.05 * (1 - hk) + hoverX * 0.35 * hk, -0.4, 0.4);
      sp.pitch.t = cur.face === "sleep" ? 0.25 : cur.face === "shy" ? 0.18 : THREE.MathUtils.clamp(cur.gaze.ey * 0.045 * (1 - hk) - hoverY * 0.25 * hk, -0.3, 0.3);
      body.rotation.y = sp.yaw.step(dt);
      body.rotation.x = sp.pitch.step(dt);
      spin += dt * (0.15 + coreUniforms.uSwirl.value * 0.35) * slow;
      core.rotation.y = spin;
      if (cur.face === "dizzy") eyesGroup.rotation.z = Math.sin(now / 120) * 0.35;
      else eyesGroup.rotation.z = THREE.MathUtils.clamp(-cur.gaze.tilt * 0.015, -0.15, 0.15);

      // Eyes: look, blink, and change shape with the mood.
      sp.eyeX.t = (THREE.MathUtils.clamp(cur.gaze.ex / 6, -1, 1) * (1 - hk) + THREE.MathUtils.clamp(hoverX, -1, 1) * hk) * 0.05;
      sp.eyeY.t = (THREE.MathUtils.clamp(-cur.gaze.ey / 4.5, -1, 1) * (1 - hk) + THREE.MathUtils.clamp(hoverY, -1, 1) * hk) * 0.035;
      eyesGroup.position.x = sp.eyeX.step(dt);
      eyesGroup.position.y = 0.04 + sp.eyeY.step(dt);
      if (now > nextBlink && blinkT < 0) {
        blinkT = 0;
        nextBlink = now + 2200 + Math.random() * 3800;
      }
      let blink = 0;
      if (blinkT >= 0) {
        blinkT += dt * 9;
        blink = blinkT < 1 ? blinkT : Math.max(0, 2 - blinkT);
        if (blinkT >= 2) blinkT = -1;
      }
      const smiling = cur.face === "happy" || cur.face === "love";
      const asleep = cur.face === "sleep";
      eyes.forEach((e, i) => {
        const winkClosed = cur.face === "wink" && i === 1;
        e.arc.visible = smiling || winkClosed;
        e.open.visible = !e.arc.visible;
        const openY = asleep ? 0.12 : cur.face === "thinking" ? 0.75 : 1;
        e.open.scale.set(1 + hover * 0.08, Math.max(0.1, (openY + hover * 0.12) * (1 - blink * 0.92)), 1);
      });
      eyeMat.color.setHex(cur.face === "love" ? 0xffd1e2 : 0xf4f7ff);
      mouth.visible = voice > 0.05;
      mouth.scale.set(1, 1 + voice * 0.6, 1 + voice * 2.5);
      cheekMat.opacity += ((cur.face === "shy" || cur.face === "love" ? 0.55 : 0) - cheekMat.opacity) * k;
      cheeks.forEach((c) => (c.visible = cheekMat.opacity > 0.02));

      // Shadow tightens as the orb rises.
      const lift = Math.max(0, hv);
      shadow.visible = pool.visible = !cur.dragging;
      shadow.scale.setScalar(1 - lift * 0.9);
      shadowMat.opacity = 0.9 - lift * 1.5;
      poolMat.opacity = (0.18 + coreUniforms.uEnergy.value * 0.15) * (1 - coreUniforms.uDim.value * 0.7);

      renderer.render(scene, camera);
    };
    raf = requestAnimationFrame(frame);

    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
      canvas.removeEventListener("pointermove", onMove);
      canvas.removeEventListener("pointerleave", onLeave);
      haloOuterTex.dispose();
      for (const g of [auraGeo, sparkGeo, haloGeo, coreGeo, eyeGeo, arcGeo, mouthGeo, cheekGeo, glassGeo, shadowGeo]) g.dispose();
      for (const m of [auraMat, sparkMat, haloMat, coreMat, eyeMat, cheekMat, glassMat, shadowMat, poolMat]) m.dispose();
      shTex.dispose();
      haloTex.dispose();
      envTex.dispose();
      pmrem.dispose();
      renderer.dispose();
    };
  }, []);

  if (webglFailed) return null;

  // Same zone names as before, mapped onto the orb.
  const handleClickZone = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    const rx = (e.clientX - r.left) / Math.max(1, r.width);
    const ry = (e.clientY - r.top) / Math.max(1, r.height);
    const zone: MascotZone =
      ry < 0.22
        ? "antenna"
        : ry < 0.55
          ? rx > 0.3 && rx < 0.7
            ? "visor"
            : rx < 0.5
              ? "armL"
              : "armR"
          : ry < 0.8
            ? "chest"
            : "feet";
    onZoneTap(zone);
  };

  return (
    <canvas
      className="nexo-3d-canvas"
      ref={canvasRef}
      width={180}
      height={210}
      aria-label={`Nexo — ${describeGrowth(growth)}`}
      title={`${describeGrowth(growth)}\nPink veins: memory · gold: knowledge · ember: experience`}
      onPointerDown={onPointerDownDrag}
      onClick={handleClickZone}
      onContextMenu={onContextMenu}
    />
  );
}
