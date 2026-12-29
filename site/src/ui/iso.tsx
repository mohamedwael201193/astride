/** The engine in fine lines, seen from above and to one side. Everything is placed
 *  in the machine's own measures and projected here. */
export const at = (x: number, y: number, z = 0): [number, number] => [(x - y) * 0.866, (x + y) * 0.5 - z];
const xy = (...points: [number, number, number][]) => points.map(([x, y, z]) => at(x, y, z).map((n) => n.toFixed(1)).join(' ')).join('L');
export const path = (...points: [number, number, number][]) => `M${xy(...points)}`;
export const face = (...points: [number, number, number][]) => `${path(...points)}Z`;

/** A block: its top and the two sides that are seen. */
export function Block({ x, y, w, d, h }: { x: number; y: number; w: number; d: number; h: number }) {
  return (
    <g className="iso__block">
      <path className="iso__left" pathLength={1} d={face([x, y + d, 0], [x + w, y + d, 0], [x + w, y + d, h], [x, y + d, h])} />
      <path className="iso__right" pathLength={1} d={face([x + w, y, 0], [x + w, y + d, 0], [x + w, y + d, h], [x + w, y, h])} />
      <path className="iso__top" pathLength={1} d={face([x, y, h], [x + w, y, h], [x + w, y + d, h], [x, y + d, h])} />
      {[0.14, 0.28, 0.42].map((part) => (
        <path key={part} className="iso__fin" pathLength={1} d={path([x + w * part, y + d, h * 0.18], [x + w * part, y + d, h * 0.62])} />
      ))}
    </g>
  );
}

/** A flat ring on a top face: a bore, or the crown of a piston. */
function Ring({ x, y, z, r, className }: { x: number; y: number; z: number; r: number; className: string }) {
  const [cx, cy] = at(x, y, z);
  return <ellipse className={className} pathLength={1} cx={cx} cy={cy} rx={r * 1.225} ry={r * 0.707} />;
}

/** One processor: a piston in its bore, with its number. `beat` shifts its stroke. */
export function Piston({ x, y, z, n, beat }: { x: number; y: number; z: number; n: number; beat: number }) {
  const r = 17;
  const [cx, cy] = at(x, y, z);
  const [rx, ry, high] = [r * 1.225, r * 0.707, 30];
  const [, tip] = at(x, y, z + high);
  return (
    <g>
      <Ring x={x} y={y} z={z} r={r + 4} className="iso__bore" />
      <g className="iso__piston" style={{ animationDelay: `${-beat * 0.22}s` }}>
        <path pathLength={1} d={`M${cx - rx} ${cy}V${tip}A${rx} ${ry} 0 0 1 ${cx + rx} ${tip}V${cy}A${rx} ${ry} 0 0 1 ${cx - rx} ${cy}Z`} />
        <Ring x={x} y={y} z={z + high} r={r} className="iso__crown" />
        <path className="iso__groove" pathLength={1} d={`M${cx - rx} ${tip + 8}A${rx} ${ry} 0 0 0 ${cx + rx} ${tip + 8}`} />
        <text x={cx} y={tip + 4}>
          {n}
        </text>
      </g>
    </g>
  );
}

export const Bore = ({ x, y, z }: { x: number; y: number; z: number }) => <Ring x={x} y={y} z={z} r={21} className="iso__bore" />;

/** A wheel on the end of the shaft, which stands along x. */
export function Flywheel({ x, y, z, r }: { x: number; y: number; z: number; r: number }) {
  const [cx, cy] = at(x, y, z);
  // A circle in the y-z plane, as it is seen.
  return (
    <g className="iso__wheel" transform={`translate(${cx} ${cy}) matrix(0.866 -0.5 0 1 0 0)`}>
      <circle pathLength={1} r={r} />
      <circle pathLength={1} r={r * 0.72} />
      <g className="iso__spin">
        {[0, 72, 144, 216, 288].map((a) => (
          <circle key={a} r={r * 0.11} cx={Math.cos((a * Math.PI) / 180) * r * 0.45} cy={Math.sin((a * Math.PI) / 180) * r * 0.45} />
        ))}
      </g>
    </g>
  );
}
