import type { HTMLAttributes } from 'react';

/// A frosted glass card: the one surface for grouping things on a screen. `solid` is for
/// text-heavy content that shouldn't sit on glass.
export function Card({
  solid = false,
  className,
  ...rest
}: HTMLAttributes<HTMLDivElement> & { solid?: boolean }) {
  return (
    <div
      className={`ui-card${solid ? ' ui-card-solid' : ''}${className ? ` ${className}` : ''}`}
      {...rest}
    />
  );
}
