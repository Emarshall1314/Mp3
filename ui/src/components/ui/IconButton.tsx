import type { ButtonHTMLAttributes, ReactNode } from 'react';

/// A round button holding only an icon. `label` is required: it's the accessible name and the
/// tooltip. `chip` puts the icon in a frosted circle (secondary actions, card icons); `active`
/// marks a toggled-on state with the accent and an outline, not colour alone.
export function IconButton({
  label,
  chip = false,
  active = false,
  className,
  children,
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & {
  label: string;
  chip?: boolean;
  active?: boolean;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      aria-pressed={active || undefined}
      className={`ui-icon-button${chip ? ' ui-icon-chip' : ''}${active ? ' on' : ''}${className ? ` ${className}` : ''}`}
      {...rest}
    >
      {children}
    </button>
  );
}
