// The object: one engine on one shaft, whose cylinders are in as many blocks as there are servers. The pistons are the
// machine's processors, the shaft is the machine: it does not stop while a piston crosses, while a block is bolted on, or
// when one is lost. The first block is the machine's home. It has a bore for every processor, and where one is away a
// brass cap stands in for it, as a stand-in does in the vmm. When a block is lost, its pistons go on in those bores.
import * as THREE from 'three';

import { box, drawn, Stage, stuff, turned, type StageOptions } from './kit';

/** Whose processors each server runs: home first, then the others with their part of the machine. */
export type Server = { name: string; runs: number[] };

export type EngineOptions = Omit<StageOptions, 'camera'> & {
  servers: Server[];
  home: string;
  other: string;
  face: string;
  camera: NonNullable<StageOptions['camera']>;
  turn?: number;
  /** Which of them are bolted on at first: home alone, unless it is said. */
  on?: number;
  /** Whether nobody waits for it any more: a canvas that another engine has by now is left alone. */
  gone?: () => boolean;
};

const PITCH = 0.8;
const ROW = 0.86;
const DECK = 1.52;
const AXIS = 0.72;
const DEEP = ROW * 2 + 0.24;
/** Between two blocks, where a flange joins the shaft. */
const JOINT = 0.5;
/** How wide an engine may be before all of it is made smaller. */
const WIDE = 7.9;
/** One crossing, and how much later each of several begins. */
const CROSS = 0.62;
const LATER = 0.085;
/** A block comes down from above, and is taken off the same way. */
const HIGH = 7.5;
const COMES = 0.95;
const GOES = 0.8;

type Piston = {
  group: THREE.Group;
  at: number;
  to: number;
  /** When it leaves, or less than 0; and where it leaves, if that is in the air. */
  from: number;
  out: THREE.Vector3 | null;
  phase: number;
  lift: number;
};
type Stands = 'off' | 'coming' | 'on' | 'lost' | 'going';

export type Engine = ReturnType<typeof build>;

export async function openEngine(host: HTMLElement, canvas: HTMLCanvasElement, o: EngineOptions) {
  await document.fonts.load(`800 60px ${o.face}`);
  return o.gone?.() ? null : build(host, canvas, o);
}

