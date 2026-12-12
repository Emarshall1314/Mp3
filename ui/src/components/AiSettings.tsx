import { useEffect, useRef, useState } from 'react';
import { api, isAndroid } from '../api';
import { attempt } from '../store';
import {
  CLOUDS,
  SERVERS,
  localAddress,
  readSetup,
  startingProvider,
  writeSetup,
  cloudOf,
  missing,
  type Setup,
  type Where,
} from '../ai/setup';
import type {
  AiFeature,
  AiLogEntry,
  AiOverview,
  AiProvider,
  AiRoute,
  AiSettings as Settings,
  CapabilityReport,
  ProviderSettings,
} from '../types';

const NAMES: Record<AiProvider, string> = {
  anthropic: 'Anthropic',
  'open-ai': 'OpenAI',
  gemini: 'Google Gemini',
  'open-ai-compatible': 'OpenAI-compatible',
  ollama: 'Ollama',
};

const FEATURES: { id: AiFeature; name: string; what: string }[] = [
  {
    id: 'voice',
    name: 'Voice',
    what: 'loose requests (“that blue album I played last week”)',
  },
  {
    id: 'repair',
    name: 'Library Repair',
    what: 'close-match decisions and tag clean-up',
  },
];

const PLACES: { id: Where; name: string; what: string }[] = [
  {
    id: 'device',
    name: 'On this device',
    what: 'A model running on this computer, in Ollama or LM Studio. Nothing leaves it.',
  },
  {
    id: 'network',
    name: 'Local AI on my network',
    what: 'A computer at home runs the model. Nothing leaves your network.',
  },
  {
    id: 'cloud',
    name: 'Cloud',
    what: 'Anthropic, OpenAI, Gemini or another service. Needs an API key; stays within a budget.',
  },
];

function routeText(r: AiRoute): string {
  if (r.kind === 'none') return r.reason;
  const where = r.local ? 'on your network' : 'in the cloud';
  const name = r.local ? NAMES[r.settings.kind] : cloudOf(r.settings).name.replace(/ \(.*\)$/, '');
  return `Uses ${name} (${r.settings.model}) ${where}.`;
}

function money(usd: number): string {
  return usd < 0.01 && usd > 0 ? `$${usd.toFixed(4)}` : `$${usd.toFixed(2)}`;
}

/// "192.168.1.20", "studio.local:1234" or a full address, as the address of the server's API.
function toAddress(text: string, kind: AiProvider): string | null {
  const t = text.trim();
  if (!t) return null;
  if (t.includes('://')) return t;
  const port = SERVERS.find((s) => s.kind === kind)?.port ?? 11434;
  const host = t.replace(/\/+$/, '');
  return /:\d+$/.test(host) ? `http://${host}/v1` : `http://${host}:${port}/v1`;
}

function Choice({
  on,
  name,
  what,
  disabled,
  onPick,
}: {
  on: boolean;
  name: string;
  what: string;
  disabled?: boolean;
  onPick: () => void;
}) {
  return (
    <button
      type="button"
      role="radio"
      aria-checked={on}
      className={on ? 'ai-choice on' : 'ai-choice'}
      disabled={disabled}
      onClick={onPick}
    >
      <strong>{name}</strong>
      <span className="muted small">{what}</span>
    </button>
  );
}

function KeyField({
  kind,
  overview,
  update,
}: {
  kind: AiProvider;
  overview: AiOverview;
  update: (o: AiOverview) => void;
}) {
  const [draft, setDraft] = useState('');
  const has = overview.keys.includes(kind);
  return (
    <form
      className="field-row"
      onSubmit={(e) => {
        e.preventDefault();
        if (!draft.trim()) return;
        void attempt(api.setAiKey(kind, draft)).then((o) => {
          if (o) update(o);
          setDraft('');
        });
      }}
    >
      <span>API key</span>
      <input
        type="password"
        autoComplete="off"
        aria-label={`${NAMES[kind]} API key`}
        placeholder={has ? 'Stored' : 'Paste a key'}
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={(e) => e.currentTarget.form?.requestSubmit()}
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
            onClick={() => void attempt(api.setAiKey(kind, null)).then((o) => o && update(o))}
          >
            Remove
          </button>
        )
      )}
    </form>
  );
}

