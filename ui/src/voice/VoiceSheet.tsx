// The voice sheet: push-to-talk on Android (the system recogniser, on the device where it can),
// typing everywhere. What was heard goes to the core, which understands it; pickers settle
// ambiguous names; the command runs with an Undo in the toast (docs/VOICE_AND_REPAIR.md).
import { useEffect, useRef, useState, type FormEvent } from 'react';
import { addPluginListener } from '@tauri-apps/api/core';
import { Loader2, Mic, X } from 'lucide-react';
import { create } from 'zustand';
import { api, isAndroid } from '../api';
import { useLens } from '../hooks/useGlass';
import { useStore } from '../store';
import type { VoiceChoice, VoiceResult } from '../types';
import { execute } from './execute';
import { initWake, WakePill } from './wake';

/** Music plays at this share of its volume while listening. */
const DUCK = 0.25;

type Phase = 'idle' | 'listening' | 'thinking' | 'choose' | 'message';

interface VoiceState {
  open: boolean;
  phase: Phase;
  heard: string;
  message: string;
  result: VoiceResult | null;
  show: () => void;
  hide: () => void;
}

export const useVoice = create<VoiceState>((set) => ({
  open: false,
  phase: 'idle',
  heard: '',
  message: '',
  result: null,
  show: () => set({ open: true, phase: 'idle', heard: '', message: '', result: null }),
  hide: () => set({ open: false }),
}));

let speakReplies = false;
void api
  .voiceSettings()
  .then((v) => (speakReplies = v.speakReplies))
  .catch(() => undefined);

export function setSpeakReplies(on: boolean) {
  speakReplies = on;
}

function speak(text: string) {
  if (!speakReplies || !text || typeof speechSynthesis === 'undefined') return;
  speechSynthesis.cancel();
  speechSynthesis.speak(new SpeechSynthesisUtterance(text));
}

/** Lowers the music while listening; returns the call that puts it back. */
async function duck(): Promise<() => Promise<void>> {
  const p = await api.player();
  if (p.status !== 'playing' || p.volume === 0) return async () => undefined;
  const old = p.volume;
  await api.setVolume(old * DUCK);
  return async () => {
    // Only if nothing else moved it meanwhile.
    const now = await api.player();
    if (Math.abs(now.volume - old * DUCK) < 0.001) await api.setVolume(old);
  };
}

/** What happens with an understood command. */
async function settle(result: VoiceResult) {
  const v = useVoice.getState();
  const o = result.outcome;
  switch (o.kind) {
    case 'run': {
      useVoice.setState({ phase: 'thinking', result });
      try {
        const done = await execute(result);
        if (done.open) useStore.getState().navigate({ name: done.open });
        const toast = useStore.getState().showToast;
        const say = done.say || 'Done';
        const undo = done.undo;
        toast(say, undo ? { label: 'Undo', run: () => void undo() } : undefined);
        speak(say);
        v.hide();
      } catch (e) {
        useVoice.setState({ phase: 'message', message: String(e) });
      }
      return;
    }
    case 'choose':
      useVoice.setState({ phase: 'choose', result, message: o.prompt });
      speak(o.prompt);
      return;
    case 'ask':
      useVoice.setState({ phase: 'message', result, message: o.question });
      speak(o.question);
      return;
    case 'notFound':
    case 'unsupported':
      useVoice.setState({ phase: 'message', result, message: o.message });
      speak(o.message);
      return;
    case 'needsAi':
      useVoice.setState({
        phase: 'message',
        result,
        message: result.answer ?? 'Didn’t catch a command',
      });
      return;
  }
}

export async function understand(text: string) {
  const heard = text.trim();
  if (!heard) return;
  useVoice.setState({ phase: 'thinking', heard, message: '' });
  try {
    await settle(await api.voiceInterpret(heard));
  } catch (e) {
    useVoice.setState({ phase: 'message', message: String(e) });
  }
}

async function pick(choice: VoiceChoice) {
  const r = useVoice.getState().result;
  if (r?.outcome.kind !== 'choose') return;
  useVoice.setState({ phase: 'thinking' });
  try {
    await settle(await api.voicePick(r.transcript, r.outcome.intent, r.outcome.field, choice));
  } catch (e) {
    useVoice.setState({ phase: 'message', message: String(e) });
  }
}

