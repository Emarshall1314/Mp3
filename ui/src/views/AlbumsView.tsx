import { useCallback, useEffect, useRef, useState } from 'react';
import { api } from '../api';
import { useStore } from '../store';
import type { AlbumSort, LetterStart } from '../types';
import { AlphabetIndex } from '../components/AlphabetIndex';
import { AlbumGrid, DESKTOP_SIZES, PHONE_COLUMNS } from './AlbumGrid';
import { SelectButton, SelectionBar, songActions } from '../components/SelectionBar';
import { SelectionContext, useSelection } from '../hooks/useSelection';
import { EmptyLibrary } from './EmptyLibrary';
import { GridZoom } from '../components/GridZoom';
import { usePhone } from '../hooks/usePhone';
import { Select } from '../components/Select';

function stored<T extends string>(key: string, fallback: T): T {
  try {
    return (localStorage.getItem(key) as T | null) ?? fallback;
  } catch {
    return fallback;
  }
}

function remember(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Private mode or blocked storage: the setting just isn't remembered.
  }
}

/// Albums (or Recently Added): a grid with a sort order and a card size (− and +, or a pinch).
export function AlbumsView({ recent = false }: { recent?: boolean }) {
  const libraryVersion = useStore((s) => s.libraryVersion);
  const [count, setCount] = useState<number | null>(null);
  const [sort, setSort] = useState<AlbumSort>(() =>
    recent ? 'added' : stored('albums.sort', 'artist'),
  );
  const phone = usePhone();
  const levels = phone ? PHONE_COLUMNS.length : DESKTOP_SIZES.length;
  const key = phone ? 'albums.zoom.phone' : 'albums.zoom';
  const [zooms, setZooms] = useState(() => ({
    phone: Number(stored('albums.zoom.phone', '2')),
    desktop: Number(stored('albums.zoom', '2')),
  }));
  const raw = phone ? zooms.phone : zooms.desktop;
  const zoom = Number.isFinite(raw) ? Math.min(levels - 1, Math.max(0, raw)) : 2;
  const setZoom = (z: number) => {
    const to = Math.min(levels - 1, Math.max(0, z));
    setZooms((was) => (phone ? { ...was, phone: to } : { ...was, desktop: to }));
    remember(key, String(to));
  };

  useEffect(() => {
    void api.stats().then((s) => setCount(s.albums));
  }, [libraryVersion]);

  // The A–Z index, for orders by name.
  const [letters, setLetters] = useState<LetterStart[]>([]);
  const jump = useRef<((index: number) => void) | null>(null);
  useEffect(() => {
    let live = true;
    void api.albumLetters(recent ? 'added' : sort).then((l) => live && setLetters(l));
    return () => {
      live = false;
    };
  }, [sort, recent, libraryVersion]);

  const load = useCallback(
    (offset: number, limit: number) => api.albums(recent ? 'added' : sort, offset, limit),
    [sort, recent],
  );

  const shown = count === null ? 0 : recent ? Math.min(count, 300) : count;
  const chosen = useSelection(shown, `${sort}-${recent}-${libraryVersion}`);
  const chosenAlbums = async () => {
    const at = chosen.indexes();
    const from = at[0] ?? 0;
    const rows = await load(from, (at.at(-1) ?? 0) - from + 1);
    return at.flatMap((i) => {
      const a = rows[i - from];
      return a ? [a] : [];
    });
  };
  const chosenIds = async () => {
    const albums = await chosenAlbums();
    const details = await Promise.all(albums.map((a) => api.album(a.id)));
    return details.flatMap((d) => d.tracks.map((t) => t.id));
  };
  const chosenWhat = () => (chosen.size === 1 ? 'the album' : `${chosen.size} albums`);

  if (count === 0) return <EmptyLibrary />;
  return (
    <section className="view has-index">
      <header className="view-header">
        <h1>{recent ? 'Recently Added' : 'Albums'}</h1>
        <div className="view-controls">
          {!recent && (
            <label>
              Sort by{' '}
              <Select<AlbumSort>
                label="Sort by"
                value={sort}
                options={[
                  { value: 'artist', label: 'Artist' },
                  { value: 'title', label: 'Title' },
                  { value: 'year', label: 'Year' },
                  { value: 'added', label: 'Date Added' },
                ]}
                onChange={(v) => {
                  setSort(v);
                  remember('albums.sort', v);
                }}
              />
            </label>
          )}
          <GridZoom value={zoom} levels={levels} onChange={setZoom} />
          <SelectButton selection={chosen} />
        </div>
      </header>
      {count !== null && (
        <SelectionContext.Provider value={chosen}>
          <AlbumGrid
            count={shown}
            load={load}
            zoom={zoom}
            onZoom={(step) => setZoom(zoom + step)}
            resetKey={`${sort}-${recent}-${libraryVersion}`}
            jump={jump}
          />
        </SelectionContext.Provider>
      )}
      <SelectionBar
        selection={chosen}
        noun="albums"
        count={shown}
        actions={songActions(chosenIds, chosenWhat)}
      />
      {letters.length > 1 && (count ?? 0) > 24 && (
        <AlphabetIndex
          live
          available={new Set(letters.map((l) => l.letter))}
          value={null}
          onChange={(letter) => {
            const at = letters.find((l) => l.letter === letter);
            if (at) jump.current?.(at.index);
          }}
        />
      )}
    </section>
  );
}
