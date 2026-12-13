import type { ButtonHTMLAttributes, ReactNode } from 'react';

export type ButtonVariant = 'primary' | 'secondary' | 'quiet';

/// The app's one button. Primary is the single main action on a screen (the accent pill);
/// secondary is a frosted pill; quiet is text only. `loading` keeps the label's width and
/// shows a spinner, and the button can't be pressed meanwhile.
export function Button({
  variant = 'secondary',
  icon,
  loading = false,
  disabled,
  className,
  children,
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: ButtonVariant;
  icon?: ReactNode;
  loading?: boolean;
}) {
  return (
    <button
      type="button"
      className={`ui-button ui-button-${variant}${className ? ` ${className}` : ''}`}
      disabled={disabled || loading}
      aria-busy={loading || undefined}
      {...rest}
    >
      {loading ? <span className="ui-spinner" aria-hidden /> : icon}
      {children}
    </button>
  );
}
