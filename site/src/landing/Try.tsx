import { useState } from 'react';

import json from '../data/asks.json';
import { brand } from '../brand';
import { codeIsPublic } from '../ui/Code';
import { Flat, rowsOf } from '../machine/Flat';
import { lenderOf } from '../machine/state';
import { Copy } from '../ui/Copy';
import { Lit } from '../ui/Lit';
import './try.css';

type Ask = { lines: string[] };
const asks = json as unknown as { refused: Ask; made: Ask } | null;
/** Of what it printed, the lines that answer the question. */
const answers = (lines: string[]) => lines.filter((line) => /^\$|error|why|Phase|Worker|Processors|Lent/.test(line)).map((line) => (line.length > 150 ? `${line.slice(0, line.indexOf(';', 90) + 1)} …` : line));

/** The same request, asked of both: what it is for in one look. And how to have it. */
export function Try() {
  const [mine, setMine] = useState(true);
  return (
    <section className="try" id="try" data-ground="night" aria-labelledby="try-title">
      <div className="wrap">
        <Lit id="try-title" lines={['Ask for eight processors', 'where a server has two.']} />
        {asks && (
          <div className="term frame" data-mine={mine || undefined}>
            <div className="term__tabs" role="group" aria-label="Who is asked">
              <button aria-pressed={!mine} onClick={() => setMine(false)}>
                virtax 0.1.28
              </button>
              <button aria-pressed={mine} onClick={() => setMine(true)}>
                this fork
              </button>
            </div>
            <pre key={String(mine)} tabIndex={0} aria-label="What it answers">
              {answers((mine ? asks.made : asks.refused).lines).map((line, i) => (
                <span key={i} style={{ animationDelay: `${i ? 0.35 + i * 0.09 : 0}s` }} data-is={line.startsWith('$') ? 'asked' : /error/.test(line) ? 'error' : /Lent/.test(line) ? 'lent' : undefined}>
                  {line}
                </span>
              ))}
            </pre>
            <div className="term__drawn">
              <Flat of={rowsOf(mine ? lenderOf : () => null)} says={mine ? 'A drawing: eight processors of one machine, two on each of four servers' : 'A drawing: four servers, and no machine on them'} />
            </div>
          </div>
        )}
        <div className="try__ways">
          <Way title="Count our numbers again" words="With Python only, in some seconds. It counts every raw result line by line, and says where a number differs." code={`git clone ${brand.source} && cd astride\n./verify`} />
          <Way title="Kill a lender yourself" words="On one server with KVM and Linux 6.17: a real Linux on three halves, some of them killed. The halves are processes there, not servers." code="./try-it" />
          <Way title="Put it on your servers" words="Two or more. It installs as virtax does, and upgrades a cluster of virtax 0.1.28 in place. After that there is no way back to virtax’s own releases." code="./virtax-install up cluster.toml" to="/docs/start" />
        </div>
        {!codeIsPublic && <p className="try__note">The code opens when the work is handed in. Until then these commands have nothing to fetch.</p>}
      </div>
    </section>
  );
}

const Way = ({ title, words, code, to }: { title: string; words: string; code: string; to?: string }) => (
  <div className="way">
    <h3>{to ? <a href={to}>{title}</a> : title}</h3>
    <p>{words}</p>
    <div className="way__code">
      <pre tabIndex={0}>{code}</pre>
      <Copy text={code} of={title} />
    </div>
  </div>
);
