import { useEffect, useState } from 'react';
import { ChevronRight, Clock, Disc3, ListMusic, Music2, Mic2, Sparkles } from 'lucide-react';
import { api } from '../api';
import { type Route, useStore } from '../store';
import type { SavedSearch } from '../types';

const ENTRIES: { label: string; route: Route; icon: typeof Clock }[] = [
  { label: 'Recently added', route: { name: 'recent' }, icon: Clock },
  { label: 'Artists', route: { name: 'artists' }, icon: Mic2 },
  { label: 'Albums', route: { name: 'albums' }, icon: Disc3 },
  { label: 'Songs', route: { name: 'songs' }, icon: Music2 },
  { label: 'Playlists', route: { name: 'playlists' }, icon: ListMusic },
  { label: 'Mixes', route: { name: 'mixes' }, icon: Sparkles },
];

function Row({ label, route, icon: Icon }: { label: string; route: Route; icon: typeof Clock }) {
  return (
    <li>
      <button className="library-row" onClick={() => useStore.getState().navigate(route)}>
        <Icon size={20} aria-hidden />
        <span>{label}</span>
        <ChevronRight size={18} aria-hidden className="chevron" />
      </button>
    </li>
  );
}

/// A main part of the library as a frosted tile.
function Tile({ label, route, icon: Icon }: { label: string; route: Route; icon: typeof Clock }) {
  return (
    <li>
      <button className="library-tile" onClick={() => useStore.getState().navigate(route)}>
        <span className="library-tile-icon" aria-hidden>
          <Icon size={20} />
        </span>
        <span className="library-tile-label">{label}</span>
      </button>
    </li>
  );
}

/// The phone's Library tab: the library's main parts and saved searches. Folders, sync, trash
/// and sound are in Settings.
export function LibraryView() {
  const libraryVersion = useStore((s) => s.libraryVersion);
  const [saved, setSaved] = useState<SavedSearch[]>([]);
  useEffect(() => {
    void api.savedSearches().then(setSaved);
  }, [libraryVersion]);
  return (
    <section className="view scroll library-view">
      <header className="view-header">
        <h1>Library</h1>
      </header>
      <ul className="library-tiles">
        {ENTRIES.map((e) => (
          <Tile key={e.label} {...e} />
        ))}
      </ul>
      {saved.length > 0 && (
        <>
          <h2 className="section-title">Saved searches</h2>
          <ul className="library-list">
            {saved.map((s) => (
              <Row
                key={s.id}
                label={s.name}
                route={{ name: 'search', query: s.query }}
                icon={Sparkles}
              />
            ))}
          </ul>
        </>
      )}
    </section>
  );
}
