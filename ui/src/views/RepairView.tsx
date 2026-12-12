import { useEffect, useMemo, useState } from 'react';
import { api } from '../api';
import { attempt, useStore } from '../store';
import type {
  RepairCheck,
  RepairConfidence,
  RepairFinding,
  RepairReport,
  RepairSettings,
  RepairSource,
} from '../types';

const CHECK_NAMES: Record<RepairCheck, string> = {
  mojibake: 'Broken characters',
  titleTrackNumber: 'Track number in the title',
  missingAlbumArtist: 'No album artist',
  inconsistentAlbumArtist: 'Album artists differ',
  featuredAlbumArtist: 'Featured artist as album artist',
  missingTrackNumber: 'No track number',
  missingTrackTotal: 'No track total',
  duplicateTrackNumbers: 'Repeated track numbers',
  conflictingReleaseIds: 'Two releases in one album',
  splitAlbum: 'Album split by its year',
  artistVariant: 'Artist spelled two ways',
  compilationFlag: 'Compilation not marked',
  genre: 'Genre',
  missingArtwork: 'No artwork',
  smallArtwork: 'Small artwork',
  identified: 'Matched online',
};

const CONFIDENCE: Record<RepairConfidence, string> = {
  high: 'Sure',
  medium: 'Likely',
  low: 'Check',
};

function sourceText(s: RepairSource): string {
  switch (s.kind) {
    case 'tag':
      return `from the ${s.field} tag`;
    case 'encoding':
      return 'same text, read correctly';
    case 'fileName':
      return 'from the file name';
    case 'library':
      return 'spelling used elsewhere in your library';
    case 'styleGuide':
      return 'your style guide';
    case 'musicBrainz':
      return `MusicBrainz release ${s.release}`;
    case 'acoustId':
      return `AcoustID ${s.id}`;
    case 'coverArtArchive':
      return `Cover Art Archive (${s.release})`;
  }
}

const show = (v: string[]) => (v.length ? v.join('; ') : '(empty)');

function Finding({
  f,
  checked,
  onCheck,
}: {
  f: RepairFinding;
  checked: boolean;
  onCheck: (on: boolean) => void;
}) {
  const [open, setOpen] = useState(false);
  const flag = f.changes.length === 0;
  // One line per distinct change; the songs it applies to counted.
  const lines = useMemo(() => {
    const m = new Map<string, { field: string; before: string; after: string; n: number }>();
    for (const c of f.changes) {
      const k = `${c.field}\u0000${show(c.before)}\u0000${show(c.after)}`;
      const e = m.get(k);
      if (e) e.n++;
      else m.set(k, { field: c.field, before: show(c.before), after: show(c.after), n: 1 });
    }
    return [...m.values()];
  }, [f]);
  return (
    <li className={`repair-finding confidence-${f.confidence}`}>
      <label className="repair-head">
        {!flag && (
          <input type="checkbox" checked={checked} onChange={(e) => onCheck(e.target.checked)} />
        )}
        <span className="repair-title">
          {CHECK_NAMES[f.check]}
          <span className={`repair-badge ${f.confidence}`}>{CONFIDENCE[f.confidence]}</span>
        </span>
      </label>
      <p className="muted small">
        {f.reason} · {sourceText(f.source)}
        {flag ? ` · ${f.tracks.length} song${f.tracks.length === 1 ? '' : 's'}` : ''}
      </p>
      {!flag && (
        <>
          <ul className="repair-changes">
            {(open ? lines : lines.slice(0, 3)).map((l) => (
              <li key={`${l.field}${l.before}${l.after}`}>
                <span className="muted">{l.field}</span> <del>{l.before}</del> →{' '}
                <ins>{l.after}</ins>
                {l.n > 1 && <span className="muted small"> ×{l.n}</span>}
              </li>
            ))}
          </ul>
          {lines.length > 3 && (
            <button className="link small" onClick={() => setOpen(!open)}>
              {open ? 'Fewer' : `${lines.length - 3} more`}
            </button>
          )}
        </>
      )}
    </li>
  );
}

