// The chess table between the visitor and the machine. Its pieces are of glass as the valves are: the machine's have a
// lamp in their foot, the visitor's are clear. What each of its engines looks at is an arc of light over the board.
import {
  AdditiveBlending,
  BoxGeometry,
  type BufferGeometry,
  Color,
  DataTexture,
  DynamicDrawUsage,
  ExtrudeGeometry,
  FloatType,
  Group,
  InstancedBufferAttribute,
  InstancedBufferGeometry,
  InstancedMesh,
  LatheGeometry,
  LinearFilter,
  Matrix4,
  Mesh,
  NearestFilter,
  PlaneGeometry,
  Quaternion,
  RGBAFormat,
  ShaderMaterial,
  Shape,
  Vector2,
  Vector3,
} from 'three';
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js';

import { after, type Board, boardAt } from '../kill/board';
import { SQUARE, squareAt, TABLE_Z } from './size';

const KINDS = ['p', 'n', 'b', 'r', 'q', 'k'] as const;
type Kind = (typeof KINDS)[number];
/** So many of one kind at the most, of both sides together. */
const MOST = 16;
const THOUGHTS = 8;
/** How long a piece is on its way, in seconds. */
const TRIP = 0.62;

const flat = (parts: BufferGeometry[]) =>
  mergeGeometries(
    parts.map((part) => {
      const one = part.index ? part.toNonIndexed() : part;
      one.deleteAttribute('uv');
      return one;
    }),
  )!;
/** Turned on a lathe: radius and height, from the foot up. */
const turned = (outline: [number, number][]) => new LatheGeometry([[0, 0], [0.4, 0], [0.43, 0.06], [0.4, 0.14], [0.3, 0.2], ...outline].map(([x, y]) => new Vector2(x, y)), 26);

function shapes(): Record<Kind, BufferGeometry> {
  const head = new Shape();
  head.moveTo(-0.24, 0);
  head.bezierCurveTo(-0.3, 0.3, -0.16, 0.42, 0.02, 0.5);
  head.bezierCurveTo(0.04, 0.44, -0.06, 0.4, -0.16, 0.42);
  head.lineTo(-0.42, 0.34);
  head.lineTo(-0.5, 0.5);
  head.bezierCurveTo(-0.42, 0.72, -0.26, 0.84, -0.16, 0.98);
  head.lineTo(-0.12, 1.16);
  head.lineTo(0.0, 1.0);
  head.bezierCurveTo(0.3, 0.9, 0.42, 0.5, 0.28, 0);
  head.closePath();
  const neck = new ExtrudeGeometry(head, { depth: 0.2, bevelEnabled: true, bevelSize: 0.07, bevelThickness: 0.08, bevelSegments: 3, curveSegments: 10 }).translate(0.03, 0.27, -0.1);
  return {
    p: turned([[0.17, 0.4], [0.13, 0.6], [0.25, 0.66], [0.15, 0.71], [0.22, 0.8], [0.255, 0.93], [0.22, 1.05], [0.12, 1.14], [0, 1.17]]),
    r: turned([[0.24, 0.45], [0.21, 0.82], [0.31, 0.92], [0.335, 1.24], [0.24, 1.24], [0.23, 1.12], [0, 1.1]]),
    n: flat([turned([[0.3, 0.24], [0.26, 0.3], [0, 0.32]]), neck]),
    b: turned([[0.18, 0.45], [0.14, 0.86], [0.28, 0.93], [0.16, 0.99], [0.22, 1.12], [0.245, 1.25], [0.18, 1.43], [0.07, 1.54], [0.09, 1.6], [0.05, 1.68], [0, 1.69]]),
    q: turned([[0.2, 0.5], [0.15, 1.1], [0.3, 1.18], [0.17, 1.26], [0.24, 1.48], [0.36, 1.74], [0.24, 1.7], [0.14, 1.76], [0.11, 1.84], [0.06, 1.92], [0, 1.94]]),
    k: flat([turned([[0.21, 0.5], [0.165, 1.2], [0.31, 1.28], [0.18, 1.36], [0.27, 1.62], [0.29, 1.76], [0.15, 1.84], [0, 1.86]]), new BoxGeometry(0.1, 0.36, 0.1).translate(0, 2.02, 0), new BoxGeometry(0.28, 0.1, 0.1).translate(0, 2.05, 0)]),
  };
}

