import { useState } from 'react';
import type { RepairStyle } from '../types';

/** Parses "from → to" lines (also "from = to" or "from -> to"); blank lines are skipped. */
export function parseGenreMap(text: string): Record<string, string> {
  const map: Record<string, string> = {};
  for (const line of text.split('\n')) {
    const m = /^(.+?)\s*(?:→|->|=)\s*(.+)$/.exec(line.trim());
    if (m?.[1] && m[2]) map[m[1].trim()] = m[2].trim();
  }
  return map;
}

export const genreMapText = (map: Record<string, string>) =>
  Object.entries(map)
    .map(([from, to]) => `${from} → ${to}`)
    .join('\n');

export const parseGenres = (text: string) =>
  [...new Set(text.split(/[\n,]/).map((g) => g.trim()))].filter(Boolean);

/** The style guide: the owner's choices where more than one spelling is right. */
export function StyleGuide({
  style,
  onChange,
}: {
  style: RepairStyle;
  onChange: (s: RepairStyle) => void;
}) {
  const [open, setOpen] = useState(false);
  const [genres, setGenres] = useState(style.genres.join('\n'));
  const [map, setMap] = useState(genreMapText(style.genreMap));
  const [va, setVa] = useState(style.variousArtists);
  const [px, setPx] = useState(String(style.minArtworkPx));
  const [exceptions, setExceptions] = useState(style.caseExceptions.join(', '));
  const check = (key: keyof RepairStyle, label: string) => (
    <label className="check-row">
      <input
        type="checkbox"
        checked={Boolean(style[key])}
        onChange={(e) => onChange({ ...style, [key]: e.target.checked })}
      />
      <span>{label}</span>
    </label>
  );
  return (
    <div className="settings-group">
      <h2>
        <button className="link" aria-expanded={open} onClick={() => setOpen(!open)}>
          Style Guide {open ? '▾' : '▸'}
        </button>
      </h2>
      {open && (
        <>
          <label className="field-row">
            <span>Albums by many artists are credited to</span>
            <input
              value={va}
              onChange={(e) => setVa(e.target.value)}
              onBlur={() => va.trim() && onChange({ ...style, variousArtists: va.trim() })}
            />
          </label>
          {check('fillAlbumArtist', 'Fill a missing album artist from the song artists')}
          {check('joinSplitAlbums', 'Join albums split only by a different year')}
          {check('preferThe', 'Prefer “The Beatles” over “Beatles” when both are common')}
          {check('featuredInTitle', 'Featured artists in the title (“Song (feat. X)”)')}
          {check(
            'versionInTitle',
            'Version info in the title (“Song (Remastered 2011)”); off: in its own field',
          )}
          {check('originalYear', 'The year is the original release’s, not this edition’s')}
          {check('sortThe', 'Sort “The Beatles” as “Beatles, The” where no sort name is set')}
          {check('titleCase', 'Title case when tidying text (off: as released)')}
          {check(
            'classicalWorks',
            'Classical: work and movement into their own fields from “Work: I. Movement” titles',
          )}
          {check(
            'movementTitles',
            'Classical: titles hold only the movement (“I. Allegro”); off: “Work: Movement”',
          )}
          {check(
            'fullComposerNames',
            'Classical: one spelling per composer (“Beethoven” → “Ludwig van Beethoven”)',
          )}
          <label className="field-row">
            <span>Keep these words as written</span>
            <input
              value={exceptions}
              placeholder="AC/DC, iPhone, will.i.am"
              onChange={(e) => setExceptions(e.target.value)}
              onBlur={() => onChange({ ...style, caseExceptions: parseGenres(exceptions) })}
            />
          </label>
          <label className="field-row">
            <span>Flag covers smaller than (pixels)</span>
            <input
              inputMode="numeric"
              value={px}
              onChange={(e) => setPx(e.target.value)}
              onBlur={() => {
                const n = Number.parseInt(px, 10);
                if (Number.isFinite(n) && n > 0) onChange({ ...style, minArtworkPx: n });
                else setPx(String(style.minArtworkPx));
              }}
            />
          </label>
          {check(
            'specificGenres',
            'Genre fixes name the specific genre (“Industrial Metal”); off: the family (“Metal”)',
          )}
          <label className="field-col">
            <span>Genres to keep (one a line; empty means any genre is fine)</span>
            <textarea
              rows={5}
              value={genres}
              onChange={(e) => setGenres(e.target.value)}
              onBlur={() => onChange({ ...style, genres: parseGenres(genres) })}
            />
          </label>
          <label className="field-col">
            <span>Genre spellings to change (“hip hop → Hip-Hop”, one a line)</span>
            <textarea
              rows={4}
              value={map}
              onChange={(e) => setMap(e.target.value)}
              onBlur={() => onChange({ ...style, genreMap: parseGenreMap(map) })}
            />
          </label>
          <p className="muted small">Changes apply to the next check.</p>
        </>
      )}
    </div>
  );
}
