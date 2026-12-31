// The machine in three dimensions: a frame of four chassis with eight glass valves on each. All 32 valves are five
// instanced meshes, so the whole is some forty draw calls. It draws one Pose at a time and knows nothing of why.
import {
  AdditiveBlending,
  BoxGeometry,
  type BufferGeometry,
  CanvasTexture,
  CatmullRomCurve3,
  Color,
  CylinderGeometry,
  DirectionalLight,
  Group,
  HemisphereLight,
  InstancedBufferAttribute,
  InstancedMesh,
  LatheGeometry,
  Matrix4,
  Mesh,
  MeshBasicMaterial,
  MeshStandardMaterial,
  NeutralToneMapping,
  PerspectiveCamera,
  PlaneGeometry,
  PMREMGenerator,
  PointLight,
  Raycaster,
  Scene,
  ShaderMaterial,
  SplineCurve,
  SRGBColorSpace,
  TorusGeometry,
  TubeGeometry,
  Vector2,
  Vector3,
  WebGLRenderer,
} from 'three';
import { RoomEnvironment } from 'three/addons/environments/RoomEnvironment.js';
import { RoundedBoxGeometry } from 'three/addons/geometries/RoundedBoxGeometry.js';
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js';

import { CPUS, name, type Pose, SERVERS } from './state';

const PITCH = 2.06;
const WIDE = 10.7;
const DEEP = 2.3;
const HIGH = 0.66;
const valveX = (cpu: number) => -4.62 + cpu * 1.06;
const rowY = (row: number) => 0.42 + row * PITCH;
const INSTRUMENT = 4.42;

export type Colours = { night: string; lit: string; hot: string; home: string; lender: string; ink: string; text: string; face: string };
export type Tag = 'page' | 'lot' | 'world';

const at = (geometry: BufferGeometry, x: number, y: number, z: number, turn?: [number, number, number]) => {
  if (turn) geometry.rotateX(turn[0]).rotateY(turn[1]).rotateZ(turn[2]);
  return geometry.translate(x, y, z);
};
const merged = (parts: BufferGeometry[]) => mergeGeometries(parts.map((part) => (part.index ? part.toNonIndexed() : part)))!;

/** A straight wire between two points. */
function wire(a: [number, number], b: [number, number], r: number) {
  const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
  const long = Math.hypot(dx, dy);
  const rod = new CylinderGeometry(r, r, long, 6);
  rod.rotateZ(-Math.atan2(dx, dy));
  return rod.translate((a[0] + b[0]) / 2, (a[1] + b[1]) / 2, 0);
}

function valve() {
  const outline = new SplineCurve([[0.24, 0], [0.33, 0.12], [0.385, 0.34], [0.36, 0.56], [0.27, 0.74], [0.235, 0.9], [0.22, 1.05], [0.15, 1.16], [0.05, 1.2], [0.034, 1.27], [0, 1.3]].map(([x, y]) => new Vector2(x, y)));
  return {
    glass: new LatheGeometry(outline.getPoints(36), 28),
    base: merged([at(new CylinderGeometry(0.27, 0.29, 0.2, 24), 0, -0.08, 0), at(new CylinderGeometry(0.4, 0.4, 0.05, 24), 0, -0.19, 0)]),
    metal: merged([
      at(new BoxGeometry(0.05, 0.56, 0.26), -0.2, 0.42, 0),
      at(new BoxGeometry(0.05, 0.56, 0.26), 0.2, 0.42, 0),
      at(new BoxGeometry(0.45, 0.56, 0.03), 0, 0.42, -0.14),
      at(new CylinderGeometry(0.235, 0.235, 0.025, 20), 0, 0.12, 0),
      at(new CylinderGeometry(0.235, 0.235, 0.025, 20), 0, 0.72, 0),
      at(new CylinderGeometry(0.012, 0.012, 0.3, 6), -0.1, 0.86, 0),
      at(new CylinderGeometry(0.012, 0.012, 0.3, 6), 0.1, 0.86, 0),
      at(new TorusGeometry(0.11, 0.014, 6, 18), 0, 1.0, 0, [Math.PI / 2, 0, 0]),
    ]),
    // The filament is an A.
    filament: merged([wire([-0.12, 0.17], [0, 0.66], 0.021), wire([0.12, 0.17], [0, 0.66], 0.021), wire([-0.075, 0.35], [0.075, 0.35], 0.017)]),
  };
}

