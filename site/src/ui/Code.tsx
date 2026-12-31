import type { ReactNode } from 'react';

import { brand } from '../brand';

/** Whether the repository can be opened by anybody. Until then no link leads there. */
export const codeIsPublic = import.meta.env.VITE_CODE_IS_PUBLIC === '1';
export const fileAt = (path: string, line?: number) => `${brand.source}/blob/main/${path}${line ? `#L${line}` : ''}`;

/** A link to a result, or, until it can be opened, where it is. */
export const Raw = ({ file }: { file: string }) =>
  codeIsPublic ? (
    <a className="link" href={fileAt(file)}>
      The raw file
    </a>
  ) : (
    <code>{file.split('results/')[1] ?? file}</code>
  );

/** A link into the code, or only its words. */
export function Code({ at = '', className, children }: { at?: string; className?: string; children: ReactNode }) {
  if (!codeIsPublic) return className?.includes('btn') ? null : <span>{children}</span>;
  return (
    <a className={className ?? 'link'} href={at.startsWith('http') ? at : `${brand.source}${at}`}>
      {children}
    </a>
  );
}