const PIECE = {
  vertexShader: /* glsl */ `
    attribute float aLit; attribute float aSide; uniform float uShow;
    varying float vLit; varying float vSide; varying vec3 vN; varying vec3 vV; varying float vY;
    void main() {
      vec4 world = modelMatrix * instanceMatrix * vec4(position, 1.0);
      world.y -= (1.0 - uShow) * 2.3;
      vN = normalize(mat3(modelMatrix * instanceMatrix) * normal);
      vV = normalize(cameraPosition - world.xyz);
      vLit = aLit; vSide = aSide; vY = position.y;
      gl_Position = projectionMatrix * viewMatrix * world;
    }`,
  fragmentShader: /* glsl */ `
    uniform float uShow; varying float vLit; varying float vSide; varying vec3 vN; varying vec3 vV; varying float vY;
    // What is round the table, as glass bends it: the lamps of the machine in rows behind it, two long windows, and the dark.
    vec3 hall(vec3 d) {
      float rows = pow(0.5 + 0.5 * sin(d.y * 17.0 + 1.0), 5.0) * smoothstep(0.0, 0.5, -d.z) * smoothstep(0.95, 0.15, abs(d.x)) * smoothstep(-0.35, 0.05, d.y);
      float left = smoothstep(0.2, 0.04, abs(d.x + 0.58)) * smoothstep(0.85, 0.15, abs(d.y - 0.25)) * step(-0.3, d.z);
      float right = smoothstep(0.08, 0.01, abs(d.x - 0.76)) * smoothstep(0.7, 0.2, abs(d.y - 0.1)) * 0.6;
      return vec3(1.0, 0.44, 0.1) * rows * 0.9 + vec3(0.85, 0.93, 1.0) * (left + right) * 0.62 + vec3(0.02, 0.026, 0.032) * (1.0 + d.y);
    }
    void main() {
      vec3 n = normalize(vN); vec3 v = normalize(vV);
      float face = clamp(dot(n, v), 0.0, 1.0);
      float edge = pow(1.0 - face, 2.6);
      vec3 back = hall(reflect(-v, n));
      vec3 through = hall(refract(-v, n, 0.72));
      // The lamp is in the foot: the lower, the hotter. Where one looks through the middle there is more glass alight.
      float deep = exp(-max(0.0, vY - 0.1) * 1.55);
      float body = 0.25 + 0.75 * face;
      vec3 hot = mix(vec3(0.3, 0.06, 0.004), vec3(1.35, 0.46, 0.05), pow(deep * body, 1.15)) * (0.1 + 1.15 * vLit);
      hot += vec3(2.2, 1.35, 0.5) * smoothstep(0.17, 0.0, abs(vY - 0.17)) * face * vLit * 0.6;
      hot += vec3(1.0, 0.5, 0.14) * edge * (0.25 + 0.85 * vLit) + through * 0.25 + back * 0.55;
      vec3 cold = through * (0.5 + 0.5 * vLit) + back * 0.8 + vec3(0.9, 1.02, 1.12) * edge * (0.15 + 0.95 * vLit) + vec3(0.3, 0.36, 0.41) * (0.25 + 0.75 * deep) * face * vLit * 0.62;
      float cover = mix(0.5 + 0.5 * edge, 0.97, vSide);
      gl_FragColor = vec4(mix(cold, hot, vSide) * smoothstep(0.0, 0.5, uShow), cover);
      #include <colorspace_fragment>
    }`,
};
const GROUND = {
  vertexShader: /* glsl */ `varying vec2 vAt; void main() { vAt = uv * 8.4 - 0.2; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }`,
  fragmentShader: /* glsl */ `
    uniform sampler2D uHeat; uniform sampler2D uSoft; uniform float uShow; uniform float uTime; uniform vec3 uWave; varying vec2 vAt;
    void main() {
      vec2 cell = floor(vAt); vec2 in_ = fract(vAt) - 0.5;
      bool out_ = vAt.x < 0.0 || vAt.y < 0.0 || vAt.x > 8.0 || vAt.y > 8.0;
      vec2 at = (cell + 0.5) / 8.0;
      vec4 heat = out_ ? vec4(0.0) : texture2D(uHeat, at);
      float light = mod(cell.x + cell.y, 2.0);
      float d = max(abs(in_.x), abs(in_.y));
      vec3 colour = light > 0.5 ? vec3(0.085, 0.072, 0.058) : vec3(0.012, 0.011, 0.01);
      float cover = light > 0.5 ? 0.9 : 0.66;
      // What a lamp throws on the squares round it.
      vec3 glow = texture2D(uSoft, vAt / 8.0).rgb;
      colour += glow * (0.3 + 0.9 * light) * (out_ ? 0.0 : 1.0);
      // The square that a move was made from, and the one it went to.
      float rim = smoothstep(0.34, 0.5, d) * smoothstep(0.5, 0.47, d);
      colour += vec3(1.0, 0.42, 0.06) * heat.r * (0.34 + rim * 1.5);
      colour += vec3(1.0, 0.07, 0.03) * heat.g * (0.3 + rim * 1.2);
      // Where its engines look.
      float ring = smoothstep(0.07, 0.0, abs(length(in_) - 0.34 + 0.03 * sin(uTime * 5.0 + cell.x * 2.0 + cell.y)));
      colour += vec3(1.0, 0.5, 0.12) * heat.b * ring * 0.8;
      float line = smoothstep(0.485, 0.5, d);
      colour += vec3(0.16, 0.115, 0.07) * line;
      // The mate goes over the board once.
      float far = distance(vAt, uWave.xy) - uWave.z;
      colour += vec3(1.0, 0.45, 0.08) * smoothstep(0.9, 0.0, abs(far)) * step(0.01, uWave.z) * smoothstep(13.0, 3.0, uWave.z) * 0.8;
      if (out_) { float b = min(min(vAt.x + 0.2, 8.2 - vAt.x), min(vAt.y + 0.2, 8.2 - vAt.y)) / 0.2; colour = vec3(0.07, 0.06, 0.05) + vec3(1.0, 0.44, 0.09) * smoothstep(0.35, 0.0, abs(b - 0.86)) * 0.5; cover = 0.96; }
      gl_FragColor = vec4(colour, cover * uShow);
      #include <colorspace_fragment>
    }`,
};
/** A thought: from the piece that would go to where it would go. */
const THOUGHT = {
  vertexShader: /* glsl */ `
    attribute vec4 aWay; attribute float aHeat; attribute float aSeed; uniform float uWide; varying vec2 vAt; varying float vHeat; varying float vSeed; varying float vLong;
    vec3 way(float u) {
      float long_ = distance(aWay.xy, aWay.zw);
      vec2 p = mix(aWay.xy, aWay.zw, u);
      return vec3(p.x, 0.5 + (0.75 + long_ * 0.24) * 4.0 * u * (1.0 - u) - 0.42 * u, p.y);
    }
    void main() {
      float u = position.x + 0.5;
      vec4 here = viewMatrix * modelMatrix * vec4(way(u), 1.0);
      vec4 next = viewMatrix * modelMatrix * vec4(way(u + 0.02), 1.0);
      vec2 along = normalize(next.xy - here.xy + vec2(1e-5));
      here.xy += vec2(-along.y, along.x) * position.y * uWide;
      vAt = vec2(u, position.y * 2.0); vHeat = aHeat; vSeed = aSeed; vLong = distance(aWay.xy, aWay.zw);
      gl_Position = projectionMatrix * here;
    }`,
  fragmentShader: /* glsl */ `
    uniform float uTime; varying vec2 vAt; varying float vHeat; varying float vSeed; varying float vLong;
    void main() {
      float core = smoothstep(0.24, 0.0, abs(vAt.y)); float soft = pow(max(0.0, 1.0 - abs(vAt.y)), 2.5);
      float run = fract(vAt.x * (0.5 + vLong * 0.14) - uTime * 1.1 + vSeed);
      float pulse = smoothstep(0.55, 0.97, run) * smoothstep(1.0, 0.97, run);
      float ends = smoothstep(0.0, 0.06, vAt.x) * smoothstep(1.0, 0.96, vAt.x);
      vec3 colour = vec3(1.0, 0.36, 0.05) * soft * 0.34 + vec3(1.0, 0.62, 0.22) * core * (0.36 + 1.9 * pulse) + vec3(1.0, 0.4, 0.06) * soft * pulse;
      gl_FragColor = vec4(colour * vHeat * ends, 1.0);
      #include <colorspace_fragment>
    }`,
};