const GLASS = {
  vertexShader: /* glsl */ `
    attribute float aLit; varying float vLit; varying vec3 vN; varying vec3 vV; varying float vY;
    void main() {
      vec4 world = modelMatrix * instanceMatrix * vec4(position, 1.0);
      vN = normalize(mat3(modelMatrix * instanceMatrix) * normal);
      vV = normalize(cameraPosition - world.xyz);
      vLit = aLit; vY = position.y;
      gl_Position = projectionMatrix * viewMatrix * world;
    }`,
  fragmentShader: /* glsl */ `
    uniform vec3 uGlow; uniform vec3 uRim; varying float vLit; varying vec3 vN; varying vec3 vV; varying float vY;
    void main() {
      vec3 n = normalize(vN); vec3 v = normalize(vV);
      float edge = pow(1.0 - abs(dot(n, v)), 2.4);
      vec3 r = reflect(-v, n);
      // Two windows of the room, long and soft, as bent by the glass.
      float left = smoothstep(0.10, 0.02, abs(r.x + 0.62)) * smoothstep(0.75, 0.2, abs(r.y - 0.12)) * step(0.0, r.z + 0.2);
      float right = smoothstep(0.05, 0.01, abs(r.x - 0.78)) * smoothstep(0.6, 0.2, abs(r.y - 0.1)) * 0.5;
      // The mirror inside the top, where the last air was burned.
      float getter = smoothstep(0.98, 1.16, vY);
      vec3 colour = uRim * (edge * 0.62 + (left + right) * 0.75) + vec3(0.42, 0.5, 0.5) * getter * (0.22 + edge * 0.7);
      colour += uGlow * vLit * (edge * 0.34 + 0.02 + 0.05 * smoothstep(0.9, 0.2, vY));
      float cover = clamp(edge * 0.35 + (left + right) * 0.5 + getter * 0.75, 0.0, 0.9);
      gl_FragColor = vec4(colour, cover);
      #include <colorspace_fragment>
    }`,
};
const HALO = {
  vertexShader: /* glsl */ `
    attribute float aLit; uniform float uSize; varying float vLit; varying vec2 vAt;
    void main() {
      vec4 middle = viewMatrix * modelMatrix * instanceMatrix * vec4(0.0, 0.42, 0.0, 1.0);
      middle.xy += position.xy * uSize; middle.z += 0.5;
      vLit = aLit; vAt = uv * 2.0 - 1.0;
      gl_Position = projectionMatrix * middle;
    }`,
  fragmentShader: /* glsl */ `
    uniform vec3 uGlow; varying float vLit; varying vec2 vAt;
    void main() {
      float d = length(vAt);
      float glow = pow(max(0.0, 1.0 - d), 3.4) * 0.34 + pow(max(0.0, 1.0 - d * 3.2), 2.0) * 0.3;
      gl_FragColor = vec4(uGlow * glow * vLit, 1.0);
      #include <colorspace_fragment>
    }`,
};
const LEAD = {
  vertexShader: /* glsl */ `varying vec2 vAt; void main() { vAt = uv; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }`,
  fragmentShader: /* glsl */ `
    uniform vec3 uGlow; uniform vec3 uCold; uniform float uTime; uniform float uOn; uniform float uSpeed; uniform float uMany; varying vec2 vAt;
    void main() {
      float t = fract(vAt.x * uMany - uTime * uSpeed);
      float pulse = smoothstep(0.72, 0.98, t) * smoothstep(1.0, 0.985, t);
      gl_FragColor = vec4(mix(uCold, uGlow, clamp(pulse * uOn, 0.0, 1.0)) + uGlow * uOn * 0.1, 1.0);
      #include <colorspace_fragment>
    }`,
};

