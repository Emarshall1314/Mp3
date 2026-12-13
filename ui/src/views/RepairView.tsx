import { useEffect, useMemo, useState } from 'react';
import { api, artUrl, onApiEvent } from '../api';
import { attempt, useStore } from '../store';
import { StyleGuide } from '../components/RepairStyle';
import type {
  IdentifyStatus,
  RepairInbox,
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
  differentArtwork: 'Different cover online',
  identified: 'Matched online',
  textCleanup: 'Text tidy-up',
  versionInfo: 'Version info',
  originalYear: 'Original year',
  sortName: 'Sort name',
  workMovement: 'Work and movement',
  composerVariant: 'Composer spelling',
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
    case 'reformatted':
      return `your ${s.field} tag, reformatted by ${s.model} (same words)`;
    case 'aiGenre':
      return `the genre ${s.model} gives this artist and album`;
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
                {l.after.startsWith('front:') ? (
                  <img
                    className="repair-cover"
                    src={artUrl(l.after.slice('front:'.length), 128)}
                    alt="The proposed front cover"
                    width={64}
                    height={64}
                  />
                ) : (
                  <ins>{l.after}</ins>
                )}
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
  const [status, setStatus] = useState<IdentifyStatus | null>(null);
  const [inbox, setInbox] = useState<RepairInbox | null>(null);
  const [hasKey, setHasKey] = useState(false);
  const [keyDraft, setKeyDraft] = useState('');

  useEffect(() => {
    void api
      .hasAcoustidKey()
      .then(setHasKey)
      .catch(() => undefined);
  }, []);

  useEffect(() => {
    void api
      .repairInbox()
      .then(setInbox)
      .catch(() => undefined);
  }, []);

  useEffect(() => {
    void api.repairStatus().then(setStatus);
    const off = onApiEvent((e) => {
      if (e.kind === 'repairProgress') setStatus(e.status);
    });
    return () => void off.then((f) => f());
  }, []);

  const saveSettings = (next: RepairSettings) => {
    setSettings(next);
    void attempt(api.setRepairSettings(next));
  };

  const identify = () => {
    if (!report) return;
    const keep = new Set(chosen);
    void attempt(api.repairIdentify(report.madeAt)).then((r) => {
      if (!r) return;
      setReport(r);
      // Matches found now start ticked like other sure fixes; earlier choices stay.
      r.findings.forEach((f, i) => {
        if (i >= report.findings.length && f.confidence === 'high' && f.changes.length) keep.add(i);
      });
      setChosen(keep);
    });
  };

  const [tidying, setTidying] = useState(false);
  const tidy = () => {
    if (!report) return;
    const keep = new Set(chosen);
    setTidying(true);
    void attempt(api.repairTidy(report.madeAt))
      .then((r) => {
        if (!r) return;
        setReport(r);
        setChosen(keep);
      })
      .finally(() => setTidying(false));
  };

  const [genring, setGenring] = useState(false);
  const checkGenres = () => {
    if (!report) return;
    const keep = new Set(chosen);
    setGenring(true);
    void attempt(api.repairGenres(report.madeAt))
      .then((r) => {
        if (!r) return;
        setReport(r);
        setChosen(keep);
      })
      .finally(() => setGenring(false));
  };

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
      {inbox && inbox.albums.length > 0 && (
        <div className="settings-group repair-inbox">
          <h2>Needs Review</h2>
          <ul>
            {inbox.albums.map((a) => (
              <li key={a.id}>
                {a.title || `Album ${a.id}`}{' '}
                <span className="muted small">
                  {a.fixes} fix{a.fixes === 1 ? '' : 'es'}
                  {a.flags ? `, ${a.flags} to check` : ''}
                </span>
              </li>
            ))}
          </ul>
          <button
            className="pill"
            onClick={() =>
              void attempt(api.repairReviewInbox()).then((r) => {
                if (!r) return;
                choose(r);
                setInbox({ ...inbox, albums: [] });
              })
            }
          >
            Review {inbox.albums.length} New Album{inbox.albums.length === 1 ? '' : 's'}
          </button>
        </div>
      )}
      {settings && (
        <div className="settings-group">
          <h2>MusicBrainz</h2>
          <label className="check-row">
            <input
              type="checkbox"
              checked={settings.online}
              onChange={(e) => saveSettings({ ...settings, online: e.target.checked })}
            />
            <span>Look albums up on MusicBrainz</span>
          </label>
          <p className="muted small">
            Sends each album’s title, artist and number of songs to musicbrainz.org, then reads the
            matching releases. One request a second, as MusicBrainz asks: about 4 seconds an album.
            A clear match proposes its titles, artists, dates, label and ids; when several releases
            fit, it says so and changes nothing.
          </p>
          {settings.online && (
            <>
              <label className="check-row">
                <input
                  type="checkbox"
                  checked={settings.fingerprints}
                  onChange={(e) => saveSettings({ ...settings, fingerprints: e.target.checked })}
                />
                <span>Also identify songs by their sound (AcoustID)</span>
              </label>
              {settings.fingerprints && (
                <>
                  <p className="muted small">
                    Fingerprints three songs an album here (from their first two minutes) and sends
                    each fingerprint and song length to api.acoustid.org; audio never leaves the
                    device. Helps with albums whose tags are too poor to search for. Needs an
                    AcoustID application key (free from acoustid.org), kept in the keychain.
                  </p>
                  <label className="field-row">
                    <span>AcoustID key {hasKey ? '(saved)' : ''}</span>
                    <input
                      type="password"
                      autoComplete="off"
                      value={keyDraft}
                      placeholder={hasKey ? 'Enter a new key to replace it' : 'Paste the key'}
                      onChange={(e) => setKeyDraft(e.target.value)}
                    />
                    <button
                      className="pill"
                      disabled={!keyDraft.trim()}
                      onClick={() =>
                        void attempt(api.setAcoustidKey(keyDraft.trim())).then((ok) => {
                          if (ok !== undefined) setHasKey(ok);
                          setKeyDraft('');
                        })
                      }
                    >
                      Save
                    </button>
                    {hasKey && (
                      <button
                        className="pill"
                        onClick={() =>
                          void attempt(api.setAcoustidKey(null)).then(() => setHasKey(false))
                        }
                      >
                        Remove
                      </button>
                    )}
                  </label>
                </>
              )}
            </>
          )}
          {settings.online && (
            <label className="field-row">
              <span>Contact (optional)</span>
              <input
                value={settings.contact}
                placeholder="an email or web page, sent so MusicBrainz can reach you"
                onChange={(e) => setSettings({ ...settings, contact: e.target.value })}
                onBlur={() => saveSettings(settings)}
              />
            </label>
          )}
        </div>
      )}
      {settings && (
        <StyleGuide
          style={settings.style}
          onChange={(style) => saveSettings({ ...settings, style })}
        />
      )}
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
      {settings && (
        <label className="check-row">
          <input
            type="checkbox"
            checked={settings.checkImports}
            onChange={(e) => saveSettings({ ...settings, checkImports: e.target.checked })}
          />
          <span>Check new albums after each library scan (they wait under Needs Review)</span>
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
            {settings?.online &&
              (status?.running ? (
                <button className="pill" onClick={() => void attempt(api.repairStop())}>
                  Stop ({status.done}/{status.total}, ~{Math.ceil(status.etaSecs / 60)} min left)
                </button>
              ) : (
                <button
                  className="pill"
                  disabled={report.identified.length >= report.albums}
                  onClick={identify}
                >
                  {report.identified.length > 0 && report.identified.length < report.albums
                    ? `Continue Lookup (${report.identified.length}/${report.albums})`
                    : 'Look Up on MusicBrainz'}
                </button>
              ))}
            <button
              className="pill"
              disabled={tidying || report.tidied.length >= report.albums}
              title="Asks the AI set up for Library Repair to fix capitals, spacing and “feat.”; only changes that keep the same words are shown, and none start ticked"
              onClick={tidy}
            >
              {tidying ? 'Tidying…' : 'Tidy Text with AI'}
            </button>
            <button
              className="pill"
              disabled={genring || report.genresChecked.length >= report.albums}
              title="Asks the AI set up for Library Repair for each album’s broad genre (sends album titles, artists and genres only); albums MusicBrainz already placed are skipped, and none start ticked"
              onClick={checkGenres}
            >
              {genring ? 'Checking Genres…' : 'Check Genres with AI'}
            </button>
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
          {status && !status.running && status.total > 0 && (
            <p className="muted small" role="status">
              MusicBrainz: {status.matched} matched
              {status.aiChose > 0 ? ` (${status.aiChose} chosen by AI)` : ''}, {status.close} with
              several close releases
              {status.error ? ` · stopped: ${status.error}` : ''}
            </p>
          )}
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
