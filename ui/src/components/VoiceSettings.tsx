import { useEffect, useState } from 'react';
import { api, isAndroid } from '../api';
import { attempt } from '../store';
import type { VoiceAlias, VoiceKind, VoiceSettings as Settings } from '../types';
import { setSpeakReplies } from '../voice/VoiceSheet';
import { setWake, useWake } from '../voice/wake';

interface Target {
  kind: VoiceKind;
  id: string;
  label: string;
}

const KIND_LABEL: Partial<Record<VoiceKind, string>> = {
  artist: 'Artist',
  album: 'Album',
  playlist: 'Playlist',
  mix: 'Mix',
};

/** Library things matching `q` that an alias can point at. */
async function findTargets(q: string): Promise<Target[]> {
  const query = q.trim().toLowerCase();
  if (!query) return [];
  const [found, playlists, mixes] = await Promise.all([
    api.search(q, 8),
    api.playlists(),
    api.mixes(),
  ]);
  return [
    ...found.artists.map((a) => ({ kind: 'artist' as const, id: a.name, label: a.name })),
    ...found.albums.map((a) => ({
      kind: 'album' as const,
      id: String(a.id),
      label: `${a.title} · ${a.albumartist}`,
    })),
    ...playlists
      .filter((p) => p.name.toLowerCase().includes(query))
      .map((p) => ({ kind: 'playlist' as const, id: String(p.id), label: p.name })),
    ...mixes
      .filter((m) => m.name.toLowerCase().includes(query))
      .map((m) => ({ kind: 'mix' as const, id: m.id, label: m.name })),
  ].slice(0, 12);
}

