/** Authentic 3D WebGL Nexo Mascot renderer built with Three.js,
 *  ported cleanly from nexonictechnologies.com's 3D Nexo design & spring physics. */

import { useEffect, useRef, useState } from "react";
import * as THREE from "three";
import type { MascotActivity, MascotFace, MascotZone } from "../lib/mascot";

interface Props {
  face: MascotFace;
  activity: MascotActivity;
  gaze: { ex: number; ey: number; tilt: number };
  dragging: boolean;
  velocity: { vx: number; vy: number };
  tapPulse: number;
  speaking: boolean;
  onZoneTap: (zone: MascotZone) => void;
  onContextMenu: (e: React.MouseEvent) => void;
  onPointerDownDrag: (e: React.PointerEvent) => void;
}

class Spring {
  x: number;
  v = 0;
  t: number;
  k: number;
  d: number;
  constructor(initial = 0, stiffness = 120, damping = 18) {
    this.x = initial;
    this.t = initial;
    this.k = stiffness;
    this.d = damping;
  }
  step(dt: number): number {
    const acc = this.k * (this.t - this.x) - this.d * this.v;
    this.v += acc * dt;
    this.x += this.v * dt;
    return this.x;
  }
}

const _edgeScratch = new THREE.Vector3();
function cornerUv(dir: THREE.Vector3, norm: THREE.Vector3, axis: "x" | "y" | "z", zeroAxis: "x" | "y" | "z", radius: number, size: number) {
  const arc = (2 * Math.PI * radius) / 4;
  const flat = Math.max(size - 2 * radius, 0);
  _edgeScratch.copy(norm);
  _edgeScratch[zeroAxis] = 0;
  _edgeScratch.normalize();
  const ratio = (0.5 * arc) / (arc + flat);
  const frac = 1 - _edgeScratch.angleTo(dir) / (Math.PI / 4);
  return Math.sign(_edgeScratch[axis]) === 1
    ? frac * ratio
    : flat / (arc + flat) + ratio + ratio * (1 - frac);
}

/** Smooth beveled rounded-box geometry matching Nexo's signature silhouette. */
function makeRoundedBox(w = 1, h = 1, d = 1, segments = 6, radius = 0.1): THREE.BufferGeometry {
  const s = segments * 2 + 1;
  const r = Math.min(w / 2, h / 2, d / 2, radius);
  const raw = new THREE.BoxGeometry(1, 1, 1, s, s, s);
  const geo = raw.toNonIndexed();
  raw.dispose();

  const a = new THREE.Vector3();
  const c = new THREE.Vector3();
  const half = new THREE.Vector3(w, h, d).divideScalar(2).subScalar(r);
  const pos = geo.attributes.position!.array as Float32Array;
  const norm = geo.attributes.normal!.array as Float32Array;
  const uv = geo.attributes.uv!.array as Float32Array;
  const faceStride = pos.length / 6;
  const dir = new THREE.Vector3();
  const shift = 0.5 / s;

  for (let m = 0, u = 0; m < pos.length; m += 3, u += 2) {
    a.fromArray(pos, m);
    c.copy(a);
    c.x -= Math.sign(c.x) * shift;
    c.y -= Math.sign(c.y) * shift;
    c.z -= Math.sign(c.z) * shift;
    c.normalize();
    pos[m] = half.x * Math.sign(a.x) + c.x * r;
    pos[m + 1] = half.y * Math.sign(a.y) + c.y * r;
    pos[m + 2] = half.z * Math.sign(a.z) + c.z * r;
    norm[m] = c.x;
    norm[m + 1] = c.y;
    norm[m + 2] = c.z;
    switch (Math.floor(m / faceStride)) {
      case 0:
        dir.set(1, 0, 0);
        uv[u] = cornerUv(dir, c, "z", "y", r, d);
        uv[u + 1] = 1 - cornerUv(dir, c, "y", "z", r, h);
        break;
      case 1:
        dir.set(-1, 0, 0);
        uv[u] = 1 - cornerUv(dir, c, "z", "y", r, d);
        uv[u + 1] = 1 - cornerUv(dir, c, "y", "z", r, h);
        break;
      case 2:
        dir.set(0, 1, 0);
        uv[u] = 1 - cornerUv(dir, c, "x", "z", r, w);
        uv[u + 1] = cornerUv(dir, c, "z", "x", r, d);
        break;
      case 3:
        dir.set(0, -1, 0);
        uv[u] = 1 - cornerUv(dir, c, "x", "z", r, w);
        uv[u + 1] = 1 - cornerUv(dir, c, "z", "x", r, d);
        break;
      case 4:
        dir.set(0, 0, 1);
        uv[u] = 1 - cornerUv(dir, c, "x", "y", r, w);
        uv[u + 1] = 1 - cornerUv(dir, c, "y", "x", r, h);
        break;
      case 5:
        dir.set(0, 0, -1);
        uv[u] = cornerUv(dir, c, "x", "y", r, w);
        uv[u + 1] = 1 - cornerUv(dir, c, "y", "x", r, h);
        break;
    }
  }
  return geo;
}