type Piece = { kind: Kind; side: 0 | 1; square: string; x: number; z: number; y: number; lit: number; wants: number; fall: number; gone: boolean; up: number; lifted: number; way: { x0: number; z0: number; x1: number; z1: number; t: number; high: number } | null };

export class Table {
  readonly group = new Group();
  /** What of it is only light. */
  readonly light: Mesh[];
  private meshes = new Map<Kind, { mesh: InstancedMesh; lit: InstancedBufferAttribute; side: InstancedBufferAttribute }>();
  private pieces: Piece[] = [];
  private show = { value: 0 };
  private time = { value: 0 };
  private heat = new Float32Array(64 * 4);
  private heatMap = new DataTexture(this.heat, 8, 8, RGBAFormat, FloatType);
  private soft = new Uint8Array(24 * 24 * 4);
  private softMap = new DataTexture(this.soft, 24, 24, RGBAFormat);
  private wave = new Vector3();
  private waves = -1;
  private ways = new InstancedBufferAttribute(new Float32Array(THOUGHTS * 4), 4);
  private hot = new InstancedBufferAttribute(new Float32Array(THOUGHTS), 1);
  private thought: { move: string; heat: number; wants: number }[] = Array.from({ length: THOUGHTS }, () => ({ move: '', heat: 0, wants: 0 }));
  private many = -1;
  private name = '';
  private board: Board = {};
  private over = false;
  private may: string[] = [];
  /** Told when a piece is taken, and where; and when one lands. */
  taken: (x: number, z: number, side: 0 | 1) => void = () => {};
  lands: () => void = () => {};

