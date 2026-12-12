import { useEffect, useState } from 'react';
import { api } from '../api';
import { attempt } from '../store';
import type {
  AiFeature,
  AiLogEntry,
  AiMode,
  AiOverview,
  AiProvider,
  AiRoute,
  AiSettings as Settings,
  CapabilityReport,
  FeatureAi,
  ProviderSettings,
} from '../types';

const PROVIDERS: { kind: AiProvider; name: string; cloud: boolean; needsUrl: boolean }[] = [
  { kind: 'anthropic', name: 'Anthropic', cloud: true, needsUrl: false },
  { kind: 'open-ai', name: 'OpenAI', cloud: true, needsUrl: false },
  { kind: 'gemini', name: 'Google Gemini', cloud: true, needsUrl: false },
  { kind: 'open-ai-compatible', name: 'OpenAI-compatible server', cloud: true, needsUrl: true },
  { kind: 'ollama', name: 'Ollama', cloud: false, needsUrl: false },
];

const providerName = (k: AiProvider) => PROVIDERS.find((p) => p.kind === k)?.name ?? k;

const FEATURES: { id: AiFeature; name: string; what: string }[] = [
  {
    id: 'voice',
    name: 'Voice',
    what: 'Loose requests (“that blue album I played last week”) and names the grammar can’t place.',
  },
  {
    id: 'repair',
    name: 'Library Repair',
    what: 'Close-match decisions and tag clean-up, album by album.',
  },
];

function routeText(r: AiRoute): string {
  if (r.kind === 'none') return r.reason;
  const where = r.local ? 'on your network' : 'in the cloud';
  return `Uses ${providerName(r.settings.kind)} (${r.settings.model}) ${where}`;
}

function money(usd: number): string {
  return usd < 0.01 && usd > 0 ? `$${usd.toFixed(4)}` : `$${usd.toFixed(2)}`;
}

function ProviderFields({
  value,
  local,
  suggested,
  onChange,
}: {
  value: ProviderSettings | null;
  local: boolean;
  suggested: [AiProvider, string][];
  onChange: (p: ProviderSettings | null) => void;
}) {
  const choices = local
    ? PROVIDERS.filter((p) => !p.cloud || p.needsUrl)
    : PROVIDERS.filter((p) => p.cloud);
  const kind = value?.kind ?? '';
  const needsUrl = local || PROVIDERS.find((p) => p.kind === kind)?.needsUrl;
  return (
    <>
      <label className="field-row">
        <span>{local ? 'Local server' : 'Provider'}</span>
        <select
          value={kind}
          onChange={(e) => {
            const k = e.target.value as AiProvider | '';
            if (!k) return onChange(null);
            const model = suggested.find(([p]) => p === k)?.[1] ?? value?.model ?? '';
            onChange({ kind: k, model, base_url: value?.base_url ?? null });
          }}
        >
          <option value="">None</option>
          {choices.map((p) => (
            <option key={p.kind} value={p.kind}>
              {p.name}
            </option>
          ))}
        </select>
      </label>
      {value && (
        <label className="field-row">
          <span>Model</span>
          <input
            value={value.model}
            placeholder={local ? 'e.g. a model you’ve pulled' : 'model name'}
            onChange={(e) => onChange({ ...value, model: e.target.value })}
          />
        </label>
      )}
      {value && needsUrl && (
        <label className="field-row">
          <span>Address</span>
          <input
            value={value.base_url ?? ''}
            placeholder={value.kind === 'ollama' ? 'http://localhost:11434/v1' : 'https://…/v1'}
            onChange={(e) => onChange({ ...value, base_url: e.target.value || null })}
          />
        </label>
      )}
    </>
  );
}

