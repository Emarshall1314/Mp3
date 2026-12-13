import { useEffect, useMemo, useState } from 'react';
import { Check, History, ImageIcon, Pencil, Play, Shuffle, X } from 'lucide-react';
import { artistMenu, artistTrackIds, menuHandler } from '../actions';
import {
  type BarAction,
  SelectButton,
  SelectionBar,
  songActions,
} from '../components/SelectionBar';
import { useSelection } from '../hooks/useSelection';
import { api } from '../api';
import { attempt, useStore } from '../store';
import type { ArtistPage, ArtistRow, ReleaseSection } from '../types';
import { Artwork } from '../components/Artwork';
import { CompactTracks } from '../components/CompactTracks';
import { AlbumCard } from './AlbumGrid';
import { EmptyLibrary } from './EmptyLibrary';
import { AlphabetIndex, artistLetters } from '../components/AlphabetIndex';

/// Artists: a grid of every artist, with an A–Z index down the side that narrows it to the
/// artists under a letter. An artist's page shows all of their music, whatever the letter.
export function ArtistsView({ selected }: { selected?: string }) {
  const libraryVersion = useStore((s) => s.libraryVersion);
  const navigate = useStore((s) => s.navigate);
  const [artists, setArtists] = useState<ArtistRow[] | null>(null);
  const [letter, setLetter] = useState<string | null>(null);

  useEffect(() => {
    void api.artists().then(setArtists);
  }, [libraryVersion]);

  const lettered = useMemo(
    () => (artists ?? []).map((a) => ({ a, letters: artistLetters(a.name || 'Unknown Artist') })),
    [artists],
  );
  const available = useMemo(() => new Set(lettered.flatMap((x) => x.letters)), [lettered]);
  const shown = letter ? lettered.filter((x) => x.letters.includes(letter)) : lettered;
  const chosen = useSelection(shown.length, `${letter}-${libraryVersion}`);
  const chosenNames = () => chosen.indexes().flatMap((i) => (shown[i] ? [shown[i].a.name] : []));
  const chosenWhat = () =>
    chosen.size === 1 ? 'the artist’s songs' : `${chosen.size} artists’ songs`;
  const actions: BarAction[] = [...songActions(() => artistTrackIds(chosenNames()), chosenWhat)];
  actions.splice(1, 0, {
    label: 'Change picture…',
    icon: <ImageIcon size={14} aria-hidden />,
    run: () => useStore.getState().openArtistPicture(chosenNames()),
  });

  if (artists && artists.length === 0) return <EmptyLibrary />;
  if (selected !== undefined)
    return (
      <section className="view artists-view">
        <ArtistDetail name={selected} />
      </section>
    );
  return (
    <section className="view artists-page">
      <header className="view-header">
        <h1>Artists</h1>
        {letter && (
          <button
            className="pill letter-chip"
            onClick={() => setLetter(null)}
            aria-label={`Showing artists under ${letter}. Show all`}
          >
            {letter} · {shown.length} <X size={14} aria-hidden />
          </button>
        )}
        <div className="view-controls">
          <SelectButton selection={chosen} />
        </div>
      </header>
      <ul className="artist-grid scroll" aria-label="Artists">
        {shown.map(({ a }, i) => (
          <li key={a.name}>
            <button
              className={`artist-card ${chosen.has(i) ? 'chosen' : ''}`}
              aria-pressed={chosen.mode || chosen.size > 0 ? chosen.has(i) : undefined}
              onClick={(e) => {
                if (!chosen.click(i, e)) navigate({ name: 'artist', artist: a.name });
              }}
              onContextMenu={menuHandler(() => artistMenu(a.name))}
            >
              <span className="artist-card-art">
                <Artwork hash={a.artHash} size={140} alt="" className="round" />
                {chosen.has(i) && (
                  <span className="chosen-mark" aria-hidden>
                    <Check size={16} strokeWidth={3} />
                  </span>
                )}
              </span>
              <span>{a.name || 'Unknown Artist'}</span>
              <span className="subtitle">
                {a.albumCount} {a.albumCount === 1 ? 'album' : 'albums'}
              </span>
            </button>
          </li>
        ))}
      </ul>
      <SelectionBar selection={chosen} noun="artists" count={shown.length} actions={actions} />
      {artists && artists.length > 12 && (
        <AlphabetIndex available={available} value={letter} onChange={setLetter} />
      )}
    </section>
  );
}

