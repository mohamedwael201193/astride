import { useEffect, useMemo, useRef, useState } from 'react';

import { day } from '../lib/build';
import { late } from '../lib/late';
import { thousands, useNear } from '../lib/use';
import { type Lamps, longest, type Loss, seconds } from '../losses/lamps';
import { HOW } from '../losses/how';
import { Raw } from '../ui/Code';
import { Show, Window } from './Window';
import { type Tape, useTape } from './tape';

/** In how many seconds all of it goes by. */
const LONG = 16;

/** The losses of a long run that had come by a part of it, and the orders confirmed by the last of them. */
export function until({ losses, orders }: Pick<Lamps, 'losses' | 'orders'>, part: number) {
  const end = losses.at(-1)![2];
  const at = part * end;
  let many = 0;
  while (many < losses.length && losses[many]![2] <= at) many++;
  return { many, orders: part >= 1 ? orders : many ? losses[many - 1]![5] : 0, minutes: at / 60000 };
}

/** Hours of losses under open connections, in some seconds. */
export function Hours() {
  const [near, isNear] = useNear<HTMLDivElement>();
  const [lamps, setLamps] = useState<Lamps | null>();
  useEffect(() => {
    if (isNear) void late(() => import('../data/lamps.json')).then((all) => setLamps(all.default as unknown as Lamps | null), () => {});
  }, [isNear]);
  if (lamps === null) return null;
  return <div ref={near}>{lamps ? <Of lamps={lamps} /> : <section className="show" id="hours" style={{ minHeight: 760 }} />}</div>;
}

function Of({ lamps }: { lamps: Lamps }) {
  const { losses, how } = lamps;
  const [box, tape] = useTape(LONG);
  const now = until(lamps, tape.t / LONG);
  const clean = !lamps.wrong && !lamps.broken;
  const long = losses[longest(losses)]!;
  const hours = Math.round((losses.at(-1)![2] / 3.6e6) * 10) / 10;
  return (
    <Show
      id="hours"
      title={[`${thousands(losses.length)} ${HOW[how][1]}.`, clean ? 'No order lost.' : `${thousands(lamps.wrong)} answers wrong.`]}
      words={`Customers outside place orders over ${thousands(lamps.connections)} connections, for ${hours} hours. Each answer has the sum of all orders before it, so one that was lost or doubled would show in every answer after it.`}
      more={<a className="link" href="/play#printer">Print the receipt of any loss</a>}
    >
      <Window
        name={`${hours === 1 ? 'An hour' : `${hours} hours`} in ${LONG} seconds`}
        tape={tape}
        box={box}
        foot={
          <>
            Recorded {day(new Date(lamps.began).toISOString().slice(0, 10))}, on {lamps.where.replace(/ with .*/, '')}. <Raw file={lamps.file} />
          </>
        }
      >
        <div className="hours">
          <p className="hours__big num">
            <b>{thousands(now.orders)}</b>
            <span>orders confirmed, each once and in its place</span>
          </p>
          <Wires losses={losses} many={now.many} tape={tape} />
          <dl className="num">
            {(
              [
                ['servers reset so far', now.many],
                ['into it', `${Math.floor(now.minutes / 60)} h ${String(Math.floor(now.minutes % 60)).padStart(2, '0')} min`],
                ['answers wrong, at the end', lamps.wrong],
                ['connections broken, at the end', lamps.broken],
                ['longest until it was seen to go on', seconds(long[4])],
              ] as const
            ).map(([what, value]) => (
              <div key={what}>
                <dt>{what}</dt>
                <dd>{value}</dd>
              </div>
            ))}
          </dl>
        </div>
      </Window>
    </Show>
  );
}

/** A wire for each loss, when it came and as high as the machine took to go on; the last one is hot. */
function Wires({ losses, many, tape }: { losses: Loss[]; many: number; tape: Tape }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const most = useMemo(() => Math.max(...losses.map((one) => one[4])) * 1.08, [losses]);
  const end = losses.at(-1)![2];
  const [size, setSize] = useState(0);
  useEffect(() => {
    const watch = new ResizeObserver(() => setSize(canvas.current!.clientWidth));
    watch.observe(canvas.current!);
    return () => watch.disconnect();
  }, []);
  useEffect(() => {
    const c = canvas.current!;
    const [w, h, ratio] = [c.clientWidth, c.clientHeight, Math.min(2, devicePixelRatio)];
    if (!w) return;
    c.width = w * ratio;
    c.height = h * ratio;
    const pen = c.getContext('2d')!;
    pen.scale(ratio, ratio);
    pen.font = '400 16px "Jersey 25"';
    const step = most > 4000 ? 2000 : most > 2000 ? 1000 : 500;
    for (let at = step; at <= most; at += step) {
      const y = h - 24 - (h - 54) * (at / most);
      pen.fillStyle = '#332d23';
      pen.fillRect(0, y, w, 1);
      pen.fillStyle = '#9c9484';
      pen.textAlign = 'right';
      pen.fillText(`${at / 1000} s`, w, y - 5);
      pen.textAlign = 'left';
    }
    losses.forEach((one, i) => {
      const x = 6 + (one[2] / end) * (w - 64);
      const y = h - 24 - (h - 54) * (one[4] / most);
      const isPast = i < many;
      const age = tape.goes ? many - 1 - i : 9;
      const hot = isPast ? Math.max(0, 1 - age / 5) : 0;
      pen.fillStyle = isPast ? `rgb(${150 + 105 * hot} ${92 + 80 * hot} ${34 + 60 * hot})` : '#231e17';
      pen.fillRect(x - 0.5 - hot, y, 1 + hot * 2, h - 24 - y);
      if (!isPast) return;
      if (hot) {
        const glow = pen.createRadialGradient(x, y, 0, x, y, 34 * hot + 6);
        glow.addColorStop(0, 'rgb(255 190 90 / 0.9)');
        glow.addColorStop(1, 'rgb(255 110 10 / 0)');
        pen.fillStyle = glow;
        pen.fillRect(x - 44, y - 44, 88, 88);
      }
      pen.fillStyle = hot ? '#fff3dc' : '#ffa733';
      pen.fillRect(Math.round(x - 2 - hot), Math.round(y - 2 - hot), 4 + 2 * hot, 4 + 2 * hot);
    });
    pen.fillStyle = '#5b5347';
    pen.fillRect(0, h - 24, w, 2);
    pen.fillStyle = '#aaa59b';
    pen.fillText('the first loss', 0, h - 4);
    pen.textAlign = 'right';
    pen.fillText('the last', w - 52, h - 4);
  }, [many, size, tape.goes]); // eslint-disable-line
  return <canvas ref={canvas} role="img" aria-label={`${losses.length} losses in the order in which they came. The machine was seen to go on after ${seconds(Math.min(...losses.map((one) => one[4])))} at the least and ${seconds(Math.max(...losses.map((one) => one[4])))} at the most.`} />;
}
