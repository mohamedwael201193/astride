// The machine in three dimensions: a frame of four chassis with eight glass valves on each, a red button on each that is
// borrowed, and the chess table before it. All 32 valves are five instanced meshes, so the whole is some sixty draw calls.
// It draws one Pose at a time and knows nothing of why.
import {
  AdditiveBlending,
  BoxGeometry,
  BufferAttribute,
  BufferGeometry,
  CanvasTexture,
  CatmullRomCurve3,
  Color,
  CylinderGeometry,
  DirectionalLight,
  Group,
  HalfFloatType,
  HemisphereLight,
  InstancedBufferAttribute,
  InstancedMesh,
  LatheGeometry,
  Matrix4,
  Mesh,
  MeshBasicMaterial,
  MeshStandardMaterial,
  type Object3D,
  PerspectiveCamera,
  PlaneGeometry,
  PMREMGenerator,
  PointLight,
  Points,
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
  WebGLRenderTarget,
} from 'three';
import { RoomEnvironment } from 'three/addons/environments/RoomEnvironment.js';
import { RoundedBoxGeometry } from 'three/addons/geometries/RoundedBoxGeometry.js';
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js';

import { BUTTON, DEEP, FOOT, HIGH, INSTRUMENT, PITCH, rowY, squareAt, valveX, WIDE } from './size';
import { CPUS, type Pose, SERVERS } from './state';
import { Table } from './table';

/** The layer of what is not mirrored in the floor. */
const BARE = 1;
const bare = (one: Object3D) => one.traverse((each) => each.layers.set(BARE));

