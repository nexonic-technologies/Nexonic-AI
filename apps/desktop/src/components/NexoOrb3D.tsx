/** Nexo as a living glass orb (M94).
 *
 *  No robot body: a clear glass sphere holding a core of moving liquid light.
 *  Nexo's mood, listening and speaking show through light and motion: the
 *  core's flow and colour, two soft light eyes behind the glass, a gentle
 *  hover, squash on tap and lean while dragged. Real studio reflections
 *  (image-based lighting) and a soft contact shadow ground it.
 *  Drop-in replacement for the old robot renderer: same props and hit zones. */

import { drawNow } from "../lib/pace";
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
  /** Double-click: open the conversation. */
  onOpen?: () => void;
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
  onOpen,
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
    // Volumetric core: every pixel marches a ray through the sphere and gathers glowing
    // gas, so the light has real depth and parallax as the orb turns (no painted surface).
    const coreUni = { ...coreUniforms, uCamObj: { value: new THREE.Vector3(0, 0, 5) }, uSteps: { value: reduced ? 18 : 34 } };
    const coreGeo = new THREE.SphereGeometry(RADIUS * 0.985, 64, 48);
    const coreMat = new THREE.ShaderMaterial({
      uniforms: coreUni,
      vertexShader: /* glsl */ `
        varying vec3 vObj;
        void main(){ vObj = position; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }`,
      fragmentShader: /* glsl */ `
        ${NOISE_GLSL}
        uniform float uTime, uEnergy, uSwirl, uDim, uMem, uKnow, uExp, uHeart, uHover, uVoice, uSteps;
        uniform vec3 uA, uB, uC, uHoverDir, uCamObj;
        varying vec3 vObj;
        const float R = ${(RADIUS * 0.985).toFixed(4)};
        float ridge(vec3 p){ return 1.0 - abs(noise(p)); }
        void main(){
          vec3 ro = uCamObj;
          vec3 rd = normalize(vObj - ro);
          float b = dot(ro, rd);
          float c = dot(ro, ro) - R * R;
          float h = b * b - c;
          if (h < 0.0) discard;
          h = sqrt(h);
          float t0 = max(-b - h, 0.0), t1 = -b + h;
          float dt = (t1 - t0) / uSteps;
          float t = uTime * (0.18 + uSwirl * 0.55);
          vec3 acc = vec3(0.0);
          float T = 1.0;
          float jitter = fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453);
          for (int i = 0; i < 40; i++) {
            if (float(i) >= uSteps || T < 0.03) break;
            vec3 p = ro + rd * (t0 + (float(i) + jitter) * dt);
            float r = length(p) / R;
            vec3 q = p * 2.4;
            // domain-warped gas with thin ridged filaments
            vec3 w = vec3(noise(q + vec3(0.0, t, 0.0)), noise(q + vec3(5.2, -t, 1.3)), noise(q + vec3(-t, 2.8, 7.1)));
            vec3 qw = q + w * (0.9 + uSwirl * 0.5);
            float gas = fbm(qw * 0.9 + vec3(0.0, -t * 0.5, t * 0.3));
            float fil = pow(ridge(qw * 1.7 + vec3(t * 0.4, 0.0, -t * 0.3)), 6.0);
            float shell = smoothstep(1.0, 0.82, r);
            float d = (smoothstep(0.12, 0.6, gas) * 0.5 + fil * (0.45 + uEnergy * 0.7)) * shell;
            // heartbeat and voice push waves through the gas; hover draws it toward the cursor
            d *= 1.0 + uHeart * 0.8 * (1.0 - r) + uVoice * 0.5 * sin(r * 18.0 - uTime * 10.0);
            d += uHover * 0.5 * pow(max(dot(normalize(p), uHoverDir), 0.0), 4.0) * shell;
            vec3 col = mix(uA * 0.7, uB, smoothstep(0.05, 0.6, d));
            col += mix(uB, uC, 0.3 + uEnergy * 0.3) * fil * (0.9 + uEnergy * 1.2);
            float g1 = fbm(qw * 1.3 + 3.1), g2 = fbm(qw * 1.5 + 5.7), g3 = fbm(qw * 1.1 + 9.2);
            col += vec3(1.0, 0.37, 0.66) * smoothstep(0.3, 0.5, g1) * uMem * 0.55;
            col += vec3(1.0, 0.82, 0.29) * smoothstep(0.32, 0.52, g2) * uKnow * 0.55;
            col += vec3(1.0, 0.48, 0.27) * smoothstep(0.34, 0.54, g3) * uExp * 0.5;
            // a hot heart of light in the middle that beats
            float core = exp(-r * r * 14.0) * (0.5 + uHeart * 1.6 + uEnergy * 0.5);
            col += mix(uB, vec3(1.0), 0.45) * core;
            float dens = (d * 2.0 + core * 1.2) * dt * 3.2;
            acc += T * col * dens;
            T *= exp(-dens * 1.25);
          }
          // smoked-glass interior where the gas is thin, and light gathering at the lower rim
          vec3 n = normalize(vObj);
          float fres = pow(1.0 - abs(dot(n, -rd)), 2.5);
          vec3 interior = uA * 0.06;
          vec3 rim = mix(uB, uC, 0.35) * fres * smoothstep(0.2, -0.8, n.y) * (0.6 + uEnergy);
          vec3 outc = (acc + T * interior + rim) * (1.0 - uDim * 0.65);
          outc = outc / (1.0 + outc * 0.55); // soft highlight roll-off so bright gas never clips to flat white
          gl_FragColor = vec4(outc, 1.0);
        }`,
    });
    const core = new THREE.Mesh(coreGeo, coreMat);
    body.add(core);

    // ---- Eyes: two soft lights floating just behind the front of the glass ----
    // Drawn after the glass, without depth testing, so the eyes stay crisp instead of going through the blurred refraction buffer.
    const eyeMat = new THREE.MeshBasicMaterial({ color: 0xd8f0ff, toneMapped: false, transparent: true, depthTest: false, depthWrite: false });
    const glintMat = new THREE.MeshBasicMaterial({ color: 0xffffff, toneMapped: false, transparent: true, depthTest: false, depthWrite: false });
    const glintGeo = new THREE.CircleGeometry(0.019, 20);
    const eyeGeo = new THREE.CapsuleGeometry(0.06, 0.1, 10, 28);
    const arcGeo = new THREE.TorusGeometry(0.075, 0.034, 14, 40, Math.PI);
    // soft bloom behind each eye so they read as light, not stickers
    const haloCanvas = document.createElement("canvas");
    haloCanvas.width = haloCanvas.height = 64;
    const hCtx = haloCanvas.getContext("2d")!;
    const hg = hCtx.createRadialGradient(32, 32, 0, 32, 32, 32);
    hg.addColorStop(0, "rgba(200,232,255,0.45)");
    hg.addColorStop(0.45, "rgba(170,210,255,0.12)");
    hg.addColorStop(1, "rgba(220,230,255,0)");
    hCtx.fillStyle = hg;
    hCtx.fillRect(0, 0, 64, 64);
    const haloTex = new THREE.CanvasTexture(haloCanvas);
    const haloMat = new THREE.MeshBasicMaterial({ map: haloTex, transparent: true, blending: THREE.AdditiveBlending, depthWrite: false, depthTest: false, toneMapped: false });
    const haloGeo = new THREE.PlaneGeometry(0.4, 0.46);
    const eyesGroup = new THREE.Group();
    eyesGroup.position.set(0, 0.05, RADIUS * 0.86);
    body.add(eyesGroup);
    eyesGroup.renderOrder = 11;
    const eyes = [-1, 1].map((side) => {
      const g = new THREE.Group();
      g.position.x = side * 0.155;
      g.rotation.y = side * 0.28; // follow the curve of the glass
      const open = new THREE.Mesh(eyeGeo, eyeMat);
      // catchlight: a small bright reflection that makes the eye read as alive
      const glint = new THREE.Mesh(glintGeo, glintMat);
      glint.position.set(-0.022, 0.05, 0.062);
      open.add(glint);
      const arc = new THREE.Mesh(arcGeo, eyeMat);
      arc.position.y = -0.03;
      const halo = new THREE.Mesh(haloGeo, haloMat);
      halo.position.z = -0.01;
      halo.renderOrder = 9;
      g.add(halo, open, arc);
      eyesGroup.add(g);
      return { g, open, arc };
    });
    const mouthGeo = new THREE.CapsuleGeometry(0.02, 0.1, 6, 14);
    const mouth = new THREE.Mesh(mouthGeo, eyeMat);
    mouth.rotation.z = Math.PI / 2;
    mouth.position.y = -0.19;
    eyesGroup.add(mouth);
    const cheekMat = new THREE.MeshBasicMaterial({ color: 0xff7aa8, transparent: true, opacity: 0, toneMapped: false, depthWrite: false, depthTest: false });
    const cheekGeo = new THREE.CircleGeometry(0.055, 24);
    const cheeks = [-1, 1].map((side) => {
      const c = new THREE.Mesh(cheekGeo, cheekMat);
      c.position.set(side * 0.27, -0.11, 0.01);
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

    eyesGroup.traverse((o) => {
      if (o === eyesGroup) return;
      const m = (o as THREE.Mesh).material;
      o.renderOrder = m === haloMat ? 9 : m === glintMat ? 12 : 11;
    });

    // ---- Glass shell ----
    const glassGeo = new THREE.SphereGeometry(RADIUS, 96, 64);
    // (the volume above fills the glass; the glass adds reflections on top)
    // Thin clear glass: only its reflections are added over the glowing interior, strongest at the
    // edges (Fresnel), with a sharp key-light highlight from the clearcoat.
    const glassMat = new THREE.MeshPhysicalMaterial({
      color: 0x000000,
      roughness: 0.02,
      metalness: 0,
      ior: 1.5,
      clearcoat: 1,
      clearcoatRoughness: 0.01,
      iridescence: 0.3,
      iridescenceIOR: 1.3,
      specularIntensity: 1,
      envMapIntensity: 1.6,
      transparent: true,
      blending: THREE.AdditiveBlending,
      depthWrite: false,
    });
    const glass = new THREE.Mesh(glassGeo, glassMat);
    glass.renderOrder = 8;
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
    // caustic: a glass sphere focuses its inner light into a bright spot on the floor,
    // offset away from the key light
    const causticMat = new THREE.MeshBasicMaterial({ map: shTex, color: 0x8b7cff, transparent: true, opacity: 0.5, blending: THREE.AdditiveBlending, depthWrite: false, toneMapped: false });
    const caustic = new THREE.Mesh(shadowGeo, causticMat);
    caustic.rotation.x = -Math.PI / 2;
    caustic.position.set(0.12, 0.03, 0.18);
    caustic.scale.set(0.22, 0.16, 1);
    root.add(caustic);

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
    const WHITE = new THREE.Color(0xffffff);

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
      if (!drawNow(now, reduced)) return;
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
      causticMat.color.copy(growthCol).lerp(WHITE, 0.35);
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
      core.updateMatrixWorld();
      coreUni.uCamObj.value.copy(camera.position);
      core.worldToLocal(coreUni.uCamObj.value);
      if (cur.face === "dizzy") eyesGroup.rotation.z = Math.sin(now / 120) * 0.35;
      else eyesGroup.rotation.z = THREE.MathUtils.clamp(-cur.gaze.tilt * 0.015, -0.15, 0.15);

      // Eyes: look, blink, and change shape with the mood.
      sp.eyeX.t = 1.6 * (THREE.MathUtils.clamp(cur.gaze.ex / 6, -1, 1) * (1 - hk) + THREE.MathUtils.clamp(hoverX, -1, 1) * hk) * 0.05;
      sp.eyeY.t = 1.6 * (THREE.MathUtils.clamp(-cur.gaze.ey / 4.5, -1, 1) * (1 - hk) + THREE.MathUtils.clamp(hoverY, -1, 1) * hk) * 0.035;
      eyesGroup.position.x = sp.eyeX.step(dt);
      eyesGroup.position.y = 0.05 + sp.eyeY.step(dt);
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
      causticMat.opacity = (0.35 + coreUniforms.uHeart.value * 0.6 + coreUniforms.uEnergy.value * 0.2) * (1 - coreUniforms.uDim.value * 0.7) * Math.max(0, 1 - lift * 2);
      caustic.visible = !cur.dragging;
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
      for (const g of [glintGeo, auraGeo, sparkGeo, haloGeo, coreGeo, eyeGeo, arcGeo, mouthGeo, cheekGeo, glassGeo, shadowGeo]) g.dispose();
      for (const m of [causticMat, glintMat, auraMat, sparkMat, haloMat, coreMat, eyeMat, cheekMat, glassMat, shadowMat, poolMat]) m.dispose();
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
      title={`Double-click to talk · right-click for more\n${describeGrowth(growth)}\nPink veins: memory · gold: knowledge · ember: experience`}
      onPointerDown={onPointerDownDrag}
      onClick={handleClickZone}
      onDoubleClick={onOpen}
      onContextMenu={onContextMenu}
    />
  );
}
