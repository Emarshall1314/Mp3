import type { ReactNode } from 'react';
import { Artwork } from '../Artwork';

/// A square of artwork (or its gradient placeholder) with a frosted pill label along the
/// bottom. For playlists, mixes and moods. `onOpen` makes the whole tile a button; `action`
/// is an optional round button at the end of the label (play).
export function ArtworkTile({
  hash,
  title,
  subtitle,
  size,
  action,
  onOpen,
}: {
  hash: string | null;
  title: string;
  subtitle?: string;
  size: number;
  action?: ReactNode;
  onOpen?: () => void;
}) {
  const label = (
    <span className="ui-tile-label">
      <span className="ui-tile-text">
        <span className="ui-tile-title">{title}</span>
        {subtitle && <span className="ui-tile-subtitle">{subtitle}</span>}
      </span>
    </span>
  );
  return (
    <div className="ui-tile" style={{ width: size }}>
      {onOpen ? (
        <button type="button" className="ui-tile-open" onClick={onOpen} aria-label={title}>
          <Artwork hash={hash} size={size} alt="" />
        </button>
      ) : (
        <Artwork hash={hash} size={size} alt="" />
      )}
      {label}
      {action && <span className="ui-tile-action">{action}</span>}
    </div>
  );
}
