import { useEffect, useState } from 'react';
import { Play } from 'lucide-react';
import { api } from '../api';
import { attempt, useStore } from '../store';
import type { Rediscover } from '../types';
import { Artwork } from '../components/Artwork';
import { AlbumCard } from './AlbumGrid';

/// Today's Rediscover, fetched once per page visit (and when the library changes); the picks
/// only change at the owner's midnight anyway.
function useRediscover(): Rediscover | null {
  const libraryVersion = useStore((s) => s.libraryVersion);
  const [r, setR] = useState<Rediscover | null>(null);
  useEffect(() => {
    let live = true;
    void api.rediscover().then(
      (x) => live && setR(x),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [libraryVersion]);
  return r;
}

/// Home's Rediscover shelf: the album of the day and this week's still unplayed albums (its mixes
/// moved to the mix engine: Your Mixes). Parts with nothing in them are left out; with no listening yet at all it
/// says how it fills up.
export function RediscoverShelf() {
  const r = useRediscover();
  const navigate = useStore((s) => s.navigate);
  if (!r) return null;
  const day = r.albumOfTheDay;
  const empty = !day && r.unplayed.length === 0;
  return (
    <section className="shelf rediscover" aria-label="Rediscover">
      <h2 className="section-title">Rediscover</h2>
      {empty && (
        <p className="muted home-hint">
          As you listen, this fills with an album to revisit each day and albums you haven’t got to
          yet. (Mixes are in Your Mixes.)
        </p>
      )}
      {day && (
        <div className="album-of-the-day">
          <button
            className="aotd-art"
            onClick={() => navigate({ name: 'album', id: day.id })}
            aria-label={`${day.title} by ${day.albumartist}`}
          >
            <Artwork hash={day.artHash} size={132} alt="" />
          </button>
          <div className="aotd-text">
            <span className="aotd-label">Album of the Day</span>
            <span className="title">{day.title}</span>
            <span className="subtitle">{day.albumartist}</span>
            <button className="pill primary" onClick={() => void attempt(api.playAlbum(day.id, 0))}>
              <Play size={14} fill="currentColor" aria-hidden /> Play
            </button>
          </div>
        </div>
      )}
      {r.unplayed.length > 0 && (
        <>
          <h3 className="shelf-subtitle">Still Unplayed · this week</h3>
          <div className="card-row">
            {r.unplayed.map((a) => (
              <AlbumCard key={a.id} album={a} size={150} />
            ))}
          </div>
        </>
      )}
    </section>
  );
}
