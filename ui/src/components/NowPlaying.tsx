import { VoiceButton } from '../voice/VoiceSheet';
import { type RefObject, useCallback, useEffect, useRef, useState } from 'react';
import {
  Cast,
  ChevronDown,
  Ellipsis,
  ListMusic,
  MessageSquareQuote,
  Pause,
  Play,
  Repeat,
  Repeat1,
  Shuffle,
  SkipBack,
  SkipForward,
} from 'lucide-react';
import { trackMenu } from '../actions';
import type { MenuItem } from '../store';
import type { TrackRow } from '../types';
import { api } from '../api';
import { usePhone } from '../hooks/usePhone';
import { useCurrentTrack } from '../hooks/useCurrentTrack';
import { attempt, useStore } from '../store';
import { Artwork } from './Artwork';
import { LyricsView } from './LyricsView';
import { useModal } from '../hooks/useModal';
import { useLook } from '../hooks/useAppearance';
import { useLens, useLiquid } from '../hooks/useGlass';
import { NO_SWIPE, swipeAxis, swipeDone } from '../hooks/useSwipeBack';
import { Visualizer } from './Visualizer';
import { Scrubber, VolumeControl } from './PlayerBar';
import { QueuePanel } from './QueuePanel';
import { CastButton } from './CastButton';

type Rgb = [number, number, number];

/// Calm defaults for artwork without colours (or none at all).
const FALLBACK: Rgb[] = [
  [58, 64, 92],
  [92, 54, 84],
  [40, 70, 80],
  [70, 70, 70],
];