function drawn(w: number, h: number, paint: (c: CanvasRenderingContext2D) => void) {
  const canvas = document.createElement('canvas');
  canvas.width = w;
  canvas.height = h;
  paint(canvas.getContext('2d')!);
  const map = new CanvasTexture(canvas);
  map.colorSpace = SRGBColorSpace;
  map.anisotropy = 8;
  return map;
}

export class Machine {
  private renderer: WebGLRenderer;
  private scene = new Scene();
  private camera = new PerspectiveCamera(24, 1, 1, 90);
  private frame = new Group();
  private lit = new InstancedBufferAttribute(new Float32Array(SERVERS * CPUS), 1);
  private filaments: InstancedMesh;
  private lights: PointLight[] = [];
  private bodies: MeshStandardMaterial[] = [];
  private lamps: MeshBasicMaterial[] = [];
  private levers: Mesh[] = [];
  /** What is written on each front: as a server that lends, and as the home. */
  private plates: { on: MeshStandardMaterial; maps: [CanvasTexture, CanvasTexture] }[] = [];
  private leads: ShaderMaterial[] = [];
  private world: ShaderMaterial;
  private meter = new Group();
  private needle = new Group();
  private page: Mesh;
  private lot = new Group();
  private column: Mesh;
  private targets: Mesh[] = [];
  private raycaster = new Raycaster();
  private lean = new Vector2();
  private leans = new Vector2();
  private colours: { [key in keyof Omit<Colours, 'face'>]: Color };
  private time = 0;
  private needleAt = 0;
  private size = { w: 1, h: 1 };
  /** Where on the canvas the middle of the machine is, as parts of it, and how much of it the machine may fill. */
  place = { x: 0.5, y: 0.5, zoom: 1 };
  hover = -1;