export type Colours = { night: string; lit: string; hot: string; home: string; lender: string; ink: string; text: string };
export type Tag = 'page' | 'lot' | 'point';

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
      vec3 colour = uRim * (edge * 0.85 + (left + right) * 0.85) + vec3(0.42, 0.5, 0.5) * getter * (0.22 + edge * 0.7);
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
      float glow = pow(max(0.0, 1.0 - d), 3.0) * 0.46 + pow(max(0.0, 1.0 - d * 3.4), 2.0) * 0.42;
      gl_FragColor = vec4(uGlow * glow * vLit, 1.0);
      #include <colorspace_fragment>
    }`,
};
/** What hangs in the air: it is seen only where a lamp shines into it. Painted small, and stretched. */
const AIR = {
  vertexShader: /* glsl */ `varying vec2 vAt; void main() { vAt = uv; gl_Position = vec4(position.xy, 1.0, 1.0); }`,
  fragmentShader: /* glsl */ `
    uniform float uTime; uniform float uWide; uniform vec3 uLamp[5]; uniform vec2 uHand; uniform vec2 uDrift; varying vec2 vAt;
    float hash(vec2 p) { p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }
    float noise(vec2 p) {
      vec2 i = floor(p); vec2 f = fract(p); f = f * f * (3.0 - 2.0 * f);
      return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y);
    }
    float smoke(vec2 p) {
      float sum = 0.0; float part = 0.5;
      for (int i = 0; i < 4; i++) { sum += part * noise(p); p = mat2(1.6, 1.2, -1.2, 1.6) * p + 3.1; part *= 0.5; }
      return sum;
    }
    void main() {
      vec2 p = vec2((vAt.x - 0.5) * uWide, vAt.y - 0.5);
      vec2 q = p * 2.1 + uDrift;
      // The hand stirs it.
      vec2 h = vec2((uHand.x - 0.5) * uWide, uHand.y - 0.5) - p;
      q += h * 0.55 * exp(-dot(h, h) * 14.0);
      vec2 bend = vec2(smoke(q + vec2(0.0, uTime * 0.05)), smoke(q + vec2(5.2, 1.3 - uTime * 0.04)));
      float thick = smoke(q + 2.4 * bend + vec2(uTime * 0.03, -uTime * 0.06));
      float wisps = smoothstep(0.32, 0.78, thick);
      vec3 colour = vec3(0.0);
      for (int i = 0; i < 5; i++) {
        vec2 d = p - vec2((uLamp[i].x - 0.5) * uWide, uLamp[i].y - 0.5);
        float far = dot(d, d);
        colour += vec3(1.0, 0.36, 0.07) * uLamp[i].z * (0.0068 / (far + 0.024) * (0.1 + 1.3 * wisps * wisps) + 0.007 * exp(-far * 3.0));
      }
      // A cold breath from above, or the warm would have nothing to be warm against.
      colour += vec3(0.035, 0.06, 0.095) * wisps * wisps * smoothstep(-0.4, 0.55, p.y);
      colour *= smoothstep(1.25, 0.25, length(p / vec2(uWide, 1.0)) * 1.5);
      gl_FragColor = vec4(colour, 1.0);
    }`,
};
const SHOWN = {
  vertexShader: /* glsl */ `varying vec2 vAt; void main() { vAt = uv; gl_Position = vec4(position.xy, 1.0, 1.0); }`,
  fragmentShader: /* glsl */ `
    uniform sampler2D uAir; uniform vec3 uNight; varying vec2 vAt;
    void main() { gl_FragColor = vec4(uNight + texture2D(uAir, vAt).rgb, 1.0); }`,
};
/** The picture as it is printed: in dots of a few inks, light by how many of them there are. Where the hand is the dots
 *  melt, and one looks through to the glass itself. */
const PRINT = {
  vertexShader: /* glsl */ `varying vec2 vAt; void main() { vAt = uv; gl_Position = vec4(position.xy, 1.0, 1.0); }`,
  fragmentShader: /* glsl */ `
    uniform sampler2D uPicture; uniform sampler2D uSharp; uniform vec2 uSize; uniform float uDot; uniform vec2 uHand; uniform float uLens; uniform float uFine; uniform float uEdges; varying vec2 vAt;
    float two(vec2 a) { a = floor(a); return fract(a.x / 2.0 + a.y * a.y * 0.75); }
    float bayer(vec2 a) { return two(0.25 * a) * 0.0625 + two(0.5 * a) * 0.25 + two(a); }
    // Khronos' neutral tone mapping: what is bright keeps its colour.
    vec3 tone(vec3 c) {
      float x = min(c.r, min(c.g, c.b)); float off = x < 0.08 ? x - 6.25 * x * x : 0.04; c -= off;
      float peak = max(c.r, max(c.g, c.b)); if (peak < 0.76) return c;
      float d = 1.0 - 0.76; float now = 1.0 - d * d / (peak + d - 0.76); c *= now / peak;
      float g = 1.0 - 1.0 / (0.15 * (peak - now) + 1.0); return mix(c, vec3(now), g);
    }
    vec3 shown(vec3 c) { return pow(max(vec3(0.0), tone(c)), vec3(1.0 / 2.2)); }
    vec3 seen(vec2 at) { return shown(texture2D(uSharp, at).rgb); }
    float grey(vec3 c) { return dot(c, vec3(0.299, 0.587, 0.114)); }
    // Edges made soft along themselves (FXAA, by T. Lottes), for a chip that is too weak to see each point four times.
    vec3 soft(vec2 at) {
      vec2 px = 1.0 / uSize;
      vec3 m = seen(at);
      float nw = grey(seen(at + vec2(-1.0, 1.0) * px)); float ne = grey(seen(at + px)); float sw = grey(seen(at - px)); float se = grey(seen(at + vec2(1.0, -1.0) * px)); float c = grey(m);
      float low = min(c, min(min(nw, ne), min(sw, se))); float high = max(c, max(max(nw, ne), max(sw, se)));
      if (high - low < max(0.03, high * 0.11)) return m;
      // Along the edge: across it it is from dark to light. Up is +y here.
      vec2 way = vec2((sw + se) - (nw + ne), (ne + se) - (nw + sw));
      way = clamp(way / (min(abs(way.x), abs(way.y)) + max((nw + ne + sw + se) * 0.03125, 0.0078)), -8.0, 8.0) * px;
      vec3 a = 0.5 * (seen(at - way / 6.0) + seen(at + way / 6.0));
      vec3 b = a * 0.5 + 0.25 * (seen(at - way * 0.5) + seen(at + way * 0.5));
      float g = grey(b);
      return g < low || g > high ? a : b;
    }
    // Six inks of each kind, from the black of the page to paper.
    vec3 warm(float i) { return i < 0.5 ? vec3(0.043, 0.039, 0.035) : i < 1.5 ? vec3(0.235, 0.105, 0.03) : i < 2.5 ? vec3(0.505, 0.225, 0.04) : i < 3.5 ? vec3(0.86, 0.42, 0.07) : i < 4.5 ? vec3(1.0, 0.68, 0.23) : vec3(1.0, 0.95, 0.83); }
    vec3 cool(float i) { return i < 0.5 ? vec3(0.043, 0.039, 0.035) : i < 1.5 ? vec3(0.14, 0.135, 0.13) : i < 2.5 ? vec3(0.32, 0.31, 0.3) : i < 3.5 ? vec3(0.55, 0.535, 0.51) : i < 4.5 ? vec3(0.8, 0.78, 0.735) : vec3(0.98, 0.965, 0.92); }
    void main() {
      vec2 px = vAt * uSize;
      vec2 cell = floor(px / uDot);
      float b = bayer(cell);
      float d = distance(px, uHand * uSize);
      float through = max(uFine, smoothstep(uLens, uLens * 0.62, d));
      if (through > b * 0.96 + 0.02) { gl_FragColor = vec4(uEdges > 0.5 ? soft(vAt) : seen(vAt), 1.0); return; }
      vec3 c = shown(texture2D(uPicture, (cell + 0.5) * uDot / uSize).rgb);
      // What is nearly dark is dark: an empty wall has no dots.
      float light = pow(max(0.0, max(c.r, max(c.g, c.b)) - 0.085) / 0.915, 1.05);
      float i = min(5.0, floor(light * 5.4 + (b - 0.06) * 1.02));
      // Warm or cold is decided for the whole dot, and by dots as well.
      float heat = smoothstep(0.03, 0.2, c.r - c.b);
      gl_FragColor = vec4(heat > b * 0.9 + 0.05 ? warm(i) : cool(i), 1.0);
    }`,
};
const DUST = {
  vertexShader: /* glsl */ `
    attribute float aSeed; uniform float uTime; uniform float uSize; varying float vGlow;
    void main() {
      vec3 at = position;
      at.y = mod(at.y + uTime * (0.05 + 0.12 * aSeed), 10.0) - 0.3;
      at.x += sin(uTime * 0.3 + aSeed * 40.0) * 0.35;
      at.z += cos(uTime * 0.23 + aSeed * 70.0) * 0.3;
      vec4 seen = modelViewMatrix * vec4(at, 1.0);
      vGlow = (0.35 + 0.65 * sin(uTime * (0.6 + aSeed) + aSeed * 90.0)) * smoothstep(9.0, 2.0, length(at.xz));
      gl_PointSize = uSize * (0.5 + aSeed) / -seen.z;
      gl_Position = projectionMatrix * seen;
    }`,
  fragmentShader: /* glsl */ `
    uniform vec3 uGlow; varying float vGlow;
    void main() {
      float d = length(gl_PointCoord - 0.5) * 2.0;
      gl_FragColor = vec4(uGlow * max(0.0, vGlow) * smoothstep(1.0, 0.0, d) * 0.8, 1.0);
      #include <colorspace_fragment>
    }`,
};
const FAR = {
  vertexShader: /* glsl */ `attribute float aSeed; uniform float uTime; uniform float uTall; varying float vGlow; void main() { vec4 seen = modelViewMatrix * vec4(position, 1.0); vGlow = (0.75 + 0.25 * sin(uTime * (1.0 + aSeed * 2.0) + aSeed * 60.0)) * step(0.06, fract(aSeed * 17.0 + uTime * 0.05)) * smoothstep(120.0, 30.0, -seen.z); gl_PointSize = uTall * 2.6 / -seen.z; gl_Position = projectionMatrix * seen; }`,
  fragmentShader: /* glsl */ `varying float vGlow; void main() { float d = length(gl_PointCoord - 0.5) * 2.0; gl_FragColor = vec4(vec3(1.0, 0.34, 0.06) * vGlow * (0.42 * pow(max(0.0, 1.0 - d), 2.6) + 1.3 * smoothstep(0.24, 0.08, d)), 1.0); }`,
};
const SPARK = {
  vertexShader: /* glsl */ `attribute float aLeft; uniform float uPart; varying float vLeft; void main() { vLeft = aLeft; vec4 seen = modelViewMatrix * vec4(position, 1.0); gl_PointSize = uPart * (90.0 + 160.0 * aLeft) / -seen.z * step(0.01, aLeft); gl_Position = projectionMatrix * seen; }`,
  fragmentShader: /* glsl */ `varying float vLeft; void main() { float d = length(gl_PointCoord - 0.5) * 2.0; gl_FragColor = vec4(mix(vec3(1.4, 0.3, 0.03), vec3(2.6, 1.9, 1.0), vLeft) * smoothstep(1.0, 0.2, d) * min(1.0, vLeft * 2.0), 1.0); }`,
};
const ORB = {
  vertexShader: /* glsl */ `attribute float aLeft; uniform float uPart; varying float vLeft; void main() { vLeft = aLeft; vec4 seen = modelViewMatrix * vec4(position, 1.0); gl_PointSize = uPart * aLeft; gl_Position = projectionMatrix * seen; }`,
  fragmentShader: /* glsl */ `varying float vLeft; void main() { float d = length(gl_PointCoord - 0.5) * 2.0; gl_FragColor = vec4((vec3(1.0, 0.42, 0.07) * pow(max(0.0, 1.0 - d), 2.4) + vec3(1.6, 1.2, 0.7) * smoothstep(0.26, 0.08, d)) * vLeft, 1.0); }`,
};
/** The red light round a button that may be pressed. */
const ROUND = {
  vertexShader: /* glsl */ `varying vec2 vAt; void main() { vAt = uv * 2.0 - 1.0; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }`,
  fragmentShader: /* glsl */ `uniform float uOn; varying vec2 vAt; void main() { float d = length(vAt); gl_FragColor = vec4(vec3(1.0, 0.06, 0.03) * pow(max(0.0, 1.0 - d), 2.0) * uOn, 1.0); }`,
};
/** The floor is black glass: over the mirrored machine lies a sheet that lets less through the deeper one looks. */
const FLOOR = {
  vertexShader: /* glsl */ `varying vec3 vWhere; void main() { vec4 w = modelMatrix * vec4(position, 1.0); vWhere = w.xyz; gl_Position = projectionMatrix * viewMatrix * w; }`,
  fragmentShader: /* glsl */ `
    uniform vec3 uNight; uniform float uTable; varying vec3 vWhere;
    void main() { float on = uTable * smoothstep(5.6, 4.6, abs(vWhere.x)) * smoothstep(1.6, 2.6, vWhere.z) * smoothstep(12.6, 11.4, vWhere.z);
      gl_FragColor = vec4(uNight, mix(clamp(0.72 + 0.03 * vWhere.z, 0.0, 0.93), 0.56, on));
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
  /** One for each server, where the middle of what glows there is, and one over the table. */
  private lights: PointLight[] = [];
  private caps: { box: Group; cap: Group; red: MeshStandardMaterial; halo: ShaderMaterial; down: number }[] = [];
  /** How far each red button is held down, and how much it asks to be pressed. */
  pressed = [0, 0, 0, 0];
  asks = 0;
  readonly table: Table;
  private onTable = { value: 0 };
  private orbs: { from: Vector3; to: Vector3; t: number; long: number; there: () => void }[] = [];
  private orb!: Points;
  private flashes = [0, 0, 0, 0];
  /** One white moment, as a lamp has when it burns out. */
  flash(row: number) {
    this.flashes[row] = 1;
  }
  /** The picture trembles for a moment. */
  shakes = 0;
  private bodies: MeshStandardMaterial[] = [];
  private lamps: MeshBasicMaterial[] = [];
  private leads: ShaderMaterial[] = [];
  private world: ShaderMaterial;
  private far!: Points;
  private air: { scene: Scene; target: WebGLRenderTarget; uniforms: Record<string, { value: unknown }> };
  private back = new Scene();
  private picture: WebGLRenderTarget;
  private sharp: WebGLRenderTarget;
  private print: { scene: Scene; uniforms: { uPicture: { value: unknown }; uSharp: { value: unknown }; uSize: { value: Vector2 }; uDot: { value: number }; uHand: { value: Vector2 }; uLens: { value: number }; uFine: { value: number }; uEdges: { value: number } } };
  /** How far the hand sees through the dots, in pixels of the page; 0 while there is none. */
  lens = 0;
  /** 1: no dots at all. */
  fine = 0;
  private dust: Points;
  private floor: Mesh;
  private hand = new Vector2(0.5, 0.5);
  private sparks: Points;
  private flies = { at: new Float32Array(0), by: new Float32Array(0), left: new Float32Array(0), next: 0 };
  /** One valve that is touched, as row * 8 + number, and how warm the hand has made it. */
  touched = -1;
  private warmth = new Float32Array(SERVERS * CPUS);
  /** How far it was turned by hand. */
  turned = { x: 0, y: 0 };
  private meter = new Group();
  private needle = new Group();
  private page: Mesh;
  private lot = new Group();
  private point = new Group();
  private column: Mesh;
  private targets: Mesh[] = [];
  private raycaster = new Raycaster();
  private lean = new Vector2();
  private leans = new Vector2();
  /** How much of the hand's leaning is taken. */
  leaning = 1;
  private stirs = new Vector2(0.5, 0.5);
  private colours: { [key in keyof Colours]: Color };
  private time = 0;
  private needleAt = 0;
  private size = { w: 1, h: 1 };
  /** Where on the canvas the middle of the picture is, as parts of it, and how large it is drawn: nothing is bent by either. */
  place = { x: 0.5, y: 0.5, zoom: 1 };
  hover = -1;

  constructor(readonly canvas: HTMLCanvasElement, colours: Colours) {
    this.colours = Object.fromEntries(Object.entries(colours).map(([key, value]) => [key, new Color(value)])) as never;
    const touch = matchMedia('(pointer: coarse)').matches;
    this.renderer = new WebGLRenderer({ canvas, antialias: false, powerPreference: 'high-performance' });
    this.renderer.setPixelRatio(Math.min(devicePixelRatio, 1.75));
    this.renderer.setClearColor(this.colours.night);
    const rooms = new PMREMGenerator(this.renderer);
    this.scene.environment = rooms.fromScene(new RoomEnvironment(), 0.04).texture;
    this.scene.environmentIntensity = 0.42;
    rooms.dispose();
    this.scene.add(this.frame);

    const sky = new HemisphereLight(0xcfdcea, 0x140d06, 0.5);
    // One cold light from behind, so that every edge is drawn against the dark.
    const moon = new DirectionalLight(0xd3dde8, 2.4);
    moon.position.set(-9, 13, -7);
    this.scene.add(sky, moon);

    this.builds();
    this.others();
    this.table = new Table(touch);
    this.table.taken = (x, z, side) => this.sparksAt(x, 0.7, z, side ? 46 : 30, 0.9);
    this.frame.add(this.table.group);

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
    place(new InstancedMesh(parts.metal, new MeshStandardMaterial({ color: 0x34373c, roughness: 0.42, metalness: 0.9 }), many));
    this.filaments = place(new InstancedMesh(parts.filament, new MeshBasicMaterial({ toneMapped: false }), many));
    for (let i = 0; i < many; i++) this.filaments.setColorAt(i, new Color(0x333333));
    const glass = new ShaderMaterial({ ...GLASS, uniforms: { uGlow: glow, uRim: { value: new Color(0xb7c6d6) } }, transparent: true, depthWrite: false, premultipliedAlpha: true, blending: 5, blendSrc: 201, blendDst: 205 });
    const shell = place(new InstancedMesh(lit(parts.glass), glass, many));
    shell.renderOrder = 3;
    const halo = place(new InstancedMesh(lit(new PlaneGeometry(2, 2)), new ShaderMaterial({ ...HALO, uniforms: { uGlow: glow, uSize: { value: 2.15 } }, transparent: true, depthWrite: false, blending: AdditiveBlending }), many));
    halo.renderOrder = 4;

    for (let row = 0; row <= SERVERS; row++) {
      const light = new PointLight(new Color(1, 0.42, 0.1), 0, row < SERVERS ? 6.2 : 9, 1.6);
      light.position.set(0, row < SERVERS ? rowY(row) + 0.95 : 1.6, row < SERVERS ? 0.85 : 4.4);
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
    const whole = new Mesh(new RoundedBoxGeometry(1.5, 1.5, 1.1, 4, 0.08), new MeshStandardMaterial({ color: 0xffc478, metalness: 0.2, roughness: 0.3, emissive: 0xff8a1e, emissiveIntensity: 0.55, transparent: true }));
    this.point.add(whole);
    for (const y of [-0.38, 0, 0.38]) {
      const row = new Mesh(new BoxGeometry(1.2, 0.2, 0.04), new MeshBasicMaterial({ color: 0x2a1604, transparent: true }));
      row.position.set(0, y, 0.56);
      this.point.add(row);
    }
    this.column = new Mesh(new PlaneGeometry(0.98, PITCH * SERVERS + 0.2), new MeshBasicMaterial({ color: this.colours.home, transparent: true, opacity: 0, depthWrite: false, blending: AdditiveBlending }));
    this.column.position.set(0, FOOT + (PITCH * SERVERS) / 2 + 0.1, -0.9);
    this.frame.add(this.page, this.lot, this.point, this.column);
    [this.column, this.meter, halo, this.far, ...this.table.light].forEach(bare);
    this.camera.layers.enable(BARE);
    this.world = this.leads.pop()!;

    // The air of the hall, a third as fine as the picture: there is nothing sharp in it.
    const uniforms = { uTime: { value: 0 }, uWide: { value: 1 }, uLamp: { value: Array.from({ length: SERVERS + 1 }, () => new Vector3()) }, uHand: { value: this.hand }, uDrift: { value: new Vector2() } };
    const target = new WebGLRenderTarget(8, 8, { type: HalfFloatType, depthBuffer: false });
    const air = new Scene();
    const sheet = new PlaneGeometry(2, 2);
    const full = (material: ShaderMaterial) => {
      const mesh = new Mesh(sheet, material);
      mesh.frustumCulled = false;
      return mesh;
    };
    air.add(full(new ShaderMaterial({ ...AIR, uniforms, depthTest: false, depthWrite: false })));
    this.air = { scene: air, target, uniforms };
    this.back.add(full(new ShaderMaterial({ ...SHOWN, uniforms: { uAir: { value: target.texture }, uNight: { value: this.colours.night } }, depthTest: false, depthWrite: false })));
    this.picture = new WebGLRenderTarget(8, 8, { type: HalfFloatType, samples: 2 });
    this.sharp = new WebGLRenderTarget(8, 8, { type: HalfFloatType, samples: touch ? 0 : 4 });
    this.print = { scene: new Scene(), uniforms: { uPicture: { value: this.picture.texture }, uSharp: { value: this.picture.texture }, uSize: { value: new Vector2(1, 1) }, uDot: { value: 3 }, uHand: { value: new Vector2(-1, -1) }, uLens: { value: 0 }, uFine: { value: 0 }, uEdges: { value: touch ? 1 : 0 } } };
    this.print.scene.add(full(new ShaderMaterial({ ...PRINT, uniforms: this.print.uniforms, depthTest: false, depthWrite: false, toneMapped: false })));

    const motes = touch ? 160 : 420;
    const dust = new BufferGeometry();
    const spread = (wide: number) => (Math.random() - 0.5) * wide;
    dust.setAttribute('position', new BufferAttribute(Float32Array.from({ length: motes * 3 }, (_, i) => (i % 3 === 1 ? Math.random() * 10 : i % 3 ? spread(13) : spread(17))), 3));
    dust.setAttribute('aSeed', new BufferAttribute(Float32Array.from({ length: motes }, () => Math.random()), 1));
    this.dust = new Points(dust, new ShaderMaterial({ ...DUST, uniforms: { uGlow: { value: new Color(1, 0.55, 0.22) }, uTime: { value: 0 }, uSize: { value: 110 } }, transparent: true, depthWrite: false, blending: AdditiveBlending }));
    this.dust.frustumCulled = false;
    this.scene.add(this.dust);
    const many_ = 260;
    this.flies = { at: new Float32Array(many_ * 3).fill(-99), by: new Float32Array(many_ * 3), left: new Float32Array(many_), next: 0 };
    const sparks = new BufferGeometry();
    sparks.setAttribute('position', new BufferAttribute(this.flies.at, 3));
    sparks.setAttribute('aLeft', new BufferAttribute(this.flies.left, 1));
    this.sparks = new Points(sparks, new ShaderMaterial({ ...SPARK, uniforms: { uPart: { value: 1 } }, transparent: true, depthWrite: false, blending: AdditiveBlending }));
    this.sparks.frustumCulled = false;
    this.scene.add(this.sparks);
    const orbs = new BufferGeometry();
    orbs.setAttribute('position', new BufferAttribute(new Float32Array(12), 3));
    orbs.setAttribute('aLeft', new BufferAttribute(new Float32Array(4), 1));
    this.orb = new Points(orbs, new ShaderMaterial({ ...ORB, uniforms: { uPart: { value: 1 } }, transparent: true, depthWrite: false, depthTest: false, blending: AdditiveBlending }));
    this.orb.frustumCulled = false;
    this.orb.renderOrder = 8;
    this.scene.add(this.orb);
    this.floor = new Mesh(new PlaneGeometry(400, 260), new ShaderMaterial({ ...FLOOR, uniforms: { uNight: { value: this.colours.night }, uTable: this.onTable }, transparent: true }));
    this.floor.rotation.x = -Math.PI / 2;
    this.floor.position.y = -0.1;
    this.renderer.autoClear = false;
  }

  /** The rest of the hall: other frames in the dark, one behind another, each with a few lamps of its own. */
  private others() {
    const places: [number, number, number][] = [];
    for (let deep = 0; deep < 6; deep++) for (const side of [-1, 1]) for (let out = 0; out < 3; out++) places.push([side * (13.5 + out * 13), -7 - deep * 11, side * -0.16]);
    for (let deep = 1; deep < 6; deep++) places.push([0, -9 - deep * 11, 0]);
    const tall = FOOT + PITCH * SERVERS + 0.4;
    const shelves = Array.from({ length: SERVERS }, (_, row) => at(new BoxGeometry(WIDE, HIGH, DEEP), 0, rowY(row), 0));
    const posts = [-1, 1].flatMap((x) => [-1, 1].map((z) => at(new BoxGeometry(0.2, tall, 0.2), x * (WIDE / 2 + 0.17), tall / 2 - 0.1, z)));
    const frames = new InstancedMesh(merged([...shelves, ...posts]), new MeshStandardMaterial({ color: 0x121110, roughness: 0.75, metalness: 0.5, envMapIntensity: 0.35 }), places.length);
    const lamps: number[] = [];
    const seeds: number[] = [];
    places.forEach(([x, z, turn], i) => {
      const matrix = new Matrix4().makeRotationY(turn);
      matrix.setPosition(x, 0, z);
      frames.setMatrixAt(i, matrix);
      for (let row = 0; row < SERVERS; row++)
        for (let cpu = 0; cpu < CPUS; cpu++) {
          // About one in five is lit: they have work of their own.
          if (Math.sin(i * 91.7 + row * 37.3 + cpu * 11.9) < 0.6) continue;
          const lamp = new Vector3(valveX(cpu), rowY(row) + 0.95, 0.3).applyMatrix4(matrix);
          lamps.push(lamp.x, lamp.y, lamp.z);
          seeds.push(Math.abs(Math.sin(i * 7.1 + row * 3.3 + cpu)));
        }
    });
    frames.frustumCulled = false;
    const far = new BufferGeometry();
    far.setAttribute('position', new BufferAttribute(new Float32Array(lamps), 3));
    far.setAttribute('aSeed', new BufferAttribute(new Float32Array(seeds), 1));
    this.far = new Points(far, new ShaderMaterial({ ...FAR, uniforms: { uTime: { value: 0 }, uTall: { value: 900 } }, transparent: true, depthWrite: false, blending: AdditiveBlending }));
    this.far.frustumCulled = false;
    this.frame.add(frames, this.far);
  }

  private builds() {
    const { frame } = this;
    const steel = new MeshStandardMaterial({ color: 0x24282d, roughness: 0.38, metalness: 0.9 });
    const bright = new MeshStandardMaterial({ color: 0xa9b8b4, roughness: 0.3, metalness: 0.9 });
    const tall = FOOT + PITCH * SERVERS + 0.5;
    const posts = [-1, 1].flatMap((x) => [-1, 1].map((z) => at(new BoxGeometry(0.16, tall, 0.16), x * (WIDE / 2 + 0.17), tall / 2 - 0.1, z * (DEEP / 2 - 0.1))));
    const rails = [0, FOOT, tall - 0.2].flatMap((y) => [-1, 1].map((x) => at(new BoxGeometry(0.16, 0.16, DEEP), x * (WIDE / 2 + 0.17), y, 0)));
    const across = [-1, 1].map((z) => at(new BoxGeometry(WIDE + 0.5, 0.12, 0.12), 0, tall - 0.2, z * (DEEP / 2 - 0.1)));
    frame.add(new Mesh(merged([...posts, ...rails, ...across]), steel));

    const body = new RoundedBoxGeometry(WIDE, HIGH, DEEP, 4, 0.07);
    for (let row = 0; row < SERVERS; row++) {
      const y = rowY(row);
      const enamel = new MeshStandardMaterial({ color: row ? this.colours.lender : this.colours.home, roughness: row ? 0.36 : 0.3, metalness: 0.82 });
      this.bodies.push(enamel);
      const chassis = new Mesh(body, enamel);
      chassis.position.y = y;
      // A lamp for power.
      const lamp = new MeshBasicMaterial({ color: this.colours.lit, toneMapped: false });
      this.lamps.push(lamp);
      const bulb = new Mesh(new CylinderGeometry(0.075, 0.075, 0.06, 20), lamp);
      bulb.rotation.x = Math.PI / 2;
      bulb.position.set(-5.18, y, DEEP / 2 + 0.03);
      const target = new Mesh(new BoxGeometry(WIDE + 0.4, PITCH, DEEP + 0.3), new MeshBasicMaterial({ visible: false }));
      target.position.y = y + 0.6;
      target.userData.row = row;
      this.targets.push(target);
      bare(bulb);
      frame.add(chassis, bulb, target);

      if (!row) continue;
      this.caps.push(this.button(row, bright));
      // Its lead, down the side to home and to nobody else.
      const out = 0.42 + row * 0.24;
      const x = WIDE / 2 + 0.05;
      const z = 0.5 - row * 0.42;
      const lead = new CatmullRomCurve3([[x - 0.2, y], [x + out * 0.7, y - 0.05], [x + out, y - 0.55], [x + out, rowY(0) + 0.55], [x + out * 0.7, rowY(0) + 0.05], [x - 0.2, rowY(0)]].map(([px, py]) => new Vector3(px, py, z)), false, 'catmullrom', 0.4);
      const material = new ShaderMaterial({ ...LEAD, uniforms: { uGlow: { value: this.colours.lit.clone().multiplyScalar(1.2) }, uCold: { value: new Color(0x23272c) }, uTime: { value: 0 }, uOn: { value: 1 }, uSpeed: { value: 0.55 }, uMany: { value: row } } });
      this.leads.push(material);
      const tube = new Mesh(new TubeGeometry(lead, 70, 0.05, 8), material);
      bare(tube);
      frame.add(tube);
    }

    // The world is on home's line alone.
    const line = new CatmullRomCurve3([[WIDE / 2 - 0.1, FOOT + 0.3, 0.9], [WIDE / 2 + 0.7, FOOT + 0.1, 1.1], [WIDE / 2 + 1.5, -0.03, 1.7], [WIDE / 2 + 6, -0.05, 2.6], [WIDE / 2 + 20, -0.05, 4]].map(([a, b, c]) => new Vector3(a, b, c)));
    const world = new ShaderMaterial({ ...LEAD, uniforms: { uGlow: { value: this.colours.home.clone() }, uCold: { value: new Color(0x23272c) }, uTime: { value: 0 }, uOn: { value: 1 }, uSpeed: { value: 0.9 }, uMany: { value: 9 } } });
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

  /** What kills: a red cap on a dark box, as on any machine that can hurt somebody. */
  private button(row: number, bright: MeshStandardMaterial) {
    const { x, y, z, r: wide } = BUTTON;
    const box = new Group();
    const housing = new Mesh(new RoundedBoxGeometry(1.62, 1.3, 0.72, 4, 0.1), new MeshStandardMaterial({ color: 0x1d1b1a, roughness: 0.5, metalness: 0.4 }));
    housing.position.z = -0.5;
    const collar = new Mesh(at(new CylinderGeometry(0.5, 0.56, 0.16, 36), 0, 0, 0, [Math.PI / 2, 0, 0]), bright);
    collar.position.z = -0.1;
    const red = new MeshStandardMaterial({ color: 0xc41a12, roughness: 0.32, emissive: 0xff1a0a, emissiveIntensity: 0.3 });
    const dome = new LatheGeometry([[0, 0.34], [0.2, 0.33], [0.4, 0.28], [0.56, 0.18], [wide, 0.05], [0.6, -0.04], [0.42, -0.1], [0.4, -0.3]].map(([px, py]) => new Vector2(px, py)).reverse(), 40);
    const cap = new Group();
    cap.add(new Mesh(dome.rotateX(Math.PI / 2), red));
    const halo = new ShaderMaterial({ ...ROUND, uniforms: { uOn: { value: 0 } }, transparent: true, depthWrite: false, blending: AdditiveBlending });
    const light = new Mesh(new PlaneGeometry(4.4, 4.4), halo);
    light.position.z = 0.1;
    light.renderOrder = 5;
    box.add(housing, collar, cap, light);
    bare(collar);
    bare(light);
    box.position.set(x, rowY(row) + y, z);
    this.frame.add(box);
    return { box, cap, red, halo, down: 0 };
  }

  /** Sparks from a valve: many and downwards where it burns out, a few and upwards where it is lit. */
  bursts(row: number, cpu: number, many: number, up: number) {
    this.sparksAt(valveX(cpu), rowY(row) + HIGH / 2 + 0.7, 0.3, many, up);
  }
  sparksAt(x: number, y: number, z: number, many: number, up: number) {
    const { flies } = this;
    for (let i = 0; i < many; i++) {
      const n = flies.next++ % flies.left.length;
      const round = Math.random() * 6.283;
      const fast = 0.8 + Math.random() * 3.4;
      flies.at.set([x + Math.cos(round) * 0.2, y, z], n * 3);
      flies.by.set([Math.cos(round) * fast, up * (1 + Math.random() * 2.5) + Math.random() * 2, Math.abs(Math.sin(round)) * fast * 0.8], n * 3);
      flies.left[n] = 0.6 + Math.random() * 0.4;
    }
  }
  /** A light that goes from one valve to another, in front of the machine, and says when it is there. */
  flyTo(from: [row: number, cpu: number], to: [row: number, cpu: number], long: number, there: () => void) {
    const at = ([row, cpu]: [number, number]) => new Vector3(valveX(cpu), rowY(row) + HIGH / 2 + 0.6, 0.3);
    this.orbs.push({ from: at(from), to: at(to), t: 0, long, there });
  }
  private orbsOn(dt: number) {
    const at = this.orb.geometry.attributes.position as BufferAttribute;
    const left = this.orb.geometry.attributes.aLeft as BufferAttribute;
    for (let i = 0; i < 4; i++) left.setX(i, 0);
    this.orbs.forEach((one, i) => {
      one.t += dt / one.long;
      const t = Math.min(1, one.t);
      const s = t * t * (3 - 2 * t);
      const [x, y, z] = [one.from.x + (one.to.x - one.from.x) * s + Math.sin(Math.PI * s) * 0.5, one.from.y + (one.to.y - one.from.y) * s, one.from.z + Math.sin(Math.PI * s) * 2.6];
      if (i < 4) {
        at.setXYZ(i, x, y, z);
        left.setX(i, 1);
      }
      if (Math.random() < dt * 90) this.sparksAt(x, y, z, 1, 0);
    });
    for (const one of this.orbs.filter(({ t }) => t >= 1)) one.there();
    this.orbs = this.orbs.filter(({ t }) => t < 1);
    at.needsUpdate = left.needsUpdate = true;
  }
  private fliesOn(dt: number) {
    const { at, by, left } = this.flies;
    for (let n = 0; n < left.length; n++) {
      if (left[n]! <= 0) continue;
      left[n] = Math.max(0, left[n]! - dt * 0.75);
      by[n * 3 + 1]! -= 9 * dt;
      for (const axis of [0, 1, 2]) at[n * 3 + axis]! += by[n * 3 + axis]! * dt;
      // The floor is hard.
      if (at[n * 3 + 1]! < -0.05 && by[n * 3 + 1]! < 0) by[n * 3 + 1]! *= -0.42;
    }
    this.sparks.geometry.attributes.position!.needsUpdate = true;
    this.sparks.geometry.attributes.aLeft!.needsUpdate = true;
  }
  /** The valve that is nearest to a point of the canvas, in pixels, or -1. */
  valveAt(x: number, y: number) {
    let [best, near] = [-1, 1e9];
    const reach = Math.max(16, this.scale(this.camera.position.length()) * 0.75);
    for (let row = 0; row < SERVERS; row++)
      for (let cpu = 0; cpu < CPUS; cpu++) {
        this.seen.set(valveX(cpu), rowY(row) + HIGH / 2 + 0.75, 0.12).project(this.camera);
        const d = Math.hypot(((this.seen.x + 1) / 2) * this.size.w - x, (((1 - this.seen.y) / 2) * this.size.h - y) * 0.8);
        if (d < near) [best, near] = [row * CPUS + cpu, d];
      }
    return near < reach ? best : -1;
  }

  /** Where the words are: the name of each server and the number of each valve, in pixels of the canvas. */
  words(say: (row: number, cpu: number, x: number, y: number) => void) {
    const at = (x: number, y: number) => {
      this.seen.set(x, y, DEEP / 2 + 0.02).applyMatrix4(this.frame.matrixWorld).project(this.camera);
      return [((this.seen.x + 1) / 2) * this.size.w, ((1 - this.seen.y) / 2) * this.size.h] as const;
    };
    for (let row = 0; row < SERVERS; row++) {
      say(row, -1, ...at(INSTRUMENT, rowY(row)));
      for (let cpu = 0; cpu < CPUS; cpu++) say(row, cpu, ...at(valveX(cpu), rowY(row)));
    }
  }

  resize(w: number, h: number) {
    this.size = { w, h };
    this.renderer.setSize(w, h, false);
    this.camera.aspect = w / h;
    this.air.target.setSize(Math.ceil(w / 3), Math.ceil(h / 3));
    const ratio = this.renderer.getPixelRatio();
    this.picture.setSize(Math.ceil((w * ratio) / 2), Math.ceil((h * ratio) / 2));
    this.sharp.setSize(Math.ceil(w * ratio), Math.ceil(h * ratio));
    this.places();
  }
  /** How many pixels one unit of the machine takes at this distance. */
  scale(far: number) {
    return (this.size.h / (2 * far * Math.tan((this.camera.fov * Math.PI) / 360))) * this.place.zoom;
  }
  /** The camera looks at the machine's own middle; the picture is moved, not the machine, so nothing is bent. */
  places() {
    const { w, h } = this.size;
    this.camera.zoom = this.place.zoom;
    this.camera.setViewOffset(w, h, (0.5 - this.place.x) * w, (0.5 - this.place.y) * h, w, h);
  }

  /** The row under a point of the canvas, in parts of its size. */
  under(x: number, y: number) {
    this.raycaster.setFromCamera(new Vector2(x * 2 - 1, 1 - y * 2), this.camera);
    return (this.raycaster.intersectObjects(this.targets)[0]?.object.userData.row as number | undefined) ?? -1;
  }
  /** Where what stands on a square is pressed. */
  placeOf(square: string) {
    const [x, z] = squareAt(square);
    this.seen.set(x, 0.4, z);
    return this.onCanvas();
  }
  /** Of these squares of the board the one that is nearest to a point of the canvas, if a finger there can mean it. */
  squareNear(x: number, y: number, squares: string[]) {
    let [best, near]: [string | null, number] = [null, Math.max(26, this.scale(this.camera.position.length()) * 0.75)];
    for (const square of squares) {
      const at = this.placeOf(square);
      const d = Math.hypot(at.x - x, at.y - y);
      if (d < near) [best, near] = [square, d];
    }
    return best;
  }
  leansTo(x: number, y: number) {
    this.stirs.set((x + 1) / 2, (1 - y) / 2);
    this.leans.set(x, y);
  }

  /** Where something is on the canvas, in pixels. */
  private seen = new Vector3();
  where(tag: Tag) {
    this.seen.copy(this[tag].position);
    this.seen.y += tag === 'point' ? 1.05 : 0.75;
    return this.onCanvas();
  }
  /** The middle of a red button. */
  buttonAt(row: number) {
    this.seen.copy(this.caps[row - 1]!.box.position);
    this.seen.z += 0.25;
    return this.onCanvas();
  }
  private onCanvas() {
    this.seen.applyMatrix4(this.frame.matrixWorld).project(this.camera);
    return { x: ((this.seen.x + 1) / 2) * this.size.w, y: ((1 - this.seen.y) / 2) * this.size.h };
  }

  draw(pose: Pose, dt: number) {
    const { colours, time } = this;
    this.time += dt;
    this.fliesOn(dt);
    for (let row = 0; row < SERVERS; row++) {
      const on = pose.power[row]!;
      this.lamps[row]!.color.copy(colours.lit).multiplyScalar(0.12 + 1.3 * on);
      const isHome = Math.max(0, 1 - Math.abs(pose.home - row));
      const body = this.bodies[row]!;
      body.color.copy(colours.lender).lerp(colours.home, isHome).multiplyScalar((0.42 + 0.58 * on) * (this.hover === row ? 1.22 : 1));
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
    for (let row = 0; row < SERVERS; row++) {
      let [across, sum] = [0, 0];
      for (let cpu = 0; cpu < CPUS; cpu++) {
        const i = row * CPUS + cpu;
        const ember = row === 0 ? pose.ember[cpu]! * 0.13 : 0;
        const breath = 1 + 0.045 * Math.sin(time * 7 + i * 2.4) + 0.03 * Math.sin(time * 17 + i);
        // A hand warms a cold valve a little, for as long as it is there.
        const wants = i === this.touched ? 0.42 : 0;
        this.warmth[i]! += (wants - this.warmth[i]!) * (1 - Math.exp(-dt * (wants ? 16 : 3.5)));
        const now = Math.max(pose.lit[row]![cpu]! + this.warmth[i]! * 0.5, ember, pose.power[row]! > 0.5 ? this.warmth[i]! : 0) * breath;
        lit[i] = now;
        // From cold wire through red to amber, as a filament does.
        colour.setRGB(0.16 + 2.4 * now, 0.17 + 1.5 * now * now, 0.17 + 0.62 * now * now * now);
        this.filaments.setColorAt(i, colour);
        across += now * valveX(cpu);
        sum += now;
      }
      const light = this.lights[row]!;
      const flash = (this.flashes[row]! *= Math.exp(-dt * 7));
      light.intensity = Math.min(4, sum) * 6 + flash * 130;
      if (sum > 0.01) light.position.x += (across / sum - light.position.x) * (1 - Math.exp(-dt * 9));
    }
    this.lights[SERVERS]!.intensity = pose.table * 5;
    this.onTable.value = pose.table;
    this.table.draw(pose.table, dt);
    this.orbsOn(dt);
    this.caps.forEach((one, i) => {
      const row = i + 1;
      const on = pose.power[row]!;
      one.down += (this.pressed[row]! - one.down) * (1 - Math.exp(-dt * (this.pressed[row]! > one.down ? 34 : 7)));
      one.cap.position.z = -0.24 * one.down;
      const asks = this.asks * on * (0.55 + 0.45 * Math.sin(time * 2.6 - row * 0.9)) + (this.hover === row ? 0.8 * on : 0);
      one.red.emissiveIntensity = (0.16 + 0.5 * asks) * on * (1 - 0.6 * one.down);
      one.red.color.setRGB(0.55 * (0.3 + 0.7 * on), 0.012, 0.008);
      one.halo.uniforms.uOn!.value = (0.1 + 0.34 * asks) * on * pose.buttons;
      const there = pose.buttons;
      one.box.visible = there > 0.01;
      one.box.scale.setScalar(0.001 + there);
    });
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
    // A point goes to the pool, which is no part of this frame: it lies on the floor before it, and another server takes it up from there.
    const { at: gone, from: of, to, show: there } = pose.point;
    this.point.visible = there > 0.01;
    if (this.point.visible) {
      const [row, t] = gone < 1 ? [of, gone] : [to, 2 - gone];
      const out = t * t * (3 - 2 * t);
      this.point.position.set(-0.4 + out * 2.4, rowY(row) + 0.95 + (0.72 - rowY(row) - 0.95) * out + Math.sin(Math.PI * out) * 0.9, 2.1 + out * 4.4);
      this.point.rotation.y = -0.45 * out;
      this.point.scale.setScalar(0.7 + 0.3 * there);
      this.point.traverse((one) => {
        if (one instanceof Mesh) (one.material as MeshBasicMaterial).opacity = there;
      });
    }
    const beam = this.column.material as MeshBasicMaterial;
    beam.opacity += ((pose.column < 0 ? 0 : 0.2) - beam.opacity) * (1 - Math.exp(-dt * 12));
    if (pose.column >= 0) this.column.position.x = valveX(pose.column);

    this.lean.lerp(this.leans, 1 - Math.exp(-dt * 4));
    const { turn, rise, far, x, y, z } = pose.view;
    const a = turn + this.lean.x * 0.07 * this.leaning + this.turned.x;
    const b = Math.min(1.1, Math.max(0.02, rise + this.lean.y * 0.035 * this.leaning + this.turned.y));
    this.shakes *= Math.exp(-dt * 6);
    const shake = this.shakes * 0.09;
    const [sx, sy] = [shake * Math.sin(time * 71), shake * Math.sin(time * 83 + 1)];
    this.camera.position.set(x + Math.sin(a) * Math.cos(b) * far + sx, y + Math.sin(b) * far + sy, z + Math.cos(a) * Math.cos(b) * far);
    this.camera.lookAt(x + sx, y + sy, z);
    this.paints(dt);
  }

  private paints(dt: number) {
    const { renderer, air, camera } = this;
    camera.updateMatrixWorld();
    air.uniforms.uTime!.value = this.time;
    air.uniforms.uWide!.value = this.size.w / this.size.h;
    // The air moves the other way when the camera goes round.
    (air.uniforms.uDrift!.value as Vector2).set(camera.position.x * 0.06, camera.position.y * 0.05);
    this.hand.lerp(this.stirs, 1 - Math.exp(-dt * 9));
    const lamps = air.uniforms.uLamp!.value as Vector3[];
    this.lights.forEach((light, row) => {
      const { intensity } = light;
      light.getWorldPosition(this.seen).project(camera);
      lamps[row]!.set((this.seen.x + 1) / 2, (this.seen.y + 1) / 2, intensity / (row < SERVERS ? 9 : 16));
    });
    (this.dust.material as ShaderMaterial).uniforms.uTime!.value = this.time;
    (this.far.material as ShaderMaterial).uniforms.uTime!.value = this.time;

    renderer.setRenderTarget(air.target);
    renderer.render(air.scene, camera);
    const { uniforms: print } = this.print;
    const whole = this.fine > 0.01;
    // Of each dot one point is seen, so the picture is made half as fine. Through the hand's lens one sees the glass
    // itself: that round piece is made again, as fine as the screen is.
    if (!whole) this.renders(this.picture, 0.5);
    const lens = print.uLens.value;
    if (whole || lens > 2) {
      const { sharp } = this;
      if (!whole) {
        sharp.scissorTest = true;
        const [x, y] = [this.hand.x * sharp.width, this.hand.y * sharp.height];
        const left = Math.max(0, Math.floor(x - lens));
        const low = Math.max(0, Math.floor(y - lens));
        sharp.scissor.set(left, low, Math.max(1, Math.min(sharp.width - left, Math.ceil(lens * 2))), Math.max(1, Math.min(sharp.height - low, Math.ceil(lens * 2))));
      } else sharp.scissorTest = false;
      this.renders(sharp, 1);
    }
    print.uPicture.value = (whole ? this.sharp : this.picture).texture;
    print.uSharp.value = this.sharp.texture;
    renderer.setRenderTarget(null);
    const ratio = renderer.getPixelRatio();
    print.uSize.value.set(this.size.w * ratio, this.size.h * ratio);
    print.uDot.value = Math.max(1, Math.round(2 * ratio));
    print.uHand.value.copy(this.hand);
    print.uLens.value += (this.lens * ratio - print.uLens.value) * (1 - Math.exp(-dt * 6));
    print.uFine.value = this.fine;
    renderer.render(this.print.scene, camera);
  }

  /** The hall into one picture. `part`: how fine that is against the screen. */
  private renders(target: WebGLRenderTarget, part: number) {
    const { renderer, camera, frame, floor } = this;
    const ratio = renderer.getPixelRatio() * part;
    (this.dust.material as ShaderMaterial).uniforms.uSize!.value = 110 * ratio;
    (this.sparks.material as ShaderMaterial).uniforms.uPart!.value = ratio;
    (this.orb.material as ShaderMaterial).uniforms.uPart!.value = ratio * this.size.h * 0.2 * Math.min(1, this.place.zoom);
    (this.far.material as ShaderMaterial).uniforms.uTall!.value = this.size.h * ratio;
    renderer.setRenderTarget(target);
    renderer.clear();
    renderer.render(this.back, camera);
    // First as the floor shows it, upside down, then the floor over it, then as it is.
    frame.scale.y = -1;
    frame.position.y = -0.24;
    this.dust.visible = this.sparks.visible = this.orb.visible = false;
    // What is small, or only light, is not missed in the floor.
    camera.layers.disable(BARE);
    renderer.render(this.scene, camera);
    camera.layers.enable(BARE);
    frame.scale.y = 1;
    frame.position.y = 0;
    renderer.clearDepth();
    renderer.render(floor, camera);
    renderer.clearDepth();
    this.dust.visible = this.sparks.visible = true;
    this.orb.visible = this.orbs.length > 0;
    renderer.render(this.scene, camera);
  }

  /** Whether each point is still seen four times. */
  get isLavish() {
    return this.sharp.samples > 0;
  }
  /** A slow screen gets softer edges first, and then fewer pixels, rather than fewer pictures. */
  coarser() {
    if (this.isLavish) {
      this.sharp.samples = 0;
      this.sharp.dispose();
      this.print.uniforms.uEdges.value = 1;
      return true;
    }
    const now = this.renderer.getPixelRatio();
    if (now <= 0.8) return false;
    this.renderer.setPixelRatio(Math.max(0.8, now * 0.78));
    this.resize(this.size.w, this.size.h);
    return true;
  }
  close() {
    this.scene.traverse((one) => {
      if (one instanceof Mesh) {
        one.geometry.dispose();
        for (const material of [one.material].flat()) material.dispose();
      }
    });
    this.table.close();
    this.scene.environment?.dispose();
    this.air.target.dispose();
    this.picture.dispose();
    this.sharp.dispose();
    this.renderer.dispose();
  }
}
