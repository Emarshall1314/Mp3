import { useEffect, useRef, useState } from 'react';
import { useVirtualizer } from '@tanstack/react-virtual';
import { ChevronDown, ChevronUp, Shuffle } from 'lucide-react';
import { api } from '../api';
import { menuHandler, trackMenu } from '../actions';
import { duration, trackSpec } from '../format';
import { attempt, useStore } from '../store';
import type { LetterStart, SongSort, TrackRow } from '../types';
import { AlphabetIndex } from '../components/AlphabetIndex';
import { EmptyLibrary } from './EmptyLibrary';
import { updateLayout, useLook } from '../hooks/useAppearance';
import {
  COLUMN_SPECS,
  type Column,
  type ColumnId,
  type Grouping,
  columnTemplate,
  moveTo,
} from '../theme/layout';
import { DENSITY } from '../theme/look';
import { QualityBadge } from '../components/QualityBadge';
import { usePhone } from '../hooks/usePhone';
import { Select } from '../components/Select';
import { SelectButton, SelectionBar, songActions } from '../components/SelectionBar';
import { useSelection } from '../hooks/useSelection';

const PAGE = 200;

const GROUP_LABELS: Record<Exclude<Grouping, 'none'>, string> = {
  album: 'Album',
  artist: 'Artist',
  genre: 'Genre',
};

/// The group a song belongs to (albums by id: titles repeat across artists).
function groupOf(g: Grouping, t: TrackRow): string {
  if (g === 'album') return String(t.albumId);
  if (g === 'artist') return t.artist;
  if (g === 'genre') return t.genre;
  return '';
}

/// What a group is called.
function groupLabel(g: Grouping, t: TrackRow): string {
  if (g === 'album') return [t.album, t.albumartist].filter(Boolean).join(' — ');
  return groupOf(g, t);
}

const PHONE_COLUMNS: Column[] = [
  { id: 'title', width: 200 },
  { id: 'time', width: 56 },
];

/// One cell's content for a column.
function cell(id: ColumnId, t: TrackRow) {
  switch (id) {
    case 'title':
      return t.title;
    case 'artist':
      return t.artist;
    case 'album':
      return t.album;
    case 'albumartist':
      return t.albumartist;
    case 'track':
      return t.trackNo ?? '';
    case 'year':
      return t.year ?? '';
    case 'genre':
      return t.genre;
    case 'format':
      return t.codec.toUpperCase();
    case 'quality':
      return <QualityBadge quality={t.quality} detail={trackSpec(t)} />;
    case 'plays':
      return t.playCount || '';
    case 'time':
      return duration(t.durationMs);
  }
}

/// A column header: sorts on click, reorders by dragging, resizes from its right edge.
function ColumnHeader({
  column,
  index,
  sort,
  desc,
  onSort,
}: {
  column: Column;
  index: number;
  sort: SongSort;
  desc: boolean;
  onSort: (s: SongSort) => void;
}) {
  const spec = COLUMN_SPECS[column.id];
  const resize = (e: React.PointerEvent) => {
    e.preventDefault();
    e.stopPropagation();
    const target = e.currentTarget as HTMLElement;
    target.setPointerCapture(e.pointerId);
    const startX = e.clientX;
    const startWidth = column.width;
    const move = (m: PointerEvent) => {
      const columns = useLook.getState().look.layout.columns.map((c) =>
        c.id === column.id
          ? {
              ...c,
              width: Math.round(Math.min(600, Math.max(40, startWidth + m.clientX - startX))),
            }
          : c,
      );
      updateLayout({ columns });
    };
    const up = () => {
      target.removeEventListener('pointermove', move);
      target.removeEventListener('pointerup', up);
    };
    target.addEventListener('pointermove', move);
    target.addEventListener('pointerup', up);
  };
  return (
    <div
      role="columnheader"
      className={`c-${column.id}`}
      aria-sort={spec.sort && spec.sort === sort ? (desc ? 'descending' : 'ascending') : undefined}
      draggable
      onDragStart={(e) => e.dataTransfer.setData('text/x-cadenza-column', String(index))}
      onDragOver={(e) => {
        if (e.dataTransfer.types.includes('text/x-cadenza-column')) e.preventDefault();
      }}
      onDrop={(e) => {
        const from = Number(e.dataTransfer.getData('text/x-cadenza-column'));
        const columns = useLook.getState().look.layout.columns;
        if (Number.isInteger(from)) updateLayout({ columns: moveTo(columns, from, index) });
      }}
    >
      {spec.sort ? (
        <button className="column-button" onClick={() => spec.sort && onSort(spec.sort)}>
          {spec.label}
          {spec.sort === sort && (desc ? <ChevronDown size={12} /> : <ChevronUp size={12} />)}
        </button>
      ) : (
        <span className="column-label">{spec.label}</span>
      )}
      {column.id !== 'title' && (
        <span
          className="column-resize"
          aria-hidden
          onPointerDown={resize}
          onClick={(e) => e.stopPropagation()}
        />
      )}
    </div>
  );
}