/// Library Repair: checks the tags for problems, proposes fixes with where each value comes
/// from, and applies the chosen ones as one batch that "Revert" undoes.
export function RepairView() {
  const [report, setReport] = useState<RepairReport | null>(null);
  const [settings, setSettings] = useState<RepairSettings | null>(null);
  const [busy, setBusy] = useState(false);
  const [chosen, setChosen] = useState<Set<number>>(new Set());
  const [onlyChanges, setOnlyChanges] = useState(false);
  const toast = useStore((s) => s.showToast);

  const choose = (r: RepairReport | null) => {
    setReport(r);
    // Sure fixes start ticked; likely ones wait for a look.
    setChosen(
      new Set(
        (r?.findings ?? [])
          .map((f, i) => (f.confidence === 'high' && f.changes.length ? i : -1))
          .filter((i) => i >= 0),
      ),
    );
  };

  useEffect(() => {
    void api.repairReport().then(choose);
    void api.repairSettings().then(setSettings);
  }, []);

  const scan = () => {
    setBusy(true);
    void attempt(api.repairScan())
      .then((r) => r && choose(r))
      .finally(() => setBusy(false));
  };

  const groups = useMemo(() => {
    const m = new Map<number, number[]>();
    report?.findings.forEach((f, i) => {
      if (onlyChanges && f.changes.length === 0) return;
      m.set(f.albumId, [...(m.get(f.albumId) ?? []), i]);
    });
    return [...m.entries()];
  }, [report, onlyChanges]);

  const changeCount = report
    ? [...chosen].reduce((n, i) => n + (report.findings[i]?.changes.length ?? 0), 0)
    : 0;
  const lastBatch = report?.applied.at(-1);

  const apply = () => {
    if (!report) return;
    void attempt(
      api.repairApply(
        report.madeAt,
        [...chosen].sort((a, b) => a - b),
      ),
    ).then((batch) => {
      if (batch === undefined) return;
      setReport({ ...report, applied: [...report.applied, batch] });
      setChosen(new Set());
      toast(`Writing ${changeCount} change${changeCount === 1 ? '' : 's'}`, {
        label: 'Revert',
        run: () => void attempt(api.undoEdit(batch)),
      });
    });
  };

  return (
    <section className="view scroll repair-view">
      <header className="view-header">
        <h1>Library Repair</h1>
        <div className="view-controls">
          <button className="pill" disabled={busy} onClick={scan}>
            {busy ? 'Checking…' : report ? 'Check Again' : 'Check Library'}
          </button>
        </div>
      </header>
      <p className="muted">
        Looks for broken characters, track numbers in titles, missing or mixed-up album artists,
        albums split by their year, one artist spelled two ways, genres outside your list and
        missing artwork. Every proposed value comes from your files (or, later, MusicBrainz) and
        says so. Nothing changes until you apply; Revert undoes a whole run. Audio is never touched.
      </p>
      {settings && (
        <label className="check-row">
          <input
            type="checkbox"
            checked={settings.autoApply}
            onChange={(e) => {
              const next = { ...settings, autoApply: e.target.checked };
              setSettings(next);
              void attempt(api.setRepairSettings(next));
            }}
          />
          <span>Apply sure fixes automatically after each check</span>
        </label>
      )}
      {report && (
        <>
          <div className="repair-summary">
            <span>
              {report.albums} albums, {report.tracks} songs checked{' '}
              {new Date(report.madeAt * 1000).toLocaleString()} · {report.findings.length} findings
            </span>
            <label className="check-row">
              <input
                type="checkbox"
                checked={onlyChanges}
                onChange={(e) => setOnlyChanges(e.target.checked)}
              />
              <span>Only fixes</span>
            </label>
            <button className="pill" disabled={chosen.size === 0} onClick={apply}>
              Apply {changeCount} change{changeCount === 1 ? '' : 's'}
            </button>
            {lastBatch !== undefined && (
              <button
                className="pill"
                onClick={() =>
                  void attempt(api.undoEdit(lastBatch)).then(() => toast('Reverting the last run'))
                }
              >
                Revert Last Run
              </button>
            )}
          </div>
          {groups.length === 0 && <p className="muted">Nothing found.</p>}
          {groups.map(([album, idx]) => (
            <div className="settings-group" key={album}>
              <h2>{report.albumTitles[String(album)] ?? `Album ${album}`}</h2>
              <ul className="repair-findings">
                {idx.map((i) => {
                  const f = report.findings[i];
                  if (!f) return null;
                  return (
                    <Finding
                      key={i}
                      f={f}
                      checked={chosen.has(i)}
                      onCheck={(on) =>
                        setChosen((s) => {
                          const n = new Set(s);
                          if (on) n.add(i);
                          else n.delete(i);
                          return n;
                        })
                      }
                    />
                  );
                })}
              </ul>
            </div>
          ))}
        </>
      )}
    </section>
  );
}
