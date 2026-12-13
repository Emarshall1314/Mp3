// The optional wake word (Android): "Hey Cadenza" heard on the phone starts listening for a
// command, as the microphone button does. Off by default; while it's on, a pill beside the
// microphone says so, and one tap on it turns it off (docs/VOICE_AND_REPAIR.md).
import { addPluginListener } from '@tauri-apps/api/core';
import { Ear, X } from 'lucide-react';
import { create } from 'zustand';
import { api, isAndroid } from '../api';
import { useStore } from '../store';

export type WakePhase = 'off' | 'downloading' | 'listening' | 'paused' | 'error';

interface WakeState {
  /** The setting, as far as this device knows. */
  on: boolean;
  phase: WakePhase;
  done: number;
  total: number;
}

export const useWake = create<WakeState>(() => ({ on: false, phase: 'off', done: 0, total: 0 }));

/** What the pill says, or null when there is no pill. */
export function wakeLabel(s: Pick<WakeState, 'phase' | 'done' | 'total'>): string | null {
  switch (s.phase) {
    case 'listening':
    case 'paused':
      return 'Hey Cadenza';
    case 'downloading':
      return s.total > 0
        ? `Downloading ${Math.floor((100 * s.done) / s.total)}%`
        : 'Downloading model';
    default:
      return null;
  }
}

/** Turns the wake word on or off here and remembers it. Throws if it can't (no microphone). */
export async function setWake(on: boolean) {
  await api.voiceWake(on);
  useWake.setState({ on });
  const settings = await api.voiceSettings();
  if (settings.wakeWord !== on) await api.setVoiceSettings({ ...settings, wakeWord: on });
  if (!on) useWake.setState({ phase: 'off', done: 0, total: 0 });
}

let started = false;

/** Android, once at start: follows the spotter's state, answers it, and turns it on if set. */
export async function initWake(listen: () => Promise<void>) {
  if (!isAndroid || started) return;
  started = true;
  // Each subscription on its own: one refused must not stop the others (a refusal is noted in
  // the assistant's press log, where it shows up when the power button doesn't work).
  const subscribe = <T,>(event: string, handler: (p: T) => void) =>
    addPluginListener<T>('cadenza-android', event, handler).catch((e: unknown) => {
      void api.assistantNote(`page can't hear "${event}": ${String(e)}`).catch(() => undefined);
    });
  // Holding the power button, with Cadenza as the phone's digital assistant: listen at once.
  // Asked once at start too, for when the button is what launched the app.
  const assist = async () => {
    if (await api.voiceTakeAssist().catch(() => false)) {
      void api.assistantNote('app started listening').catch(() => undefined);
      void listen().finally(() => void api.voiceWakeResume().catch(() => undefined));
    }
  };
  // And whenever Cadenza comes back on screen, in case the event came before the page woke.
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'visible') void assist();
  });
  void assist();
  await Promise.all([
    subscribe<{ state: WakePhase; done: number; total: number; error: string | null }>(
      'wakeState',
      (p) => {
        useWake.setState({ phase: p.state, done: p.done, total: p.total });
        if (p.state === 'error') {
          useStore.getState().showToast(p.error ?? 'The wake word stopped');
          void setWake(false).catch(() => undefined);
        }
      },
    ),
    subscribe('wakeWord', () => {
      void listen().finally(() => void api.voiceWakeResume().catch(() => undefined));
    }),
    subscribe('assist', () => {
      void api.assistantNote('page heard the button').catch(() => undefined);
      void assist();
    }),
  ]);
  const settings = await api.voiceSettings();
  if (settings.wakeWord) {
    useWake.setState({ on: true });
    await api.voiceWake(true).catch(() => useWake.setState({ on: false }));
  }
}

/** Beside the microphone while the wake word is on: tap to turn it off. */
export function WakePill() {
  const s = useWake();
  const label = wakeLabel(s);
  if (!label) return null;
  return (
    <button
      className={`wake-pill${s.phase === 'listening' ? ' live' : ''}`}
      title="Listening for “Hey Cadenza” on this phone. Tap to turn the wake word off."
      aria-label="Wake word on. Turn off"
      onClick={() =>
        void setWake(false)
          .then(() => useStore.getState().showToast('Wake word off'))
          .catch((e) => useStore.getState().showToast(String(e)))
      }
    >
      <Ear size={14} />
      <span>{label}</span>
      <X size={12} />
    </button>
  );
}