/// Every song, virtualised: only the visible rows exist in the DOM, fetched in pages.
export function SongsView() {
  const libraryVersion = useStore((s) => s.libraryVersion);
  const playingId = useStore((s) => s.player?.trackId);
  const [count, setCount] = useState<number | null>(null);
  const [sort, setSort] = useState<SongSort>('artist');
  const [desc, setDesc] = useState(false);
  const [pages, setPages] = useState<Map<number, TrackRow[]>>(new Map());
  const [selected, setSelected] = useState<number | null>(null);
  const pending = useRef(new Set<number>());
  const scroller = useRef<HTMLDivElement>(null);
  const phone = usePhone();
  const layoutColumns = useLook((s) => s.look.layout.columns);
  // A phone shows a simple list: the title with the artist under it, and the time.
  const columns = phone ? PHONE_COLUMNS : layoutColumns;
  const layoutGrouping = useLook((s) => s.look.layout.grouping);
  const grouping = layoutGrouping;
  // Grouped lists are sorted by their group (albums keep disc and track order within).
  const sortBy: SongSort = grouping === 'none' ? sort : grouping;
  const descending = grouping === 'none' ? desc : false;
  const chosen = useSelection(count ?? 0, `${sortBy}-${descending}-${libraryVersion}`);
  const chosenIds = async () => {
    const all = await api.songIds(sortBy, descending);
    return chosen.indexes().flatMap((i) => (all[i] === undefined ? [] : [all[i]]));
  };
  const chosenWhat = () => (chosen.size === 1 ? 'the song' : `${chosen.size} songs`);
  const density = DENSITY[useLook((s) => s.look.density)].row;
  const ROW = phone ? Math.max(56, density) : density;

  useEffect(() => {
    void api.stats().then((s) => setCount(s.tracks));
  }, [libraryVersion]);

  useEffect(() => {
    setPages(new Map());
    pending.current.clear();
  }, [sortBy, descending, libraryVersion]);

  // On a phone a group's first row carries its heading above it (there's no room for the
  // desktop's group column), so those rows are taller.
  const HEADING = 30;
  const rowAt = (i: number) => pages.get(Math.floor(i / PAGE))?.[i % PAGE];
  const startsGroup = (i: number) => {
    if (grouping === 'none') return false;
    const t = rowAt(i);
    if (!t) return false;
    const prev = i > 0 ? rowAt(i - 1) : undefined;
    return i === 0 || (prev !== undefined && groupOf(grouping, prev) !== groupOf(grouping, t));
  };
  const headed = (i: number) => phone && startsGroup(i);
  const v = useVirtualizer({
    count: count ?? 0,
    getScrollElement: () => scroller.current,
    estimateSize: (i) => ROW + (headed(i) ? HEADING : 0),
    overscan: 20,
  });
  // The A–Z index, for orders by name.
  const [letters, setLetters] = useState<LetterStart[]>([]);
  useEffect(() => {
    let live = true;
    void api.songLetters(sortBy, descending).then((l) => live && setLetters(l));
    return () => {
      live = false;
    };
  }, [sortBy, descending, libraryVersion]);
  // Headings depend on loaded rows: re-measure as pages arrive.
  useEffect(() => {
    if (phone && grouping !== 'none') v.measure();
  }, [pages, phone, grouping, v]);
  const items = v.getVirtualItems();
  const first = items[0]?.index ?? 0;
  const last = items.at(-1)?.index ?? 0;

  useEffect(() => {
    if (!count) return;
    for (let p = Math.floor(first / PAGE); p <= Math.floor(last / PAGE); p++) {
      if (pages.has(p) || pending.current.has(p)) continue;
      pending.current.add(p);
      const key = `${sortBy}-${descending}`;
      void api.songs(sortBy, descending, p * PAGE, PAGE).then((rows) => {
        pending.current.delete(p);
        if (key === `${sortBy}-${descending}`) setPages((prev) => new Map(prev).set(p, rows));
      });
    }
  }, [first, last, pages, sortBy, descending, count]);

  // One row is in the Tab order (the selected one, else the first visible); arrows move.
  const focusSelected = useRef(false);
  useEffect(() => {
    if (!focusSelected.current || selected === null) return;
    const el = scroller.current?.querySelector<HTMLElement>(`[aria-rowindex="${selected + 1}"]`);
    if (el) {
      el.focus({ preventScroll: true });
      focusSelected.current = false;
    }
  });
  const moveTo = (i: number) => {
    const to = Math.max(0, Math.min((count ?? 1) - 1, i));
    setSelected(to);
    v.scrollToIndex(to, { align: 'auto' });
    focusSelected.current = true;
  };
  const onRowKey = (e: React.KeyboardEvent, i: number) => {
    const page = Math.max(1, Math.floor((scroller.current?.clientHeight ?? 0) / ROW) - 1);
    const to: Record<string, number> = {
      ArrowDown: i + 1,
      ArrowUp: i - 1,
      PageDown: i + page,
      PageUp: i - page,
      Home: 0,
      End: (count ?? 1) - 1,
    };
    if (e.key === 'Enter') play(i);
    else if (e.key in to && !e.shiftKey && !e.ctrlKey && !e.altKey) moveTo(to[e.key] ?? i);
    else return;
    e.preventDefault();
  };
  const tabRow = selected !== null && selected >= first && selected <= last ? selected : first;

  if (count === 0) return <EmptyLibrary />;
  const row = (i: number) => pages.get(Math.floor(i / PAGE))?.[i % PAGE];
  const play = (i: number) => void attempt(api.playSongs(sortBy, descending, i));

  return (
    <section className="view has-index">
      <header className="view-header">
        <h1>Songs</h1>
        <div className="view-controls">
          <span className="muted">{count?.toLocaleString()} songs</span>
          <label>
            Group by{' '}
            <Select<Grouping>
              label="Group by"
              value={grouping}
              options={[
                { value: 'none', label: 'Nothing' },
                { value: 'album', label: 'Album' },
                { value: 'artist', label: 'Artist' },
                { value: 'genre', label: 'Genre' },
              ]}
              onChange={(grouping) => updateLayout({ grouping })}
            />
          </label>
          <button
            className="pill"
            onClick={() => void attempt(api.playSongs(sortBy, descending, 0, true))}
            disabled={!count}
          >
            <Shuffle size={14} aria-hidden /> Shuffle All
          </button>
          <SelectButton selection={chosen} />
        </div>
      </header>
      <div
        className="song-table"
        role="grid"
        aria-rowcount={count ?? 0}
        style={
          {
            '--song-cols': (grouping === 'none' || phone ? '' : '180px ') + columnTemplate(columns),
          } as React.CSSProperties
        }
      >
        <div className="song-head" role="row">
          {grouping !== 'none' && !phone && (
            <div role="columnheader" className="c-group">
              {GROUP_LABELS[grouping]}
            </div>
          )}
          {columns.map((c, i) => (
            <ColumnHeader
              key={c.id}
              column={c}
              index={i}
              sort={sortBy}
              desc={descending}
              onSort={(by) => {
                // Sorting by another column ends grouping.
                if (grouping !== 'none') updateLayout({ grouping: 'none' });
                if (by === sortBy && grouping === 'none') setDesc(!desc);
                else {
                  setSort(by);
                  setDesc(false);
                }
              }}
            />
          ))}
        </div>
        <div className="scroll" ref={scroller}>
          <div style={{ height: v.getTotalSize(), position: 'relative' }}>
            {items.map((it) => {
              const t = row(it.index);
              const label = t && grouping !== 'none' ? groupOf(grouping, t) : null;
              const prev = it.index > 0 ? row(it.index - 1) : undefined;
              const starts =
                label !== null && (it.index === 0 || (prev && groupOf(grouping, prev) !== label));
              return (
                <div
                  key={it.key}
                  role="row"
                  aria-rowindex={it.index + 1}
                  aria-selected={chosen.has(it.index) || selected === it.index}
                  tabIndex={it.index === tabRow ? 0 : -1}
                  className={`song-row ${it.index % 2 ? 'odd' : ''} ${t && t.id === playingId ? 'playing' : ''} ${chosen.has(it.index) || (selected === it.index && chosen.size === 0) ? 'selected' : ''} ${starts ? 'group-start' : ''}`}
                  style={{ transform: `translateY(${it.start}px)`, height: it.size }}
                  data-headed={phone && starts ? '' : undefined}
                  // On a phone a tap plays, as in every phone music app (unless choosing).
                  onClick={(e) => {
                    if (chosen.click(it.index, e)) {
                      setSelected(it.index);
                      return;
                    }
                    if (phone) play(it.index);
                    else {
                      setSelected(it.index);
                      chosen.clear();
                    }
                  }}
                  onDoubleClick={() => play(it.index)}
                  onKeyDown={(e) => onRowKey(e, it.index)}
                  onContextMenu={t ? menuHandler(() => trackMenu(t)) : undefined}
                >
                  {t ? (
                    <>
                      {phone && starts && grouping !== 'none' && (
                        <div className="phone-group-heading" aria-hidden>
                          {groupLabel(grouping, t) || `Unknown ${GROUP_LABELS[grouping]}`}
                        </div>
                      )}
                      {!phone && grouping !== 'none' && (
                        <div role="gridcell" className="c-group">
                          {starts
                            ? groupLabel(grouping, t) || `Unknown ${GROUP_LABELS[grouping]}`
                            : ''}
                        </div>
                      )}
                      {columns.map((c) => (
                        <div key={c.id} role="gridcell" className={`c-${c.id}`}>
                          {phone && c.id === 'title' ? (
                            <>
                              <span className="title">{t.title}</span>
                              <span className="subtitle">{t.artist}</span>
                            </>
                          ) : (
                            cell(c.id, t)
                          )}
                        </div>
                      ))}
                    </>
                  ) : (
                    <div role="gridcell" className="loading-cell" />
                  )}
                </div>
              );
            })}
          </div>
        </div>
      </div>
      <SelectionBar
        selection={chosen}
        noun="songs"
        count={count ?? 0}
        actions={songActions(chosenIds, chosenWhat)}
      />
      {letters.length > 1 && (count ?? 0) > 40 && (
        <AlphabetIndex
          live
          available={new Set(letters.map((l) => l.letter))}
          value={null}
          onChange={(letter) => {
            const at = letters.find((l) => l.letter === letter);
            if (at) v.scrollToIndex(at.index, { align: 'start' });
          }}
        />
      )}
    </section>
  );
}