function build(host: HTMLElement, canvas: HTMLCanvasElement, o: EngineOptions) {
  const stage = new Stage(host, canvas, o);
  const engine = new THREE.Group();
  engine.rotation.y = o.turn ?? 0.6;
  stage.group.add(engine);

  const every = o.servers.flatMap((one) => one.runs).sort((a, b) => a - b);
  // A block has two rows, and home has the columns of all servers side by side: each processor stands there as it does
  // in the block that it is lent to. A bore of nobody is -1.
  const rows = o.servers.map(({ runs }) => {
    const front = runs.slice(0, Math.ceil(runs.length / 2));
    return [front, front.map((_, i) => runs[front.length + i] ?? -1)] as const;
  });
  const seated = rows.map(([front, back], at) => (at ? [...front, ...back] : [...rows.flatMap((one) => one[0]), ...rows.flatMap((one) => one[1])]));
  const wide = seated.map((seats) => (seats.length / 2) * PITCH + 0.22);
  const length = wide.reduce((sum, one) => sum + one, 0) + JOINT * (wide.length - 1);
  engine.scale.setScalar(Math.min(1, WIDE / length));

  const paints = stuff.steel();
  let left = -length / 2;
  const blocks = o.servers.map((one, at) => {
    const seats = seated[at]!;
    const made = block(at ? o.other : o.home, one.name, seats.length, o.face);
    const x = left + wide[at]! / 2;
    left += wide[at]! + JOINT;
    made.group.position.x = x;
    made.group.userData.server = at;
    made.plug.position.x += x;
    engine.add(made.group, made.plug);
    return { ...made, x, seats, stands: (at < (o.on ?? 1) ? 'on' : 'off') as Stands, since: -9, thud: 0 };
  });

  const shaft = new THREE.Group();
  shaft.position.y = AXIS;
  // It begins at the wheel and ends in a bearing, with room for every block from the beginning on.
  const [from, to] = [-length / 2 - 0.75, length / 2 + 0.62];
  const bar = new THREE.Mesh(new THREE.CylinderGeometry(0.17, 0.17, to - from, 40), paints);
  bar.rotation.z = Math.PI / 2;
  bar.position.x = (from + to) / 2;
  bar.castShadow = true;
  shaft.add(bar);
  const brass = stuff.brass();
  blocks.slice(1).forEach((one, at) => {
    const middle = one.x - wide[at + 1]! / 2 - JOINT / 2;
    for (const x of [-0.085, 0.085]) {
      const ring = new THREE.Mesh(new THREE.CylinderGeometry(0.33, 0.33, 0.13, 48), brass);
      ring.rotation.z = Math.PI / 2;
      ring.position.x = middle + x;
      ring.castShadow = true;
      shaft.add(ring);
    }
    // Bolts, or nobody sees it turn.
    for (let i = 0; i < 3; i++) {
      const bolt = new THREE.Mesh(new THREE.CylinderGeometry(0.06, 0.06, 0.36, 6), paints);
      bolt.rotation.z = Math.PI / 2;
      bolt.position.set(middle, Math.cos((i / 3) * Math.PI * 2) * 0.24, Math.sin((i / 3) * Math.PI * 2) * 0.24);
      shaft.add(bolt);
    }
  });
  const round = wheel();
  round.position.x = from + 0.06;
  shaft.add(round);
  engine.add(shaft, bearing(to - 0.16));

  const pistons: Piston[] = every.map((id) => {
    const group = piston(id, o.servers.findIndex((one) => one.runs.includes(id)) > 0, o.face);
    engine.add(group);
    return { group, at: 0, to: 0, from: -1, out: null, phase: (id * 3 * Math.PI) / 4, lift: 0.3 };
  });
  const by = new Map(every.map((id, i) => [id, pistons[i]!]));
  /** The server that runs this processor when it is away. */
  const away = every.map((id) => Math.max(0, o.servers.findIndex((one) => one.runs.includes(id))));

  /** Where a piston stands in a block. */
  const seat = (id: number, server: number) => {
    const { x, seats, group } = blocks[server]!;
    const at = bore(Math.max(0, seats.indexOf(id)), seats.length);
    return new THREE.Vector3(x + at.x, DECK + group.position.y, at.z);
  };

  const sparks = sparkles(engine);
  let angle = 0;
  let speed = 1;
  let wanted = 1;
  let ended = false;

  const draw = (dt: number) => {
    speed += ((ended ? 0 : wanted) - speed) * (1 - Math.exp(-dt * (ended ? 2.2 : 2.6)));
    angle += dt * speed * 3.4;
    shaft.rotation.x = angle;
    engine.rotation.z = stage.lean.z * 0.35;
    engine.rotation.x = stage.lean.x * 0.5;
    for (const [at, one] of blocks.entries()) {
      const t = stage.clock - one.since;
      one.thud *= Math.exp(-dt * 9);
      if (one.stands === 'coming' && t >= COMES) {
        one.stands = 'on';
        one.thud = 1.6;
        one.lit(true);
      }
      if (one.stands === 'going' && t >= GOES) one.stands = 'off';
      one.group.visible = one.stands !== 'off';
      // Fast from above, slow over the shaft; and off it with a pull that grows.
      const high = one.stands === 'coming' ? HIGH * Math.pow(1 - Math.max(0, t) / COMES, 2.4) : one.stands === 'going' ? HIGH * Math.pow(Math.max(0, t) / GOES, 2.2) : 0;
      // A little life in a block that works.
      one.group.position.y = high + (one.stands === 'on' && !ended ? Math.abs(Math.sin(angle * 2 + at)) * 0.006 * Math.min(2, speed) : 0);
      one.group.rotation.z = one.stands === 'going' ? -0.05 * Math.min(1, t / GOES) : 0;
      one.group.scale.y = 1 - one.thud * 0.035;
      one.keeps(one.stands === 'on', dt);
    }
    pistons.forEach((p, i) => {
      const id = every[i]!;
      // One that has nothing to run on sinks where it stopped.
      const works = !ended && blocks[p.at]!.stands === 'on';
      const beat = works ? 0.16 + 0.2 * (1 + Math.sin(angle + p.phase)) : 0.04;
      p.lift += (beat - p.lift) * (1 - Math.exp(-dt * (works ? 34 : 4)));
      p.group.rotation.z = 0;
      if (p.from >= 0) {
        const t = (stage.clock - p.from) / CROSS;
        if (t >= 0 && t < 1) {
          const u = t * t * (3 - 2 * t);
          const [out, into] = [p.out ?? seat(id, p.at), seat(id, p.to)];
          p.group.position.lerpVectors(out, into, u);
          p.group.position.y += p.lift + Math.sin(Math.PI * u) * 1.7;
          p.group.rotation.z = Math.sin(Math.PI * u) * (into.x > out.x ? -0.3 : 0.3);
          return;
        }
        if (t >= 1) {
          p.at = p.to;
          p.from = -1;
          p.out = null;
          blocks[p.at]!.thud = 1;
        }
      }
      p.group.position.copy(seat(id, p.at));
      p.group.position.y += p.lift;
    });
    // A cap stands in each bore whose processor is elsewhere, and makes way before it comes.
    for (const [at, one] of blocks.entries())
      one.caps.forEach((cap, slot) => {
        const p = by.get(one.seats[slot]!);
        if (!p) return void cap.scale.setScalar(1);
        const t = p.from < 0 ? -1 : (stage.clock - p.from) / CROSS;
        const free = t < 0 ? p.at !== at : p.at === at ? t > 0.22 : p.to !== at || t < 0.5;
        const size = cap.scale.x + ((free ? 1 : 0) - cap.scale.x) * (1 - Math.exp(-dt * 16));
        cap.scale.setScalar(Math.max(0.001, size));
        cap.visible = size > 0.02;
      });
    sparks.draw(dt);
  };
  stage.onFrame(draw);

  const ray = new THREE.Raycaster();
  const stands = (server: number, how: Stands) => {
    const one = blocks[server]!;
    one.stands = how;
    one.since = stage.clock;
  };

  return {
    stage,
    /** The processors that are away from now on, each at the server that runs it. At once, or by going there. */
    away(ids: number[], how: 'cross' | 'at once' = 'cross') {
      let order = 0;
      pistons.forEach((p, i) => {
        const goes = ids.includes(every[i]!) ? away[i]! : 0;
        if (how === 'at once') Object.assign(p, { at: goes, to: goes, from: -1, out: null });
        else if (goes !== p.to) {
          // One that is in the air turns round where it is.
          const flies = p.from >= 0 && stage.clock > p.from;
          p.out = flies ? p.group.position.clone().setY(p.group.position.y - p.lift) : null;
          p.to = goes;
          p.from = !flies && goes === p.at ? -1 : stage.clock + (flies ? 0 : LATER * order++);
        }
      });
    },
    count: () => pistons.filter((p) => p.to > 0).length,
    /** 1 is what one server does. */
    runs(times: number) {
      wanted = times;
    },
    /** A block comes down on the shaft, which turns on. */
    bolts(server: number, how: 'now' | 'at once' = 'now') {
      const one = blocks[server]!;
      if (one.stands === 'on' || one.stands === 'coming') return;
      one.lit(how === 'at once', true);
      stands(server, how === 'at once' ? 'on' : 'coming');
    },
    /** The plug of a server is out: nothing in its block moves by itself any more. */
    loses(server: number, how: 'now' | 'at once' = 'now') {
      const one = blocks[server]!;
      if (one.stands !== 'on') return;
      one.lit(false);
      stands(server, 'lost');
      if (how === 'at once') one.since -= 9;
      else sparks.burst(new THREE.Vector3(one.x + wide[server]! / 2 - 0.27, 0.34, DEEP / 2 + 0.16));
    },
    /** What is left of it is taken off. */
    lifts(server: number, how: 'now' | 'at once' = 'now') {
      if (blocks[server]!.stands === 'lost') stands(server, how === 'at once' ? 'off' : 'going');
    },
    stands: (server: number) => blocks[server]!.stands,
    /** The machine as a whole ended, or runs again. */
    ends(now: boolean) {
      ended = now;
    },
    /** The server whose block is under this point of the scene. */
    under(at: { x: number; y: number }) {
      ray.setFromCamera(new THREE.Vector2(at.x, at.y), stage.camera);
      for (const hit of ray.intersectObjects(blocks.filter((one) => one.group.visible).map((one) => one.group))) {
        let up: THREE.Object3D | null = hit.object;
        while (up && up.userData.server === undefined) up = up.parent;
        if (up) return up.userData.server as number;
      }
      return null;
    },
    /** One picture of what is so by now. */
    still() {
      for (let i = 0; i < 4; i++) draw(0.4);
      stage.draw();
    },
    destroy: () => stage.destroy(),
  };
}