  constructor(readonly canvas: HTMLCanvasElement, colours: Colours) {
    const { face, ...plain } = colours;
    this.colours = Object.fromEntries(Object.entries(plain).map(([key, value]) => [key, new Color(value)])) as never;
    const touch = matchMedia('(pointer: coarse)').matches;
    this.renderer = new WebGLRenderer({ canvas, antialias: true, powerPreference: 'high-performance' });
    this.renderer.setPixelRatio(Math.min(devicePixelRatio, touch ? 1.5 : 1.75));
    this.renderer.toneMapping = NeutralToneMapping;
    this.renderer.setClearColor(this.colours.night);
    const rooms = new PMREMGenerator(this.renderer);
    this.scene.environment = rooms.fromScene(new RoomEnvironment(), 0.04).texture;
    this.scene.environmentIntensity = 0.3;
    rooms.dispose();
    this.scene.add(this.frame);

    const sky = new HemisphereLight(0xbfe6e0, 0x0a2a2c, 0.75);
    const moon = new DirectionalLight(0xcff3ec, 1.5);
    moon.position.set(-7, 11, 9);
    this.scene.add(sky, moon);

    this.builds(face);

    const parts = valve();
    const many = SERVERS * CPUS;
    // Redder than the amber it is seen as: where much of it falls together it turns to amber by itself.
    const glow = { value: new Color(1, 0.27, 0.035) };
    const lit = (geometry: BufferGeometry) => geometry.setAttribute('aLit', this.lit);
    this.lit.setUsage(35048);
    const place = (mesh: InstancedMesh) => {
      const matrix = new Matrix4();
      for (let row = 0; row < SERVERS; row++) for (let cpu = 0; cpu < CPUS; cpu++) mesh.setMatrixAt(row * CPUS + cpu, matrix.makeTranslation(valveX(cpu), rowY(row) + HIGH / 2 + 0.22, 0.12));
      mesh.frustumCulled = false;
      this.frame.add(mesh);
      return mesh;
    };
    place(new InstancedMesh(parts.base, new MeshStandardMaterial({ color: 0x1a1512, roughness: 0.42 }), many));
    place(new InstancedMesh(parts.metal, new MeshStandardMaterial({ color: 0x8b9a98, roughness: 0.42, metalness: 0.75 }), many));
    this.filaments = place(new InstancedMesh(parts.filament, new MeshBasicMaterial({ toneMapped: false }), many));
    for (let i = 0; i < many; i++) this.filaments.setColorAt(i, new Color(0x333333));
    const glass = new ShaderMaterial({ ...GLASS, uniforms: { uGlow: glow, uRim: { value: new Color(0xb9d9d3) } }, transparent: true, depthWrite: false, premultipliedAlpha: true, blending: 5, blendSrc: 201, blendDst: 205 });
    const shell = place(new InstancedMesh(lit(parts.glass), glass, many));
    shell.renderOrder = 3;
    const halo = place(new InstancedMesh(lit(new PlaneGeometry(2, 2)), new ShaderMaterial({ ...HALO, uniforms: { uGlow: glow, uSize: { value: 1.75 } }, transparent: true, depthWrite: false, blending: AdditiveBlending }), many));
    halo.renderOrder = 4;

    for (let cpu = 0; cpu < CPUS; cpu++) {
      const light = new PointLight(new Color(1, 0.42, 0.1), 0, 4.6, 1.7);
      light.position.set(valveX(cpu), 0, 0.75);
      this.lights.push(light);
      this.frame.add(light);
    }

    const card = drawn(200, 260, (c) => {
      c.fillStyle = colours.text;
      c.fillRect(0, 0, 200, 260);
      c.fillStyle = colours.ink;
      for (let y = 0; y < 7; y++) for (let x = 0; x < 8; x++) if ((x * 7 + y * 5 + x * y) % 3) c.fillRect(22 + x * 20, 26 + y * 31, 13, 17);
    });
    this.page = new Mesh(new RoundedBoxGeometry(0.72, 0.94, 0.04, 3, 0.02), new MeshBasicMaterial({ map: card, transparent: true }));
    const crate = new Mesh(new RoundedBoxGeometry(1.7, 0.78, 0.5, 4, 0.07), new MeshStandardMaterial({ color: 0xf0c884, metalness: 0.15, roughness: 0.4, transparent: true }));
    this.lot.add(crate);
    for (const x of [-0.42, 0.42]) {
      const sheet = new Mesh(new RoundedBoxGeometry(0.5, 0.62, 0.05, 3, 0.02), new MeshBasicMaterial({ map: card, transparent: true }));
      sheet.position.set(x, 0.5, 0.05);
      this.lot.add(sheet);
    }
    this.column = new Mesh(new PlaneGeometry(0.98, PITCH * SERVERS + 0.2), new MeshBasicMaterial({ color: this.colours.home, transparent: true, opacity: 0, depthWrite: false, blending: AdditiveBlending }));
    this.column.position.set(0, (PITCH * SERVERS) / 2 + 0.1, -0.9);
    this.frame.add(this.page, this.lot, this.column);
    this.world = this.leads.pop()!;
  }

