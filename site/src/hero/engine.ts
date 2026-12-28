// The object: one engine whose cylinders are in two blocks. The blocks are the servers, the pistons are the machine's
// processors, and the shaft is the machine: it does not stop while a piston crosses.
import * as THREE from 'three';

import { box, drawn, Stage, stuff, turned, type StageOptions } from './kit';

export type EngineOptions = Omit<StageOptions, 'camera'> & {
  home: string;
  other: string;
  face: string;
  camera: NonNullable<StageOptions['camera']>;
  turn?: number;
  names?: [string, string];
};

const PITCH = 0.8;
const ROW = 0.86;
const DECK = 1.52;
const APART = 2.08;
/** One crossing, and how much later each of several begins. */
const CROSS = 0.62;
const LATER = 0.085;

type Piston = { group: THREE.Group; at: number; to: number; from: number; phase: number };

export type Engine = ReturnType<typeof build>;

export async function openEngine(host: HTMLElement, canvas: HTMLCanvasElement, o: EngineOptions) {
  await document.fonts.load(`800 60px ${o.face}`);
  return build(host, canvas, o);
}

function build(host: HTMLElement, canvas: HTMLCanvasElement, o: EngineOptions) {
  const stage = new Stage(host, canvas, o);
  const engine = new THREE.Group();
  engine.rotation.y = o.turn ?? 0.6;
  stage.group.add(engine);

  const names = o.names ?? ['worker-0', 'worker-1'];
  const blocks = [block(o.home, names[0], o.face), block(o.other, names[1], o.face)] as const;
  blocks[0].group.position.x = -APART;
  blocks[1].group.position.x = APART;
  engine.add(blocks[0].group, blocks[1].group);

  // One shaft through both, and the wheel that shows how fast it goes.
  const shaft = new THREE.Group();
  shaft.position.y = 0.72;
  const steel = stuff.steel();
  const bar = new THREE.Mesh(new THREE.CylinderGeometry(0.17, 0.17, 8.1, 40), steel);
  bar.rotation.z = Math.PI / 2;
  bar.castShadow = true;
  shaft.add(bar);
  for (const x of [-0.24, 0.24]) {
    const ring = new THREE.Mesh(new THREE.CylinderGeometry(0.33, 0.33, 0.16, 48), stuff.brass());
    ring.rotation.z = Math.PI / 2;
    ring.position.x = x;
    ring.castShadow = true;
    shaft.add(ring);
    // Two bolts, or nobody sees it turn.
    for (const a of [0, Math.PI]) {
      const bolt = new THREE.Mesh(new THREE.SphereGeometry(0.075, 16, 12), steel);
      bolt.position.set(x, Math.cos(a) * 0.31, Math.sin(a) * 0.31);
      shaft.add(bolt);
    }
  }
  shaft.add(wheel());
  engine.add(shaft);

  const pistons: Piston[] = Array.from({ length: 8 }, (_, id) => {
    const group = piston(id, o.face);
    engine.add(group);
    return { group, at: 0, to: 0, from: -1, phase: (id * 3 * Math.PI) / 4 };
  });

  /** Where a piston stands in a block: the front row is 0 to 3, the back row 4 to 7. */
  const seat = (id: number, side: number) =>
    new THREE.Vector3((side ? APART : -APART) + ((id % 4) - 1.5) * PITCH, DECK, id < 4 ? ROW / 2 : -ROW / 2);

  let angle = 0;
  let speed = 1;
  let wanted = 1;
  let dead = -1;
  const thud = [0, 0];

  const draw = (dt: number) => {
    const broken = dead >= 0;
    speed += ((broken ? 0 : wanted) - speed) * (1 - Math.exp(-dt * (broken ? 2.2 : 3)));
    angle += dt * speed * 5.2;
    shaft.rotation.x = angle;
    engine.rotation.z = stage.lean.z * 0.35;
    engine.rotation.x = stage.lean.x * 0.5;
    for (const [side, one] of blocks.entries()) {
      thud[side]! *= Math.exp(-dt * 9);
      one.group.scale.y = 1 - thud[side]! * 0.035;
      // A little life in a block that works.
      one.group.position.y = broken && side === 1 ? 0 : Math.abs(Math.sin(angle * 2 + side)) * 0.006 * speed;
    }
    for (const p of pistons) {
      const id = pistons.indexOf(p);
      const beat = 0.16 + 0.2 * (1 + Math.sin(angle + p.phase));
      if (p.from >= 0) {
        const t = (stage.clock - p.from) / CROSS;
        if (t < 0) {
          p.group.position.copy(seat(id, p.at)).y += beat;
          continue;
        }
        if (t < 1) {
          const u = t * t * (3 - 2 * t);
          p.group.position.lerpVectors(seat(id, p.at), seat(id, p.to), u);
          p.group.position.y += 0.3 + Math.sin(Math.PI * u) * 1.7;
          p.group.rotation.z = Math.sin(Math.PI * u) * (p.to > p.at ? -0.3 : 0.3);
          continue;
        }
        p.at = p.to;
        p.from = -1;
        p.group.rotation.z = 0;
        thud[p.at] = 1;
      }
      p.group.position.copy(seat(id, p.at));
      const lost = broken && (p.at === 1 || stage.clock - dead > 0.4);
      p.group.position.y += lost ? 0.04 : beat;
    }
  };
  stage.onFrame(draw);

  return {
    stage,
    /** The pistons that are in the other block from now on. At once, or by going there. */
    away(ids: number[], how: 'cross' | 'at once' = 'cross') {
      let order = 0;
      pistons.forEach((p, id) => {
        const to = ids.includes(id) ? 1 : 0;
        if (how === 'at once') {
          Object.assign(p, { at: to, to, from: -1 });
          p.group.rotation.z = 0;
        } else if (to !== p.to) {
          if (p.from < 0) p.from = stage.clock + LATER * order++;
          p.to = to;
        }
      });
    },
    count: () => pistons.filter((p) => p.to === 1).length,
    /** 1 is what one block does. */
    runs(times: number) {
      wanted = times;
    },
    /** The other block is gone, or there again. */
    breaks(gone: boolean) {
      if (gone === dead >= 0) return;
      dead = gone ? stage.clock : -1;
      blocks[1].lost(gone);
    },
    still: () => draw(0.4),
    destroy: () => stage.destroy(),
  };
}

