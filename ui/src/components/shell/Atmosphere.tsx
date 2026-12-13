import { useEffect } from 'react';
import { api } from '../../api';
import { useCurrentTrack } from '../../hooks/useCurrentTrack';

const GLOWS = ['--glow-1', '--glow-2', '--glow-3'] as const;

/// The moving gradient behind every screen: three soft glows drifting slowly. While a song
/// plays they take its cover's colours; otherwise the theme's own (tokens.css).
export function Atmosphere() {
  const track = useCurrentTrack();
  const hash = track?.artHash ?? null;
  useEffect(() => {
    const root = document.documentElement.style;
    const clear = () => GLOWS.forEach((g) => root.removeProperty(g));
    if (!hash) {
      clear();
      return;
    }
    let live = true;
    api.artworkPalette(hash).then(
      (colors) => {
        if (!live || colors.length === 0) return;
        GLOWS.forEach((g, i) => {
          const c = colors[i % colors.length];
          if (c) root.setProperty(g, `rgb(${c.join(' ')})`);
        });
      },
      () => live && clear(),
    );
    return () => {
      live = false;
    };
  }, [hash]);
  return (
    <div className="atmosphere" aria-hidden>
      <span />
      <span />
      <span />
    </div>
  );
}