/// The third question: which model, and where exactly.
function ModelFields({
  where,
  value,
  overview,
  update,
  onChange,
}: {
  where: Where;
  value: ProviderSettings;
  overview: AiOverview;
  update: (o: AiOverview) => void;
  onChange: (p: ProviderSettings) => void;
}) {
  const [addr, setAddr] = useState(value.base_url ?? '');
  const suggested = (k: AiProvider) => overview.suggested.find(([p]) => p === k)?.[1];
  const pick = (kind: AiProvider) => {
    const model = suggested(kind) ?? (where === 'cloud' ? '' : value.model);
    let base_url: string | null = null;
    if (where === 'device') base_url = localAddress(kind);
    if (where === 'network') base_url = toAddress(addr, kind);
    onChange({ kind, model, base_url });
  };
  if (where === 'cloud') {
    const cloud = cloudOf(value);
    const pickCloud = (id: string) => {
      const c = CLOUDS.find((x) => x.id === id) ?? cloud;
      onChange({
        kind: c.kind,
        model: c.model ?? suggested(c.kind) ?? '',
        base_url: c.base_url ?? null,
      });
    };
    return (
      <>
        <label className="field-row">
          <span>Service</span>
          <select value={cloud.id} onChange={(e) => pickCloud(e.target.value)}>
            {CLOUDS.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name}
              </option>
            ))}
          </select>
        </label>
        {cloud.needsUrl && (
          <label className="field-row">
            <span>Address</span>
            <input
              value={value.base_url ?? ''}
              placeholder="https://api.deepseek.com/v1"
              onChange={(e) => onChange({ ...value, base_url: e.target.value || null })}
            />
          </label>
        )}
        <KeyField key={value.kind} kind={value.kind} overview={overview} update={update} />
        <label className="field-row">
          <span>Model</span>
          <input
            value={value.model}
            placeholder={cloud.model ?? suggested(value.kind) ?? 'model name'}
            onChange={(e) => onChange({ ...value, model: e.target.value })}
          />
        </label>
      </>
    );
  }
  return (
    <>
      <label className="field-row">
        <span>Runs in</span>
        <select value={value.kind} onChange={(e) => pick(e.target.value as AiProvider)}>
          {SERVERS.map((s) => (
            <option key={s.kind} value={s.kind}>
              {s.name}
            </option>
          ))}
        </select>
      </label>
      {where === 'network' && (
        <label className="field-row">
          <span>Computer’s address</span>
          <input
            value={addr}
            placeholder="192.168.1.20 or studio.local"
            onChange={(e) => {
              setAddr(e.target.value);
              onChange({ ...value, base_url: toAddress(e.target.value, value.kind) });
            }}
          />
        </label>
      )}
      <label className="field-row">
        <span>Model</span>
        <input
          value={value.model}
          placeholder={value.kind === 'ollama' ? 'e.g. llama3.1 (one you’ve pulled)' : 'model name'}
          onChange={(e) => onChange({ ...value, model: e.target.value })}
        />
      </label>
      <p className="muted small">
        {where === 'device'
          ? `Cadenza talks to it at ${value.base_url ?? localAddress(value.kind)}.`
          : value.base_url
            ? `Cadenza talks to it at ${value.base_url}. On that computer, let it accept connections from the network.`
            : 'The address of the computer running it, on your home network.'}
      </p>
    </>
  );
}

function Check({ feature, target }: { feature: AiFeature; target: ProviderSettings }) {
  const [report, setReport] = useState<CapabilityReport | null>(null);
  const [checking, setChecking] = useState(false);
  return (
    <>
      <button
        className="pill"
        disabled={checking}
        onClick={() => {
          setChecking(true);
          setReport(null);
          void attempt(api.aiCheck(feature, target))
            .then((r) => r && setReport(r))
            .finally(() => setChecking(false));
        }}
      >
        {checking ? 'Testing…' : 'Test it'}
      </button>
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
    </>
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
      <h3>Request Log</h3>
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
                  {new Date(e.at * 1000).toLocaleString()} · {NAMES[e.provider]} {e.model}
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
    <div className="settings-group">
      <h3>Every Number</h3>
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
    </div>
  );
}

