import { useEffect, useRef, useState } from 'react';
import { api } from '../api';
import { attempt, useStore } from '../store';
import type { Exclusion, MixInfo, MixSettings } from '../types';
import { GROUP_LABELS, useMixes } from '../views/Mixes';

/// A number in the tuned config (`config.<section>.<key>`), or its default.
function get(s: MixSettings, section: string, key: string): unknown {
  const sec = (s.config ?? {})[section] as Record<string, unknown> | undefined;
  return sec?.[key];
}

function withConfig(s: MixSettings, section: string, key: string, value: unknown): MixSettings {
  const config = { ...(s.config ?? {}) };
  config[section] = { ...((config[section] as Record<string, unknown>) ?? {}), [key]: value };
  return { ...s, config };
}

const hours = Array.from({ length: 24 }, (_, h) => h);
const hourLabel = (h: number) => `${String(h).padStart(2, '0')}:00`;

function HourSelect({
  label,
  value,
  onChange,
}: {
  label: string;
  value: number;
  onChange: (h: number) => void;
}) {
  return (
    <select aria-label={label} value={value} onChange={(e) => onChange(Number(e.target.value))}>
      {hours.map((h) => (
        <option key={h} value={h}>
          {hourLabel(h)}
        </option>
      ))}
    </select>
  );
}

/// Settings → Mixes: each mix on or off, when the time-based ones run, what's kept out of mixes,
/// and importing listening history from another player.
export function MixesSettings() {
  const mixes = useMixes();
  const [s, setS] = useState<MixSettings | null>(null);
  const [exclusions, setExclusions] = useState<Exclusion[]>([]);
  const [report, setReport] = useState<string | null>(null);
  const file = useRef<HTMLInputElement>(null);
  const version = useStore((x) => x.mixesVersion);
  useEffect(() => {
    void api.mixSettings().then(setS);
    void api.exclusions().then(setExclusions);
  }, [version]);
  if (!s || !mixes) return null;
  const save = (next: MixSettings) => {
    setS(next);
    void attempt(api.setMixSettings(next));
  };
  const toggle = (m: MixInfo, on: boolean) => {
    const base = m.id.replace(/-\d+$/, '');
    const disabled = on ? s.disabled.filter((d) => d !== base) : [...s.disabled, base];
    save({ ...s, disabled });
  };
  // One row per mix (Common Thread's instances share one switch).
  const seen = new Set<string>();
  const rows = mixes.filter((m) => {
    const base = m.id.replace(/-\d+$/, '');
    if (seen.has(base)) return false;
    seen.add(base);
    return true;
  });
  const window = (section: string, key: string, dflt: [number, number]) => {
    const v = get(s, section, key) as [number, number] | undefined;
    return v ?? dflt;
  };
  const mornings = window('daypart', 'mornings', [5, 11]);
  const late = window('daypart', 'lateNight', [22, 3]);
  const windDown = (get(s, 'windDown', 'refreshHour') as number | undefined) ?? 20;
  return (
    <>
      <div className="settings-group">
        <h2>Mixes</h2>
        <p className="muted small">
          Made on this device from your library and listening. A mix stays hidden until it has
          enough to go on.
        </p>
        {rows.map((m) => (
          <label className="check-row" key={m.id}>
            <input
              type="checkbox"
              checked={!s.disabled.includes(m.id.replace(/-\d+$/, ''))}
              onChange={(e) => toggle(m, e.target.checked)}
            />
            <span>
              {m.name} <span className="muted small">· {GROUP_LABELS[m.group]}</span>
            </span>
          </label>
        ))}
      </div>

      <div className="settings-group">
        <h2>Times</h2>
        <label className="field-row">
          <span>Mornings</span>
          <HourSelect
            label="Mornings start"
            value={mornings[0]}
            onChange={(h) => save(withConfig(s, 'daypart', 'mornings', [h, mornings[1]]))}
          />
          <span>to</span>
          <HourSelect
            label="Mornings end"
            value={mornings[1]}
            onChange={(h) => save(withConfig(s, 'daypart', 'mornings', [mornings[0], h]))}
          />
        </label>
        <label className="field-row">
          <span>Late Night</span>
          <HourSelect
            label="Late night starts"
            value={late[0]}
            onChange={(h) => save(withConfig(s, 'daypart', 'lateNight', [h, late[1]]))}
          />
          <span>to</span>
          <HourSelect
            label="Late night ends"
            value={late[1]}
            onChange={(h) => save(withConfig(s, 'daypart', 'lateNight', [late[0], h]))}
          />
        </label>
        <label className="field-row">
          <span>Wind Down made at</span>
          <HourSelect
            label="Wind Down refresh"
            value={windDown}
            onChange={(h) => save(withConfig(s, 'windDown', 'refreshHour', h))}
          />
        </label>
        <p className="muted small">
          Each listen’s own local time counts, so travelling doesn’t mix up mornings and nights.
        </p>
      </div>

      <div className="settings-group">
        <h2>Kept Out</h2>
        {exclusions.length === 0 ? (
          <p className="muted small">
            Right-click a song (or press and hold on a phone) for Never in Mixes or Skip When
            Shuffling.
          </p>
        ) : (
          <ul className="history-list">
            {exclusions.map((x) => (
              <li key={`${x.scope}/${x.kind}/${x.value}`}>
                <div>
                  <span>{x.label || x.value}</span>
                  <span className="muted small">
                    {x.kind === 'track' ? 'Song' : x.kind[0]?.toUpperCase() + x.kind.slice(1)} ·{' '}
                    {x.scope === 'shuffle' ? 'skipped when shuffling' : 'never in mixes'}
                  </span>
                </div>
                <button
                  className="pill"
                  onClick={() =>
                    void attempt(api.setExclusion(x, false)).then(() =>
                      setExclusions((list) => list.filter((y) => y !== x)),
                    )
                  }
                >
                  Allow
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>

      <div className="settings-group">
        <h2>Listening History</h2>
        <p className="muted small">
          History mixes (On This Day, This Time Last Year, Rising and Fading, Comfort Rotation) need
          months or years of listening. Bring it from another player: Spotify’s extended streaming
          history (the JSON files) or a CSV with artist, title, album and time (a Last.fm export).
          Songs are matched by artist and title; importing twice adds nothing.
        </p>
        <input
          ref={file}
          type="file"
          accept=".json,.csv,application/json,text/csv"
          multiple
          hidden
          onChange={(e) => {
            const files = [...(e.target.files ?? [])];
            e.target.value = '';
            void (async () => {
              let read = 0;
              let added = 0;
              let unmatched = 0;
              for (const f of files) {
                const r = await attempt(api.importHistory(await f.text()));
                if (!r) return;
                read += r.read;
                added += r.added;
                unmatched += r.read - r.matched;
              }
              setReport(
                `${added} listens added from ${read} read${unmatched ? `; ${unmatched} weren’t songs in your library` : ''}.`,
              );
            })();
          }}
        />
        <div className="row-actions">
          <button className="pill" onClick={() => file.current?.click()}>
            Import Listening History…
          </button>
        </div>
        {report && (
          <p className="small" role="status">
            {report}
          </p>
        )}
      </div>
    </>
  );
}
