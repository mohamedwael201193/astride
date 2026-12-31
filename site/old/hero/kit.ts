// The stage and the materials of the 3D scenes. Plain three.js, no React inside.
import * as THREE from 'three';
import { RoundedBoxGeometry } from 'three/examples/jsm/geometries/RoundedBoxGeometry.js';

export type Point = [radius: number, height: number, corner?: number];

export type StageOptions = {
  /** The page's own ground colour, so the canvas has no edge. Read it from the CSS token. */
  ground: string;
  /** A light tint of the ground. It fills the reflections, so metal and glass belong to the page. */
  glow: string;
  /** A dark tone of the ground's hue for the shadow. Never grey: grey shadows look dirty on a colour. */
  shadow: string;
  /** Reduced motion, posters and tests: settle first, then draw one picture. */
  still?: boolean;
  camera?: { from: [number, number, number]; to: [number, number, number]; angle?: number; phoneDistance?: number };
};

/** The renderer, the light, the floor, the pointer and the clock. It rests off screen and cleans up after itself. */
export class Stage {
  readonly scene = new THREE.Scene();
  /** Everything that turns a little with the pointer goes in here. */
  readonly group = new THREE.Group();
  readonly camera: THREE.PerspectiveCamera;
  readonly renderer: THREE.WebGLRenderer;
  readonly still: boolean;
  /** Seconds of motion so far. It stops while the hero is off screen. */
  clock = 0;
  /** -1 to 1, from the middle of the scene. */
  readonly pointer = { x: 0, y: 0 };
  /** Smoothed lean, in radians. Use it on the object, not on the camera. */
  readonly lean = { x: 0, z: 0 };
  private frames: ((dt: number) => void)[] = [];
  private presses: ((at: { x: number; y: number }) => void)[] = [];
  private raf = 0;
  private last = 0;
  private seen = true;
  private resizer: ResizeObserver;
  private watcher: IntersectionObserver;

  constructor(private host: HTMLElement, canvas: HTMLCanvasElement, private options: StageOptions) {
    this.still = !!options.still;
    const touch = matchMedia('(pointer: coarse)').matches;
    this.renderer = new THREE.WebGLRenderer({ canvas, antialias: true, powerPreference: 'high-performance', preserveDrawingBuffer: this.still });
    this.renderer.setPixelRatio(Math.min(devicePixelRatio || 1, touch ? 1.5 : 2));
    // Neutral keeps brand colours true. ACES and Reinhard turn a yellow or a red into mud.
    this.renderer.toneMapping = THREE.NeutralToneMapping;
    this.renderer.toneMappingExposure = 1.02;
    this.renderer.shadowMap.enabled = true;
    this.renderer.shadowMap.type = THREE.PCFShadowMap;
    this.renderer.setClearColor(options.ground, 1);
    this.camera = new THREE.PerspectiveCamera(options.camera?.angle ?? 27, 1, 0.1, 60);
    this.scene.environment = studio(this.renderer, options.glow);
    this.scene.add(this.group);
    this.addLight();
    this.addFloor();

    this.resizer = new ResizeObserver(() => this.resize());
    this.resizer.observe(host);
    this.watcher = new IntersectionObserver(([e]) => {
      this.seen = e?.isIntersecting ?? true;
    });
    this.watcher.observe(host);
    host.addEventListener('pointermove', this.onMove, { passive: true });
    host.addEventListener('pointerleave', this.onLeave);
    host.addEventListener('pointerdown', this.onPress);
    this.resize();
  }

  onFrame(run: (dt: number) => void) {
    this.frames.push(run);
  }

  /** With where, from -1 to 1 in the scene, as a ray wants it. */
  onTap(run: (at: { x: number; y: number }) => void) {
    this.presses.push(run);
  }

  /** Call it once the object is in the scene. */
  play() {
    if (this.still) return this.draw();
    this.last = performance.now();
    this.raf = requestAnimationFrame(this.tick);
  }

  draw() {
    this.renderer.render(this.scene, this.camera);
  }

  destroy() {
    cancelAnimationFrame(this.raf);
    this.resizer.disconnect();
    this.watcher.disconnect();
    this.host.removeEventListener('pointermove', this.onMove);
    this.host.removeEventListener('pointerleave', this.onLeave);
    this.host.removeEventListener('pointerdown', this.onPress);
    this.scene.traverse((o) => {
      const m = o as THREE.Mesh;
      m.geometry?.dispose();
      for (const mat of [m.material ?? []].flat()) mat.dispose();
    });
    this.scene.environment?.dispose();
    this.renderer.dispose();
  }