function block(color: string, name: string, face: string) {
  const group = new THREE.Group();
  const paint = stuff.lacquer(color);
  const w = PITCH * 4 + 0.22;
  const d = ROW * 2 + 0.24;
  const body = box(w, DECK - 0.32, d, 0.1, paint);
  body.position.y = 0.3 + (DECK - 0.32) / 2 - 0.1;
  const sump = box(w - 0.35, 0.34, d - 0.35, 0.09, stuff.shell('#1b2430'));
  sump.position.y = 0.17;
  const steel = stuff.steel();
  const deck = box(w + 0.05, 0.1, d + 0.05, 0.03, steel);
  deck.position.y = DECK - 0.05;
  group.add(body, sump, deck);
  // Fins along the front and the back, as cast.
  for (const z of [d / 2, -d / 2])
    for (let i = 0; i < 9; i++) {
      const fin = box(0.05, 0.36, 0.07, 0.02, paint);
      fin.position.set((i - 4) * 0.35, 0.52, z);
      group.add(fin);
    }
  const hole = new THREE.MeshBasicMaterial({ color: '#0c1118' });
  for (let i = 0; i < 8; i++) {
    const x = ((i % 4) - 1.5) * PITCH;
    const z = i < 4 ? ROW / 2 : -ROW / 2;
    const bore = new THREE.Mesh(new THREE.CircleGeometry(0.31, 48), hole);
    bore.rotation.x = -Math.PI / 2;
    bore.position.set(x, DECK + 0.004, z);
    const rim = new THREE.Mesh(new THREE.TorusGeometry(0.315, 0.026, 12, 64), steel);
    rim.rotation.x = -Math.PI / 2;
    rim.position.set(x, DECK + 0.006, z);
    group.add(bore, rim);
  }
  // Four bolts between the bores, and a plate with the server's name.
  for (const x of [-PITCH, 0, PITCH]) {
    const bolt = turned([[0, 0], [0.075, 0, 0.01], [0.075, 0.07, 0.02], [0, 0.07]], stuff.brass(), 6);
    bolt.position.set(x, DECK, 0);
    group.add(bolt);
  }
  const plate = drawn(900, 210, (x) => {
    x.fillStyle = '#f7f9fb';
    x.fillRect(0, 0, 900, 210);
    x.fillStyle = '#141b24';
    x.textAlign = 'center';
    x.textBaseline = 'middle';
    x.font = `800 138px ${face}`;
    x.fillText(name, 450, 114);
  });
  const sign = box(1.62, 0.38, 0.05, 0.02, stuff.paper());
  sign.position.set(0, 1.02, d / 2 + 0.03);
  const words = new THREE.Mesh(new THREE.PlaneGeometry(1.52, 0.355), stuff.paper(plate.map));
  words.position.set(0, 1.02, d / 2 + 0.057);
  group.add(sign, words);
  const warm = paint.color.clone();
  return {
    group,
    lost(gone: boolean) {
      paint.color.copy(gone ? new THREE.Color('#5d646e') : warm);
    },
  };
}

function piston(id: number, face: string) {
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
    x.fillStyle = id < 4 ? '#e9edf1' : '#ffd9a0';
    x.fillRect(0, 0, 256, 256);
    x.fillStyle = '#141b24';
    x.textAlign = 'center';
    x.textBaseline = 'middle';
    x.font = `800 168px ${face}`;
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
  group.position.x = -APART - 1.98;
  return group;
}