/** Where the bore of this number is, from the middle of a block with so many: the front row before the back row. */
function bore(slot: number, many: number) {
  const row = Math.ceil(many / 2);
  return { x: ((slot % row) - (row - 1) / 2) * PITCH, z: slot < row ? ROW / 2 : -ROW / 2 };
}

function block(color: string, name: string, bores: number, face: string) {
  const group = new THREE.Group();
  const paint = stuff.lacquer(color);
  const columns = Math.ceil(bores / 2);
  const w = PITCH * columns + 0.22;
  const d = DEEP;
  const body = box(w, DECK - 0.32, d, 0.1, paint);
  body.position.y = 0.3 + (DECK - 0.32) / 2 - 0.1;
  const dark = stuff.shell('#1b2430');
  const sump = box(w - 0.24, 0.34, d - 0.35, 0.09, dark);
  sump.position.y = 0.17;
  const steel = stuff.steel();
  const deck = box(w + 0.05, 0.1, d + 0.05, 0.03, steel);
  deck.position.y = DECK - 0.05;
  group.add(body, sump, deck);
  // Fins along the front and the back, as cast.
  const fins = Math.max(3, Math.round(w / 0.36));
  for (const z of [d / 2, -d / 2])
    for (let i = 0; i < fins; i++) {
      const fin = box(0.05, 0.36, 0.07, 0.02, paint);
      fin.position.set((i - (fins - 1) / 2) * ((w - 0.34) / (fins - 1)), 0.52, z);
      group.add(fin);
    }
  const hole = new THREE.MeshBasicMaterial({ color: '#0c1118' });
  const brass = stuff.brass();
  const caps = Array.from({ length: bores }, (_, slot) => {
    const { x, z } = bore(slot, bores);
    const inside = new THREE.Mesh(new THREE.CircleGeometry(0.31, 48), hole);
    inside.rotation.x = -Math.PI / 2;
    inside.position.set(x, DECK + 0.004, z);
    const rim = new THREE.Mesh(new THREE.TorusGeometry(0.315, 0.026, 12, 64), steel);
    rim.rotation.x = -Math.PI / 2;
    rim.position.set(x, DECK + 0.006, z);
    const cap = turned([[0, 0], [0.27, 0, 0.01], [0.27, 0.05, 0.02], [0.1, 0.07, 0.02], [0.085, 0.13, 0.03], [0, 0.135]], brass, 48);
    cap.position.set(x, DECK + 0.005, z);
    cap.scale.setScalar(0.001);
    group.add(inside, rim, cap);
    return cap;
  });
  // Bolts between the bores, and a plate with the server's name.
  for (let i = 0; i <= columns; i++) {
    const edge = i === 0 || i === columns;
    const bolt = turned([[0, 0], [0.06, 0, 0.01], [0.06, 0.06, 0.02], [0, 0.06]], brass, 6);
    bolt.position.set((i - columns / 2) * PITCH + (edge ? (i ? -0.02 : 0.02) : 0), DECK, 0);
    group.add(bolt);
  }
  const size = Math.min(1, (w - 0.14) / 1.62);
  const plate = drawn(900, 210, (x) => {
    x.fillStyle = '#f7f9fb';
    x.fillRect(0, 0, 900, 210);
    x.fillStyle = '#141b24';
    x.textAlign = 'center';
    x.textBaseline = 'middle';
    x.font = `800 ${size < 1 ? 176 : 138}px ${face}`;
    x.fillText(name, 450, 114, 850);
  });
  const sign = box(1.62 * size, 0.38 * size, 0.05, 0.02, stuff.paper());
  sign.position.set(0, 1.04, d / 2 + 0.03);
  const words = new THREE.Mesh(new THREE.PlaneGeometry(1.54 * size, 0.355 * size), stuff.paper(plate.map));
  words.position.set(0, 1.04, d / 2 + 0.057);
  group.add(sign, words);

  // Its own power: a socket, a plug and a cord that ends on the floor.
  const socket = box(0.3, 0.24, 0.06, 0.03, dark);
  socket.position.set(w / 2 - 0.27, 0.3, d / 2 + 0.03);
  const plug = new THREE.Group();
  const grip = box(0.17, 0.15, 0.2, 0.04, stuff.shell('#2b3645'));
  grip.position.z = 0.1;
  const pins = [-0.04, 0.04].map((x) => {
    const pin = new THREE.Mesh(new THREE.CylinderGeometry(0.014, 0.014, 0.12, 12), steel);
    pin.rotation.x = Math.PI / 2;
    pin.position.set(x, 0, -0.05);
    return pin;
  });
  const cord = new THREE.Mesh(
    new THREE.TubeGeometry(new THREE.CatmullRomCurve3([[0, 0, 0.18], [0, -0.05, 0.36], [0.03, -0.255, 0.56], [0.1, -0.268, 0.86], [0.02, -0.268, 1.2], [0.12, -0.268, 1.6]].map(([x, y, z]) => new THREE.Vector3(x, y, z))), 60, 0.032, 12),
    dark,
  );
  cord.castShadow = true;
  plug.add(grip, ...pins, cord);
  plug.position.copy(socket.position).z += 0.03;
  const [low, near] = [plug.position.y, plug.position.z];
  const lamp = new THREE.MeshBasicMaterial({ color: '#7df0a8', toneMapped: false });
  const light = new THREE.Mesh(new THREE.SphereGeometry(0.045, 20, 14), lamp);
  light.position.set(-w / 2 + 0.2, 0.3, d / 2 + 0.03);
  group.add(socket, light);

  const warm = paint.color.clone();
  const grey = new THREE.Color('#69717b');
  let bright = 1;
  let wanted = 1;
  let out = 1;
  return {
    group,
    caps,
    /** Its plug lies on the floor before the block comes and after it has gone. */
    plug,
    lit(on: boolean, atOnce = false) {
      wanted = on ? 1 : 0;
      if (atOnce) bright = wanted;
      lamp.color.set(on ? '#7df0a8' : '#59636e');
    },
    /** Whether the plug is in: it goes in fast and comes out with a hop. */
    keeps(plugged: boolean, dt: number) {
      bright += (wanted - bright) * (1 - Math.exp(-dt * 7));
      paint.color.copy(grey).lerp(warm, bright);
      out += ((plugged ? 0 : 1) - out) * (1 - Math.exp(-dt * (plugged ? 14 : 9)));
      plug.position.y = low + Math.sin(Math.min(1, out) * Math.PI) * (plugged ? 0 : 0.14);
      plug.position.z = near + out * 0.46;
    },
  };
}