  private builds(face: string) {
    const { frame } = this;
    const steel = new MeshStandardMaterial({ color: 0x0e2b2e, roughness: 0.5, metalness: 0.6 });
    const bright = new MeshStandardMaterial({ color: 0xa9b8b4, roughness: 0.3, metalness: 0.9 });
    const tall = PITCH * SERVERS + 0.5;
    const posts = [-1, 1].flatMap((x) => [-1, 1].map((z) => at(new BoxGeometry(0.16, tall, 0.16), x * (WIDE / 2 + 0.17), tall / 2 - 0.1, z * (DEEP / 2 - 0.1))));
    const rails = [0, tall - 0.2].flatMap((y) => [-1, 1].map((x) => at(new BoxGeometry(0.16, 0.16, DEEP), x * (WIDE / 2 + 0.17), y, 0)));
    const across = [-1, 1].map((z) => at(new BoxGeometry(WIDE + 0.5, 0.12, 0.12), 0, tall - 0.2, z * (DEEP / 2 - 0.1)));
    frame.add(new Mesh(merged([...posts, ...rails, ...across]), steel));

    const floor = new Mesh(new PlaneGeometry(70, 40), new MeshStandardMaterial({ color: 0x0a3a3f, roughness: 0.6, metalness: 0.1, envMapIntensity: 0.12, transparent: true, depthWrite: false }));
    floor.rotation.x = -Math.PI / 2;
    floor.position.y = -0.12;
    // It ends in the ground's own colour, so that no edge of it is seen.
    (floor.material as MeshStandardMaterial).onBeforeCompile = (shader) => {
      shader.vertexShader = shader.vertexShader.replace('#include <common>', '#include <common>\nvarying vec2 vFloor;').replace('#include <begin_vertex>', '#include <begin_vertex>\nvFloor = position.xy;');
      shader.fragmentShader = shader.fragmentShader
        .replace('#include <common>', '#include <common>\nvarying vec2 vFloor;')
        .replace('#include <opaque_fragment>', '#include <opaque_fragment>\ngl_FragColor.a = smoothstep(9.5, 2.0, length(vFloor * vec2(0.8, 1.7))) * 0.8;');
    };
    frame.add(floor);

    const body = new RoundedBoxGeometry(WIDE, HIGH, DEEP, 4, 0.07);
    for (let row = 0; row < SERVERS; row++) {
      const y = rowY(row);
      const enamel = new MeshStandardMaterial({ color: row ? this.colours.lender : this.colours.home, roughness: 0.44, metalness: 0.12 });
      this.bodies.push(enamel);
      const chassis = new Mesh(body, enamel);
      chassis.position.y = y;
      const front = new Mesh(new PlaneGeometry(WIDE - 0.3, HIGH - 0.12), new MeshStandardMaterial({ transparent: true, roughness: 0.5 }));
      this.plates.push({ on: front.material, maps: [this.plate(row, face, false), this.plate(row, face, true)] });
      front.position.set(0, y, DEEP / 2 + 0.004);
      // A lamp for power, and a switch that is up while there is some.
      const lamp = new MeshBasicMaterial({ color: this.colours.lit, toneMapped: false });
      this.lamps.push(lamp);
      const bulb = new Mesh(new CylinderGeometry(0.075, 0.075, 0.06, 20), lamp);
      bulb.rotation.x = Math.PI / 2;
      bulb.position.set(4.3, y, DEEP / 2 + 0.03);
      const collar = new Mesh(new TorusGeometry(0.12, 0.035, 8, 24), bright);
      collar.position.set(4.78, y, DEEP / 2 + 0.02);
      const lever = new Mesh(at(new CylinderGeometry(0.035, 0.06, 0.3, 12), 0, 0.13, 0), bright);
      lever.position.set(4.78, y, DEEP / 2 + 0.03);
      this.levers.push(lever);
      const target = new Mesh(new BoxGeometry(WIDE + 0.4, PITCH, DEEP + 0.3), new MeshBasicMaterial({ visible: false }));
      target.position.y = y + 0.6;
      target.userData.row = row;
      this.targets.push(target);
      frame.add(chassis, front, bulb, collar, lever, target);

      if (!row) continue;
      // Its lead, down the side to home and to nobody else.
      const out = 0.42 + row * 0.24;
      const x = WIDE / 2 + 0.05;
      const z = 0.5 - row * 0.42;
      const lead = new CatmullRomCurve3([[x - 0.2, y], [x + out * 0.7, y - 0.05], [x + out, y - 0.55], [x + out, rowY(0) + 0.55], [x + out * 0.7, rowY(0) + 0.05], [x - 0.2, rowY(0)]].map(([px, py]) => new Vector3(px, py, z)), false, 'catmullrom', 0.4);
      const material = new ShaderMaterial({ ...LEAD, uniforms: { uGlow: { value: this.colours.lit.clone().multiplyScalar(1.2) }, uCold: { value: new Color(0x17494b) }, uTime: { value: 0 }, uOn: { value: 1 }, uSpeed: { value: 0.55 }, uMany: { value: row } } });
      this.leads.push(material);
      frame.add(new Mesh(new TubeGeometry(lead, 70, 0.05, 8), material));
    }

    // The world is on home's line alone.
    const line = new CatmullRomCurve3([[WIDE / 2 - 0.1, 0.3, 0.9], [WIDE / 2 + 0.7, 0.24, 1.1], [WIDE / 2 + 1.5, -0.03, 1.7], [WIDE / 2 + 6, -0.05, 2.6], [WIDE / 2 + 20, -0.05, 4]].map(([a, b, c]) => new Vector3(a, b, c)));
    const world = new ShaderMaterial({ ...LEAD, uniforms: { uGlow: { value: this.colours.home.clone() }, uCold: { value: new Color(0x17494b) }, uTime: { value: 0 }, uOn: { value: 1 }, uSpeed: { value: 0.9 }, uMany: { value: 9 } } });
    frame.add(new Mesh(new TubeGeometry(line, 130, 0.055, 8), world));
    this.leads.push(world);

    // The meter stands on whichever server is the home.
    const dial = drawn(256, 256, (c) => {
      c.fillStyle = '#fbf6e9';
      c.fillRect(0, 0, 256, 256);
      c.strokeStyle = c.fillStyle = '#17211f';
      c.lineCap = 'round';
      for (let i = 0; i <= 10; i++) {
        const a = Math.PI * (1.18 + (i / 10) * 0.64);
        const long = i % 5 ? 14 : 26;
        c.lineWidth = i % 5 ? 4 : 7;
        c.beginPath();
        c.moveTo(128 + Math.cos(a) * 104, 170 + Math.sin(a) * 104);
        c.lineTo(128 + Math.cos(a) * (104 - long), 170 + Math.sin(a) * (104 - long));
        c.stroke();
      }
      c.font = `700 32px ${face}`;
      c.textAlign = 'center';
      c.fillText('answers', 128, 212);
    });
    const housing = new Mesh(at(new CylinderGeometry(0.62, 0.68, 0.6, 40), 0, 0, 0, [Math.PI / 2, 0, 0]), new MeshStandardMaterial({ color: 0x151c1b, roughness: 0.35 }));
    const glass = new Mesh(new CylinderGeometry(0.54, 0.54, 0.02, 40), [new MeshStandardMaterial(), new MeshStandardMaterial({ map: dial, roughness: 0.25, emissive: 0xffc978, emissiveMap: dial, emissiveIntensity: 0.35 }), new MeshStandardMaterial()]);
    glass.rotation.set(Math.PI / 2, Math.PI / 2, 0);
    glass.position.z = 0.31;
    const ring = new Mesh(new TorusGeometry(0.56, 0.05, 10, 44), bright);
    ring.position.z = 0.32;
    this.needle.add(new Mesh(at(new BoxGeometry(0.03, 0.5, 0.01), 0, 0.22, 0), new MeshBasicMaterial({ color: 0xb3261e })));
    this.needle.position.set(0, -0.18, 0.335);
    const foot = new Mesh(at(new BoxGeometry(0.5, 0.2, 0.4), 0, -0.66, 0), new MeshStandardMaterial({ color: 0x151c1b, roughness: 0.5 }));
    this.meter.add(housing, glass, ring, this.needle, foot);
    this.meter.position.set(INSTRUMENT, 0, 0.3);
    frame.add(this.meter);
  }

