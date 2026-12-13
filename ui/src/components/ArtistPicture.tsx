import { useEffect, useRef, useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { Search, Upload, X } from 'lucide-react';
import { api } from '../api';
import { attempt, useStore } from '../store';
import type { AlbumRow, ArtistPhoto } from '../types';
import { useModal } from '../hooks/useModal';
import { Artwork } from './Artwork';

type Tab = 'online' | 'covers' | 'file';

/// Choosing an artist's picture: one found online (Deezer), one of their album covers, or an
/// image of your own; or back to the latest cover. For several artists at once, "Find Pictures"
/// takes the same-named artist's picture for each, with progress.
export function ArtistPicture() {
  const names = useStore((s) => s.artistPicture);
  return names ? <PictureDialog key={names.join('\n')} names={names} /> : null;
}

function PictureDialog({ names }: { names: string[] }) {
  const close = useStore((s) => s.closeArtistPicture);
  const showToast = useStore((s) => s.showToast);
  const ref = useRef<HTMLDivElement>(null);
  useModal(true, ref, close);
  const many = names.length > 1;
  const [tab, setTab] = useState<Tab>('online');
  const [busy, setBusy] = useState(false);

  const done = (what: string) => {
    showToast(what);
    close();
  };

  const chooseFile = async () => {
    const path = await open({
      title: 'Choose an image',
      filters: [{ name: 'Images', extensions: ['jpg', 'jpeg', 'png', 'webp', 'gif', 'bmp'] }],
    });
    if (typeof path !== 'string') return;
    setBusy(true);
    const art = await attempt(api.importArtwork(path));
    if (art && (await attempt(api.setArtistArt(names, art.hash, 'file'))) !== undefined)
      done(many ? `Picture set for ${names.length} artists` : 'Picture set');
    setBusy(false);
  };

  const reset = async () => {
    if ((await attempt(api.resetArtistArt(names))) !== undefined)
      done(many ? `${names.length} artists show their latest cover` : 'Showing the latest cover');
  };

  const title = many
    ? `Pictures for ${names.length} Artists`
    : `Picture for ${names[0] || 'Unknown Artist'}`;
  return (
    <div className="sheet-backdrop" onMouseDown={(e) => e.target === e.currentTarget && close()}>
      <div
        ref={ref}
        className="sheet artist-picture"
        role="dialog"
        aria-modal="true"
        aria-label={title}
      >
        <header className="sheet-header">
          <div className="sheet-title">
            <h2>{title}</h2>
            <p className="muted">
              {many
                ? names.slice(0, 4).join(', ') +
                  (names.length > 4 ? ` and ${names.length - 4} more` : '')
                : 'Instead of the cover of their latest album.'}
            </p>
          </div>
          <button className="icon-button" aria-label="Close" onClick={close}>
            <X size={18} />
          </button>
        </header>
        <div className="tabs" role="tablist">
          {(
            [
              ['online', 'Search Online'],
              ['covers', many ? 'One Cover' : 'Their Covers'],
              ['file', 'Your Image'],
            ] as const
          ).map(([t, label]) => (
            <button
              key={t}
              role="tab"
              aria-selected={tab === t}
              className={tab === t ? 'on' : ''}
              onClick={() => setTab(t)}
            >
              {label}
            </button>
          ))}
        </div>
        <div className="sheet-body" aria-busy={busy}>
          {tab === 'online' &&
            (many ? (
              <FindMany names={names} onDone={done} />
            ) : (
              <SearchOne name={names[0] ?? ''} onDone={done} />
            ))}
          {tab === 'covers' && <Covers names={names} onDone={done} />}
          {tab === 'file' && (
            <div className="picture-file">
              <p className="muted">
                Choose a picture on this device{many ? '; all the chosen artists will use it' : ''}.
                It stays in Cadenza; your music files aren't changed.
              </p>
              <button className="pill primary" disabled={busy} onClick={() => void chooseFile()}>
                <Upload size={14} aria-hidden /> Choose image…
              </button>
            </div>
          )}
        </div>
        <footer className="sheet-footer">
          <span className="muted">Pictures stay on this device.</span>
          <button className="pill" onClick={() => void reset()}>
            Use latest cover
          </button>
        </footer>
      </div>
    </div>
  );
}

/// Searches Deezer for one artist; pick one of the pictures.
function SearchOne({ name, onDone }: { name: string; onDone: (what: string) => void }) {
  const [query, setQuery] = useState(name);
  const [found, setFound] = useState<ArtistPhoto[] | null>(null);
  const [searching, setSearching] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState<string | null>(null);

  const search = async (q: string) => {
    if (!q.trim()) return;
    setSearching(true);
    setError(null);
    try {
      setFound(await api.artistPhotoSearch(q.trim()));
    } catch (e) {
      setError(String(e));
      setFound(null);
    }
    setSearching(false);
  };
  // Straight away, for the artist's own name.
  useEffect(() => {
    let live = true;
    api
      .artistPhotoSearch(name)
      .then((f) => live && setFound(f))
      .catch((e: unknown) => live && setError(String(e)))
      .finally(() => live && setSearching(false));
    return () => {
      live = false;
    };
  }, [name]);

  const choose = async (p: ArtistPhoto) => {
    setSaving(p.url);
    const hash = await attempt(api.setArtistPhoto([name], p.url));
    setSaving(null);
    if (hash !== undefined) onDone('Picture set');
  };

  return (
    <div className="picture-search">
      <form
        className="picture-query"
        onSubmit={(e) => {
          e.preventDefault();
          void search(query);
        }}
      >
        <input
          type="text"
          value={query}
          aria-label="Artist to search for"
          onChange={(e) => setQuery(e.target.value)}
        />
        <button className="pill" type="submit" disabled={searching} aria-label="Search">
          <Search size={16} aria-hidden />
          <span className="picture-search-label">Search</span>
        </button>
      </form>
      <p className="muted small">Searching sends the name to Deezer.</p>
      {searching && <p className="muted">Searching Deezer…</p>}
      {error && <p className="error">{error}</p>}
      {found && !searching && found.length === 0 && (
        <p className="muted">
          Deezer has no picture for “{query}”. Try their covers or your own image.
        </p>
      )}
      {found && found.length > 0 && !searching && !found.some((p) => p.exact) && (
        <p className="picture-other">
          No artist is called “{query}” on Deezer. These have similar names; check before choosing.
        </p>
      )}
      {found && found.length > 0 && !searching && (
        <ul className="picture-grid" aria-label="Pictures found">
          {found.map((p) => (
            <li key={p.url}>
              <button
                className="picture-choice"
                disabled={saving !== null}
                onClick={() => void choose(p)}
              >
                <img src={p.preview} alt="" width={120} height={120} />
                <span>{p.name}</span>
                {saving === p.url && <span className="subtitle">Saving…</span>}
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/// For several artists: each gets the picture of the same-named artist on Deezer.
function FindMany({ names, onDone }: { names: string[]; onDone: (what: string) => void }) {
  const [at, setAt] = useState<number | null>(null);
  const [results, setResults] = useState<{ name: string; result: 'found' | 'none' | string }[]>([]);
  const stop = useRef(false);

  const run = async () => {
    stop.current = false;
    setResults([]);
    let found = 0;
    for (let i = 0; i < names.length && !stop.current; i++) {
      setAt(i);
      const name = names[i] ?? '';
      let result: string;
      try {
        result = (await api.findArtistPhoto(name)) ? 'found' : 'none';
        if (result === 'found') found++;
      } catch (e) {
        result = String(e);
      }
      setResults((r) => [...r, { name, result }]);
    }
    setAt(null);
    if (!stop.current && found === names.length) onDone(`Found pictures for all ${found} artists`);
  };

  const running = at !== null;
  return (
    <div className="picture-many">
      <p className="muted">
        Looks each artist up on Deezer by name (sending the names) and uses the picture of the
        artist with the same name. Check the results; change any that are wrong one artist at a
        time.
      </p>
      {running ? (
        <div className="picture-progress">
          <progress max={names.length} value={at} />
          <span>
            Looking up {names[at] || 'Unknown Artist'} ({at + 1} of {names.length})
          </span>
          <button className="pill" onClick={() => (stop.current = true)}>
            Stop
          </button>
        </div>
      ) : (
        <button className="pill primary" onClick={() => void run()}>
          <Search size={14} aria-hidden /> Find Pictures for {names.length} Artists
        </button>
      )}
      {results.length > 0 && (
        <ul className="picture-results">
          {results.map((r) => (
            <li key={r.name} className={r.result === 'found' ? 'ok' : 'warn'}>
              <span>{r.name || 'Unknown Artist'}</span>
              <span className="muted">
                {r.result === 'found'
                  ? 'Picture set'
                  : r.result === 'none'
                    ? 'No same-named artist with a picture'
                    : r.result}
              </span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/// The artists' album covers to choose from.
function Covers({ names, onDone }: { names: string[]; onDone: (what: string) => void }) {
  const [albums, setAlbums] = useState<AlbumRow[] | null>(null);
  useEffect(() => {
    let live = true;
    void Promise.all(names.slice(0, 20).map((n) => api.artistAlbums(n))).then((lists) => {
      if (!live) return;
      const seen = new Set<string>();
      setAlbums(
        lists
          .flat()
          .filter((a) => a.artHash && !seen.has(a.artHash) && (seen.add(a.artHash), true)),
      );
    });
    return () => {
      live = false;
    };
  }, [names]);

  const choose = async (hash: string) => {
    if ((await attempt(api.setArtistArt(names, hash, 'cover'))) !== undefined)
      onDone(names.length > 1 ? `Picture set for ${names.length} artists` : 'Picture set');
  };

  if (!albums) return <p className="muted">Loading covers…</p>;
  if (albums.length === 0) return <p className="muted">None of their albums has a cover.</p>;
  return (
    <ul className="picture-grid" aria-label="Album covers">
      {albums.map((a) => (
        <li key={a.id}>
          <button className="picture-choice" onClick={() => a.artHash && void choose(a.artHash)}>
            <Artwork hash={a.artHash} size={120} alt="" />
            <span>{a.title}</span>
            <span className="subtitle">{a.year ?? ''}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}
