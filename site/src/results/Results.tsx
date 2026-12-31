import { useDeferredValue, useMemo, useState } from 'react';

import faultless from '../data/shelf.json';
import said from '../data/said.json';
import { type Build, day, on, which } from '../lib/build';
import { Light } from '../docs/Docs';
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

/** Every result, with what was asked, all its numbers, and the file that they are from. */
export default function Results() {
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
    <div data-ground="page" className="results">
      <Nav>
        <Light />
      </Nav>
      <main id="main" tabIndex={-1} className="wrap">
        <div className="results__head">
          <Lit as="h1" lines={['Every number,', 'and its file.']} now />
          <div>
            <p>
              {files.length ? `${files.length} results, each` : 'Each is'} as the tool wrote it on the servers. A file begins with the servers and the build, has a control that had to be found, and ends with one line of numbers. Here is that line of each. <a href="/docs/measures">How to measure it again</a>.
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
          <section key={group.title}>
            <h2>{group.title}</h2>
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
          </section>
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
      </main>
      <End />
    </div>
  );
}
