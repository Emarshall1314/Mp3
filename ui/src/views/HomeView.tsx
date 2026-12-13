import { useEffect, useState } from 'react';
import { Clock3, Disc3, MicVocal, Play } from 'lucide-react';
import { api, artUrl } from '../api';
import { attempt, useStore } from '../store';
import type { AlbumRow, Home, LibraryStats } from '../types';
import { AlbumCard } from './AlbumGrid';
import { EmptyLibrary } from './EmptyLibrary';
import { useLook } from '../hooks/useAppearance';
import { SHELF_LABELS } from '../theme/layout';
import { RediscoverShelf } from './Rediscover';
import { YourMixesShelf } from './Mixes';
import { AlbumOfTheDay } from './AlbumOfTheDay';
import { Artwork } from '../components/Artwork';
import { StatTile } from '../components/ui/StatTile';
import { usePhone } from '../hooks/usePhone';

/// Home: a greeting and the album to pick up again as the hero, the library at a glance, then
/// the owner's shelves in their chosen order. Shelves without albums are left out.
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
      <header className="home-hero">
        <h1 className="greeting">
          <span>{greeting()}</span>
          {stats && <strong>{songsReady(stats.tracks)}</strong>}
        </h1>
      </header>

      <div className="home-top">
        {hero && <HeroAlbum album={hero} resume={!!resume} />}
        {stats && (
          <div className="home-stats" aria-label="Your library">
            <StatTile
              value={stats.albums.toLocaleString()}
              label="Albums"
              icon={<Disc3 size={18} />}
              mood="stress"
            />
            <StatTile
              value={stats.artists.toLocaleString()}
              label="Artists"
              icon={<MicVocal size={18} />}
              mood="distraction"
            />
            <StatTile
              value={hoursOf(stats.durationMs)}
              label="Hours of music"
              icon={<Clock3 size={18} />}
              mood="calm"
            />
          </div>
        )}
      </div>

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

/// The album to go back to (or the newest one, before anything's been played): its own
/// artwork, blown up and blurred, as the tile's background, with a frosted label and the
/// screen's one accent button.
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
        <Artwork hash={album.artHash} size={phone ? 120 : 152} alt="" />
      </button>
      <div className="home-feature-label">
        <div className="home-feature-text">
          <span className="home-feature-kicker">
            {resume ? 'Pick up where you left off' : 'Newly added'}
          </span>
          <span className="home-feature-title">{album.title}</span>
          <span className="home-feature-artist">{album.albumartist}</span>
        </div>
        <button
          className="home-feature-play"
          aria-label={`Play ${album.title}`}
          onClick={() => void attempt(api.playAlbum(album.id, 0))}
        >
          <Play size={22} fill="currentColor" />
        </button>
      </div>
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

function songsReady(tracks: number): string {
  return `${tracks.toLocaleString()} ${tracks === 1 ? 'song' : 'songs'} ready to play`;
}

function hoursOf(ms: number): string {
  return Math.round(ms / 3_600_000).toLocaleString();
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
