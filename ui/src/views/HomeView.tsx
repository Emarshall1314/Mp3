import { useEffect, useState } from 'react';
import { Disc3, ListMusic, MicVocal, Music2, Play } from 'lucide-react';
import { api, artUrl } from '../api';
import { attempt, type Route, useStore } from '../store';
import type { AlbumRow, Home, LibraryStats } from '../types';
import { AlbumCard } from './AlbumGrid';
import { EmptyLibrary } from './EmptyLibrary';
import { useLook } from '../hooks/useAppearance';
import { SHELF_LABELS } from '../theme/layout';
import { RediscoverShelf } from './Rediscover';
import { YourMixesShelf } from './Mixes';
import { AlbumOfTheDay } from './AlbumOfTheDay';
import { Artwork } from '../components/Artwork';
import { usePhone } from '../hooks/usePhone';

/// Home: a big greeting, the album to pick up again, big buttons into the library, then the
/// owner's shelves in their chosen order. Shelves without albums are left out.
export function HomeView() {
  const libraryVersion = useStore((s) => s.libraryVersion);
  // Plays change the shelves too; refetch when the track changes.
  const trackId = useStore((s) => s.player?.trackId);
  const [home, setHome] = useState<Home | null>(null);
  const [stats, setStats] = useState<LibraryStats | null>(null);
  const shelves = useLook((s) => s.look.layout.shelves);

  useEffect(() => {
    void api.home().then(setHome);
  }, [libraryVersion, trackId]);
  useEffect(() => {
    void api.stats().then(setStats);
  }, [libraryVersion]);

  if (!home) return <section className="view" aria-busy="true" />;
  if (home.recentlyAdded.length === 0) return <EmptyLibrary />;

  const resume = home.recentlyPlayed[0];
  const hero = resume ?? home.recentlyAdded[0];

  return (
    <section className="view scroll home-view">
      <h1 className="home-greeting">{greeting()}</h1>
      <div className="home-lead">
        {hero && <HeroAlbum album={hero} resume={!!resume} />}
        <nav className="home-jump" aria-label="Your library">
          <JumpButton
            icon={<Disc3 />}
            label="Albums"
            count={stats?.albums}
            route={{ name: 'albums' }}
          />
          <JumpButton
            icon={<MicVocal />}
            label="Artists"
            count={stats?.artists}
            route={{ name: 'artists' }}
          />
          <JumpButton
            icon={<Music2 />}
            label="Songs"
            count={stats?.tracks}
            route={{ name: 'songs' }}
          />
          <JumpButton icon={<ListMusic />} label="Playlists" route={{ name: 'playlists' }} />
        </nav>
      </div>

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
      <AlbumOfTheDay />
      {shelves.length === 0 && (
        <p className="muted home-hint">All shelves are hidden. Choose them in Settings, Layout.</p>
      )}
    </section>
  );
}

/// A big button into one part of the library, with how many there are.
function JumpButton({
  icon,
  label,
  count,
  route,
}: {
  icon: React.ReactNode;
  label: string;
  count?: number;
  route: Route;
}) {
  return (
    <button className="jump-button" onClick={() => useStore.getState().navigate(route)}>
      <span className="jump-icon" aria-hidden>
        {icon}
      </span>
      <span className="jump-label">{label}</span>
      {count !== undefined && <span className="jump-count tabular">{count.toLocaleString()}</span>}
    </button>
  );
}

/// The album to go back to (or the newest one, before anything's been played), on a gradient
/// drawn from its own cover, with the screen's one accent button.
function HeroAlbum({ album, resume }: { album: AlbumRow; resume: boolean }) {
  const navigate = useStore((s) => s.navigate);
  const phone = usePhone();
  return (
    <article
      className="home-feature"
      aria-label={`${resume ? 'Pick up where you left off' : 'Newly added'}: ${album.title}`}
    >
      <div
        className="home-feature-bg"
        aria-hidden
        style={
          album.artHash ? { backgroundImage: `url("${artUrl(album.artHash, 300)}")` } : undefined
        }
      />
      <button
        className="home-feature-art"
        onClick={() => navigate({ name: 'album', id: album.id })}
        aria-label={`Open ${album.title}`}
      >
        <Artwork hash={album.artHash} size={phone ? 112 : 168} alt="" />
      </button>
      <div className="home-feature-text">
        <span className="home-feature-kicker">{resume ? 'Keep listening' : 'Just added'}</span>
        <span className="home-feature-title">{album.title}</span>
        <span className="home-feature-artist">{album.albumartist}</span>
      </div>
      <button
        className="home-feature-play"
        aria-label={`Play ${album.title}`}
        onClick={() => void attempt(api.playAlbum(album.id, 0))}
      >
        <Play size={28} fill="currentColor" />
      </button>
    </article>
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
