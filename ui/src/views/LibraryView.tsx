import { useEffect, useState } from 'react';
import {
  ChevronRight,
  Clock,
  Disc3,
  ListMusic,
  Music2,
  Mic2,
  Search,
  Sparkles,
} from 'lucide-react';
import { api } from '../api';
import { type Route, useStore } from '../store';
import type { LibraryStats, SavedSearch } from '../types';

type Entry = {
  label: string;
  route: Route;
  icon: typeof Clock;
  count?: (s: LibraryStats) => number;
};

const ENTRIES: Entry[] = [
  { label: 'Albums', route: { name: 'albums' }, icon: Disc3, count: (s) => s.albums },
  { label: 'Artists', route: { name: 'artists' }, icon: Mic2, count: (s) => s.artists },
  { label: 'Songs', route: { name: 'songs' }, icon: Music2, count: (s) => s.tracks },
  { label: 'Playlists', route: { name: 'playlists' }, icon: ListMusic },
  { label: 'Mixes', route: { name: 'mixes' }, icon: Sparkles },
  { label: 'Recently added', route: { name: 'recent' }, icon: Clock },
];

/// One big button into a part of the library: icon, name, how many, and a chevron.
function BigRow({ label, route, icon: Icon, count }: Omit<Entry, 'count'> & { count?: number }) {
  return (
    <li>
      <button className="big-row" onClick={() => useStore.getState().navigate(route)}>
        <span className="big-row-icon" aria-hidden>
          <Icon size={22} />
        </span>
        <span className="big-row-label">{label}</span>
        {count !== undefined && (
          <span className="big-row-count tabular">{count.toLocaleString()}</span>
        )}
        <ChevronRight size={22} aria-hidden className="big-row-chevron" />
      </button>
    </li>
  );
}

/// The phone's Library tab: a big button for each part of the library, then saved searches.
/// Folders, sync, trash and sound are in Settings.
export function LibraryView() {
  const libraryVersion = useStore((s) => s.libraryVersion);
  const [saved, setSaved] = useState<SavedSearch[]>([]);
  const [stats, setStats] = useState<LibraryStats | null>(null);
  useEffect(() => {
    void api.savedSearches().then(setSaved);
    void api.stats().then(setStats);
  }, [libraryVersion]);
  return (
    <section className="view scroll library-view">
      <header className="view-header">
        <h1>Library</h1>
      </header>
      <ul className="big-rows">
        {ENTRIES.map(({ count, ...e }) => (
          <BigRow key={e.label} {...e} count={stats && count ? count(stats) : undefined} />
        ))}
      </ul>
      {saved.length > 0 && (
        <>
          <h2 className="section-title">Saved searches</h2>
          <ul className="big-rows">
            {saved.map((s) => (
              <BigRow
                key={s.id}
                label={s.name}
                route={{ name: 'search', query: s.query }}
                icon={Search}
              />
            ))}
          </ul>
        </>
      )}
    </section>
  );
}