/// Full-screen Now Playing: big artwork over a gradient drawn from its colours, transport, and a
/// lyrics or queue panel.
export function NowPlaying() {
  const open = useStore((s) => s.nowPlaying);
  const setOpen = useStore((s) => s.setNowPlaying);
  const panel = useStore((s) => s.nowPlayingPanel);
  const setPanel = useStore((s) => s.setNowPlayingPanel);
  const player = useStore((s) => s.player);
  const castTo = useStore((s) => s.cast?.connected ?? null);
  const track = useCurrentTrack();
  const [palette, setPalette] = useState<{ hash: string; colors: Rgb[] } | null>(null);
  const hash = track?.artHash ?? null;
  const style = useLook((s) => s.look.layout.nowPlaying);
  const fromLeft = useStore((s) => s.nowPlayingFromLeft);

  // Lyrics-first opens on the lyrics.
  useEffect(() => {
    if (open && style === 'lyrics') setPanel('lyrics');
  }, [open, style, setPanel]);

  useEffect(() => {
    if (!open || !hash) return;
    let live = true;
    api.artworkPalette(hash).then(
      (colors) => live && setPalette({ hash, colors }),
      () => live && setPalette({ hash, colors: [] }),
    );
    return () => {
      live = false;
    };
  }, [open, hash]);

  const dialog = useRef<HTMLDivElement>(null);
  const phone = usePhone();
  const liquid = useLiquid();
  const glass = liquid ? ' glass-button glass-lit' : '';
  const playButton = useRef<HTMLButtonElement>(null);
  useLens(playButton, liquid && open);
  const close = useCallback(() => setOpen(false), [setOpen]);
  useModal(open, dialog, close);
  useSheetGestures(dialog, open && phone, close);

  if (!open) return null;
  const repeat = player?.repeat ?? 'off';
  const nextRepeat = repeat === 'off' ? 'all' : repeat === 'all' ? 'one' : 'off';
  const menuAt = (x: number, y: number) => {
    if (track) useStore.getState().openMenu(x, y, nowPlayingMenu(track, close));
  };
  // The last song's colours stay until the new song's arrive, then fade across (no flash of
  // the fallback colours in between).
  const found = palette?.colors ?? [];
  const colors = FALLBACK.map((f, i) => found[i] ?? found[0] ?? f);
  const playing = player?.status === 'playing';
  const toggles = (
    <div className="np-panel-toggles">
      <CastButton className={`icon-button${glass}`} />
      <VoiceButton className={`icon-button${glass}`} />
      <button
        className={`icon-button${glass} ${panel === 'lyrics' ? 'active' : ''}`}
        aria-pressed={panel === 'lyrics'}
        aria-label="Lyrics"
        title="Lyrics"
        onClick={() => setPanel(panel === 'lyrics' ? null : 'lyrics')}
      >
        <MessageSquareQuote size={18} />
      </button>
      <button
        className={`icon-button${glass} ${panel === 'queue' ? 'active' : ''}`}
        aria-pressed={panel === 'queue'}
        aria-label="Queue"
        title="Queue"
        onClick={() => setPanel(panel === 'queue' ? null : 'queue')}
      >
        <ListMusic size={18} />
      </button>
    </div>
  );

  return (
    <div
      ref={dialog}
      className="now-playing-view"
      data-style={style}
      style={fromLeft ? { transform: 'translateX(-100%)', animation: 'none' } : undefined}
      role="dialog"
      aria-modal="true"
      aria-label="Now playing"
    >
      <div className="np-bg" aria-hidden>
        {colors.map((c, i) => (
          <span
            key={i}
            className={`np-blob b${i}`}
            style={{ backgroundColor: `rgb(${c.join(' ')})` }}
          />
        ))}
      </div>
      {phone && (
        <div className="np-grab" aria-hidden>
          <span />
        </div>
      )}
      <header className="np-top">
        <button
          className={`icon-button${glass}`}
          aria-label="Close now playing"
          title="Close (Esc)"
          onClick={() => setOpen(false)}
        >
          <ChevronDown size={22} />
        </button>
      </header>

      <div className={`np-body ${panel && style !== 'minimal' ? 'with-panel' : ''}`}>
        <div className="np-main">
          <div
            className={`np-art ${playing ? 'playing' : 'paused'}`}
            // Holding the artwork (or right-clicking it): go to the album or artist, and the rest.
            onContextMenu={(e) => {
              e.preventDefault();
              menuAt(e.clientX, e.clientY);
            }}
          >
            <Artwork hash={hash} size={1024} alt={track ? `${track.album} artwork` : ''} />
          </div>
          <div className="np-info-row">
            <div className="np-info">
              <h1>{track?.title ?? 'Not playing'}</h1>
              <p className="np-artist">{track?.artist ?? ''}</p>
              {track?.album && <p className="np-album">{track.album}</p>}
              {castTo && (
                <p className="np-cast">
                  <Cast size={16} aria-hidden /> {castTo.name}
                </p>
              )}
            </div>
            <button
              className={`icon-button${glass}`}
              aria-label="More"
              title="More"
              disabled={!track}
              onClick={(e) => {
                const r = e.currentTarget.getBoundingClientRect();
                menuAt(r.left, r.bottom + 4);
              }}
            >
              <Ellipsis size={20} />
            </button>
          </div>
          {style === 'visualizer' && <Visualizer color="#ffffff" />}
          <div className="np-controls">
            <Scrubber />
            <div className="np-transport">
              <button
                className={`icon-button np-mode ${player?.shuffle ? 'active' : ''}`}
                aria-pressed={player?.shuffle ?? false}
                aria-label="Shuffle"
                title="Shuffle"
                disabled={!track}
                onClick={() => void attempt(api.setShuffle(!player?.shuffle))}
              >
                <Shuffle size={22} />
              </button>
              <button
                className="icon-button"
                aria-label="Previous"
                disabled={!track}
                onClick={() => void attempt(api.previous())}
              >
                <SkipBack size={28} fill="currentColor" />
              </button>
              <button
                ref={playButton}
                className={`icon-button np-play${liquid ? ' glass-lit' : ''}`}
                aria-label={playing ? 'Pause' : 'Play'}
                disabled={!track}
                onClick={() => void attempt(api.toggle())}
              >
                {playing ? (
                  <Pause size={40} fill="currentColor" />
                ) : (
                  <Play size={40} fill="currentColor" />
                )}
              </button>
              <button
                className="icon-button"
                aria-label="Next"
                disabled={!track}
                onClick={() => void attempt(api.next())}
              >
                <SkipForward size={28} fill="currentColor" />
              </button>
              <button
                className={`icon-button np-mode ${repeat !== 'off' ? 'active' : ''}`}
                aria-pressed={repeat !== 'off'}
                aria-label={
                  repeat === 'one' ? 'Repeat one' : repeat === 'all' ? 'Repeat all' : 'Repeat off'
                }
                title={repeat === 'one' ? 'Repeat one' : repeat === 'all' ? 'Repeat all' : 'Repeat'}
                disabled={!track}
                onClick={() => void attempt(api.setRepeat(nextRepeat))}
              >
                {repeat === 'one' ? <Repeat1 size={22} /> : <Repeat size={22} />}
              </button>
            </div>
            {(style !== 'minimal' || !phone) && (
              <div className="np-controls-foot">
                {!phone && <VolumeControl />}
                {style !== 'minimal' && toggles}
              </div>
            )}
          </div>
        </div>
        {panel && style !== 'minimal' && (
          <div className="np-panel">
            {panel === 'lyrics' ? <LyricsView trackId={player?.trackId ?? null} /> : <QueuePanel />}
          </div>
        )}
      </div>
    </div>
  );
}