const SECTION_TITLES: Record<ReleaseSection['kind'], string> = {
  albums: 'Albums',
  eps: 'EPs',
  singles: 'Singles',
  live: 'Live',
  compilations: 'Compilations',
  soundtracks: 'Soundtracks',
  other: 'Other Releases',
};

/// An artist's page: hero, Play/Shuffle, top songs by play count, releases by type, Appears On.
function ArtistDetail({ name }: { name: string }) {
  const libraryVersion = useStore((s) => s.libraryVersion);
  const [page, setPage] = useState<ArtistPage | null>(null);

  useEffect(() => {
    let live = true;
    void api.artistPage(name).then((p) => live && setPage(p));
    return () => {
      live = false;
    };
  }, [name, libraryVersion]);

  const own = page?.sections.flatMap((s) => s.albums) ?? [];
  const playAll = async (shuffle: boolean) => {
    const details = await Promise.all(own.map((a) => api.album(a.id)));
    const ids = details.flatMap((d) => d.tracks.map((t) => t.id));
    await api.playTracks(ids, 0, shuffle);
  };

  return (
    <div className="artist-detail scroll" aria-busy={!page}>
      <header className="artist-hero">
        <Artwork hash={page?.artHash ?? null} size={160} alt="" className="round hero-art" />
        <div>
          <h1>{name || 'Unknown Artist'}</h1>
          <p className="muted">
            {own.length} {own.length === 1 ? 'release' : 'releases'}
            {page && page.appearsOn.length > 0 && `, appears on ${page.appearsOn.length} more`}
          </p>
          <div className="hero-buttons">
            <button
              className="pill primary"
              disabled={!own.length}
              onClick={() => void attempt(playAll(false))}
            >
              <Play size={14} fill="currentColor" aria-hidden /> Play
            </button>
            <button
              className="pill"
              disabled={!own.length}
              onClick={() => void attempt(playAll(true))}
            >
              <Shuffle size={14} aria-hidden /> Shuffle
            </button>
            <button
              className="pill"
              disabled={!own.length}
              title="This artist from first release to last, in a mix"
              onClick={() =>
                void attempt(api.makeMix('career-retrospective', { artist: name })).then(
                  (id) =>
                    id !== undefined &&
                    useStore
                      .getState()
                      .navigate({ name: 'mix', id: 'career-retrospective', edition: id }),
                )
              }
            >
              <History size={14} aria-hidden /> Career retrospective
            </button>
            <button
              className="pill"
              title="A photo found online, one of their covers, or your own image"
              onClick={() => useStore.getState().openArtistPicture([name])}
            >
              <ImageIcon size={14} aria-hidden /> Picture…
            </button>
            <button
              className="pill"
              disabled={!own.length}
              title="Edit the tags of all their songs together"
              onClick={() =>
                void attempt(artistTrackIds([name])).then(
                  (ids) => ids && useStore.getState().openSongInfo(ids),
                )
              }
            >
              <Pencil size={14} aria-hidden /> Edit info…
            </button>
          </div>
        </div>
      </header>
      {page && page.topSongs.length > 0 && (
        <section aria-label="Top songs">
          <h2 className="section-title">Top songs</h2>
          <CompactTracks tracks={page.topSongs} showPlays />
        </section>
      )}
      {page?.sections.map((s) => (
        <section key={s.kind} aria-label={SECTION_TITLES[s.kind]}>
          <h2 className="section-title">{SECTION_TITLES[s.kind]}</h2>
          <div className="card-grid">
            {s.albums.map((a) => (
              <AlbumCard key={a.id} album={a} size={170} />
            ))}
          </div>
        </section>
      ))}
      {page && page.appearsOn.length > 0 && (
        <section aria-label="Appears on">
          <h2 className="section-title">Appears on</h2>
          <div className="card-row">
            {page.appearsOn.map((a) => (
              <AlbumCard key={a.id} album={a} size={150} />
            ))}
          </div>
        </section>
      )}
    </div>
  );
}
