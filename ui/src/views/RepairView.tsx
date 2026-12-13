import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Check, CircleAlert, Loader2, Settings2, X } from 'lucide-react';
import { api, artUrl, onApiEvent } from '../api';
import { attempt, useStore } from '../store';
import { RepairSettingsPanel } from '../components/RepairSettingsPanel';
import type {
  IdentifyStatus,
  RepairCheck,
  RepairConfidence,
  RepairFinding,
  RepairInbox,
  RepairOutcome,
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
  identified: 'Matched on MusicBrainz',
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
      return 'the spelling used elsewhere in your library';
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

/** Where a finding stands, and so which list it's in. */
type Bucket = 'review' | 'applied' | 'failed' | 'dismissed' | 'notes';

function bucketOf(f: RepairFinding, o: RepairOutcome | undefined): Bucket {
  if (f.changes.length === 0) return 'notes';
  if (!o) return 'review';
  if (o.state === 'dismissed') return 'dismissed';
  if (o.state === 'approved' || o.state === 'writing' || o.state === 'applied') return 'applied';
  return 'failed';
}

/** The outcomes without finding `i`'s. */
const without = (o: Record<string, RepairOutcome>, i: number) =>
  Object.fromEntries(Object.entries(o).filter(([k]) => k !== String(i)));

/** Not sure enough to tick and apply in bulk: each gets Approve or Disapprove. */
const needsApproval = (f: RepairFinding) => f.confidence !== 'high' && f.changes.length > 0;

const BUCKETS: { id: Bucket; label: string; empty: string }[] = [
  { id: 'review', label: 'To Review', empty: 'Nothing left to review.' },
  { id: 'applied', label: 'Applied', empty: 'Nothing applied from this check yet.' },
  { id: 'failed', label: 'Didn’t Apply', empty: 'Everything applied went through.' },
  { id: 'dismissed', label: 'Disapproved', empty: 'Nothing disapproved.' },
  { id: 'notes', label: 'Notes', empty: 'No notes.' },
];

const plural = (n: number, one: string, many = `${one}s`) =>
  `${n.toLocaleString()} ${n === 1 ? one : many}`;

const show = (v: string[]) => (v.length ? v.join('; ') : '(empty)');

function OutcomeLine({ o }: { o: RepairOutcome }) {
  switch (o.state) {
    case 'approved':
      return (
        <span className="repair-state writing">
          <Check size={14} aria-hidden /> Approved — written as soon as the current write finishes
        </span>
      );
    case 'dismissed':
      return <span className="repair-state">Disapproved — won’t be written</span>;
    case 'writing':
      return (
        <span className="repair-state writing">
          <Loader2 className="spin" size={14} aria-hidden /> Writing to your files…
        </span>
      );
    case 'applied':
      return (
        <span className="repair-state applied">
          <Check size={14} aria-hidden /> Applied to {plural(o.total, 'song')}
        </span>
      );
    case 'partly':
      return (
        <span className="repair-state failed">
          <CircleAlert size={14} aria-hidden /> Applied to {o.done} of {plural(o.total, 'song')}
          {o.note ? ` — ${o.note}` : ''}
        </span>
      );
    case 'notApplied':
      return (
        <span className="repair-state failed">
          <CircleAlert size={14} aria-hidden /> Not applied{o.note ? ` — ${o.note}` : ''}
        </span>
      );
  }
}

function Finding({
  f,
  outcome,
  selectable,
  checked,
  onCheck,
  onDecide,
  onRestore,
}: {
  f: RepairFinding;
  outcome: RepairOutcome | undefined;
  selectable: boolean;
  checked: boolean;
  onCheck: (on: boolean) => void;
  /** Approve / Disapprove, for fixes that need a decision. */
  onDecide?: (approve: boolean) => void;
  /** Back to review, for a disapproved fix. */
  onRestore?: () => void;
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
  const body = (
    <>
      <span className="repair-title">
        {CHECK_NAMES[f.check]}
        {!outcome && (
          <span className={`repair-badge ${f.confidence}`}>{CONFIDENCE[f.confidence]}</span>
        )}
      </span>
      {outcome && <OutcomeLine o={outcome} />}
      <span className="repair-reason muted small">
        {f.reason} · {sourceText(f.source)}
        {flag ? ` · ${plural(f.tracks.length, 'song')}` : ''}
      </span>
    </>
  );
  return (
    <li className={`repair-finding${checked ? ' chosen' : ''}`}>
      {onDecide || onRestore ? (
        <div className="repair-head decide">
          <span className="repair-body">{body}</span>
          <span className="repair-decide">
            {onDecide && (
              <>
                <button className="pill approve" onClick={() => onDecide(true)}>
                  <Check size={14} aria-hidden /> Approve
                </button>
                <button className="pill disapprove" onClick={() => onDecide(false)}>
                  <X size={14} aria-hidden /> Disapprove
                </button>
              </>
            )}
            {onRestore && (
              <button className="pill" onClick={onRestore}>
                Back to Review
              </button>
            )}
          </span>
        </div>
      ) : selectable ? (
        <label className="repair-head">
          <input type="checkbox" checked={checked} onChange={(e) => onCheck(e.target.checked)} />
          <span className="repair-body">{body}</span>
        </label>
      ) : (
        <div className="repair-head">
          <span className="repair-body">{body}</span>
        </div>
      )}
      {!flag && (
        <>
          <ul className="repair-changes">
            {(open ? lines : lines.slice(0, 3)).map((l) => (
              <li key={`${l.field}${l.before}${l.after}`}>
                <span className="repair-field">{l.field}</span>
                <del>{l.before}</del>
                <span aria-hidden>→</span>
                {l.after.startsWith('front:') ? (
                  <img
                    className="repair-cover"
                    src={artUrl(l.after.slice('front:'.length), 128)}
                    alt="The new front cover"
                    width={64}
                    height={64}
                  />
                ) : (
                  <ins>{l.after}</ins>
                )}
                {l.n > 1 && <span className="muted small">{plural(l.n, 'song')}</span>}
              </li>
            ))}
          </ul>
          {lines.length > 3 && (
            <button className="link small" onClick={() => setOpen(!open)}>
              {open ? 'Show fewer' : `Show ${lines.length - 3} more`}
            </button>
          )}
        </>
      )}
    </li>
  );
}

/** What's going on, in one line: the thing running now, or how the last one ended. */
type Activity =
  | { kind: 'idle' }
  | { kind: 'busy'; text: string; stop?: boolean }
  | { kind: 'done'; text: string; warn?: boolean };

/// Library Repair: check the library, review what it proposes (with where each value comes
/// from), apply the chosen fixes, and see which took. Undo takes back the last apply.
export function RepairView() {
  const [report, setReport] = useState<RepairReport | null>(null);
  const [settings, setSettings] = useState<RepairSettings | null>(null);
  const [inbox, setInbox] = useState<RepairInbox | null>(null);
  const [chosen, setChosen] = useState<Set<number>>(new Set());
  const [bucket, setBucket] = useState<Bucket>('review');
  const [showSettings, setShowSettings] = useState(false);
  const [status, setStatus] = useState<IdentifyStatus | null>(null);
  const [activity, setActivity] = useState<Activity>({ kind: 'idle' });
  const edit = useStore((s) => s.edit);
  const reportRef = useRef<RepairReport | null>(null);
  useEffect(() => {
    reportRef.current = report;
  }, [report]);

  /** Sure fixes still to review start ticked; likely ones wait for a look. */
  const pickSure = (r: RepairReport | null) =>
    new Set(
      (r?.findings ?? [])
        .map((f, i) =>
          f.confidence === 'high' && bucketOf(f, r?.outcomes[String(i)]) === 'review' ? i : -1,
        )
        .filter((i) => i >= 0),
    );

  /** Reads back what was written and says how it went. */
  const verify = useCallback((r: RepairReport) => {
    const writing = Object.values(r.outcomes).filter((o) => o.state === 'writing');
    const approved = Object.values(r.outcomes).some((o) => o.state === 'approved');
    if (writing.length === 0 && !approved) return;
    setActivity({
      kind: 'busy',
      text: writing.length ? 'Checking your files…' : 'Writing approved fixes…',
    });
    void attempt(api.repairVerify(r.madeAt)).then((next) => {
      if (!next) return setActivity({ kind: 'idle' });
      setReport(next);
      // Only approved fixes were waiting: they're being written now, checked when done.
      if (writing.length === 0) return setActivity({ kind: 'idle' });
      const batch = writing[0]?.batch;
      const mine = Object.values(next.outcomes).filter((o) => o.batch === batch);
      // Still being written: checked again when the writer says it's done.
      if (mine.some((o) => o.state === 'writing')) return setActivity({ kind: 'idle' });
      const ok = mine.filter((o) => o.state === 'applied').length;
      const bad = mine.length - ok;
      if (bad > 0) {
        setActivity({
          kind: 'done',
          warn: true,
          text: `${plural(ok, 'fix', 'fixes')} applied; ${plural(bad, 'fix', 'fixes')} didn’t fully apply.`,
        });
        setBucket('failed');
      } else {
        setActivity({ kind: 'done', text: `${plural(ok, 'fix', 'fixes')} applied and checked.` });
      }
    });
  }, []);

  useEffect(() => {
    void api.repairReport().then((r) => {
      setReport(r);
      setChosen(pickSure(r));
      if (r) verify(r);
    });
    void api.repairSettings().then(setSettings);
    void api.repairStatus().then(setStatus);
    void api
      .repairInbox()
      .then(setInbox)
      .catch(() => undefined);
    const off = onApiEvent((e) => {
      if (e.kind === 'repairProgress') setStatus(e.status);
      // A batch of this report's finished writing: read the files back.
      if (e.kind === 'editFinished') {
        const r = reportRef.current;
        if (
          r &&
          (r.applied.includes(e.report.batch) ||
            Object.values(r.outcomes).some((o) => o.state === 'approved'))
        )
          verify(r);
      }
    });
    return () => void off.then((f) => f());
  }, [verify]);

  const saveSettings = (next: RepairSettings) => {
    setSettings(next);
    void attempt(api.setRepairSettings(next));
  };

  /** A step that adds findings to the report (lookup, AI tidy, AI genres). */
  const addFindings = (run: Promise<RepairReport>, label: string, ended: string) => {
    if (!report) return;
    const before = report.findings.length;
    setActivity({ kind: 'busy', text: label, stop: true });
    void attempt(run).then((r) => {
      if (!r) return setActivity({ kind: 'idle' });
      setReport(r);
      const added = r.findings.slice(before);
      setChosen((s) => {
        const n = new Set(s);
        added.forEach((f, k) => {
          if (f.confidence === 'high' && f.changes.length) n.add(before + k);
        });
        return n;
      });
      const fixes = added.filter((f) => f.changes.length).length;
      setActivity({
        kind: 'done',
        text: `${ended}: ${fixes ? plural(fixes, 'new fix', 'new fixes') : 'nothing new'} to review.`,
      });
      setBucket('review');
    });
  };

  const check = (run: Promise<RepairReport>) => {
    setActivity({ kind: 'busy', text: 'Checking your library…' });
    void attempt(run).then((r) => {
      if (!r) return setActivity({ kind: 'idle' });
      setReport(r);
      setChosen(pickSure(r));
      setBucket('review');
      const fixes = r.findings.filter((f) => f.changes.length).length;
      const auto = Object.keys(r.outcomes).length;
      setActivity({
        kind: 'done',
        text:
          `Checked ${plural(r.albums, 'album')}: ${plural(fixes, 'fix', 'fixes')} found` +
          (auto ? `, ${auto} sure ones being applied automatically.` : '.'),
      });
      verify(r);
    });
  };

  const apply = () => {
    if (!report) return;
    const picked = [...visibleChosen].sort((a, b) => a - b);
    void attempt(api.repairApply(report.madeAt, picked)).then((batch) => {
      if (batch === undefined) return;
      const next: RepairReport = {
        ...report,
        applied: [...report.applied, batch],
        outcomes: { ...report.outcomes },
      };
      for (const i of picked) {
        const f = report.findings[i];
        if (!f) continue;
        next.outcomes[String(i)] = {
          state: 'writing',
          batch,
          done: 0,
          total: new Set(f.changes.map((c) => c.trackId)).size,
          note: null,
        };
      }
      setReport(next);
      setChosen((s) => new Set([...s].filter((i) => !picked.includes(i))));
      setActivity({ kind: 'busy', text: `Writing ${plural(picked.length, 'fix', 'fixes')}…` });
      // A small batch can finish before this answer arrives; then nothing else would check it.
      if (!useStore.getState().edit?.running) verify(next);
    });
  };

  /** Approve or Disapprove one fix: it leaves the list at once and the rest move up. */
  const decide = (i: number, approve: boolean) => {
    if (!report) return;
    const f = report.findings[i];
    if (!f) return;
    const total = new Set(f.changes.map((c) => c.trackId)).size;
    setReport({
      ...report,
      outcomes: {
        ...report.outcomes,
        [String(i)]: {
          state: approve ? 'approved' : 'dismissed',
          batch: 0,
          done: 0,
          total,
          note: null,
        },
      },
    });
    setChosen((s) => {
      const n = new Set(s);
      n.delete(i);
      return n;
    });
    const name = CHECK_NAMES[f.check];
    void api
      .repairDecide(report.madeAt, i, approve)
      .then((next) => {
        // The core's view, plus decisions made since that it hasn't answered yet.
        setReport((cur) => {
          if (!cur || cur.madeAt !== next.madeAt) return next;
          const outcomes = { ...next.outcomes };
          for (const [k, o] of Object.entries(cur.outcomes))
            if (!(k in outcomes) && (o.state === 'approved' || o.state === 'dismissed'))
              outcomes[k] = o;
          return { ...next, outcomes };
        });
        if (approve && next.outcomes[String(i)]?.state === 'writing')
          setActivity({ kind: 'busy', text: `Writing “${name}”…` });
        else if (approve)
          setActivity({
            kind: 'busy',
            text: `Approved “${name}”; it’s written after the current write.`,
          });
      })
      .catch((e: unknown) => {
        // Put it back where it was, and say why.
        setReport((cur) => {
          if (!cur) return cur;
          return { ...cur, outcomes: without(cur.outcomes, i) };
        });
        useStore
          .getState()
          .showToast(`Couldn’t ${approve ? 'approve' : 'disapprove'} “${name}”: ${String(e)}`);
      });
    if (!approve)
      useStore.getState().showToast(`Disapproved “${name}”`, {
        label: 'Undo',
        run: () => restore(i),
      });
  };

  /** A disapproved (or approved, not yet written) fix back to review. */
  const restore = (i: number) => {
    const r = reportRef.current;
    if (!r) return;
    void attempt(api.repairUndecide(r.madeAt, i)).then((next) => {
      if (!next) return;
      setReport((cur) => {
        if (!cur || cur.madeAt !== next.madeAt) return next;
        const now = next.outcomes[String(i)];
        return {
          ...cur,
          outcomes: now ? { ...cur.outcomes, [String(i)]: now } : without(cur.outcomes, i),
        };
      });
    });
  };

  const undo = () => {
    if (!report) return;
    void attempt(api.repairUndo(report.madeAt)).then((b) => {
      if (b === undefined) return;
      const last = report.applied.at(-1);
      const outcomes = Object.fromEntries(
        Object.entries(report.outcomes).filter(([, o]) => o.batch !== last),
      );
      setReport({ ...report, applied: report.applied.slice(0, -1), outcomes });
      setActivity({
        kind: 'done',
        text: 'Undoing the last apply; those fixes are back to review.',
      });
      setBucket('review');
    });
  };

  // The line at the top: what runs now wins over how the last thing ended.
  const running: Activity | null = status?.running
    ? {
        kind: 'busy',
        stop: true,
        text:
          status.task === 'tidy'
            ? `AI tidying text: ${status.done} of ${plural(status.total, 'album')}`
            : status.task === 'genres'
              ? `AI checking genres: ${status.done} of ${plural(status.total, 'album')}`
              : `Looking up on MusicBrainz: ${status.done} of ${plural(status.total, 'album')}` +
                (status.etaSecs > 0 ? ` · about ${Math.ceil(status.etaSecs / 60)} min left` : ''),
      }
    : edit?.running && report?.applied.includes(edit.batch ?? -1)
      ? {
          kind: 'busy',
          text: `Writing to your files: ${edit.done} of ${plural(edit.total, 'song')}`,
        }
      : null;
  const shown = running ?? activity;

  const counts = useMemo(() => {
    const c: Record<Bucket, number> = { review: 0, applied: 0, failed: 0, dismissed: 0, notes: 0 };
    report?.findings.forEach((f, i) => c[bucketOf(f, report.outcomes[String(i)])]++);
    return c;
  }, [report]);

  const groups = useMemo(() => {
    const m = new Map<number, number[]>();
    report?.findings.forEach((f, i) => {
      if (bucketOf(f, report.outcomes[String(i)]) !== bucket) return;
      m.set(f.albumId, [...(m.get(f.albumId) ?? []), i]);
    });
    return [...m.entries()];
  }, [report, bucket]);

  const selectable = bucket === 'review' || bucket === 'failed';
  const visibleChosen = [...chosen].filter((i) => {
    const f = report?.findings[i];
    return f && bucketOf(f, report.outcomes[String(i)]) === bucket;
  });
  const changeCount = visibleChosen.reduce(
    (n, i) => n + (report?.findings[i]?.changes.length ?? 0),
    0,
  );
  const busy = shown.kind === 'busy';

  const toggle = (i: number, on: boolean) =>
    setChosen((s) => {
      const n = new Set(s);
      if (on) n.add(i);
      else n.delete(i);
      return n;
    });
  const setMany = (ids: number[], on: boolean) =>
    setChosen((s) => {
      const n = new Set(s);
      ids.forEach((i) => (on ? n.add(i) : n.delete(i)));
      return n;
    });

  const steps = report && settings && (
    <div className="repair-steps">
      <span className="muted small">Find more fixes:</span>
      <button
        className="pill"
        disabled={busy || !settings.online || report.identified.length >= report.albums}
        title={
          settings.online
            ? 'Matches each album to a MusicBrainz release and proposes its tags, genre and cover'
            : 'Turn on MusicBrainz lookups in Settings first'
        }
        onClick={() =>
          addFindings(
            api.repairIdentify(report.madeAt),
            'Looking up on MusicBrainz…',
            'MusicBrainz lookup done',
          )
        }
      >
        {report.identified.length >= report.albums ? (
          <>
            <Check size={14} aria-hidden /> Looked Up on MusicBrainz
          </>
        ) : report.identified.length > 0 ? (
          `Continue MusicBrainz (${report.identified.length}/${report.albums})`
        ) : (
          'Look Up on MusicBrainz'
        )}
      </button>
      <button
        className="pill"
        disabled={busy || report.tidied.length >= report.albums}
        title="The AI fixes capitals, spacing and “feat.”; only changes keeping the same words are kept"
        onClick={() =>
          addFindings(api.repairTidy(report.madeAt), 'AI tidying text…', 'AI tidy-up done')
        }
      >
        {report.tidied.length >= report.albums ? (
          <>
            <Check size={14} aria-hidden /> Text Tidied
          </>
        ) : (
          'Tidy Text with AI'
        )}
      </button>
      <button
        className="pill"
        disabled={busy || report.genresChecked.length >= report.albums}
        title="The AI names each album’s broad genre (sends album titles, artists and genres only)"
        onClick={() =>
          addFindings(api.repairGenres(report.madeAt), 'AI checking genres…', 'AI genre check done')
        }
      >
        {report.genresChecked.length >= report.albums ? (
          <>
            <Check size={14} aria-hidden /> Genres Checked
          </>
        ) : (
          'Check Genres with AI'
        )}
      </button>
      {!settings.online && (
        <button className="link small" onClick={() => setShowSettings(true)}>
          Turn on MusicBrainz
        </button>
      )}
    </div>
  );

  return (
    <section className="view scroll repair-view">
      <header className="view-header">
        <h1>Library Repair</h1>
        <div className="view-controls">
          <button
            className={`pill${showSettings ? ' on' : ''}`}
            aria-expanded={showSettings}
            onClick={() => setShowSettings(!showSettings)}
          >
            <Settings2 size={14} aria-hidden /> Settings
          </button>
          <button className="pill primary" disabled={busy} onClick={() => check(api.repairScan())}>
            {report ? 'Check Again' : 'Check Library'}
          </button>
        </div>
      </header>

      <div
        className={`repair-activity ${shown.kind}${shown.kind === 'done' && shown.warn ? ' warn' : ''}`}
        role="status"
        aria-live="polite"
      >
        {shown.kind === 'busy' && <Loader2 className="spin" size={16} aria-hidden />}
        {shown.kind === 'done' &&
          (shown.warn ? <CircleAlert size={16} aria-hidden /> : <Check size={16} aria-hidden />)}
        <span>
          {shown.kind === 'idle'
            ? report
              ? `Last checked ${new Date(report.madeAt * 1000).toLocaleString()}: ${plural(report.albums, 'album')}, ${plural(report.tracks, 'song')}.`
              : 'Nothing changes in your files until you apply. Audio is never touched.'
            : shown.text}
        </span>
        {shown.kind === 'busy' && shown.stop && (
          <button className="link small" onClick={() => void attempt(api.repairStop())}>
            Stop
          </button>
        )}
        {shown.kind === 'done' && (
          <button className="link small" onClick={() => setActivity({ kind: 'idle' })}>
            Dismiss
          </button>
        )}
      </div>

      {showSettings && settings && (
        <RepairSettingsPanel settings={settings} onChange={saveSettings} />
      )}

      {inbox && inbox.albums.length > 0 && (
        <div className="settings-group repair-inbox">
          <h2>New Albums to Review</h2>
          <p className="muted small">
            {inbox.albums
              .slice(0, 5)
              .map((a) => a.title || `Album ${a.id}`)
              .join(', ')}
            {inbox.albums.length > 5 ? ` and ${inbox.albums.length - 5} more` : ''}
          </p>
          <button
            className="pill"
            disabled={busy}
            onClick={() => {
              check(api.repairReviewInbox());
              setInbox({ ...inbox, albums: [] });
            }}
          >
            Review {plural(inbox.albums.length, 'New Album')}
          </button>
        </div>
      )}

      {!report && (
        <div className="empty-state">
          <p>
            Checks your tags for broken characters, track numbers in titles, mixed-up album artists,
            split albums, artists spelled two ways, wrong genres and missing artwork.
          </p>
          <p className="muted small">
            You review every proposed change and where it comes from before anything is written.
          </p>
        </div>
      )}

      {report && (
        <>
          {steps}
          <div className="segmented repair-tabs" role="tablist" aria-label="Findings">
            {BUCKETS.map((b) => (
              <button
                key={b.id}
                role="tab"
                aria-selected={bucket === b.id}
                className={bucket === b.id ? 'on' : ''}
                onClick={() => setBucket(b.id)}
              >
                {b.label}
                <span
                  className={`repair-count${b.id === 'failed' && counts.failed ? ' warn' : ''}`}
                >
                  {counts[b.id]}
                </span>
              </button>
            ))}
          </div>

          {groups.length === 0 && (
            <p className="muted repair-empty">{BUCKETS.find((b) => b.id === bucket)?.empty}</p>
          )}
          {groups.map(([album, idx]) => {
            const open = idx.filter((i) => {
              const f = report.findings[i];
              return (
                selectable &&
                f &&
                f.changes.length > 0 &&
                !(bucket === 'review' && needsApproval(f))
              );
            });
            const all = open.length > 0 && open.every((i) => chosen.has(i));
            return (
              <div className="settings-group repair-album" key={album}>
                <div className="repair-album-head">
                  <h2>{report.albumTitles[String(album)] ?? `Album ${album}`}</h2>
                  {open.length > 1 && (
                    <button className="link small" onClick={() => setMany(open, !all)}>
                      {all ? 'Untick all' : 'Tick all'}
                    </button>
                  )}
                </div>
                <ul className="repair-findings">
                  {idx.map((i) => {
                    const f = report.findings[i];
                    if (!f) return null;
                    return (
                      <Finding
                        key={i}
                        f={f}
                        outcome={report.outcomes[String(i)]}
                        selectable={selectable && f.changes.length > 0}
                        checked={chosen.has(i)}
                        onCheck={(on) => toggle(i, on)}
                        onDecide={
                          bucket === 'review' && needsApproval(f)
                            ? (approve) => decide(i, approve)
                            : undefined
                        }
                        onRestore={bucket === 'dismissed' ? () => restore(i) : undefined}
                      />
                    );
                  })}
                </ul>
              </div>
            );
          })}

          {(selectable || report.applied.length > 0) && (
            <div className="repair-bar">
              {selectable && (
                <span className="muted small">
                  {visibleChosen.length
                    ? `${plural(visibleChosen.length, 'fix', 'fixes')} ticked · ${plural(changeCount, 'change')}`
                    : bucket === 'review'
                      ? 'Tick the sure fixes you want; approve or disapprove the others one by one'
                      : 'Tick the fixes to try again'}
                </span>
              )}
              {bucket === 'review' && counts.review > 0 && (
                <button
                  className="link small"
                  onClick={() => setChosen((s) => new Set([...s, ...pickSure(report)]))}
                >
                  Tick sure ones
                </button>
              )}
              {selectable && visibleChosen.length > 0 && (
                <button className="link small" onClick={() => setMany(visibleChosen, false)}>
                  Untick all
                </button>
              )}
              <span className="repair-bar-gap" />
              {report.applied.length > 0 && (
                <button className="pill" disabled={busy} onClick={undo}>
                  Undo Last Apply
                </button>
              )}
              {selectable && (
                <button
                  className="pill primary"
                  disabled={busy || visibleChosen.length === 0}
                  onClick={apply}
                >
                  {bucket === 'failed' ? 'Try Again' : 'Apply'}
                  {visibleChosen.length ? ` ${plural(visibleChosen.length, 'Fix', 'Fixes')}` : ''}
                </button>
              )}
            </div>
          )}
        </>
      )}
    </section>
  );
}