function Feature({
  f,
  overview,
  save,
}: {
  f: (typeof FEATURES)[number];
  overview: AiOverview;
  save: (s: Settings) => void;
}) {
  const s = overview.settings[f.id];
  const route = f.id === 'voice' ? overview.voiceRoute : overview.repairRoute;
  const [report, setReport] = useState<CapabilityReport | null>(null);
  const [checking, setChecking] = useState(false);
  const set = (next: FeatureAi) => save({ ...overview.settings, [f.id]: next });
  const target = route.kind === 'provider' ? route.settings : null;
  return (
    <div className="settings-group">
      <h2>{f.name}</h2>
      <p className="muted small">{f.what}</p>
      <label className="field-row">
        <span>AI</span>
        <select value={s.mode} onChange={(e) => set({ ...s, mode: e.target.value as AiMode })}>
          <option value="off">Off</option>
          <option value="local">Local only (this device or your network)</option>
          <option value="cloud">Cloud allowed</option>
        </select>
      </label>
      {s.mode === 'cloud' && (
        <ProviderFields
          value={s.cloud}
          local={false}
          suggested={overview.suggested}
          onChange={(cloud) => set({ ...s, cloud })}
        />
      )}
      {s.mode !== 'off' && (
        <ProviderFields
          value={s.local}
          local
          suggested={overview.suggested}
          onChange={(l) => set({ ...s, local: l })}
        />
      )}
      <p className="muted small" role="status">
        {routeText(route)}
      </p>
      {target && (
        <button
          className="pill"
          disabled={checking}
          onClick={() => {
            setChecking(true);
            setReport(null);
            void attempt(api.aiCheck(f.id, target))
              .then((r) => r && setReport(r))
              .finally(() => setChecking(false));
          }}
        >
          {checking ? 'Checking…' : 'Check this model'}
        </button>
      )}
      {report && (
        <div className="ai-report">
          <p className={report.ok ? '' : 'error'}>{report.summary}</p>
          <ul className="history-list">
            {report.results.map((r) => (
              <li key={r.name}>
                <div>
                  <span>
                    {r.ok ? '✓' : '✗'} {r.name}
                  </span>
                  <span className="muted small">
                    {r.neededFor} · {r.detail} · {r.millis} ms
                  </span>
                </div>
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
  );
}

function Keys({ overview, update }: { overview: AiOverview; update: (o: AiOverview) => void }) {
  const [drafts, setDrafts] = useState<Partial<Record<AiProvider, string>>>({});
  return (
    <div className="settings-group">
      <h2>API Keys</h2>
      <p className="muted small">
        Kept in {overview.keyStorage}, never in settings, logs or sync. A key is only sent to its
        own provider.
      </p>
      {PROVIDERS.filter((p) => p.cloud).map((p) => {
        const has = overview.keys.includes(p.kind);
        const draft = drafts[p.kind] ?? '';
        return (
          <form
            key={p.kind}
            className="field-row"
            onSubmit={(e) => {
              e.preventDefault();
              void attempt(api.setAiKey(p.kind, draft)).then((o) => {
                if (o) update(o);
                setDrafts((d) => ({ ...d, [p.kind]: '' }));
              });
            }}
          >
            <span>{p.name}</span>
            <input
              type="password"
              autoComplete="off"
              aria-label={`${p.name} API key`}
              placeholder={has ? 'Stored' : 'Paste a key'}
              value={draft}
              onChange={(e) => setDrafts((d) => ({ ...d, [p.kind]: e.target.value }))}
            />
            {draft ? (
              <button className="pill" type="submit">
                Save
              </button>
            ) : (
              has && (
                <button
                  className="pill"
                  type="button"
                  onClick={() =>
                    void attempt(api.setAiKey(p.kind, null)).then((o) => o && update(o))
                  }
                >
                  Remove
                </button>
              )
            )}
          </form>
        );
      })}
    </div>
  );
}

function Log() {
  const [log, setLog] = useState<AiLogEntry[] | null>(null);
  const [open, setOpen] = useState<number | null>(null);
  useEffect(() => {
    void api.aiLog().then(setLog);
  }, []);
  if (!log) return null;
  return (
    <div className="settings-group">
      <h2>Request Log</h2>
      <p className="muted small">
        Every request: when, to whom, what was sent, and what it cost. Keys are never logged.
      </p>
      {log.length === 0 ? (
        <p className="muted small">Nothing sent yet.</p>
      ) : (
        <ul className="history-list">
          {log.slice(0, 100).map((e, i) => (
            <li key={`${e.at}-${i}`}>
              <div>
                <span>
                  {e.ok ? '' : '✗ '}
                  {e.summary}
                </span>
                <span className="muted small">
                  {new Date(e.at * 1000).toLocaleString()} · {providerName(e.provider)} {e.model}
                  {e.local ? ' (local)' : ''} · {e.inputTokens}+{e.outputTokens} tokens ·{' '}
                  {e.cached ? 'from cache' : money(e.costUsd)}
                  {e.error ? ` · ${e.error}` : ''}
                </span>
                {open === i && <pre className="ai-sent">{e.sent}</pre>}
              </div>
              <button className="pill" onClick={() => setOpen(open === i ? null : i)}>
                {open === i ? 'Hide' : 'What was sent'}
              </button>
            </li>
          ))}
        </ul>
      )}
      <div className="field-row">
        <button
          className="pill"
          onClick={() => void attempt(api.clearAiLog()).then(() => setLog([]))}
        >
          Clear Log
        </button>
        <button className="pill" onClick={() => void attempt(api.clearAiCache())}>
          Clear Saved Answers
        </button>
      </div>
    </div>
  );
}

function Numbers({ overview, save }: { overview: AiOverview; save: (s: Settings) => void }) {
  const [text, setText] = useState(() => JSON.stringify(overview.config, null, 2));
  const [error, setError] = useState<string | null>(null);
  return (
    <details className="settings-group">
      <summary>Every Number</summary>
      <p className="muted small">
        Timeouts, token caps, effort, prices per million tokens, the budget. Only values that differ
        from the defaults are saved.
      </p>
      <textarea
        className="code"
        rows={14}
        spellCheck={false}
        value={text}
        onChange={(e) => setText(e.target.value)}
      />
      {error && <p className="error small">{error}</p>}
      <button
        className="pill"
        onClick={() => {
          try {
            const edited = JSON.parse(text) as Record<string, unknown>;
            const over: Record<string, unknown> = {};
            for (const [k, v] of Object.entries(edited))
              if (JSON.stringify(v) !== JSON.stringify(overview.config[k])) over[k] = v;
            const config = { ...(overview.settings.config ?? {}), ...over };
            setError(null);
            save({ ...overview.settings, config });
          } catch (e) {
            setError(String(e));
          }
        }}
      >
        Save Numbers
      </button>
    </details>
  );
}

/// Settings → AI: per feature, whether AI may be used and which model; keys; the monthly budget;
/// what is sent; the request log.
export function AiSettings() {
  const [overview, setOverview] = useState<AiOverview | null>(null);
  useEffect(() => {
    void api.aiOverview().then(setOverview);
  }, []);
  if (!overview) return null;
  const save = (s: Settings) => {
    setOverview({ ...overview, settings: s });
    void attempt(api.setAiSettings(s)).then((o) => o && setOverview(o));
  };
  const budget = overview.budget;
  return (
    <>
      <div className="settings-group">
        <h2>AI</h2>
        <p className="muted small">
          Optional. Everything works without it; AI helps with loose voice requests and hard repair
          decisions. Cloud use is off until you add a key, and stays within the budget below.
        </p>
        <label className="field-row">
          <span>Monthly budget (US$)</span>
          <input
            type="number"
            min={0}
            step={0.5}
            value={budget}
            onChange={(e) =>
              save({
                ...overview.settings,
                config: {
                  ...(overview.settings.config ?? {}),
                  monthly_budget_usd: Math.max(0, Number(e.target.value) || 0),
                },
              })
            }
          />
        </label>
        <p className="muted small">
          {money(overview.spentThisMonth)} spent this month of {money(budget)}.
        </p>
      </div>
      {FEATURES.map((f) => (
        <Feature key={f.id} f={f} overview={overview} save={save} />
      ))}
      <Keys overview={overview} update={setOverview} />
      <div className="settings-group">
        <h2>What Leaves This Device</h2>
        <ul className="plain-list small">
          {overview.whatIsSent.map((w) => (
            <li key={w}>{w}</li>
          ))}
        </ul>
      </div>
      <Log />
      <Numbers key={JSON.stringify(overview.config)} overview={overview} save={save} />
    </>
  );
}