/// The song's menu from Now Playing, going-to first: Now Playing closes on the way there.
function nowPlayingMenu(t: TrackRow, close: () => void): MenuItem[] {
  const go = (label: string, run: () => void): MenuItem => ({
    label,
    run: () => {
      close();
      run();
    },
  });
  const navigate = useStore.getState().navigate;
  const items: MenuItem[] = [];
  if (t.albumId !== null) {
    const id = t.albumId;
    items.push(go(`Go to Album: ${t.album}`, () => navigate({ name: 'album', id })));
  }
  // The album's artist, and the song's own when it differs and is one name (not "A, B & C").
  const solo = t.artist && !/,|&| feat\.? | ft\.? | x /i.test(t.artist) ? t.artist : null;
  const artists = [...new Set([t.albumartist, solo].filter((a): a is string => !!a))];
  for (const a of artists)
    items.push(go(`Go to Artist: ${a}`, () => navigate({ name: 'artist', artist: a })));
  const rest = trackMenu(t).filter((i) => !i.label.startsWith('Go to'));
  return [...items, ...rest];
}

/// Now Playing on a phone follows the finger: dragged down it slides away (closing), swiped right
/// it slides off to where the music was started from (the album or page), and either springs
/// back if let go too soon.
function useSheetGestures(ref: RefObject<HTMLElement | null>, on: boolean, close: () => void) {
  useEffect(() => {
    const sheet = ref.current;
    if (!sheet || !on) return;
    let start: { x: number; y: number; t: number } | null = null;
    let axis: 'x' | 'y' | null = null;
    let moved = 0;
    let was: Pick<ReturnType<typeof useStore.getState>, 'route' | 'back' | 'forward'> | null = null;
    const down = (e: PointerEvent) => {
      if (e.button !== 0 || (e.target as Element).closest(NO_SWIPE)) return;
      start = { x: e.clientX, y: e.clientY, t: e.timeStamp };
      axis = null;
    };
    const move = (e: PointerEvent) => {
      if (!start) return;
      const dx = e.clientX - start.x;
      const dy = e.clientY - start.y;
      if (!axis) {
        axis = swipeAxis(dx, dy);
        // Swiping right: the page the music came from is put underneath straight away, so it's
        // there as Now Playing slides off (and put back if the swipe is let go early).
        if (axis === 'x') {
          const s = useStore.getState();
          was = { route: s.route, back: s.back, forward: s.forward };
          s.goToPlaySource();
        }
      }
      // Lyrics and the queue scroll up and down themselves.
      if (axis === 'y' && (e.target as Element).closest('.np-panel')) axis = null;
      if (!axis) return;
      const d = Math.max(0, axis === 'x' ? dx : dy);
      sheet.style.transition = 'none';
      sheet.style.transform =
        axis === 'x' ? `translateX(${d}px) scale(${1 - d / 4000})` : `translateY(${d}px)`;
      sheet.style.borderRadius = `${Math.min(36, d / 4)}px`;
    };
    const up = (e: PointerEvent) => {
      const from = start;
      start = null;
      if (!from || !axis) return;
      moved = e.timeStamp;
      const d = axis === 'x' ? e.clientX - from.x : e.clientY - from.y;
      const size = axis === 'x' ? innerWidth : innerHeight;
      if (swipeDone(d, e.timeStamp - from.t, size)) {
        sheet.style.transition = 'transform 220ms ease-in';
        sheet.style.transform =
          axis === 'x' ? `translateX(${innerWidth}px)` : `translateY(${innerHeight}px)`;
        setTimeout(close, 200);
        was = null;
      } else {
        sheet.style.transition = 'transform 420ms var(--ease-spring), border-radius 300ms';
        sheet.style.transform = '';
        sheet.style.borderRadius = '';
        // Let go early: the page that was showing comes back.
        if (was) useStore.setState(was);
        was = null;
      }
      axis = null;
    };
    const click = (e: MouseEvent) => {
      if (e.timeStamp - moved < 400) {
        e.stopPropagation();
        e.preventDefault();
      }
    };
    sheet.addEventListener('pointerdown', down);
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
    window.addEventListener('pointercancel', up);
    sheet.addEventListener('click', click, true);
    return () => {
      sheet.removeEventListener('pointerdown', down);
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
      window.removeEventListener('pointercancel', up);
      sheet.removeEventListener('click', click, true);
    };
  }, [ref, on, close]);
}
