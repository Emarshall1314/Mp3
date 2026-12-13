import { useEffect, useRef, useState } from 'react';
import {
  ListPlus,
  MinusCircle,
  Pin,
  PinOff,
  Play,
  RefreshCw,
  Shuffle,
  SlidersHorizontal,
  X,
} from 'lucide-react';
import { api } from '../api';
import { attempt, useStore } from '../store';
import type { EditionDetail, EditionSummary, MixGroup, MixInfo, ParamDef } from '../types';
import { Collage } from '../components/Collage';
import { Artwork } from '../components/Artwork';
import { menuHandler, trackMenu } from '../actions';
import { duration } from '../format';
import { useModal } from '../hooks/useModal';

export const GROUP_LABELS: Record<MixGroup, string> = {
  timeOfDay: 'Time of Day',
  tempoEnergy: 'Tempo and Energy',
  theme: 'Themes',
  history: 'From Your History',
  rediscover: 'Rediscover',
};

const GROUP_ORDER: MixGroup[] = ['timeOfDay', 'tempoEnergy', 'theme', 'history', 'rediscover'];

/// Every mix with its editions, refetched when editions change.
export function useMixes(): MixInfo[] | null {
  const version = useStore((s) => s.mixesVersion);
  const library = useStore((s) => s.libraryVersion);
  const [mixes, setMixes] = useState<MixInfo[] | null>(null);
  useEffect(() => {
    let live = true;
    void api.mixes().then(
      (m) => live && setMixes(m),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [version, library]);
  return mixes;
}

/// "Updated today", "Updated Tuesday", "Updated 12 Dec".
export function updated(ms: number): string {
  const d = new Date(ms);
  const days = Math.floor((Date.now() - ms) / 86_400_000);
  if (days < 1 && d.getDate() === new Date().getDate()) return 'Updated today';
  if (days < 2) return 'Updated yesterday';
  if (days < 7) return `Updated ${d.toLocaleDateString(undefined, { weekday: 'long' })}`;
  return `Updated ${d.toLocaleDateString(undefined, { day: 'numeric', month: 'short' })}`;
}

const WEEKDAYS = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday'];
const hh = (h: number) => `${String(h).padStart(2, '0')}:00`;

/// When a mix refreshes, in words.
export function scheduleText(s: MixInfo['schedule']): string {
  switch (s.kind) {
    case 'daily':
      return `New every day (${hh(s.hour)})`;
    case 'weekly':
      return `New every ${WEEKDAYS[s.weekday] ?? 'week'}`;
    case 'monthly':
      return 'New every month';
    case 'window':
      return `Made before ${hh(s.start)}, on Home ${hh(s.start)}–${hh(s.end)}`;
    case 'onDemand':
      return 'Made when you ask';
  }
}

function minutes(ms: number): string {
  const m = Math.round(ms / 60_000);
  return m >= 60 ? `${Math.floor(m / 60)} h ${m % 60} min` : `${m} min`;
}

/// An edition's cover: its artwork mosaic, washed in its colour (a Colour Mix's own, else its
/// group's), with its title.
export function EditionCover({
  e,
  group,
  size,
}: {
  e: EditionSummary;
  group: MixGroup;
  size: number;
}) {
  return (
    <Collage art={e.art} size={size} title={e.title} tint={group} wash={e.tint ?? undefined} />
  );
}

/// A mix's card for shelves: cover (opens it), play button, subtitle and when it was updated.
export function MixCard({ mix, size = 170 }: { mix: MixInfo; size?: number }) {
  const navigate = useStore((s) => s.navigate);
  const e = mix.editions[0];
  if (!e) return null;
  return (
    <div className="mix-card">
      <button
        className="mix-open"
        onClick={() => navigate({ name: 'mix', id: mix.id })}
        aria-label={`${e.title}: ${e.trackCount} songs`}
      >
        <EditionCover e={e} group={mix.group} size={size} />
      </button>
      <button
        className="play-overlay"
        aria-label={`Play ${e.title}`}
        onClick={() => void attempt(api.playEdition(e.id))}
      >
        <Play size={18} fill="currentColor" />
      </button>
      <span className="subtitle">{e.stillLearning ? 'Still learning' : e.subtitle}</span>
      <span className="subtitle muted small">{updated(e.createdAt)}</span>
    </div>
  );
}

/// A mix as a mosaic tile on Home: its cover washed in the mood colour of its group, grainy,
/// with a frosted label (title and what it is) and a quiet play button. The first tile is
/// twice the size.
function MixTile({ mix, big }: { mix: MixInfo; big: boolean }) {
  const navigate = useStore((s) => s.navigate);
  const e = mix.editions[0];
  if (!e) return null;
  return (
    <div className={`mix-tile${big ? ' big' : ''}`} data-group={mix.group}>
      <button
        className="mix-tile-open"
        onClick={() => navigate({ name: 'mix', id: mix.id })}
        aria-label={`${e.title}: ${e.trackCount} songs`}
      >
        <span className="mix-tile-art" aria-hidden>
          <Artwork hash={e.art[0] ?? null} size={big ? 360 : 170} alt="" />
          {e.art[1] && <Artwork hash={e.art[1]} size={big ? 360 : 170} alt="" />}
        </span>
      </button>
      <div className="mix-tile-label">
        <span className="mix-tile-text">
          <span className="mix-tile-title">{e.title}</span>
          {big && (
            <span className="mix-tile-subtitle">
              {e.stillLearning ? 'Still learning' : e.subtitle}
            </span>
          )}
        </span>
        <button
          className="mix-tile-play"
          aria-label={`Play ${e.title}`}
          onClick={() => void attempt(api.playEdition(e.id))}
        >
          <Play size={big ? 18 : 14} fill="currentColor" />
        </button>
      </div>
    </div>
  );
}

/// Home's "Your Mixes": every mix with a current edition that belongs on Home now (time-based
/// ones during their window), time of day first.
export function YourMixesShelf() {
  const mixes = useMixes();
  const navigate = useStore((s) => s.navigate);
  if (!mixes) return null;
  const shown = mixes
    .filter((m) => m.onHome)
    .sort((a, b) => GROUP_ORDER.indexOf(a.group) - GROUP_ORDER.indexOf(b.group));
  return (
    <section className="shelf your-mixes" aria-label="Your mixes">
      <div className="shelf-header">
        <h2 className="section-title">Your mixes</h2>
        <button className="link see-all" onClick={() => navigate({ name: 'mixes' })}>
          See all
        </button>
      </div>
      {shown.length === 0 ? (
        <p className="muted home-hint">
          Mixes made from your library appear here as Cadenza gets to know it: songs that share a
          producer or a cover colour, a bedtime wind-down, and, as you listen, what you play in the
          morning and what you played this time last year.
        </p>
      ) : (
        <div className="mix-mosaic">
          {shown.map((m, i) => (
            <MixTile key={m.id} mix={m} big={i === 0} />
          ))}
        </div>
      )}
    </section>
  );
}

/// Library → Mixes: every mix by group, with its current edition, past editions and why a mix
/// isn't there yet.
export function MixesView() {
  const mixes = useMixes();
  const navigate = useStore((s) => s.navigate);
  const [tuning, setTuning] = useState<MixInfo | null>(null);
  if (!mixes) return <section className="view" aria-busy="true" />;
  return (
    <section className="view scroll mixes-view">
      <header className="view-header">
        <h1>Mixes</h1>
      </header>
      <p className="muted home-hint">
        Made from your own library and listening, on this device. They refresh by themselves; pin an
        edition to keep it, or save a copy as a playlist.
      </p>
      {GROUP_ORDER.map((group) => {
        const list = mixes.filter((m) => m.group === group && m.enabled);
        if (!list.length) return null;
        return (
          <section key={group} className="mix-group" aria-label={GROUP_LABELS[group]}>
            <h2 className="section-title">{GROUP_LABELS[group]}</h2>
            <ul className="mix-list">
              {list.map((m) => {
                const current = m.editions[0];
                const onDemand = m.schedule.kind === 'onDemand';
                return (
                  <li key={m.id} className="mix-entry">
                    {current ? (
                      <MixCard mix={m} size={120} />
                    ) : (
                      <div className="mix-empty" style={{ width: 120, height: 120 }} aria-hidden />
                    )}
                    <div className="mix-entry-text">
                      <span className="title">{current?.title ?? m.name}</span>
                      <span className="subtitle">{m.description}</span>
                      <span className="muted small">
                        {!current && m.hidden ? m.hidden : scheduleText(m.schedule)}
                      </span>
                      {m.editions.length > 1 && (
                        <span className="mix-past">
                          Earlier:{' '}
                          {m.editions.slice(1).map((e) => (
                            <button
                              key={e.id}
                              className="link-button"
                              onClick={() => navigate({ name: 'mix', id: m.id, edition: e.id })}
                            >
                              {new Date(e.createdAt).toLocaleDateString(undefined, {
                                day: 'numeric',
                                month: 'short',
                              })}
                              {e.pinned ? ' (pinned)' : ''}
                            </button>
                          ))}
                        </span>
                      )}
                      {(onDemand || m.params.length > 0) && (
                        <div className="row-actions">
                          <button className="pill" onClick={() => setTuning(m)}>
                            <SlidersHorizontal size={14} aria-hidden />{' '}
                            {onDemand ? 'Make…' : 'Tune…'}
                          </button>
                        </div>
                      )}
                    </div>
                  </li>
                );
              })}
            </ul>
          </section>
        );
      })}
      {tuning && (
        <TuneSheet
          mix={tuning}
          onClose={() => setTuning(null)}
          onMade={(id) => {
            setTuning(null);
            navigate({ name: 'mix', id: tuning.id, edition: id });
          }}
        />
      )}
    </section>
  );
}

/// The settings of one mix (its parameters): saved for its next editions, or used to make one
/// now (an on-demand mix's only way).
export function TuneSheet({
  mix,
  onClose,
  onMade,
  preset,
}: {
  mix: MixInfo;
  onClose: () => void;
  onMade: (editionId: number) => void;
  /// Values to start from (an artist, a thread), over the saved ones.
  preset?: Record<string, unknown>;
}) {
  const ref = useRef<HTMLFormElement>(null);
  useModal(true, ref, onClose);
  const [values, setValues] = useState<Record<string, unknown>>({
    ...Object.fromEntries(mix.params.map((p) => [p.key, p.default])),
    ...(mix.values ?? {}),
    ...(preset ?? {}),
  });
  const [busy, setBusy] = useState(false);
  const onDemand = mix.schedule.kind === 'onDemand';
  const clean = () =>
    Object.fromEntries(
      Object.entries(values).filter(([, v]) => v !== null && v !== undefined && v !== ''),
    );
  const field = (p: ParamDef) => {
    const v = values[p.key];
    const set = (x: unknown) => setValues((old) => ({ ...old, [p.key]: x }));
    switch (p.kind.type) {
      case 'bool':
        return (
          <label className="check-row" key={p.key}>
            <input type="checkbox" checked={v === true} onChange={(e) => set(e.target.checked)} />
            {p.label}
          </label>
        );
      case 'number':
        return (
          <label className="field-row" key={p.key}>
            <span>{p.label}</span>
            <input
              type="number"
              min={p.kind.min}
              max={p.kind.max}
              step={p.kind.step}
              value={typeof v === 'number' ? v : ''}
              onChange={(e) => set(e.target.value === '' ? null : Number(e.target.value))}
            />
          </label>
        );
      case 'choice':
        return (
          <label className="field-row" key={p.key}>
            <span>{p.label}</span>
            <select
              value={typeof v === 'string' ? v : ''}
              onChange={(e) => set(e.target.value || null)}
            >
              <option value="">Automatic</option>
              {p.kind.options.map(([value, label]) => (
                <option key={value} value={value}>
                  {label}
                </option>
              ))}
            </select>
          </label>
        );
      case 'text':
        return (
          <label className="field-row" key={p.key}>
            <span>{p.label}</span>
            <input
              type="text"
              value={typeof v === 'string' ? v : ''}
              placeholder="Automatic"
              onChange={(e) => set(e.target.value)}
            />
          </label>
        );
    }
  };
  return (
    <div className="prompt-scrim" onPointerDown={(e) => e.target === e.currentTarget && onClose()}>
      <form
        ref={ref}
        className="prompt tune-sheet"
        role="dialog"
        aria-modal="true"
        aria-label={`Tune ${mix.name}`}
        onSubmit={(e) => {
          e.preventDefault();
          setBusy(true);
          void attempt(api.makeMix(mix.id, clean())).then((id) => {
            setBusy(false);
            if (id !== undefined) onMade(id);
          });
        }}
      >
        <h2>{mix.name}</h2>
        <p className="muted small">{mix.description}</p>
        {mix.params.map(field)}
        <div className="prompt-buttons">
          <button type="button" className="pill" onClick={onClose}>
            Cancel
          </button>
          {!onDemand && (
            <button
              type="button"
              className="pill"
              onClick={() =>
                void attempt(
                  api.mixSettings().then((s) =>
                    api.setMixSettings({
                      ...s,
                      params: { ...s.params, [mix.id.replace(/-\d+$/, '')]: clean() },
                    }),
                  ),
                ).then(onClose)
              }
            >
              Save for next time
            </button>
          )}
          <button type="submit" className="pill primary" disabled={busy}>
            {busy ? 'Making…' : 'Make Now'}
          </button>
        </div>
      </form>
    </div>
  );
}

/// A mix's page: its current (or a past) edition, with a reason beside each track, and Play,
/// Shuffle, Refresh, Pin, Save a Copy and Tune.
export function MixPage({ id, edition }: { id: string; edition?: number }) {
  const mixes = useMixes();
  const version = useStore((s) => s.mixesVersion);
  const navigate = useStore((s) => s.navigate);
  const playingId = useStore((s) => s.player?.trackId);
  const mix = mixes?.find((m) => m.id === id) ?? null;
  const editionId = edition ?? mix?.editions[0]?.id;
  const [detail, setDetail] = useState<EditionDetail | null>(null);
  const [tuning, setTuning] = useState(false);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (editionId === undefined) return;
    let live = true;
    void api.mixEdition(editionId).then(
      (d) => live && setDetail(d),
      () => live && setDetail(null),
    );
    return () => {
      live = false;
    };
  }, [editionId, version]);
  if (!mixes) return <section className="view" aria-busy="true" />;
  if (!mix || editionId === undefined)
    return (
      <section className="view scroll">
        <header className="view-header">
          <h1>{mix?.name ?? 'Mix'}</h1>
        </header>
        <p className="muted home-hint">{mix?.hidden ?? 'This mix has no edition yet.'}</p>
      </section>
    );
  const e = detail?.edition ?? mix.editions.find((x) => x.id === editionId);
  if (!e) return <section className="view" aria-busy="true" />;
  const current = mix.editions[0]?.id === e.id;
  const tracks = detail?.tracks ?? [];
  const playable = tracks.filter((t) => t.track);
  const refresh = () => {
    setBusy(true);
    void attempt(api.makeMix(mix.id)).then((nid) => {
      setBusy(false);
      if (nid !== undefined) navigate({ name: 'mix', id: mix.id, edition: nid });
    });
  };
  return (
    <section
      className="view scroll mix-page"
      style={e.tint ? ({ '--mix-page-tint': e.tint } as React.CSSProperties) : undefined}
      data-tinted={e.tint ? '' : undefined}
    >
      <div className="album-hero">
        <EditionCover e={e} group={mix.group} size={220} />
        <div className="album-hero-text">
          <h1>{e.title}</h1>
          <p className="muted">
            {e.subtitle}
            {e.header && ` · ${e.header}`}
          </p>
          <p className="muted small">
            {e.trackCount} songs · {minutes(e.durationMs)} · {updated(e.createdAt)}
            {!current && ' · an earlier edition'}
            {e.pinned && ' · pinned'}
          </p>
          {e.stillLearning && (
            <p className="small mix-learning">
              Still learning: this mix follows simple rules until there’s more listening to go on.
            </p>
          )}
          <div className="action-row">
            <button className="pill primary" onClick={() => void attempt(api.playEdition(e.id))}>
              <Play size={14} fill="currentColor" aria-hidden /> Play
            </button>
            <button className="pill" onClick={() => void attempt(api.playEdition(e.id, 0, true))}>
              <Shuffle size={14} aria-hidden /> Shuffle
            </button>
            {mix.schedule.kind !== 'onDemand' && (
              <button className="pill" disabled={busy} onClick={refresh}>
                <RefreshCw size={14} aria-hidden /> {busy ? 'Making…' : 'Refresh'}
              </button>
            )}
            <button
              className="pill"
              onClick={() => void attempt(api.pinEdition(e.id, !e.pinned))}
              title={e.pinned ? 'Let it go when the next edition replaces it' : 'Keep this edition'}
            >
              {e.pinned ? <PinOff size={14} aria-hidden /> : <Pin size={14} aria-hidden />}{' '}
              {e.pinned ? 'Unpin' : 'Pin'}
            </button>
            <button
              className="pill"
              onClick={() =>
                useStore.getState().askText(
                  'Save a Copy',
                  `${e.title} · ${new Date(e.createdAt).toLocaleDateString(undefined, { day: 'numeric', month: 'short' })}`,
                  'Save',
                  (name) =>
                    void attempt(api.saveEditionCopy(e.id, name)).then((p) => {
                      if (p) {
                        useStore.getState().playlistsChanged();
                        useStore.getState().showToast(`Saved “${p.name}” to Playlists`);
                      }
                    }),
                )
              }
            >
              <ListPlus size={14} aria-hidden /> Save a copy
            </button>
            {mix.params.length > 0 && (
              <button className="pill" onClick={() => setTuning(true)}>
                <SlidersHorizontal size={14} aria-hidden /> Tune
              </button>
            )}
          </div>
        </div>
      </div>
      <ol className="mix-tracks" aria-label="Songs">
        {tracks.map((t) => {
          const row = t.track;
          const index = row ? playable.indexOf(t) : -1;
          return (
            <li
              key={t.pos}
              className={`mix-track ${row && row.id === playingId ? 'playing' : ''} ${row ? '' : 'absent'}`}
              onContextMenu={
                row
                  ? menuHandler(() => [
                      ...trackMenu(row),
                      {
                        label: 'Remove from this edition',
                        run: () => void attempt(api.removeFromEdition(e.id, t.pos)),
                      },
                      {
                        label: 'Never suggest in this mix',
                        run: () =>
                          void attempt(api.neverInMix(mix.id, row.id, true)).then(() =>
                            useStore
                              .getState()
                              .showToast(`“${row.title}” won’t be suggested in ${mix.name} again`),
                          ),
                      },
                    ])
                  : undefined
              }
            >
              <button
                className="playlist-play"
                disabled={!row}
                onClick={() => void attempt(api.playEdition(e.id, index))}
                aria-label={row ? `Play ${row.title}` : 'Not on this device'}
              >
                <Artwork hash={row?.artHash ?? null} size={44} alt="" />
                <span className="queue-text">
                  <span className="title">{row?.title ?? 'A song on another device'}</span>
                  <span className="subtitle">
                    {row ? `${row.artist} · ` : ''}
                    <span className="mix-reason">{t.reason}</span>
                  </span>
                </span>
                <span className="time">{row ? duration(row.durationMs) : ''}</span>
              </button>
              <button
                className="icon-button small"
                aria-label="Remove from this edition"
                title="Remove from this edition"
                onClick={() => void attempt(api.removeFromEdition(e.id, t.pos))}
              >
                <X size={14} />
              </button>
              {row && (
                <button
                  className="icon-button small"
                  aria-label={`Never suggest ${row.title} in ${mix.name}`}
                  title="Never suggest in this mix"
                  onClick={() => void attempt(api.neverInMix(mix.id, row.id, true))}
                >
                  <MinusCircle size={14} />
                </button>
              )}
            </li>
          );
        })}
      </ol>
      {mix.editions.length > 1 && (
        <section className="mix-editions">
          <h2 className="section-title">Editions</h2>
          <ul className="history-list">
            {mix.editions.map((x) => (
              <li key={x.id}>
                <button
                  className="link-button"
                  disabled={x.id === e.id}
                  onClick={() => navigate({ name: 'mix', id: mix.id, edition: x.id })}
                >
                  {x.title}
                </button>
                <span className="muted small">
                  {new Date(x.createdAt).toLocaleDateString()} · {x.trackCount} songs
                  {x.pinned ? ' · pinned' : ''}
                  {x.id === mix.editions[0]?.id ? ' · current' : ''}
                </span>
              </li>
            ))}
          </ul>
        </section>
      )}
      {tuning && (
        <TuneSheet
          mix={mix}
          onClose={() => setTuning(false)}
          onMade={(nid) => {
            setTuning(false);
            navigate({ name: 'mix', id: mix.id, edition: nid });
          }}
        />
      )}
    </section>
  );
}
