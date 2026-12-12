import { useEffect, useRef, useState } from 'react';
import { useStore } from '../store';

/// The playback position in ms. Between the core's 4 Hz position events it is moved on by the
/// clock every `everyMs` (a progress bar needs no more than the events; lyrics a little more), so
/// a component using it redraws only that often, never every frame.
export function usePosition(everyMs = 250): number {
  const status = useStore((s) => s.player?.status);
  const reported = useStore((s) => s.position.ms);
  const durationMs = useStore((s) => s.player?.durationMs ?? 0);
  const anchor = useRef({ pos: 0, at: 0 });
  const [live, setLive] = useState(0);
  useEffect(() => {
    anchor.current = { pos: reported, at: performance.now() };
  }, [reported]);
  useEffect(() => {
    if (status !== 'playing' || everyMs >= 250) return;
    const timer = setInterval(() => {
      setLive(anchor.current.pos + Math.min(500, performance.now() - anchor.current.at));
    }, everyMs);
    return () => clearInterval(timer);
  }, [status, everyMs]);
  const now = status === 'playing' && everyMs < 250 ? Math.max(live, reported) : reported;
  return Math.min(now, durationMs);
}