  constructor(touch: boolean) {
    const glass = new ShaderMaterial({ ...PIECE, uniforms: { uShow: this.show }, transparent: true, premultipliedAlpha: false });
    const geometries = shapes();
    for (const kind of KINDS) {
      const geometry = geometries[kind];
      const lit = new InstancedBufferAttribute(new Float32Array(MOST), 1);
      const side = new InstancedBufferAttribute(new Float32Array(MOST), 1);
      lit.setUsage(DynamicDrawUsage);
      geometry.setAttribute('aLit', lit).setAttribute('aSide', side);
      const mesh = new InstancedMesh(geometry, glass, MOST);
      mesh.count = 0;
      mesh.frustumCulled = false;
      mesh.renderOrder = 2;
      this.meshes.set(kind, { mesh, lit, side });
      this.group.add(mesh);
    }
    this.heatMap.magFilter = this.heatMap.minFilter = NearestFilter;
    this.softMap.magFilter = this.softMap.minFilter = LinearFilter;
    const ground = new Mesh(new PlaneGeometry(SQUARE * 8.4, SQUARE * 8.4), new ShaderMaterial({ ...GROUND, uniforms: { uHeat: { value: this.heatMap }, uSoft: { value: this.softMap }, uShow: this.show, uTime: this.time, uWave: { value: this.wave } }, transparent: true }));
    ground.rotation.x = -Math.PI / 2;
    ground.position.set(0, 0.01, TABLE_Z + SQUARE * 4);
    this.group.add(ground);

    const ribbon = new PlaneGeometry(1, 1, touch ? 20 : 36, 1);
    const many = new InstancedBufferGeometry();
    many.index = ribbon.index;
    many.attributes.position = ribbon.attributes.position!;
    many.instanceCount = THOUGHTS;
    many.setAttribute('aWay', this.ways).setAttribute('aHeat', this.hot).setAttribute('aSeed', new InstancedBufferAttribute(Float32Array.from({ length: THOUGHTS }, (_, i) => (i * 0.618) % 1), 1));
    const arcs = new Mesh(many, new ShaderMaterial({ ...THOUGHT, uniforms: { uTime: this.time, uWide: { value: 0.42 } }, transparent: true, depthWrite: false, depthTest: false, blending: AdditiveBlending }));
    arcs.frustumCulled = false;
    arcs.renderOrder = 6;
    this.group.add(arcs);
    this.light = [arcs];
  }