/// Settings → AI, as three questions: use AI at all? where does it run? which model? The answers
/// become the per-feature settings the core routes by; everything else sits under Advanced.
export function AiSettings() {
  const [overview, setOverview] = useState<AiOverview | null>(null);
  const [setup, setSetup] = useState<Setup | null>(null);
  // What was chosen for each place, so switching back and forth doesn't lose it.
  const remembered = useRef<Partial<Record<Where, ProviderSettings>>>({});
  useEffect(() => {
    void api.aiOverview().then((o) => {
      setOverview(o);
      const s = readSetup(o.settings);
      if (s.where && s.provider) remembered.current[s.where] = s.provider;
      setSetup(s);
    });
  }, []);
  if (!overview || !setup) return null;

  const save = (s: Settings) => {
    setOverview({ ...overview, settings: s });
    void attempt(api.setAiSettings(s)).then((o) => o && setOverview(o));
  };
  const answer = (next: Setup) => {
    if (next.where && next.provider) remembered.current[next.where] = next.provider;
    setSetup(next);
    save(writeSetup(overview.settings, next));
  };
  const goTo = (where: Where) =>
    answer({
      ...setup,
      where,
      provider: remembered.current[where] ?? startingProvider(where, overview.suggested),
    });

  const used = FEATURES.filter((f) => setup[f.id]);
  const route = (f: AiFeature) => (f === 'voice' ? overview.voiceRoute : overview.repairRoute);
  const ready = used.map((f) => route(f.id)).find((r) => r.kind === 'provider');
  const budget = overview.budget;

  return (
    <>
      <div className="settings-group">
        <h2>AI</h2>
        <p className="muted small">
          Optional. Everything in Cadenza works without it; AI only helps with loose voice requests
          and hard repair decisions.
        </p>
        <h3>Use AI?</h3>
        <div className="ai-choices two" role="radiogroup" aria-label="Use AI?">
          <Choice
            on={!setup.on}
            name="No AI"
            what="Nothing is ever sent anywhere."
            onPick={() => answer({ ...setup, on: false })}
          />
          <Choice
            on={setup.on}
            name="Use AI"
            what="Choose where it runs next."
            onPick={() =>
              answer({
                ...setup,
                on: true,
                voice: setup.voice || !setup.repair,
                repair: setup.repair || !setup.voice,
              })
            }
          />
        </div>
      </div>

      {setup.on && (
        <div className="settings-group">
          <h3>Where should it run?</h3>
          <div className="ai-choices" role="radiogroup" aria-label="Where should it run?">
            {PLACES.map((p) => {
              const unavailable = p.id === 'device' && isAndroid;
              return (
                <Choice
                  key={p.id}
                  on={setup.where === p.id}
                  name={p.name}
                  what={
                    unavailable
                      ? 'Not on phones yet: Cadenza doesn’t include a model of its own. Use a computer on your network instead.'
                      : p.what
                  }
                  disabled={unavailable}
                  onPick={() => goTo(p.id)}
                />
              );
            })}
          </div>
        </div>
      )}

      {setup.on && setup.where && setup.provider && (
        <div className="settings-group">
          <h3>{setup.where === 'cloud' ? 'Which service?' : 'Which model?'}</h3>
          <ModelFields
            key={setup.where}
            where={setup.where}
            value={setup.provider}
            overview={overview}
            update={setOverview}
            onChange={(provider) => answer({ ...setup, provider })}
          />
          <fieldset className="ai-uses">
            <legend className="small">Use it for</legend>
            {FEATURES.map((f) => (
              <label key={f.id} className="check-row">
                <input
                  type="checkbox"
                  checked={setup[f.id]}
                  onChange={(e) => {
                    const next = { ...setup, [f.id]: e.target.checked };
                    answer({ ...next, on: next.voice || next.repair });
                  }}
                />
                <span>
                  {f.name} <span className="muted small">({f.what})</span>
                </span>
              </label>
            ))}
          </fieldset>
          {(() => {
            const need = missing(setup.where, setup.provider, overview.keys);
            if (used.length === 0)
              return (
                <p className="ai-status" role="status">
                  Tick at least one feature to use AI.
                </p>
              );
            if (need.length > 0 || !ready)
              return (
                <p className="ai-status" role="status">
                  <strong>AI isn’t on yet.</strong>{' '}
                  {need.length > 0
                    ? `Still needed: ${need.join(', ')}.`
                    : routeText(route(used[0]?.id ?? 'voice'))}
                </p>
              );
            return (
              <p className="ai-status on" role="status">
                <strong>✓ AI is on</strong> for {used.map((f) => f.name).join(' and ')}.{' '}
                {routeText(ready)} There’s nothing else to switch on; test it below.
              </p>
            );
          })()}
          {ready?.kind === 'provider' && used[0] && (
            <Check
              key={JSON.stringify(ready.settings)}
              feature={used[0].id}
              target={ready.settings}
            />
          )}
          {setup.where === 'cloud' && (
            <>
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
                {money(overview.spentThisMonth)} spent this month of {money(budget)}. Requests stop
                at the budget.
              </p>
            </>
          )}
        </div>
      )}

      <details className="settings-group">
        <summary>Advanced</summary>
        <h3>What Leaves This Device</h3>
        <ul className="plain-list small">
          {overview.whatIsSent.map((w) => (
            <li key={w}>{w}</li>
          ))}
        </ul>
        <p className="muted small">
          Keys are kept in {overview.keyStorage}, never in settings, logs or sync, and are only sent
          to their own service.
        </p>
        <Log />
        <Numbers key={JSON.stringify(overview.config)} overview={overview} save={save} />
      </details>
    </>
  );
}
