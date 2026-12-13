import { useEffect, useState } from 'react';
import {
  ChevronRight,
  Clock,
  Disc3,
  FolderOpen,
  FolderSync,
  ListMusic,
  Music2,
  Mic2,
  Settings,
  SlidersHorizontal,
  Sparkles,
  Trash2,
} from 'lucide-react';
import { api } from '../api';
import { type Route, useStore } from '../store';
import type { SavedSearch } from '../types';
import type { Mood } from '../components/ui/StatTile';

const ENTRIES: { label: string; route: Route; icon: typeof Clock; mood: Mood }[] = [
  { label: 'Recently added', route: { name: 'recent' }, icon: Clock, mood: 'sunny' },
  { label: 'Artists', route: { name: 'artists' }, icon: Mic2, mood: 'stress' },
  { label: 'Albums', route: { name: 'albums' }, icon: Disc3, mood: 'focus' },
  { label: 'Songs', route: { name: 'songs' }, icon: Music2, mood: 'calm' },
  { label: 'Playlists', route: { name: 'playlists' }, icon: ListMusic, mood: 'distraction' },
  { label: 'Mixes', route: { name: 'mixes' }, icon: Sparkles, mood: 'sunny' },
];

const MORE: { label: string; route: Route; icon: typeof Clock }[] = [
  { label: 'Music folders', route: { name: 'folders' }, icon: FolderOpen },
  { label: 'Sync', route: { name: 'sync' }, icon: FolderSync },
  { label: 'Trash', route: { name: 'trash' }, icon: Trash2 },
  { label: 'Sound', route: { name: 'sound' }, icon: SlidersHorizontal },
  { label: 'Settings', route: { name: 'settings' }, icon: Settings },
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

/// A main part of the library as a big pastel tile, in its own mood colour.
function Tile({
  label,
  route,
  icon: Icon,
  mood,
}: {
  label: string;
  route: Route;
  icon: typeof Clock;
  mood: Mood;
}) {
  return (
    <li>
      <button
        className="library-tile"
        data-mood={mood}
        onClick={() => useStore.getState().navigate(route)}
      >
        <span className="library-tile-icon" aria-hidden>
          <Icon size={20} />
        </span>
        <span className="library-tile-label">{label}</span>
      </button>
    </li>
  );
}

/// The phone's Library tab: everything the desktop sidebar holds.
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
      <h2 className="section-title">More</h2>
      <ul className="library-list">
        {MORE.map((e) => (
          <Row key={e.label} {...e} />
        ))}
      </ul>
    </section>
  );
}