  private lay(board: Board) {
    this.board = board;
    this.pieces = Object.entries(board).map(([square, letter]) => {
      const [x, z] = squareAt(square);
      const side = letter === letter.toLowerCase() ? 1 : 0;
      return { kind: letter.toLowerCase() as Kind, side, square, x, z, y: 0, lit: side ? 0.62 : 0.8, wants: side ? 0.62 : 0.8, fall: 0, gone: false, up: 0, lifted: 0, way: null };
    });
  }

  /** The game stands after so many of its moves. One more than before is a move that is seen; anything else is laid out anew. */
  stands(moves: string[], many: number, name = '') {
    if (many === this.many && name === this.name) return;
    const next = many === this.many + 1 && name === this.name;
    this.name = name;
    this.many = many;
    this.over = false;
    this.waves = -1;
    this.wave.z = 0;
    const move = moves[many - 1];
    if (!next || !move) this.lay(boardAt(moves, many));
    else {
      const [from, to] = [move.slice(0, 2), move.slice(2, 4)];
      for (const one of this.pieces) if (one.square === to && !one.gone) one.gone = true;
      const before = this.board;
      this.board = after(before, move);
      this.sends(from, to, 1);
      // A king that castles takes its rook along.
      for (const [square, letter] of Object.entries(this.board)) if (square !== to && before[square] !== letter) this.sends(Object.keys(before).find((one) => one !== from && before[one] === letter && !this.board[one])!, square, 0.4);
    }
    for (let i = 0; i < 64; i++) this.heat[i * 4] = this.heat[i * 4 + 1] = 0;
    if (move) for (const square of [move.slice(0, 2), move.slice(2, 4)]) this.warm(square, 0, 1);
  }
  private sends(from: string, to: string, high: number) {
    const piece = this.pieces.find((one) => one.square === from && !one.gone);
    if (!piece) return;
    const [x1, z1] = squareAt(to);
    piece.way = { x0: piece.x, z0: piece.z, x1, z1, t: 0, high: high * (1 + Math.hypot(x1 - piece.x, z1 - piece.z) * 0.16) };
    piece.square = to;
    piece.wants = piece.side ? 1.15 : 1;
  }
  private warm(square: string, channel: number, heat: number) {
    this.heat[((Number(square[1]) - 1) * 8 + square.charCodeAt(0) - 97) * 4 + channel] = heat;
  }

  /** The game is over: the king of this side has lost. */
  mate(loses: 0 | 1 = 0) {
    if (this.over) return;
    this.over = true;
    const king = this.pieces.find((one) => one.kind === 'k' && one.side === loses);
    if (!king) return;
    king.wants = 0.04;
    king.fall = 0.0001;
    this.warm(king.square, 1, 1);
    this.wave.set(king.x / SQUARE + 4, 8 - (king.z - TABLE_Z) / SQUARE, 0);
    this.waves = 0;
  }

  /** The piece that the visitor has taken up, and where it may be put down. */
  picks(square: string | null, to: string[]) {
    for (const one of this.pieces) one.up = !!square && one.square === square && !one.side ? 1 : 0;
    this.may = square ? to : [];
  }

  /** What each engine looks at now, and how brightly; nothing for one that is silent. */
  thinks(moves: (string | null)[], heats: number[]) {
    this.thought.forEach((one, i) => {
      const move = moves[i];
      if (move && move !== one.move) {
        const [x0, z0] = squareAt(move.slice(0, 2));
        const [x1, z1] = squareAt(move.slice(2, 4));
        this.ways.setXYZW(i, x0, z0, x1, z1);
        this.ways.needsUpdate = true;
        one.move = move;
        one.heat = 0;
      }
      one.wants = move ? heats[i]! : 0;
    });
  }

