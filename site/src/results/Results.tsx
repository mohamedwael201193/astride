import { useDeferredValue, useEffect, useMemo, useRef, useState } from 'react';

import faultless from '../data/shelf.json';
import said from '../data/said.json';
import { type Build, day, on, which } from '../lib/build';
import { Speedup, Tried } from '../gains/Gains';
import { Losses } from '../losses/Losses';
import { Database } from '../proof/Database';
import { Race } from '../proof/Race';
import { Run } from '../run/Run';
import { Backdrop } from '../ui/Backdrop';
import { Code, codeIsPublic, fileAt } from '../ui/Code';
import { End } from '../ui/End';
import { Lit } from '../ui/Lit';
import { Nav } from '../ui/Nav';
import './results.css';

type File = { name: string; group: number | null; says: string | null; build: Build | null; lines: number; numbers: [string, string][] };
const { asked, files, papers = [] } = faultless as unknown as { asked: string[]; files: File[]; papers?: { name: string; title: string }[] };
const physical = files.filter((file) => file.build?.physical).length;
/** Of what the README says of a result only what is a sentence by itself. */
const sentence = (file: File) => {
  const words = file.says ?? (said as Record<string, string | null>)[file.name];
  return words && words.length > 30 ? `${words}.` : null;
};
const figure = (value: string) => (/^\d{5,}$/.test(value) ? Number(value).toLocaleString('en-US') : value);

const PARTS = [
  ['speed', 'Speed'],
  ['count', 'The count'],
  ['programs', 'Programs'],
  ['losses', 'Losses'],
  ['run', 'One run'],
  ['database', 'Database'],
  ['files', 'Every file'],
] as const;

/** What was measured, first what it came to, and then every file with all its numbers. */
export default function Results() {
  return (
    <div data-ground="night" className="results">
      <Backdrop />
      <Nav ground="night" />
      <main id="main" tabIndex={-1} className="before-it">
        <section className="results__top" data-ground="night" aria-labelledby="results-title">
          <div className="wrap results__head">
            <Lit as="h1" id="results-title" lines={['Every number,', 'and its file.']} warm now />
            <p>
              Nothing on this site is a number that somebody typed. A tool wrote {files.length ? `${files.length} files` : 'files'} on the servers, a script reads them, and what has no file is not said. <a href="/docs/measures">How to measure it again</a>.
            </p>
          </div>
        </section>
        <Parts />
        <Speedup />
        <Race />
        <Tried />
        <Losses />
        <Run />
        <Database />
        <Files />
      </main>
      <div className="before-it">
        <End />
      </div>
    </div>
  );
}

/** Which part is read, and the way to the others. */
function Parts() {
  const [here, setHere] = useState('');
  const [there, setThere] = useState<string[]>([]);
  useEffect(() => {
    setThere(PARTS.map(([id]) => id).filter((id) => document.getElementById(id)));
    const look = () => setHere(PARTS.map(([id]) => id).filter((id) => (document.getElementById(id)?.getBoundingClientRect().top ?? Infinity) < innerHeight * 0.4).at(-1) ?? '');
    look();
    addEventListener('scroll', look, { passive: true });
    // What is loaded late pushes the rest down.
    const size = new ResizeObserver(look);
    size.observe(document.body);
    return () => {
      size.disconnect();
      removeEventListener('scroll', look);
    };
  }, []);
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const [all, one] = [list.current, list.current?.querySelector<HTMLElement>('[aria-current]')];
    if (all && one) all.scrollTo({ left: one.offsetLeft - all.clientWidth / 2 + one.offsetWidth / 2, behavior: 'smooth' });
  }, [here]);
  return (
    <nav className="parts" aria-label="Parts of the results">
      <div className="wrap" ref={list}>
        {PARTS.filter(([id]) => !there.length || there.includes(id)).map(([id, name]) => (
          <a key={id} href={`#${id}`} aria-current={here === id || undefined}>
            {name}
          </a>
        ))}
      </div>
    </nav>
  );
}

/** Every result, with what was asked, all its numbers, and the file that they are from. */
function Files() {
  const [typed, setTyped] = useState('');
  const wanted = useDeferredValue(typed).toLowerCase().trim();
  const groups = useMemo(
    () =>
      [...asked.keys(), null]
        .map((group) => ({
          title: group === null ? 'And also' : asked[group]!,
          files: files.filter((file) => file.group === group && (!wanted || `${file.name} ${group === null ? '' : asked[group]} ${file.numbers.flat().join(' ')}`.toLowerCase().includes(wanted))),
        }))
        .filter((group) => group.files.length),
    [wanted],
  );
  return (
    <section className="files" id="files" data-ground="night" aria-labelledby="files-title">
      <div className="wrap">
        <div className="results__head">
          <Lit id="files-title" lines={['All the files.']} />
          <div>
            <p>
              Each begins with the servers and the build, has a control that had to be found, and ends with one line of numbers. Here is that line of each.
            </p>
            {physical > 0 && (
              <p>
                {physical} of them {physical > 1 ? 'are' : 'is'} from physical servers, and {physical > 1 ? 'stand' : 'stands'} beside the rest, in no sum with it.
                {papers.map((paper) => (
                  <span key={paper.name}>
                    {' '}
                    <Code at={`/blob/main/worker/try/halves/results/${paper.name}`}>What those servers are</Code>, by the provider and by themselves.
                  </span>
                ))}
              </p>
            )}
            <label>
              <span className="sr-only">Search in the results</span>
              <input type="search" placeholder="Search in all of them" value={typed} onChange={(event) => setTyped(event.target.value)} />
            </label>
          </div>
        </div>
        {groups.map((group) => (
          <div className="files__group" key={group.title}>
            <h3>{group.title}</h3>
            <div>
              {group.files.map((file) => {
                const path = `worker/try/halves/results/${file.name}.txt`;
                return (
                  <details key={file.name} open={!!wanted && group.files.length < 4}>
                    <summary>
                      <b>
                        {file.name.replace('metal/', '')}
                        {file.build?.physical && <small>physical servers</small>}
                      </b>
                      <span>{sentence(file) ?? `${file.numbers.length} numbers from ${file.lines.toLocaleString('en-US')} lines`}</span>
                    </summary>
                    {file.build && (
                      <p>
                        {day(file.build.day)}, on {file.build.servers > 1 ? on(file.build) : 'one server'}, with {which(file.build)}.{' '}
                        {codeIsPublic ? <a href={fileAt(path)}>The raw file</a> : <code>{path}</code>}
                      </p>
                    )}
                    <dl className="num">
                      {file.numbers.map(([name, value], i) => (
                        <div key={i}>
                          <dt>{name}</dt>
                          <dd>{figure(value)}</dd>
                        </div>
                      ))}
                    </dl>
                  </details>
                );
              })}
            </div>
          </div>
        ))}
        {!files.length && <p className="results__none">They are being measured for the build that is here, and come as they are done.</p>}
        {files.length > 0 && !groups.length && (
          <p className="results__none">
            No result has “{typed}” in it.{' '}
            <button className="btn btn--line btn--sm" onClick={() => setTyped('')}>
              Show all of them
            </button>
          </p>
        )}
      </div>
    </section>
  );
}
