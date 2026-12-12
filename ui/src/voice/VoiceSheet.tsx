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
import { askWhich, bareplay, isEcho, matchChoice, reply } from './choose';
import { execute } from './execute';
import { Assistant } from './Assistant';
import { initWake, WakePill } from './wake';

/** Music plays at this share of its volume while listening. */
const DUCK = 0.25;

type Phase = 'idle' | 'listening' | 'thinking' | 'speaking' | 'choose' | 'message';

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
  if (!speakReplies || !text) return;
  void say(text);
}

/** How loud the microphone is now (0–1), for the waves; read every frame, not a React state. */
export const micLevel = { current: 0, at: 0, wordsAt: 0 };

/** Says a reply aloud and resolves once it has been said (Android's own speech there). */
export async function say(text: string): Promise<void> {
  if (!text) return;
  if (isAndroid) {
    await api.speak(text).catch(() => undefined);
    return;
  }
  if (typeof speechSynthesis === 'undefined') return;
  await new Promise<void>((done) => {
    speechSynthesis.cancel();
    const u = new SpeechSynthesisUtterance(text);
    u.onend = () => done();
    u.onerror = () => done();
    speechSynthesis.speak(u);
    setTimeout(done, 8000);
  });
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

/** Hears one utterance with the system recogniser; partial words and levels stream in. */
async function hearOnce(): Promise<{ text: string | null; error?: string | null }> {
  useVoice.setState({ phase: 'listening', heard: '' });
  micLevel.current = 0;
  const subs: { unregister: () => Promise<void> }[] = [];
  try {
    subs.push(
      await addPluginListener<{ text: string }>('cadenza-android', 'voicePartial', (p) => {
        micLevel.wordsAt = performance.now();
        useVoice.setState({ heard: p.text });
      }),
    );
    subs.push(
      await addPluginListener<{ level: number }>('cadenza-android', 'voiceLevel', (p) => {
        micLevel.current = p.level;
        micLevel.at = performance.now();
      }),
    );
  } catch {
    // Older shells: no partial words or levels, listening still works.
  }
  try {
    return await api.listen();
  } catch (e) {
    return { text: null, error: String(e) };
  } finally {
    micLevel.current = 0;
    for (const s of subs) void s.unregister().catch(() => undefined);
  }
}

let conversing = false;
/** A choice tapped on screen while the assistant listened for a spoken one. */
let tapped: VoiceChoice | null = null;

export function tapChoice(c: VoiceChoice) {
  tapped = c;
  // Counts at once, whether it's still asking or already listening.
  void api.stopSpeaking().catch(() => undefined);
  void api.stopListening().catch(() => undefined);
}

/**
 * Android: a short spoken conversation. Listens; runs what was asked and answers in a word
 * ("Got it"); when it could mean more than one thing, asks which aloud and listens for the
 * answer ("the album", "the second one"). Nothing stays on screen once it's done.
 */
export async function listen() {
  if (conversing) {
    // The button again while listening: stop and use what was heard.
    void api.stopListening().catch(() => undefined);
    return;
  }
  conversing = true;
  tapped = null;
  useVoice.setState({ open: true, phase: 'listening', heard: '', message: '', result: null });
  const unduck = await duck().catch(() => async () => undefined);
  let restored = false;
  const restore = async () => {
    if (restored) return;
    restored = true;
    await unduck().catch(() => undefined);
  };
  const close = () => useVoice.setState({ open: false, phase: 'idle', result: null });
  const cancelled = () => !useVoice.getState().open;
  let choosing: VoiceResult | null = null;
  let asked = '';
  let retries = 0;
  // The question being read out while it already listens, so you can answer over it.
  let speaking = false;
  let prompt = '';
  let question = '';
  // Always sent once an answer is in, not only while we think the question is being read: the
  // phone's "done speaking" can come early, and a stop with nothing to stop costs nothing.
  const hush = () => void api.stopSpeaking().catch(() => undefined);
  try {
    for (;;) {
      const early = tapped as VoiceChoice | null;
      // The mic opens first, then the question is asked: Android mutes the moment its
      // listening beep plays, and holds speech until that's past.
      const listening: ReturnType<typeof hearOnce> = early
        ? Promise.resolve({ text: null })
        : hearOnce();
      if (question) {
        speaking = true;
        void say(question).finally(() => (speaking = false));
        question = '';
      }
      const overSpeech = speaking;
      const heard = await listening;
      if (cancelled()) return;
      const tap = tapped as VoiceChoice | null;
      tapped = null;
      let text = tap ? tap.label : heard.text?.trim();
      if (tap) hush();
      if (!tap && overSpeech) {
        // Heard while the question was still being read: its own words don't count.
        if (!text || isEcho(text, prompt)) {
          if (speaking || !text) continue;
          text = undefined;
        } else hush();
      } else if (text && choosing) hush();
      if (!text) {
        close();
        await restore();
        await say(heard.error ?? 'Sorry, I didn’t catch that');
        return;
      }
      useVoice.setState({ phase: 'thinking', heard: text });
      let result: VoiceResult;
      try {
        if (choosing?.outcome.kind === 'choose') {
          const o = choosing.outcome;
          const choice = tap ?? matchChoice(text, o.options, choosing.transcript);
          if (!choice) {
            if (retries++ < 1) {
              useVoice.setState({ phase: 'speaking' });
              await say('Sorry, which one?');
              if (cancelled()) return;
              continue;
            }
            close();
            await restore();
            await say('Sorry, I couldn’t tell which');
            return;
          }
          result = await api.voicePick(choosing.transcript, o.intent, o.field, choice);
        } else {
          // "Play…" cut short while music is on: ask what, rather than "Already playing".
          if (!asked && bareplay(text) && (await api.player()).status === 'playing') {
            asked = 'play';
            useVoice.setState({ phase: 'speaking' });
            await say('What would you like to hear?');
            if (cancelled()) return;
            continue;
          }
          result = await api.voiceInterpret(asked ? `${asked} ${text}` : text);
          asked = '';
        }
      } catch (e) {
        close();
        await restore();
        await say(`Sorry, ${String(e)}`);
        return;
      }
      if (cancelled()) return;
      const o = result.outcome;
      if (o.kind === 'choose') {
        choosing = result;
        retries = 0;
        tapped = null;
        useVoice.setState({ result });
        // Read out while already listening: answer whenever you like, even mid-list. Long lists
        // are just "Which one?"; the choices are on screen, numbered.
        prompt = o.options.length <= 4 ? askWhich(o.options) : 'Which one?';
        question = prompt;
        continue;
      }
      if (o.kind === 'ask') {
        asked = result.transcript;
        useVoice.setState({ phase: 'speaking', result: null });
        await say(o.question);
        if (cancelled()) return;
        continue;
      }
      hush();
      close();
      // The music comes back up before the command runs, so "louder" starts from the real volume.
      await restore();
      if (o.kind === 'run') {
        try {
          const done = await execute(result);
          if (done.open) useStore.getState().navigate({ name: done.open });
          await say(reply(done));
        } catch (e) {
          await say(`Sorry, ${String(e)}`);
        }
      } else if (o.kind === 'needsAi') {
        await say(result.answer ?? 'Sorry, I don’t understand');
      } else {
        await say(o.message);
      }
      return;
    }
  } finally {
    conversing = false;
    if (!cancelled() && useVoice.getState().phase !== 'idle') close();
    await restore();
  }
}

/** Ends the conversation (the overlay's close, or Back). */
export function stopVoice() {
  useVoice.setState({ open: false, phase: 'idle', result: null });
  if (conversing) void api.stopListening().catch(() => undefined);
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

  if (isAndroid) return <Assistant />;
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