  draw(show: number, dt: number) {
    this.show.value = show;
    this.group.visible = show > 0.004;
    if (!this.group.visible) return;
    this.time.value += dt;
    if (this.waves >= 0) this.wave.z = this.waves += dt * 7;

    for (let i = 0; i < 64; i++) this.heat[i * 4 + 2] = 0;
    this.thought.forEach((one, i) => {
      one.heat += (one.wants - one.heat) * (1 - Math.exp(-dt * (one.wants > one.heat ? 4 : 11)));
      this.hot.setX(i, one.heat * show);
      if (one.heat > 0.03) this.warm(one.move.slice(2, 4), 2, one.heat);
    });
    for (const square of this.may) this.warm(square, 2, 0.75 + 0.25 * Math.sin(this.time.value * 5));
    this.hot.needsUpdate = true;
    this.heatMap.needsUpdate = true;

    const counts = new Map<Kind, number>(KINDS.map((kind) => [kind, 0]));
    for (let n = this.pieces.length - 1; n >= 0; n--) {
      const one = this.pieces[n]!;
      if (one.way) {
        one.way.t = Math.min(1, one.way.t + dt / TRIP);
        // Slow up, fast down.
        const t = one.way.t;
        const along = t * t * (3 - 2 * t);
        one.x = one.way.x0 + (one.way.x1 - one.way.x0) * along;
        one.z = one.way.z0 + (one.way.z1 - one.way.z0) * along;
        one.y = one.way.high * 4 * along * (1 - along) ** 1.15;
        if (t === 1) {
          one.way = null;
          one.y = 0;
          one.wants = one.side ? 0.85 : 0.8;
          this.lands();
        }
      }
      // What is taken goes as the other comes down on it.
      if (one.gone && !this.pieces.some((other) => !other.gone && other.square === one.square && other.way && other.way.t < 0.72)) {
        this.taken(one.x, one.z, one.side);
        this.pieces.splice(n, 1);
        continue;
      }
      one.lifted += (one.up - one.lifted) * (1 - Math.exp(-dt * 12));
      one.lit += (one.wants + 0.5 * one.up - one.lit) * (1 - Math.exp(-dt * 5));
      if (one.fall) one.fall = Math.min(1, one.fall + dt * (0.35 + one.fall * 3.2));
      this.puts(one, counts);
    }
    for (const [kind, { mesh, lit, side }] of this.meshes) {
      mesh.count = counts.get(kind)!;
      mesh.instanceMatrix.needsUpdate = true;
      lit.needsUpdate = side.needsUpdate = true;
    }
    this.throws();
  }
  private place = new Matrix4();
  private turn = new Quaternion();
  private at = new Vector3();
  private one = new Vector3(1, 1, 1);
  private puts(piece: Piece, counts: Map<Kind, number>) {
    const { mesh, lit, side } = this.meshes.get(piece.kind)!;
    const i = counts.get(piece.kind)!;
    if (i >= MOST) return;
    counts.set(piece.kind, i + 1);
    // A knight looks a little to the side, or nobody would know it. A king that fell lies on its side.
    const y = piece.kind === 'n' ? (piece.side ? 0.5 : Math.PI + 0.5) : 0;
    this.turn.setFromAxisAngle(piece.fall ? this.at.set(0, 0, 1) : this.at.set(0, 1, 0), piece.fall ? -1.45 * piece.fall ** 2 : y);
    this.place.compose(this.at.set(piece.x + piece.fall * 0.3, piece.y + piece.fall * 0.3 + piece.lifted * 0.55, piece.z), this.turn, this.one);
    mesh.setMatrixAt(i, this.place);
    lit.setX(i, piece.lit);
    side.setX(i, piece.side);
  }

  /** The light of its pieces on the squares, as a small soft picture. */
  private throws() {
    const { soft } = this;
    soft.fill(0);
    for (const one of this.pieces) {
      if (!one.side) continue;
      const [cx, cy] = [(one.x / SQUARE + 4) * 3, (8 - (one.z - TABLE_Z) / SQUARE) * 3];
      const most = one.lit * (1 - Math.min(0.7, one.y * 0.25));
      for (let y = Math.max(0, Math.floor(cy - 3)); y < Math.min(24, cy + 3); y++)
        for (let x = Math.max(0, Math.floor(cx - 3)); x < Math.min(24, cx + 3); x++) {
          const d = ((x + 0.5 - cx) ** 2 + (y + 0.5 - cy) ** 2) / 9;
          if (d >= 1) continue;
          const at = (y * 24 + x) * 4;
          const light = (1 - d) ** 2 * most * 96;
          soft[at] = Math.min(255, soft[at]! + light);
          soft[at + 1] = Math.min(255, soft[at + 1]! + light * 0.33);
          soft[at + 2] = Math.min(255, soft[at + 2]! + light * 0.045);
        }
    }
    this.softMap.needsUpdate = true;
  }
  get glow() {
    return new Color(1, 0.42, 0.1);
  }
  close() {
    this.heatMap.dispose();
    this.softMap.dispose();
  }
}
