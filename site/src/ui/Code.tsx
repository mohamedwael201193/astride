import type { ReactNode } from 'react';
import { brand } from '../brand';

/** The repository is opened when the work is handed in. Until then a page built without this has no link that leads nowhere. */
export const codeIsPublic = import.meta.env.VITE_CODE_IS_PUBLIC === '1';

/** A place in the repository: a link, or only its words. */
export function Code({ at = '', className, children }: { at?: string; className?: string; children: ReactNode }) {
  if (codeIsPublic)
    return (
      <a className={className} href={brand.source + at}>
        {children}
      </a>
    );
  return className ? null : <>{children}</>;
}