/** The far end of the shaft turns in a bearing of its own. */
function bearing(x: number) {
  const group = new THREE.Group();
  const iron = stuff.shell('#222c39');
  const foot = box(0.34, 0.12, 1, 0.04, iron);
  foot.position.y = 0.06;
  const post = box(0.2, AXIS, 0.42, 0.05, iron);
  post.position.y = AXIS / 2;
  const eye = new THREE.Mesh(new THREE.CylinderGeometry(0.31, 0.31, 0.24, 48), iron);
  eye.rotation.z = Math.PI / 2;
  eye.position.y = AXIS;
  eye.castShadow = true;
  const lip = new THREE.Mesh(new THREE.TorusGeometry(0.22, 0.03, 12, 48), stuff.brass());
  lip.rotation.y = Math.PI / 2;
  lip.position.set(0.12, AXIS, 0);
  group.add(foot, post, eye, lip);
  group.position.x = x;
  return group;
}

/** Sparks that fly, fall, and bounce once on the floor: thin and bright, along the way they go. */
function sparkles(into: THREE.Group) {
  const MANY = 72;
  const mesh = new THREE.InstancedMesh(new THREE.CylinderGeometry(0.016, 0.004, 0.24, 6), new THREE.MeshBasicMaterial({ color: '#ffffff', toneMapped: false }), MANY);
  mesh.frustumCulled = false;
  const each = Array.from({ length: MANY }, () => ({ at: new THREE.Vector3(), goes: new THREE.Vector3(), left: 0, whole: 1 }));
  const colors = ['#ffffff', '#fff0a8', '#ffc53d', '#ff7a1a'].map((one) => new THREE.Color(one));
  each.forEach((_, i) => mesh.setColorAt(i, colors[i % colors.length]!));
  const flash = new THREE.PointLight('#ffd890', 0, 6, 1.6);
  into.add(mesh, flash);
  const [set, up, turn, size] = [new THREE.Matrix4(), new THREE.Vector3(0, 1, 0), new THREE.Quaternion(), new THREE.Vector3()];
  const draw = (dt: number) => {
    flash.intensity *= Math.exp(-dt * 11);
    if (flash.intensity < 0.05) flash.intensity = 0;
    let some = false;
    each.forEach((one, i) => {
      one.left -= dt;
      if (one.left > 0) {
        some = true;
        one.goes.y -= 9.5 * dt;
        one.at.addScaledVector(one.goes, dt);
        if (one.at.y < 0.03 && one.goes.y < 0) {
          one.at.y = 0.03;
          one.goes.multiply(new THREE.Vector3(0.6, -0.38, 0.6));
        }
      }
      const share = Math.max(0, one.left / one.whole);
      turn.setFromUnitVectors(up, size.copy(one.goes).normalize());
      const thick = share > 0 ? 0.5 + share * 0.9 : 0;
      set.compose(one.at, turn, size.set(thick, thick * Math.min(1.8, 0.35 + one.goes.length() * 0.22), thick));
      mesh.setMatrixAt(i, set);
    });
    mesh.visible = some;
    mesh.instanceMatrix.needsUpdate = true;
  };
  return {
    draw,
    burst(from: THREE.Vector3) {
      flash.position.copy(from).z += 0.6;
      flash.intensity = 34;
      for (const one of each) {
        const a = Math.random() * Math.PI * 2;
        const wide = Math.pow(Math.random(), 0.6) * 2.6;
        one.at.copy(from).add(new THREE.Vector3((Math.random() - 0.5) * 0.5, (Math.random() - 0.5) * 0.4, 0));
        one.goes.set(Math.cos(a) * wide, 1.2 + Math.random() * 3.6, 0.9 + Math.sin(a) * wide * 0.5 + Math.random() * 1.8);
        one.left = one.whole = 0.35 + Math.random() * 0.75;
      }
    },
  };
}