  /** What is engraved on the front of a chassis: its name, and the number of each valve. */
  private plate(row: number, face: string, home: boolean) {
    const scale = 190;
    const w = WIDE - 0.3;
    return drawn(w * scale, (HIGH - 0.12) * scale, (c) => {
      const ink = home ? '#0a2b2b' : '#d9ece5';
      c.fillStyle = ink;
      c.textBaseline = 'middle';
      c.textAlign = 'center';
      c.font = `600 40px ${face}`;
      for (let cpu = 0; cpu < CPUS; cpu++) {
        c.globalAlpha = 0.95;
        c.fillText(String(cpu), (valveX(cpu) + w / 2) * scale, 24);
      }
      c.globalAlpha = 1;
      c.textAlign = 'left';
      c.font = `700 52px ${face}`;
      c.fillText(home ? `${name(row)}, home` : name(row), 20, 72);
    });
  }

  resize(w: number, h: number) {
    this.size = { w, h };
    this.renderer.setSize(w, h, false);
    this.camera.aspect = w / h;
    this.places();
  }
  /** How many pixels one unit of the machine takes at this distance. */
  scale(far: number) {
    return this.size.h / (2 * far * Math.tan((this.camera.fov * Math.PI) / 360));
  }
  /** The camera looks at the machine's own middle; the picture is moved, not the machine, so nothing is bent. */
  places() {
    const { w, h } = this.size;
    this.camera.setViewOffset(w, h, (0.5 - this.place.x) * w, (0.5 - this.place.y) * h, w, h);
  }