function drawVisorFace(
  ctx: CanvasRenderingContext2D,
  w: number,
  h: number,
  mode: MascotFace,
  blink: number,
  lx: number,
  ly: number,
  mouthOpen: number,
  tick: number,
) {
  ctx.clearRect(0, 0, w, h);
  const glowColor = mode === "love" ? "#ff7ab6" : mode === "thinking" ? "#a78bfa" : "#c8f4ff";
  ctx.shadowColor = glowColor;
  ctx.shadowBlur = 24;
  ctx.fillStyle = glowColor;
  ctx.strokeStyle = glowColor;
  ctx.lineCap = "round";

  const eyeSep = 120;
  const eyeY = 142 + ly * 24;
  const lookX = lx * 34;
  const open = 1 - blink;

  for (const side of [-1, 1] as const) {
    const cx = w / 2 + side * eyeSep + lookX;
    ctx.save();
    ctx.translate(cx, eyeY);

    if (mode === "love") {
      ctx.beginPath();
      ctx.moveTo(0, 38);
      ctx.bezierCurveTo(-56, 0, -38, -48, 0, -16);
      ctx.bezierCurveTo(38, -48, 56, 0, 0, 38);
      ctx.fill();
    } else if (mode === "dizzy") {
      ctx.lineWidth = 10;
      ctx.beginPath();
      for (let t = 0; t < 13; t += 0.22) {
        const r = t * 3.3;
        const a = t * side + tick * 0.55 * side;
        ctx.lineTo(Math.cos(a) * r, Math.sin(a) * r);
      }
      ctx.stroke();
    } else if (mode === "thinking") {
      for (let i = 0; i < 8; i++) {
        const ang = i * (Math.PI / 4);
        ctx.globalAlpha = ((i + tick) % 8) / 8 * 0.85 + 0.15;
        ctx.beginPath();
        ctx.arc(Math.cos(ang) * 32, Math.sin(ang) * 32, 8.5, 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.globalAlpha = 1;
    } else if (mode === "wink" && side > 0) {
      ctx.lineWidth = 18;
      ctx.beginPath();
      ctx.moveTo(-34, 4);
      ctx.lineTo(0, -14);
      ctx.lineTo(34, 4);
      ctx.stroke();
    } else if (mode === "happy") {
      ctx.lineWidth = 20;
      ctx.beginPath();
      ctx.arc(0, 22, 42, Math.PI * 1.15, Math.PI * 1.85);
      ctx.stroke();
    } else if (mode === "sleep" || mode === "shy") {
      ctx.lineWidth = 15;
      ctx.beginPath();
      ctx.arc(0, -6, 38, Math.PI * 0.15, Math.PI * 0.85);
      ctx.stroke();
    } else if (open < 0.15) {
      ctx.lineWidth = 14;
      ctx.beginPath();
      ctx.moveTo(-38, 0);
      ctx.lineTo(38, 0);
      ctx.stroke();
    } else {
      const bw = 68;
      const bh = 92 * open;
      ctx.beginPath();
      ctx.roundRect(-bw / 2, -bh / 2, bw, bh, Math.min(32, bh / 2));
      ctx.fill();
      ctx.shadowBlur = 0;
      ctx.fillStyle = "rgba(255,255,255,0.92)";
      ctx.beginPath();
      ctx.ellipse(-12 + lx * 5, -bh * 0.22, 10, 13 * open, 0, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.restore();
  }

  // Cheeks
  ctx.shadowBlur = 28;
  ctx.shadowColor = "#ff6f9a";
  ctx.fillStyle = mode === "shy" ? "rgba(255,110,150,0.95)" : "rgba(255,110,150,0.58)";
  for (const side of [-1, 1] as const) {
    ctx.beginPath();
    ctx.ellipse(w / 2 + side * 188 + lookX * 0.4, 222, 32, 19, 0, 0, Math.PI * 2);
    ctx.fill();
  }

  // Mouth
  ctx.shadowColor = glowColor;
  ctx.shadowBlur = 18;
  ctx.strokeStyle = glowColor;
  ctx.fillStyle = glowColor;
  const mx = w / 2 + lookX * 0.5;
  const my = 238 + ly * 9;
  if (mouthOpen > 0.08) {
    ctx.beginPath();
    ctx.ellipse(mx, my, 24 + mouthOpen * 6, 5 + mouthOpen * 22, 0, 0, Math.PI * 2);
    ctx.fill();
  } else if (mode === "dizzy") {
    ctx.lineWidth = 10;
    ctx.beginPath();
    ctx.arc(mx, my + 28, 28, Math.PI * 1.2, Math.PI * 1.8);
    ctx.stroke();
  } else if (mode === "sleep") {
    ctx.lineWidth = 9;
    ctx.beginPath();
    ctx.ellipse(mx, my, 12, 9, 0, 0, Math.PI * 2);
    ctx.stroke();
  } else {
    ctx.lineWidth = 11;
    ctx.beginPath();
    ctx.arc(mx, my - 20, 30, Math.PI * 0.2, Math.PI * 0.8);
    ctx.stroke();
  }
}

export function NexoRobot3D({
  face,
  activity,
  gaze,
  dragging,
  velocity,
  tapPulse,
  speaking,
  onZoneTap,
  onContextMenu,
  onPointerDownDrag,
}: Props) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [webglFailed, setWebglFailed] = useState(false);

  const liveProps = useRef({ face, activity, gaze, dragging, velocity, speaking });
  liveProps.current = { face, activity, gaze, dragging, velocity, speaking };
  const lastPulse = useRef(tapPulse);
  const hopPower = useRef(0);

  useEffect(() => {
    if (tapPulse !== lastPulse.current) {
      lastPulse.current = tapPulse;
      hopPower.current = 1;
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
    renderer.setClearColor(0x000000, 0);
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
    renderer.outputColorSpace = THREE.SRGBColorSpace;
    renderer.toneMapping = THREE.ACESFilmicToneMapping;
    renderer.toneMappingExposure = 1.12;

    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(24, 180 / 210, 0.1, 40);
    camera.position.set(0, 0.92, 6.2);
    camera.lookAt(0, 0.88, 0);

    // Studio lights
    scene.add(new THREE.HemisphereLight(0xdfe6ff, 0x241f5c, 1.35));
    const keyLight = new THREE.DirectionalLight(0xfff1dc, 2.3);
    keyLight.position.set(-3, 5, 6);
    scene.add(keyLight);
    const rimLight = new THREE.DirectionalLight(0x9ec5ff, 1.7);
    rimLight.position.set(4, 2, -4);
    scene.add(rimLight);

    // Materials matching nexonictechnologies.com nexo-3d.js
    const matBody = new THREE.MeshPhysicalMaterial({
      color: 0x4a44d8,
      roughness: 0.28,
      metalness: 0.06,
      clearcoat: 1,
      clearcoatRoughness: 0.12,
      sheen: 0.45,
      sheenColor: new THREE.Color(0x8f88ff),
    });
    const matDark = new THREE.MeshPhysicalMaterial({ color: 0x302a9c, roughness: 0.4, clearcoat: 0.7 });
    const matOrange = new THREE.MeshPhysicalMaterial({ color: 0xf26b1b, roughness: 0.32, clearcoat: 0.85, clearcoatRoughness: 0.14 });
    const matVisor = new THREE.MeshPhysicalMaterial({ color: 0x07080f, roughness: 0.06, metalness: 0.3, clearcoat: 1, clearcoatRoughness: 0.03 });
    const matWhite = new THREE.MeshPhysicalMaterial({ color: 0xf4f5fb, roughness: 0.3, clearcoat: 0.6 });
    const matMetal = new THREE.MeshStandardMaterial({ color: 0xc9cce0, roughness: 0.25, metalness: 1 });
    const matLedGreen = new THREE.MeshBasicMaterial({ color: 0x3df08a, toneMapped: false });
    const matLedAmber = new THREE.MeshBasicMaterial({ color: 0xffb020, toneMapped: false });
    const matFlame = new THREE.MeshBasicMaterial({
      color: 0xff9c00,
      transparent: true,
      opacity: 0.9,
      blending: THREE.AdditiveBlending,
      depthWrite: false,
      toneMapped: false,
    });

    // Dynamic Visor texture (512x336)
    const visorCanvas = document.createElement("canvas");
    visorCanvas.width = 512;
    visorCanvas.height = 336;
    const visorCtx = visorCanvas.getContext("2d")!;
    const visorTex = new THREE.CanvasTexture(visorCanvas);
    visorTex.colorSpace = THREE.SRGBColorSpace;
    visorTex.anisotropy = 4;

    // Chest 'N' badge texture (256x256)
    const badgeCanvas = document.createElement("canvas");
    badgeCanvas.width = 256;
    badgeCanvas.height = 256;
    const bCtx = badgeCanvas.getContext("2d")!;
    bCtx.fillStyle = "#f4f5fb";
    bCtx.beginPath();
    bCtx.arc(128, 128, 124, 0, Math.PI * 2);
    bCtx.fill();
    bCtx.fillStyle = "#3d36c9";
    bCtx.font = "bold 166px Inter, Arial, sans-serif";
    bCtx.textAlign = "center";
    bCtx.textBaseline = "middle";
    bCtx.fillText("N", 128, 138);
    const badgeTex = new THREE.CanvasTexture(badgeCanvas);
    badgeTex.colorSpace = THREE.SRGBColorSpace;
    const matBadge = new THREE.MeshPhysicalMaterial({ map: badgeTex, roughness: 0.28, clearcoat: 1 });

    // Ground shadow
    const shCanvas = document.createElement("canvas");
    shCanvas.width = shCanvas.height = 128;
    const shCtx = shCanvas.getContext("2d")!;
    const grad = shCtx.createRadialGradient(64, 64, 6, 64, 64, 62);
    grad.addColorStop(0, "rgba(6,8,24,0.58)");
    grad.addColorStop(1, "rgba(6,8,24,0)");
    shCtx.fillStyle = grad;
    shCtx.fillRect(0, 0, 128, 128);
    const shTex = new THREE.CanvasTexture(shCanvas);

    // Build Nexo 3D Rig
    const root = new THREE.Group();
    const hips = new THREE.Group();
    root.add(hips);
    scene.add(root);

    const torsoGeo = new THREE.SphereGeometry(0.5, 40, 28);
    const torso = new THREE.Mesh(torsoGeo, matBody);
    torso.scale.set(1.08, 1.08, 0.94);
    torso.position.y = 0.66;
    hips.add(torso);

    const badgeGeo = new THREE.CircleGeometry(0.2, 40);
    const badge = new THREE.Mesh(badgeGeo, matBadge);
    badge.position.set(0, 0.68, 0.472);
    badge.rotation.x = -0.08;
    hips.add(badge);

    const ledGeo = new THREE.SphereGeometry(0.036, 14, 12);
    const led1 = new THREE.Mesh(ledGeo, matLedGreen);
    led1.position.set(-0.15, 0.4, 0.44);
    const led2 = new THREE.Mesh(ledGeo, matLedAmber);
    led2.position.set(0.15, 0.4, 0.44);
    hips.add(led1, led2);

    // Jetpack on back (visible during ride or dragging)
    const jetpack = new THREE.Group();
    jetpack.position.set(0, 0.72, -0.48);
    const tankGeo = new THREE.CapsuleGeometry(0.12, 0.34, 8, 16);
    const ringGeo = new THREE.TorusGeometry(0.125, 0.02, 8, 22);
    const flameGeo = new THREE.ConeGeometry(0.085, 0.5, 16, 1, true);
    const flames: THREE.Mesh[] = [];
    for (const sx of [-0.17, 0.17]) {
      const tank = new THREE.Mesh(tankGeo, matMetal);
      tank.position.set(sx, 0, 0);
      const ring = new THREE.Mesh(ringGeo, matOrange);
      ring.rotation.x = Math.PI / 2;
      ring.position.set(sx, 0.08, 0);
      const flame = new THREE.Mesh(flameGeo, matFlame);
      flame.rotation.x = Math.PI;
      flame.position.set(sx, -0.5, 0);
      flame.visible = false;
      flames.push(flame);
      jetpack.add(tank, ring, flame);
    }
    jetpack.visible = false;
    hips.add(jetpack);

    // Legs
    const legJointGeo = new THREE.CapsuleGeometry(0.1, 0.12, 6, 14);
    const bootGeo = makeRoundedBox(0.26, 0.12, 0.34, 4, 0.06);
    const legs: THREE.Group[] = [];
    for (const side of [-1, 1]) {
      const leg = new THREE.Group();
      leg.position.set(side * 0.2, 0.3, 0);
      const j = new THREE.Mesh(legJointGeo, matDark);
      j.position.y = -0.1;
      const boot = new THREE.Mesh(bootGeo, matBody);
      boot.position.set(0, -0.24, 0.04);
      leg.add(j, boot);
      hips.add(leg);
      legs.push(leg);
    }

    // Arms + spherical orange hands
    const armGeo = new THREE.CapsuleGeometry(0.085, 0.26, 6, 14);
    const handGeo = new THREE.SphereGeometry(0.12, 20, 14);
    const arms: THREE.Group[] = [];
    for (const side of [-1, 1]) {
      const arm = new THREE.Group();
      arm.position.set(side * 0.6, 0.84, 0.04);
      const tube = new THREE.Mesh(armGeo, matBody);
      tube.position.y = -0.19;
      const hand = new THREE.Mesh(handGeo, matOrange);
      hand.position.y = -0.43;
      arm.add(tube, hand);
      arm.rotation.z = side * 0.5;
      hips.add(arm);
      arms.push(arm);
    }

    // Neck + Head
    const neck = new THREE.Group();
    neck.position.y = 1.08;
    hips.add(neck);

    const headGeo = makeRoundedBox(1.24, 0.94, 0.98, 8, 0.44);
    const headMesh = new THREE.Mesh(headGeo, matBody);
    headMesh.position.y = 0.44;
    neck.add(headMesh);

    const visorShellGeo = makeRoundedBox(1.0, 0.66, 0.16, 6, 0.07);
    const visorShell = new THREE.Mesh(visorShellGeo, matVisor);
    visorShell.position.set(0, 0.44, 0.445);
    neck.add(visorShell);

    const facePlaneGeo = new THREE.PlaneGeometry(0.92, 0.6);
    const faceMat = new THREE.MeshBasicMaterial({ map: visorTex, transparent: true, toneMapped: false, depthWrite: false });
    const facePlane = new THREE.Mesh(facePlaneGeo, faceMat);
    facePlane.position.set(0, 0.44, 0.528);
    neck.add(facePlane);

    // Ears
    const earGeo = new THREE.CylinderGeometry(0.17, 0.17, 0.14, 24);
    const earCapGeo = new THREE.CylinderGeometry(0.1, 0.1, 0.03, 20);
    for (const side of [-1, 1]) {
      const ear = new THREE.Mesh(earGeo, matOrange);
      ear.rotation.z = Math.PI / 2;
      ear.position.set(side * 0.66, 0.44, 0);
      const cap = new THREE.Mesh(earCapGeo, matWhite);
      cap.rotation.z = Math.PI / 2;
      cap.position.set(side * 0.745, 0.44, 0);
      neck.add(ear, cap);
    }

    // Spring Antenna + Orange Bulb
    const ant = new THREE.Group();
    ant.position.set(0, 0.9, 0);
    neck.add(ant);
    const stalkGeo = new THREE.CylinderGeometry(0.018, 0.024, 0.22, 10);
    const stalk = new THREE.Mesh(stalkGeo, matMetal);
    stalk.position.y = 0.11;
    const bulbGeo = new THREE.SphereGeometry(0.068, 20, 14);
    const bulbMat = matOrange.clone();
    bulbMat.emissive = new THREE.Color(0xf26b1b);
    bulbMat.emissiveIntensity = 0.45;
    const bulb = new THREE.Mesh(bulbGeo, bulbMat);
    bulb.position.y = 0.24;
    ant.add(stalk, bulb);

    // Shadow plane
    const shadowGeo = new THREE.PlaneGeometry(1.65, 0.75);
    const shadowMat = new THREE.MeshBasicMaterial({ map: shTex, transparent: true, depthWrite: false });
    const shadow = new THREE.Mesh(shadowGeo, shadowMat);
    shadow.rotation.x = -Math.PI / 2 + 0.42;
    shadow.position.y = -0.02;
    root.add(shadow);

    // Damped springs
    const sp = {
      yaw: new Spring(0, 65, 14),
      lean: new Spring(0, 90, 15),
      headY: new Spring(0, 85, 13),
      headX: new Spring(0, 85, 13),
      squash: new Spring(1, 250, 14),
      antX: new Spring(0, 160, 6),
      antZ: new Spring(0, 160, 6),
      armL: new Spring(0.5, 110, 14),
      armR: new Spring(-0.5, 110, 14),
      armLx: new Spring(0, 110, 14),
      armRx: new Spring(0, 110, 14),
      legL: new Spring(0, 140, 16),
      legR: new Spring(0, 140, 16),
      hipsY: new Spring(0, 140, 16),
    };

    let rafId = 0;
    let prevTime = performance.now();
    let nextBlink = prevTime + 2200;
    let blinkProg = -1;
    let phase = 0;
    let lastDrawKey = "";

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
      rafId = requestAnimationFrame(frame);
      const dt = Math.min(0.05, (now - prevTime) / 1000);
      prevTime = now;
      const cur = liveProps.current;

      // Natural blinking
      if (now > nextBlink && blinkProg < 0) {
        blinkProg = 0;
        nextBlink = now + 2000 + Math.random() * 3600;
      }
      let blink = 0;
      if (blinkProg >= 0) {
        blinkProg += dt * 9.5;
        blink = blinkProg < 1 ? blinkProg : Math.max(0, 2 - blinkProg);
        if (blinkProg >= 2) blinkProg = -1;
      }

      const speed = Math.hypot(cur.velocity.vx, cur.velocity.vy);
      phase += dt * (4.5 + Math.min(10, speed / 35));
      const riding = cur.activity === "ride";
      const dancing = cur.activity === "dance";
      const sulking = cur.activity === "sulk";

      // Hop / Squash on click
      if (hopPower.current > 0.05) {
        sp.hipsY.t = Math.sin(hopPower.current * Math.PI) * 0.28;
        hopPower.current = Math.max(0, hopPower.current - dt * 2.5);
        if (hopPower.current < 0.06) sp.squash.v -= 3.2;
      } else {
        sp.hipsY.t = riding
          ? 0.14 + Math.sin(now / 180) * 0.06
          : dancing
            ? Math.abs(Math.sin(now / 150)) * 0.14
            : Math.sin(now / 850) * 0.025;
      }

      // Yaw & lean from velocity / sulking / gaze
      sp.yaw.t = sulking ? Math.PI * 0.85 : cur.dragging ? THREE.MathUtils.clamp(cur.velocity.vx / 260, -0.75, 0.75) : cur.gaze.ex * 0.07;
      sp.lean.t = THREE.MathUtils.clamp(cur.velocity.vx / 900, -0.32, 0.32);
      root.rotation.y = sp.yaw.step(dt);

      const sq = sp.squash.step(dt);
      root.scale.set(2 - sq, sq, 2 - sq);

      hips.position.y = sp.hipsY.step(dt);
      hips.rotation.z = -sp.lean.step(dt) + (dancing ? Math.sin(now / 240) * 0.12 : 0);

      // Legs
      if (cur.dragging || riding) {
        sp.legL.t = Math.sin(now / 140) * 0.42;
        sp.legR.t = -Math.sin(now / 140) * 0.42;
      } else if (dancing) {
        sp.legL.t = Math.sin(phase) * 0.45;
        sp.legR.t = -Math.sin(phase) * 0.45;
      } else {
        sp.legL.t = 0;
        sp.legR.t = 0;
      }
      legs[0]!.rotation.x = sp.legL.step(dt);
      legs[1]!.rotation.x = sp.legR.step(dt);

      // Jetpack flames
      jetpack.visible = riding || cur.dragging;
      for (const fl of flames) {
        fl.visible = riding || (cur.dragging && cur.velocity.vy < -10);
        if (fl.visible) fl.scale.set(1, 0.75 + Math.random() * 0.55, 1);
      }

      // Arms
      let aL = 0.5;
      let aR = -0.5;
      let aLx = 0;
      let aRx = 0;
      if (cur.dragging) {
        aL = 2.4 + Math.sin(now / 95) * 0.25;
        aR = -2.4 - Math.sin(now / 95) * 0.25;
      } else if (cur.face === "shy") {
        aL = 2.1;
        aR = -2.1;
        aLx = -0.65;
        aRx = -0.65;
      } else if (dancing) {
        aL = 1.45 + Math.sin(now / 180) * 0.85;
        aR = -1.45 + Math.sin(now / 180 + 1.5) * 0.85;
      } else if (riding) {
        aL = 1.05;
        aR = -1.05;
        aLx = -0.45;
        aRx = -0.45;
      } else if (cur.activity === "wave") {
        aR = -2.35 + Math.sin(now / 110) * 0.45;
      }
      sp.armL.t = aL;
      sp.armR.t = aR;
      sp.armLx.t = aLx;
      sp.armRx.t = aRx;
      arms[0]!.rotation.z = -sp.armL.step(dt);
      arms[1]!.rotation.z = -sp.armR.step(dt);
      arms[0]!.rotation.x = sp.armLx.step(dt);
      arms[1]!.rotation.x = sp.armRx.step(dt);

      // Head & Antenna spring
      sp.headY.t = THREE.MathUtils.clamp(cur.gaze.ex * 0.06, -0.38, 0.38);
      sp.headX.t = cur.face === "sleep" ? 0.32 : THREE.MathUtils.clamp(cur.gaze.ey * 0.055, -0.28, 0.28);
      neck.rotation.y = sp.headY.step(dt);
      neck.rotation.x = sp.headX.step(dt);
      neck.rotation.z = dancing ? Math.sin(now / 220) * 0.14 : THREE.MathUtils.clamp(-cur.gaze.tilt * 0.015, -0.14, 0.14);

      sp.antX.t = -neck.rotation.x * 0.65 - cur.velocity.vy / 900;
      sp.antZ.t = cur.velocity.vx / 800 + hips.rotation.z * 0.8;
      ant.rotation.x = sp.antX.step(dt);
      ant.rotation.z = sp.antZ.step(dt);
      bulbMat.emissiveIntensity = cur.face === "thinking" || cur.speaking ? 0.85 + Math.sin(now / 120) * 0.45 : 0.45 + Math.sin(now / 600) * 0.2;

      shadow.visible = !cur.dragging;
      shadowMat.opacity = riding ? 0.35 : 0.85;

      // Update Visor 2D texture
      const mouthOpen = cur.speaking ? Math.max(0, Math.sin(now / 70) * 0.5 + Math.sin(now / 43) * 0.4) : 0;
      const tick = (now / 90) | 0;
      const drawKey = `${cur.face}|${blink.toFixed(2)}|${(cur.gaze.ex / 6).toFixed(2)}|${(cur.gaze.ey / 4.5).toFixed(2)}|${mouthOpen.toFixed(2)}|${cur.face === "thinking" || cur.face === "dizzy" ? tick : 0}`;
      if (drawKey !== lastDrawKey) {
        lastDrawKey = drawKey;
        drawVisorFace(
          visorCtx,
          visorCanvas.width,
          visorCanvas.height,
          cur.face,
          blink,
          THREE.MathUtils.clamp(cur.gaze.ex / 6, -1, 1),
          THREE.MathUtils.clamp(cur.gaze.ey / 4.5, -1, 1),
          mouthOpen,
          tick,
        );
        visorTex.needsUpdate = true;
      }

      renderer.render(scene, camera);
    };
    rafId = requestAnimationFrame(frame);

    return () => {
      cancelAnimationFrame(rafId);
      ro.disconnect();
      for (const g of [torsoGeo, badgeGeo, ledGeo, tankGeo, ringGeo, flameGeo, legJointGeo, bootGeo, armGeo, handGeo, headGeo, visorShellGeo, facePlaneGeo, earGeo, earCapGeo, stalkGeo, bulbGeo, shadowGeo]) {
        g.dispose();
      }
      visorTex.dispose();
      badgeTex.dispose();
      shTex.dispose();
      matBody.dispose();
      matDark.dispose();
      matOrange.dispose();
      matVisor.dispose();
      matWhite.dispose();
      matMetal.dispose();
      matBadge.dispose();
      faceMat.dispose();
      bulbMat.dispose();
      shadowMat.dispose();
      renderer.dispose();
    };
  }, []);

  if (webglFailed) return null;

  const handleClickZone = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    const rx = (e.clientX - r.left) / Math.max(1, r.width);
    const ry = (e.clientY - r.top) / Math.max(1, r.height);
    const zone: MascotZone =
      ry < 0.16
        ? "antenna"
        : ry < 0.48
          ? rx > 0.25 && rx < 0.75
            ? "visor"
            : "head"
          : ry < 0.78
            ? rx < 0.28
              ? "armL"
              : rx > 0.72
                ? "armR"
                : "chest"
            : "feet";
    onZoneTap(zone);
  };

  return (
    <canvas
      ref={canvasRef}
      className="nexo-3d-canvas"
      width={180}
      height={210}
      aria-label="Nexo 3D Mascot"
      onPointerDown={onPointerDownDrag}
      onClick={handleClickZone}
      onContextMenu={onContextMenu}
    />
  );
}
