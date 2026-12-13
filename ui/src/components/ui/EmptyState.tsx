import type { ReactNode } from 'react';

/// What a screen shows when there's nothing in it yet, or when loading it failed: a soft orb,
/// a heading, a sentence saying what to do next, and at most one action.
export function EmptyState({
  title,
  children,
  action,
  compact = false,
}: {
  title: string;
  children?: ReactNode;
  action?: ReactNode;
  compact?: boolean;
}) {
  return (
    <section className={`ui-empty${compact ? ' compact' : ''}`}>
      <span className="ui-orb" aria-hidden />
      <h2>{title}</h2>
      {children && <p>{children}</p>}
      {action}
    </section>
  );
}