  private onMove = (e: PointerEvent) => {
    const r = this.host.getBoundingClientRect();
    this.pointer.x = ((e.clientX - r.left) / r.width) * 2 - 1;
    this.pointer.y = ((e.clientY - r.top) / r.height) * 2 - 1;
  };
  private onLeave = () => {
    this.pointer.x = 0;
    this.pointer.y = 0;
  };
  private onPress = (e: PointerEvent) => {
    this.onMove(e);
    for (const run of this.presses) run({ x: this.pointer.x, y: -this.pointer.y });
  };

  private tick = (now: number) => {
    this.raf = requestAnimationFrame(this.tick);
    const dt = Math.min(0.05, (now - this.last) / 1000);
    this.last = now;
    if (!this.seen || document.hidden) return;
    this.step(dt);
  };

  /** This much time goes by, and the picture is drawn. */
  step(dt: number) {
    this.clock += dt;
    const ease = 1 - Math.exp(-dt * 5);
    this.lean.z += (-this.pointer.x * 0.07 - this.lean.z) * ease;
    this.lean.x += (this.pointer.y * 0.05 - this.lean.x) * ease;
    this.group.rotation.y = this.pointer.x * 0.05;
    for (const run of this.frames) run(dt);
    this.draw();
  }

  private resize() {
    const { clientWidth: w, clientHeight: h } = this.host;
    if (!w || !h) return;
    const { from = [1.4, 3.7, 12.4], to = [0.62, 2.02, 0], phoneDistance = 15.4 } = this.options.camera ?? {};
    this.renderer.setSize(w, h, false);
    this.camera.aspect = w / h;
    // A tall, narrow frame needs a step back, or the object loses its sides.
    const back = innerWidth < 760 ? 1 : Math.max(1, 1.08 / this.camera.aspect);
    this.camera.position.set(from[0], from[1] * back, innerWidth < 760 ? phoneDistance : from[2] * back);
    this.camera.lookAt(...to);
    this.camera.updateProjectionMatrix();
    if (this.still) this.draw();
  }

  private addLight() {
    const sun = new THREE.DirectionalLight('#ffffff', 2.1);
    sun.position.set(-5.5, 9, 6);
    sun.castShadow = true;
    sun.shadow.mapSize.set(2048, 2048);
    sun.shadow.radius = 7;
    sun.shadow.blurSamples = 16;
    Object.assign(sun.shadow.camera, { left: -6, right: 7, top: 7, bottom: -4, near: 1, far: 26 });
    this.scene.add(sun, new THREE.AmbientLight('#ffffff', 0.35));
  }

  private addFloor() {
    // Only the shadow is drawn, so the floor is the page itself.
    const floor = new THREE.Mesh(new THREE.PlaneGeometry(60, 60), new THREE.ShadowMaterial({ color: this.options.shadow, opacity: 0.26 }));
    floor.rotation.x = -Math.PI / 2;
    floor.receiveShadow = true;
    this.group.add(floor);
  }
}

/**
 * A small photo studio: white soft boxes give the highlights, and cards in the ground's own tone give the edges.
 * Without the cards, glass and polished metal have no outline on a flat colour. Black cards look like dirt.
 */
function studio(renderer: THREE.WebGLRenderer, glow: string) {
  const room = new THREE.Scene();
  const tone = new THREE.Color(glow);
  const card = (color: THREE.Color, w: number, h: number, at: [number, number, number]) => {
    const m = new THREE.Mesh(new THREE.PlaneGeometry(w, h), new THREE.MeshBasicMaterial({ color, side: THREE.DoubleSide }));
    m.position.set(...at);
    m.lookAt(0, 1, 0);
    room.add(m);
  };
  const white = (power: number) => new THREE.Color('#ffffff').multiplyScalar(power);
  const dark = (keep: number) => tone.clone().multiplyScalar(keep);
  room.add(new THREE.Mesh(new THREE.SphereGeometry(20, 32, 16), new THREE.MeshBasicMaterial({ color: tone.clone().multiplyScalar(0.72), side: THREE.BackSide })));
  card(white(7), 5, 9, [-9, 6, 5]);
  card(white(5), 7, 3, [2, 11, 3]);
  card(white(3.4), 2.4, 9, [10, 4, 2]);
  card(dark(0.45), 2.4, 12, [-7.6, 2, -5]);
  card(dark(0.45), 2.4, 12, [7.6, 2, -5]);
  card(dark(0.14), 1.1, 12, [5.5, 2, 8.5]);
  card(dark(0.14), 0.9, 12, [-3.8, 2, 9.4]);
  const pmrem = new THREE.PMREMGenerator(renderer);
  const map = pmrem.fromScene(room, 0.02).texture;
  pmrem.dispose();
  return map;
}

