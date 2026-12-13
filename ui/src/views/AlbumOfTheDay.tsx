import { useEffect, useState } from 'react';
import { openUrl } from '@tauri-apps/plugin-opener';
import { Play, ThumbsDown } from 'lucide-react';
import { api } from '../api';
import { attempt, useStore } from '../store';
import type { DailyAlbum } from '../types';
import { Artwork } from '../components/Artwork';
import { Card } from '../components/ui/Card';

/// A YouTube search for the album (YouTube has nearly every album, free, on every device).
export function youtubeLink(a: Pick<DailyAlbum, 'artist' | 'title'>): string {
  return `https://www.youtube.com/results?search_query=${encodeURIComponent(`${a.artist} ${a.title} full album`)}`;
}

/// The owner's local date, "YYYY-MM-DD".
export function today(now = new Date()): string {
  const p = (n: number) => String(n).padStart(2, '0');
  return `${now.getFullYear()}-${p(now.getMonth() + 1)}-${p(now.getDate())}`;
}

type State =
  | { kind: 'loading' }
  | { kind: 'off' }
  | { kind: 'album'; album: DailyAlbum }
  | { kind: 'none' }
  | { kind: 'error'; message: string };

/// Album of the Day on Home: one album you don't have that you'd likely enjoy, with why. Off
/// until turned on here (it sends a few artist names to Deezer once a day).
export function AlbumOfTheDay() {
  const [state, setState] = useState<State>({ kind: 'loading' });
  const [busy, setBusy] = useState(false);
  const [day] = useState(today);
  const showToast = useStore((s) => s.showToast);

  useEffect(() => {
    let live = true;
    api
      .settings()
      .then((s) => {
        if (!s.discover) return { kind: 'off' } as State;
        return api
          .albumOfTheDay(day)
          .then((album): State => (album ? { kind: 'album', album } : { kind: 'none' }));
      })
      .catch((e: unknown): State => ({ kind: 'error', message: String(e) }))
      .then((s) => live && setState(s));
    return () => {
      live = false;
    };
  }, [day]);

  const turnOn = async () => {
    setBusy(true);
    if ((await attempt(api.setDiscover(true))) !== undefined) {
      setState({ kind: 'loading' });
      try {
        const album = await api.albumOfTheDay(day);
        setState(album ? { kind: 'album', album } : { kind: 'none' });
      } catch (e) {
        setState({ kind: 'error', message: String(e) });
      }
    }
    setBusy(false);
  };

  /** Never this artist again; today gets another album. */
  const notForMe = async () => {
    setBusy(true);
    try {
      const album = await api.anotherAlbum(day, true);
      if (album) {
        setState({ kind: 'album', album });
        showToast('Got it: that artist won’t be suggested again');
      } else showToast('Noted; nothing else turned up today');
    } catch (e) {
      showToast(`Couldn't find another: ${String(e)}`);
    }
    setBusy(false);
  };

  if (state.kind === 'off')
    return (
      <section className="shelf daily-album off" aria-label="Album of the Day">
        <h2 className="section-title">Album of the Day</h2>
        <Card className="daily-intro">
          <p className="muted">
            Each day, one album you don’t have that you’d likely enjoy, from what’s in your library
            and what you’ve been playing lately, with a little room for something different. Cadenza
            asks Deezer which artists fans of yours also play, so a few of your artists’ names are
            sent to Deezer once a day.
          </p>
          <button className="pill primary" disabled={busy} onClick={() => void turnOn()}>
            Turn on Album of the Day
          </button>
        </Card>
      </section>
    );

  return (
    <section
      className="shelf daily-album"
      aria-label="Album of the Day"
      aria-busy={state.kind === 'loading' || busy}
    >
      <h2 className="section-title">Album of the Day</h2>
      {state.kind === 'loading' && <p className="muted">Finding today’s album…</p>}
      {state.kind === 'none' && (
        <p className="muted">
          Nothing suitable turned up today. Play some music and add a few artists; tomorrow will
          have more to go on.
        </p>
      )}
      {state.kind === 'error' && (
        <p className="muted">
          Couldn’t reach Deezer for today’s album ({state.message}). It’ll try again next time you
          open Home.
        </p>
      )}
      {state.kind === 'album' && (
        <div className="daily-body">
          <Artwork hash={state.album.coverHash} size={180} alt="" />
          <div className="daily-text">
            <h3>{state.album.title}</h3>
            <p className="daily-artist">
              {state.album.artist}
              {state.album.year ? ` · ${state.album.year}` : ''}
            </p>
            <p className="muted">{state.album.reason}</p>
            <div className="daily-buttons">
              <button
                className="pill primary"
                onClick={() => void attempt(openUrl(youtubeLink(state.album)))}
                title="Search for the album on YouTube"
              >
                <Play size={16} aria-hidden /> Listen on YouTube
              </button>
              <button
                className="pill"
                disabled={busy}
                onClick={() => void notForMe()}
                title="Something else, and never this artist again"
              >
                <ThumbsDown size={16} aria-hidden /> Not for me
              </button>
            </div>
          </div>
        </div>
      )}
      <DailyHistory current={state.kind === 'album' ? state.album.day : null} />
      <button
        className="link muted daily-off"
        onClick={() =>
          void attempt(api.setDiscover(false)).then(
            (r) => r !== undefined && setState({ kind: 'off' }),
          )
        }
      >
        Turn off Album of the Day
      </button>
    </section>
  );
}

/// Earlier days' albums.
function DailyHistory({ current }: { current: string | null }) {
  const [history, setHistory] = useState<DailyAlbum[]>([]);
  useEffect(() => {
    void api.discoverHistory().then(setHistory);
  }, [current]);
  const earlier = history.filter((d) => d.day !== current);
  if (earlier.length === 0) return null;
  return (
    <details className="daily-history">
      <summary>Earlier days ({earlier.length})</summary>
      <ul>
        {earlier.slice(0, 60).map((d) => (
          <li key={d.day}>
            <button className="link" onClick={() => void attempt(openUrl(youtubeLink(d)))}>
              <Artwork hash={d.coverHash} size={44} alt="" />
              <span>
                <span className="title">{d.title}</span>
                <span className="subtitle">
                  {d.artist} · {d.day}
                </span>
              </span>
            </button>
          </li>
        ))}
      </ul>
    </details>
  );
}
