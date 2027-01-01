import { brand } from '../brand';
import { codeIsPublic } from '../ui/Code';
import { Copy } from '../ui/Copy';
import { Lit } from '../ui/Lit';
import { Skyline } from './Skyline';
import './try.css';

/** How to have it. The one ground that is all light. */
export function Try() {
  return (
    <div className="try">
      <div className="dissolve" aria-hidden />
      <section id="try" data-ground="lit" aria-labelledby="try-title">
        <div className="wrap">
          <div className="try__head">
            <Lit id="try-title" lines={['Now kill', 'your own.']} />
            <p>{codeIsPublic ? 'All of it is open: the code, every raw result, and the runs that failed.' : 'The code opens when the work is handed in. Until then these commands have nothing to fetch.'}</p>
          </div>
          <div className="try__ways">
            <Way title="Count our numbers again" words="With Python only, in some seconds. It counts every raw result line by line, and says where a number differs." code={`git clone ${brand.source} && cd astride\n./verify`} />
            <Way title="Kill a lender yourself" words="On one server with KVM and Linux 6.17: a real Linux on three halves, some of them killed. The halves are processes there, not servers." code="./try-it" />
            <Way title="Put it on your servers" words="Two or more. It installs as virtax does, and upgrades a cluster of virtax 0.1.29 in place. After that there is no way back to virtax’s own releases." code="./virtax-install up cluster.toml" to="/docs/start" />
          </div>
        </div>
        <Skyline />
      </section>
    </div>
  );
}

const Way = ({ title, words, code, to }: { title: string; words: string; code: string; to?: string }) => (
  <div className="way">
    <h3>{to ? <a href={to}>{title}</a> : title}</h3>
    <p>{words}</p>
    <div className="way__code" data-ground="night">
      <pre tabIndex={0}>{code}</pre>
      <Copy text={code} of={title} />
    </div>
  </div>
);