/** Materials that were tuned by eye against flat colour grounds. */
export const stuff = {
  /** `thickness` is the wall, `tint` is the colour deep glass takes. Give the mesh `renderOrder = 2`. */
  glass: (tint = '#8fd6ea') =>
    new THREE.MeshPhysicalMaterial({ color: '#ffffff', roughness: 0.045, metalness: 0, transmission: 1, thickness: 0.22, ior: 1.34, attenuationColor: tint, attenuationDistance: 1.7, specularIntensity: 1, envMapIntensity: 1.3 }),
  brass: () => new THREE.MeshStandardMaterial({ color: '#e2b04a', metalness: 1, roughness: 0.26, envMapIntensity: 1.25 }),
  steel: () => new THREE.MeshStandardMaterial({ color: '#cfd6dc', metalness: 1, roughness: 0.28, envMapIntensity: 1.2 }),
  /** Dark moulded plastic with a soft coat: phones, card machines, lids. */
  shell: (color = '#17202b') => new THREE.MeshPhysicalMaterial({ color, roughness: 0.38, clearcoat: 0.5, clearcoatRoughness: 0.3 }),
  matte: (color: string) => new THREE.MeshStandardMaterial({ color, roughness: 0.62 }),
  /** Pass a colour two steps darker than you want to see: the studio light lifts it. */
  wax: (color: string) => new THREE.MeshPhysicalMaterial({ color, roughness: 0.34, clearcoat: 0.5, clearcoatRoughness: 0.3, envMapIntensity: 0.6 }),
  lacquer: (color: string) => new THREE.MeshPhysicalMaterial({ color, roughness: 0.3, clearcoat: 0.8, clearcoatRoughness: 0.18 }),
  /** Little reflection, or white paper takes the ground's colour and printed words fade. */
  paper: (map: THREE.Texture | null = null) => new THREE.MeshStandardMaterial({ color: '#fbfbfb', map, roughness: 0.95, envMapIntensity: 0.42 }),
};

/**
 * Straight walls joined by round corners. Every point is [radius, height, corner size]. A spline through the same
 * points gives soft, melted shapes, which is why this exists.
 */
export function profile(points: Point[]): THREE.Vector2[] {
  const out: THREE.Vector2[] = [];
  points.forEach(([x, y, r = 0], i) => {
    const before = points[i - 1];
    const after = points[i + 1];
    const here = new THREE.Vector2(x, y);
    if (!r || !before || !after) return out.push(here);
    const from = new THREE.Vector2(before[0], before[1]).sub(here);
    const to = new THREE.Vector2(after[0], after[1]).sub(here);
    const size = Math.min(r, from.length() / 2, to.length() / 2);
    const a = here.clone().add(from.setLength(size));
    const b = here.clone().add(to.setLength(size));
    out.push(...new THREE.QuadraticBezierCurve(a, here, b).getPoints(10));
  });
  return out;
}

/** Anything a lathe could make: jars, bells, cups, lamps, stamps, coins, knobs, bottles, pawns. */
export function turned(points: Point[], material: THREE.Material, sides = 128) {
  const m = new THREE.Mesh(new THREE.LatheGeometry(profile(points), sides), material);
  m.castShadow = true;
  m.receiveShadow = true;
  return m;
}

export function box(w: number, h: number, d: number, corner: number, material: THREE.Material) {
  const m = new THREE.Mesh(new RoundedBoxGeometry(w, h, d, 8, corner), material);
  m.castShadow = true;
  m.receiveShadow = true;
  return m;
}

/** A texture you draw with the 2D canvas: screens, labels, coin faces, paper. `redraw` paints it again. */
export function drawn(w: number, h: number, paint: (x: CanvasRenderingContext2D) => void) {
  const canvas = document.createElement('canvas');
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext('2d')!;
  paint(ctx);
  const map = new THREE.CanvasTexture(canvas);
  map.colorSpace = THREE.SRGBColorSpace;
  map.anisotropy = 8;
  return {
    map,
    redraw(next: (x: CanvasRenderingContext2D) => void) {
      next(ctx);
      map.needsUpdate = true;
    },
  };
}

/** A lit screen. `toneMapped: false` keeps its colours exactly as you drew them. */
export function screen(w: number, h: number, map: THREE.Texture) {
  return new THREE.Mesh(new THREE.PlaneGeometry(w, h), new THREE.MeshBasicMaterial({ map, toneMapped: false }));
}

/** 0 to 1 with a soft landing. */
export const settle = (t: number) => 1 - Math.pow(1 - Math.min(1, Math.max(0, t)), 3);