function piston(id: number, lent: boolean, face: string) {
  const group = new THREE.Group();
  const steel = stuff.steel();
  // It goes on below the deck, so nothing is seen through the bore.
  const skirt = turned([[0, -0.62], [0.27, -0.62, 0.03], [0.27, -0.02], [0.285, 0], [0.285, 0.3, 0.035], [0, 0.3]], steel, 72);
  group.add(skirt);
  const dark = new THREE.MeshStandardMaterial({ color: '#39424e', roughness: 0.5, metalness: 0.7 });
  for (const y of [0.1, 0.18]) {
    const ring = new THREE.Mesh(new THREE.TorusGeometry(0.283, 0.011, 8, 72), dark);
    ring.rotation.x = Math.PI / 2;
    ring.position.y = y;
    group.add(ring);
  }
  const crown = drawn(256, 256, (x) => {
    x.fillStyle = lent ? '#ffd9a0' : '#e9edf1';
    x.fillRect(0, 0, 256, 256);
    x.fillStyle = '#141b24';
    x.textAlign = 'center';
    x.textBaseline = 'middle';
    x.font = `800 ${id > 9 ? 138 : 168}px ${face}`;
    x.fillText(String(id), 128, 138);
  });
  const top = new THREE.Mesh(new THREE.CircleGeometry(0.235, 56), new THREE.MeshStandardMaterial({ map: crown.map, roughness: 0.55, metalness: 0.15, envMapIntensity: 0.6 }));
  top.rotation.x = -Math.PI / 2;
  top.position.y = 0.302;
  top.receiveShadow = true;
  group.add(top);
  return group;
}

function wheel() {
  const group = new THREE.Group();
  const iron = stuff.shell('#222c39');
  const disc = turned([[0, 0], [0.62, 0, 0.02], [0.62, 0.08, 0.02], [0.86, 0.08, 0.02], [0.92, 0, 0.03], [1, 0, 0.03], [1, 0.24, 0.03], [0.9, 0.24, 0.02], [0.86, 0.16, 0.02], [0.6, 0.16, 0.02], [0.24, 0.24, 0.05], [0, 0.24]], iron, 96);
  const hub = turned([[0, 0.2], [0.2, 0.2, 0.02], [0.18, 0.36, 0.04], [0, 0.38]], stuff.brass(), 48);
  group.add(disc, hub);
  for (let i = 0; i < 5; i++) {
    const a = (i / 5) * Math.PI * 2;
    const spot = new THREE.Mesh(new THREE.CylinderGeometry(0.13, 0.13, 0.03, 32), i ? stuff.steel() : new THREE.MeshBasicMaterial({ color: '#f26a21' }));
    spot.position.set(Math.cos(a) * 0.62, 0.17, Math.sin(a) * 0.62);
    group.add(spot);
  }
  group.rotation.z = Math.PI / 2;
  return group;
}
