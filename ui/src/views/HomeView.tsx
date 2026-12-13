import { useEffect, useState } from 'react';
import { api } from '../api';
import { useStore } from '../store';
import type { AlbumRow, Home } from '../types';
import { AlbumCard } from './AlbumGrid';
import { EmptyLibrary } from './EmptyLibrary';
import { useLook } from '../hooks/useAppearance';
import { SHELF_LABELS } from '../theme/layout';
import { RediscoverShelf } from './Rediscover';
import { YourMixesShelf } from './Mixes';
import { AlbumOfTheDay } from './AlbumOfTheDay';

/// Home: shelves of what you've been listening to and what's new. Shelves without albums are
/// left out rather than shown empty.
export function HomeView() {
  const libraryVersion = useStore((s) => s.libraryVersion);
  // Plays change the shelves too; refetch when the track changes.
  const trackId = useStore((s) => s.player?.trackId);
  const [home, setHome] = useState<Home | null>(null);
  const shelves = useLook((s) => s.look.layout.shelves);

  useEffect(() => {
    void api.home().then(setHome);
  }, [libraryVersion, trackId]);

  if (!home) return <section className="view" aria-busy="true" />;
  if (home.recentlyAdded.length === 0) return <EmptyLibrary />;

  return (
    <section className="view scroll home-view">
      <header className="view-header">
        <h1 className="greeting">{greeting()}</h1>
      </header>
      <AlbumOfTheDay />
      {shelves.map((id) =>
        id === 'rediscover' ? (
          <RediscoverShelf key={id} />
        ) : id === 'mixes' ? (
          <YourMixesShelf key={id} />
        ) : (
          <Shelf
            key={id}
            title={SHELF_LABELS[id]}
            albums={home[id as Exclude<typeof id, 'rediscover' | 'mixes'>]}
            more={id === 'recentlyAdded' ? { name: 'recent' } : undefined}
          />
        ),
      )}
      {shelves.length === 0 && (
        <p className="muted home-hint">All shelves are hidden. Choose them in Settings, Layout.</p>
      )}
      {shelves.includes('recentlyPlayed') && home.recentlyPlayed.length === 0 && (
        <p className="muted home-hint">
          Play something and your recently and most played albums appear here.
        </p>
      )}
    </section>
  );
}

/// The Home page's big friendly heading, for the time of day.
function greeting(): string {
  const h = new Date().getHours();
  return h < 5
    ? 'Good night'
    : h < 12
      ? 'Good morning'
      : h < 18
        ? 'Good afternoon'
        : 'Good evening';
}

export function Shelf({
  title,
  albums,
  more,
}: {
  title: string;
  albums: AlbumRow[];
  more?: { name: 'recent' };
}) {
  const navigate = useStore((s) => s.navigate);
  if (albums.length === 0) return null;
  return (
    <section className="shelf" aria-label={title}>
      <div className="shelf-header">
        <h2 className="section-title">{title}</h2>
        {more && (
          <button className="link see-all" onClick={() => navigate(more)}>
            See all
          </button>
        )}
      </div>
      <div className="card-row">
        {albums.map((a) => (
          <AlbumCard key={a.id} album={a} size={170} />
        ))}
      </div>
    </section>
  );
}
