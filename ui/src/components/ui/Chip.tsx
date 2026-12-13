import type { ButtonHTMLAttributes } from 'react';

/// A pill for filters and tags. A selected chip shows a check mark as well as the accent, so
/// its state isn't shown by colour alone.
export function Chip({
  selected = false,
  className,
  children,
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { selected?: boolean }) {
  return (
    <button
      type="button"
      aria-pressed={selected}
      className={`ui-chip${selected ? ' on' : ''}${className ? ` ${className}` : ''}`}
      {...rest}
    >
      {selected && <span className="ui-chip-check" aria-hidden />}
      {children}
    </button>
  );
}