/** Android: listens once, then understands what was heard. */
export async function listen() {
  useVoice.setState({ open: true, phase: 'listening', heard: '', message: '', result: null });
  let partials: { unregister: () => Promise<void> } | null;
  try {
    partials = await addPluginListener<{ text: string }>('cadenza-android', 'voicePartial', (p) =>
      useVoice.setState({ heard: p.text }),
    );
  } catch {
    partials = null;
  }
  const unduck = await duck().catch(() => async () => undefined);
  let heard: Awaited<ReturnType<typeof api.listen>>;
  try {
    heard = await api.listen();
  } catch (e) {
    heard = { text: null, error: String(e) };
  } finally {
    // The music comes back up before the command runs, so "louder" starts from the real volume.
    await unduck().catch(() => undefined);
    void partials?.unregister().catch(() => undefined);
  }
  if (!useVoice.getState().open) return;
  if (heard.text) await understand(heard.text);
  else
    useVoice.setState({
      phase: 'message',
      message: heard.error ?? 'Didn’t hear anything',
    });
}

/** Opens voice: listening straight away on Android, a text field elsewhere. */
export function startVoice() {
  if (isAndroid) void listen();
  else useVoice.getState().show();
}

export function VoiceButton({ className = 'icon-button' }: { className?: string }) {
  return (
    <>
      <WakePill />
      <button className={className} aria-label="Voice" title="Voice" onClick={startVoice}>
        <Mic size={18} />
      </button>
    </>
  );
}

/// The phone's own voice button: large and always in the dock, beside the player, so voice is
/// one tap away from every page. It glows while listening.
export function PhoneVoiceButton({ liquid }: { liquid: boolean }) {
  const ref = useRef<HTMLButtonElement>(null);
  const live = useVoice((s) => s.open && (s.phase === 'listening' || s.phase === 'thinking'));
  useLens(ref, liquid);
  return (
    <button
      ref={ref}
      className={`phone-voice-button${liquid ? ' glass-lit' : ''}`}
      data-live={live || undefined}
      aria-label="Voice"
      title="Voice"
      onClick={startVoice}
    >
      <Mic size={26} aria-hidden />
    </button>
  );
}

export function VoiceSheet() {
  useEffect(() => {
    void initWake(listen).catch(() => undefined);
  }, []);
  const { open, phase, heard, message, result, hide } = useVoice();
  const [text, setText] = useState('');
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (open && !isAndroid) requestAnimationFrame(() => input.current?.focus());
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        if (phase === 'listening') void api.stopListening().catch(() => undefined);
        hide();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, phase, hide]);

  if (!open) return null;

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const t = text;
    setText('');
    void understand(t);
  };

  const options = result?.outcome.kind === 'choose' ? result.outcome.options : [];

  return (
    <div className="voice-sheet" role="dialog" aria-label="Voice">
      <div className="voice-card">
        <button
          className="icon-button voice-close"
          aria-label="Close"
          onClick={() => {
            setText('');
            hide();
          }}
        >
          <X size={16} />
        </button>
        {phase === 'listening' && (
          <button
            className="voice-mic listening"
            aria-label="Stop listening"
            onClick={() => void api.stopListening().catch(() => undefined)}
          >
            <Mic size={28} />
          </button>
        )}
        {phase === 'thinking' && <Loader2 className="spin" size={24} aria-label="Working" />}
        <p className="voice-heard" aria-live="polite">
          {heard ? `“${heard}”` : phase === 'listening' ? 'Listening…' : ''}
        </p>
        {message && (
          <p className="voice-message" role="status" aria-live="assertive">
            {message}
          </p>
        )}
        {phase === 'choose' && (
          <ul className="voice-options">
            {options.map((c) => (
              <li key={`${c.kind}:${c.id}`}>
                <button className="voice-option" onClick={() => void pick(c)}>
                  <span>{c.label}</span>
                  {c.detail && <small>{c.detail}</small>}
                </button>
              </li>
            ))}
          </ul>
        )}
        {phase !== 'listening' && phase !== 'thinking' && (
          <div className="voice-input">
            {isAndroid && (
              <button className="voice-mic" aria-label="Speak" onClick={() => void listen()}>
                <Mic size={22} />
              </button>
            )}
            <form onSubmit={submit}>
              <input
                ref={input}
                value={text}
                onChange={(e) => setText(e.target.value)}
                placeholder="Say or type a command, e.g. “play Kind of Blue”"
                aria-label="Command"
              />
            </form>
          </div>
        )}
      </div>
    </div>
  );
}