  /** The row under a point of the canvas, in parts of its size. */
  under(x: number, y: number) {
    this.raycaster.setFromCamera(new Vector2(x * 2 - 1, 1 - y * 2), this.camera);
    return (this.raycaster.intersectObjects(this.targets)[0]?.object.userData.row as number | undefined) ?? -1;
  }
  leansTo(x: number, y: number) {
    this.leans.set(x, y);
  }

  /** Where something is on the canvas, in pixels. */
  private seen = new Vector3();
  where(tag: Tag) {
    const from = tag === 'page' ? this.page.position : tag === 'lot' ? this.lot.position : this.meter.position;
    this.seen.copy(from);
    this.seen.y += tag === 'world' ? 0.9 : 0.75;
    this.seen.applyMatrix4(this.frame.matrixWorld).project(this.camera);
    return { x: ((this.seen.x + 1) / 2) * this.size.w, y: ((1 - this.seen.y) / 2) * this.size.h };
  }

  draw(pose: Pose, dt: number) {
    const { colours, time } = this;
    this.time += dt;
    for (let row = 0; row < SERVERS; row++) {
      const on = pose.power[row]!;
      this.lamps[row]!.color.copy(colours.lit).multiplyScalar(0.12 + 1.3 * on);
      this.levers[row]!.rotation.x = 0.5 - on * 1;
      const isHome = Math.max(0, 1 - Math.abs(pose.home - row));
      const body = this.bodies[row]!;
      body.color.copy(colours.lender).lerp(colours.home, isHome).multiplyScalar((0.42 + 0.58 * on) * (this.hover === row ? 1.22 : 1));
      const plate = this.plates[row]!;
      const map = plate.maps[isHome > 0.5 ? 1 : 0];
      if (plate.on.map !== map) {
        plate.on.map = map;
        plate.on.needsUpdate = true;
      }
      if (row) {
        const { uTime, uOn } = this.leads[row - 1]!.uniforms;
        uTime!.value = time;
        uOn!.value = on * Math.min(1, pose.power[0]! + pose.home);
      }
    }
    this.world.uniforms.uTime!.value = time;
    this.world.uniforms.uOn!.value = pose.world;

    const colour = new Color();
    const lit = this.lit.array as Float32Array;
    for (let cpu = 0; cpu < CPUS; cpu++) {
      let [most, height, sum] = [0, 0, 0];
      for (let row = 0; row < SERVERS; row++) {
        const i = row * CPUS + cpu;
        const ember = row === 0 ? pose.ember[cpu]! * 0.13 : 0;
        const breath = 1 + 0.045 * Math.sin(time * 7 + i * 2.4) + 0.03 * Math.sin(time * 17 + i);
        const now = Math.max(pose.lit[row]![cpu]!, ember) * breath;
        lit[i] = now;
        // From cold wire through red to amber, as a filament does.
        colour.setRGB(0.16 + 2.4 * now, 0.17 + 1.5 * now * now, 0.17 + 0.62 * now * now * now);
        this.filaments.setColorAt(i, colour);
        most = Math.max(most, now);
        height += now * rowY(row);
        sum += now;
      }
      const light = this.lights[cpu]!;
      light.intensity = most * 5.2;
      if (sum) light.position.y = height / sum + 0.75;
    }
    this.lit.needsUpdate = true;
    this.filaments.instanceColor!.needsUpdate = true;

    // The needle has weight: it swings past, and comes to rest.
    this.needleAt += (pose.world * (0.82 + 0.05 * Math.sin(time * 5)) - this.needleAt) * (1 - Math.exp(-dt * 9));
    this.needle.rotation.z = 0.95 - this.needleAt * 1.7;
    this.meter.position.y = rowY(pose.home) + HIGH / 2 + 0.76;
    this.meter.position.z = 0.3 + 1.7 * Math.sin(Math.PI * (pose.home % 1));

    const carried = (thing: Mesh | Group, { at: t, server, show }: Pose['page'], x: number) => {
      thing.visible = show > 0.01;
      thing.position.set(x, rowY(0) + 0.75 + (rowY(server) - rowY(0)) * t, 1.75 + 0.5 * Math.sin(Math.PI * t));
      thing.scale.setScalar(0.6 + 0.4 * show);
      thing.rotation.y = 0.5 * Math.sin(Math.PI * t);
      thing.traverse((one) => {
        if (one instanceof Mesh) (one.material as MeshBasicMaterial).opacity = show;
      });
    };
    carried(this.page, pose.page, valveX(2) + 0.5);
    carried(this.lot, pose.lot, valveX(4) + 0.53);
    const beam = this.column.material as MeshBasicMaterial;
    beam.opacity += ((pose.column < 0 ? 0 : 0.2) - beam.opacity) * (1 - Math.exp(-dt * 12));
    if (pose.column >= 0) this.column.position.x = valveX(pose.column);

    this.lean.lerp(this.leans, 1 - Math.exp(-dt * 4));
    const { turn, rise, far, x, y } = pose.view;
    // As far as it takes for the whole of it to be in the picture.
    const fits = Math.max(1, 1.02 / (this.camera.aspect * this.place.zoom));
    const away = (far / this.place.zoom) * (this.camera.aspect < 1 ? fits : 1);
    const a = turn + this.lean.x * 0.07;
    const b = rise + this.lean.y * 0.035;
    this.camera.position.set(x + Math.sin(a) * Math.cos(b) * away, y + Math.sin(b) * away, Math.cos(a) * Math.cos(b) * away);
    this.camera.lookAt(x, y, 0);
    this.renderer.render(this.scene, this.camera);
  }

  /** A slow screen gets fewer pixels rather than fewer pictures. */
  coarser() {
    const now = this.renderer.getPixelRatio();
    if (now <= 0.8) return false;
    this.renderer.setPixelRatio(Math.max(0.8, now * 0.78));
    this.renderer.setSize(this.size.w, this.size.h, false);
    return true;
  }
  close() {
    this.scene.traverse((one) => {
      if (one instanceof Mesh) {
        one.geometry.dispose();
        for (const material of [one.material].flat()) material.dispose();
      }
    });
    this.scene.environment?.dispose();
    this.renderer.dispose();
  }
}