/// Settings → Voice: spoken replies, and other names for things ("the gym one" for a
/// playlist, how you say an artist the recogniser keeps mishearing).
export function VoiceSettings() {
  const [s, setS] = useState<Settings | null>(null);
  const [labels, setLabels] = useState<Record<string, string>>({});
  const [alias, setAlias] = useState('');
  const [query, setQuery] = useState('');
  const [targets, setTargets] = useState<Target[]>([]);
  const [chosen, setChosen] = useState<Target | null>(null);
  const wake = useWake();

  useEffect(() => {
    void api.voiceSettings().then(setS);
  }, []);

  useEffect(() => {
    let live = true;
    const t = setTimeout(() => {
      void findTargets(query).then((r) => live && setTargets(r));
    }, 200);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [query]);

  if (!s) return null;
  const save = (next: Settings) => {
    setS(next);
    setSpeakReplies(next.speakReplies);
    // The wake word is saved by its own switch; keep whatever it is now.
    void attempt(
      api.setVoiceSettings(isAndroid ? { ...next, wakeWord: useWake.getState().on } : next),
    );
  };
  const key = (a: VoiceAlias) => `${a.kind}:${a.id}:${a.alias}`;

  return (
    <>
      <div className="settings-group">
        <h2>Voice</h2>
        <p className="muted small">
          {isAndroid
            ? 'Tap the microphone in the player and speak. Speech is recognised on the phone where it has an offline language pack; only the words go further, and only if AI is on.'
            : 'Press the microphone in the player, or the voice shortcut, and type a command. (Speaking arrives on the desktop later; Android listens already.)'}{' '}
          Simple commands (“play Kind of Blue”, “louder”, “sleep in 20 minutes”) are understood on
          this device without AI.
        </p>
        <label className="check-row">
          <input
            type="checkbox"
            checked={s.speakReplies}
            onChange={(e) => save({ ...s, speakReplies: e.target.checked })}
          />
          <span>
            Speak replies to typed commands too (spoken requests always get a spoken answer)
          </span>
        </label>
        {isAndroid && (
          <>
            <label className="check-row">
              <input
                type="checkbox"
                checked={wake.on}
                onChange={(e) => void attempt(setWake(e.target.checked))}
              />
              <span>Wake word: “Hey Cadenza”</span>
            </label>
            <p className="muted small field-note">
              Listens for the phrase on this phone only, and only while Cadenza is on screen; the
              listener can recognise nothing but the phrase, and nothing it hears is kept or sent. A
              pill beside the microphone shows it’s on; tap the pill to turn it off. The first time,
              it downloads a 40 MB speech model (Vosk, from alphacephei.com).
            </p>
            <AssistantButton />
          </>
        )}
      </div>

      <div className="settings-group">
        <h2>Other names</h2>
        <p className="muted small">
          Say these instead of the real name. Useful for long titles and names the recogniser
          mishears.
        </p>
        {s.aliases.length > 0 && (
          <ul className="history-list">
            {s.aliases.map((a) => (
              <li key={key(a)}>
                <div>
                  <span>“{a.alias}”</span>
                  <span className="muted small">
                    {KIND_LABEL[a.kind] ?? a.kind} · {labels[`${a.kind}:${a.id}`] ?? a.id}
                  </span>
                </div>
                <button
                  className="pill"
                  onClick={() =>
                    save({ ...s, aliases: s.aliases.filter((b) => key(b) !== key(a)) })
                  }
                >
                  Remove
                </button>
              </li>
            ))}
          </ul>
        )}
        <label className="field-row">
          <span>Say</span>
          <input
            value={alias}
            placeholder="e.g. the gym one"
            onChange={(e) => setAlias(e.target.value)}
          />
        </label>
        <label className="field-row">
          <span>For</span>
          <input
            value={chosen ? chosen.label : query}
            placeholder="Find an artist, album, playlist or mix"
            onChange={(e) => {
              setChosen(null);
              setQuery(e.target.value);
            }}
          />
        </label>
        {!chosen && targets.length > 0 && (
          <ul className="voice-options">
            {targets.map((t) => (
              <li key={`${t.kind}:${t.id}`}>
                <button className="voice-option" onClick={() => setChosen(t)}>
                  <span>{t.label}</span>
                  <small>{KIND_LABEL[t.kind]}</small>
                </button>
              </li>
            ))}
          </ul>
        )}
        <button
          className="pill"
          disabled={!chosen || !alias.trim()}
          onClick={() => {
            if (!chosen) return;
            setLabels((l) => ({ ...l, [`${chosen.kind}:${chosen.id}`]: chosen.label }));
            save({
              ...s,
              aliases: [...s.aliases, { kind: chosen.kind, id: chosen.id, alias: alias.trim() }],
            });
            setAlias('');
            setQuery('');
            setChosen(null);
          }}
        >
          Add
        </button>
      </div>
    </>
  );
}

/** Holding the power button to talk to Cadenza: whether it's set up, and where to set it. */
function AssistantButton() {
  const [held, setHeld] = useState<boolean | null>(null);
  useEffect(() => {
    const check = () => void api.assistantStatus().then(setHeld, () => setHeld(null));
    check();
    // Re-checked on coming back from Android's settings.
    window.addEventListener('focus', check);
    document.addEventListener('visibilitychange', check);
    return () => {
      window.removeEventListener('focus', check);
      document.removeEventListener('visibilitychange', check);
    };
  }, []);
  return (
    <div className="field-note">
      <div className="check-row">
        <span>
          Hold the power button to talk:{' '}
          {held ? <strong>✓ Cadenza is the phone’s assistant</strong> : 'not set up'}
        </span>
      </div>
      <p className="muted small">
        Choose Cadenza as the <em>Digital assistant app</em> in Android’s default apps. On a
        Samsung, then set Settings → Advanced features → Side button → Press and hold to{' '}
        <em>Digital assistant</em> (instead of Bixby); older One UI versions only offer Bixby or the
        power menu there. Holding the button then opens Cadenza listening.
      </p>
      <button className="text-button" onClick={() => void attempt(api.openAssistantSettings())}>
        {held ? 'Change in Android settings' : 'Set up in Android settings'}
      </button>
      <AssistantLog />
    </div>
  );
}

/** What happened on the last presses, step by step: where it stops is what's wrong. */
function AssistantLog() {
  const [lines, setLines] = useState<string[] | null>(null);
  const load = () => void api.assistantLog().then(setLines, () => setLines([]));
  return (
    <details onToggle={(e) => (e.currentTarget as HTMLDetailsElement).open && load()}>
      <summary className="muted small">What happened on the last presses</summary>
      {lines === null ? null : lines.length === 0 ? (
        <p className="muted small">
          Nothing yet: Android hasn’t handed Cadenza a press. Check the two settings above.
        </p>
      ) : (
        <pre className="muted small assist-log">{lines.slice(-20).join('\n')}</pre>
      )}
      <button className="text-button" onClick={load}>
        Refresh
      </button>
    </details>
  );
}
