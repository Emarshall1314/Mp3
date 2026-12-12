// Runs a voice command the core has understood, through the same calls the rest of the UI makes,
// and returns how to undo it. Nothing here interprets language: the core already settled what
// was meant and which songs it stands for (docs/VOICE_AND_REPAIR.md).
import { api } from '../api';
import type { Exclusion, PlayerState, VoiceResolved, VoiceResult } from '../types';

export type Api = typeof api;

export interface Done {
  /** What happened, for the toast and (if enabled) to speak. */
  say: string;
  /** Puts things back as they were; absent when there is nothing to undo. */
  undo?: () => Promise<void>;
  /** A page to open. */
  open?: 'repair';
}

/** Volume steps for "louder" and "quieter". */
const VOLUME_STEP = 0.1;

interface Snapshot {
  player: PlayerState;
  ids: number[];
}

async function snapshot(a: Api): Promise<Snapshot> {
  const player = await a.player();
  const ids = player.queueLength
    ? (await a.queueWindow(0, player.queueLength)).map((t) => t.id)
    : [];
  return { player, ids };
}

/** Back to the queue, song and position from before, playing or not as it was. */
async function restore(a: Api, s: Snapshot) {
  if (!s.ids.length) {
    const now = await a.player();
    if (now.status === 'playing') await a.toggle();
    return;
  }
  await a.playTracks(s.ids, s.player.index ?? 0, false);
  if (s.player.positionMs > 0) await a.seek(s.player.positionMs);
  if (s.player.status !== 'playing') await a.toggle();
}

/** Replaces the queue, with undo back to the old one. */
async function replacing(a: Api, say: string, run: () => Promise<unknown>): Promise<Done> {
  const before = await snapshot(a);
  await run();
  return { say, undo: () => restore(a, before) };
}

async function playMix(a: Api, mixId: string): Promise<void> {
  const mix = (await a.mixes()).find((m) => m.id === mixId);
  const current = mix?.editions[0]?.id;
  const edition = current ?? (await a.makeMix(mixId));
  await a.playEdition(edition, 0, false);
}

/** The songs a command is about: its target's, or the one playing. */
async function songs(a: Api, r: VoiceResolved, ids: number[]): Promise<number[]> {
  if (ids.length) return ids;
  if (!r.target || r.target.kind.startsWith('current')) {
    const id = (await a.player()).trackId;
    return id === null ? [] : [id];
  }
  return [];
}

function exclusionFor(r: VoiceResolved, current: number | null): Exclusion | null {
  const t = r.target;
  if (!t || t.kind === 'current_track')
    return current === null
      ? null
      : { kind: 'track', value: String(current), scope: 'mixes', label: '' };
  switch (t.kind) {
    case 'track':
      return { kind: 'track', value: t.id, scope: 'mixes', label: t.label };
    case 'album':
      return { kind: 'album', value: t.id, scope: 'mixes', label: t.label };
    case 'artist':
      return { kind: 'artist', value: t.id, scope: 'mixes', label: t.label };
    case 'genre':
      return { kind: 'genre', value: t.id, scope: 'mixes', label: t.label };
    default:
      return null;
  }
}

/** Runs `result` (whose outcome must be `run`). Errors propagate for the caller to show. */
export async function execute(result: VoiceResult, a: Api = api): Promise<Done> {
  const o = result.outcome;
  if (o.kind !== 'run') return { say: '' };
  const r: VoiceResolved = o;
  const i = r.intent;
  const say = result.answer ?? r.say;
  const shuffle = i.action === 'shuffle_play';

  switch (i.action) {
    case 'play':
    case 'shuffle_play': {
      const mixId = r.target?.kind === 'mix' ? r.target.id : r.mix?.id;
      if (mixId) return replacing(a, say, () => playMix(a, mixId));
      if (r.target?.kind === 'album') {
        const album = Number(r.target.id);
        return replacing(a, say, () => a.playAlbum(album, 0, shuffle));
      }
      if (result.trackIds.length)
        return replacing(a, say, () => a.playTracks(result.trackIds, 0, shuffle));
      if (!r.target) {
        const p = await a.player();
        if (p.status !== 'playing') await a.toggle();
        return { say: say || 'Playing', undo: () => a.toggle().then(() => undefined) };
      }
      return { say: `Nothing to play for ${r.target.label}` };
    }
    case 'start_mix': {
      const mixId = r.mix?.id ?? (r.target?.kind === 'mix' ? r.target.id : null);
      if (!mixId) return { say: 'Which mix?' };
      return replacing(a, say, () => playMix(a, mixId));
    }
    case 'steady_tempo': {
      const params: Record<string, unknown> = { preset: 'custom', target: i.number ?? 120 };
      if (i.minutes) params.minutes = Math.round(i.minutes);
      return replacing(a, say, async () =>
        a.playEdition(await a.makeMix('steady-tempo', params), 0, false),
      );
    }
    case 'common_thread': {
      const id = (await a.player()).trackId;
      if (id === null) return { say: 'Nothing is playing' };
      const threads = await a.commonThreads(id);
      const first = threads[0];
      if (!first)
        return { say: 'This song shares nothing specific enough with enough other songs yet' };
      const [thread, title] = first;
      return replacing(a, `Common Thread: ${title}`, async () =>
        a.playEdition(await a.makeMix('common-thread', { thread }), 0, false),
      );
    }
    case 'pause': {
      const p = await a.player();
      if (p.status !== 'playing') return { say: 'Already paused' };
      await a.toggle();
      return { say: say || 'Paused', undo: () => a.toggle().then(() => undefined) };
    }
    case 'resume': {
      const p = await a.player();
      if (p.status === 'playing') return { say: 'Already playing' };
      await a.toggle();
      return { say: say || 'Playing', undo: () => a.toggle().then(() => undefined) };
    }
    case 'next':
      await a.next();
      return { say, undo: () => a.previous().then(() => undefined) };
    case 'previous':
      await a.previous();
      return { say, undo: () => a.next().then(() => undefined) };
    case 'set_volume':
    case 'volume_up':
    case 'volume_down':
    case 'mute': {
      const old = (await a.player()).volume;
      const to =
        i.action === 'mute'
          ? 0
          : i.action === 'volume_up'
            ? old + VOLUME_STEP
            : i.action === 'volume_down'
              ? old - VOLUME_STEP
              : (i.number ?? old * 100) / 100;
      const v = Math.min(1, Math.max(0, to));
      await a.setVolume(v);
      return {
        say: i.action === 'mute' ? 'Muted' : `Volume ${Math.round(v * 100)}%`,
        undo: () => a.setVolume(old).then(() => undefined),
      };
    }
    case 'shuffle_on':
    case 'shuffle_off': {
      const old = (await a.player()).shuffle;
      await a.setShuffle(i.action === 'shuffle_on');
      return { say, undo: () => a.setShuffle(old).then(() => undefined) };
    }
    case 'repeat_off':
    case 'repeat_all':
    case 'repeat_one': {
      const old = (await a.player()).repeat;
      const to = i.action === 'repeat_one' ? 'one' : i.action === 'repeat_all' ? 'all' : 'off';
      await a.setRepeat(to);
      return { say, undo: () => a.setRepeat(old).then(() => undefined) };
    }
    case 'favourite':
    case 'unfavourite':
    case 'rate': {
      const on = i.action === 'favourite' || (i.action === 'rate' && (i.number ?? 0) >= 4);
      const ids = await songs(a, r, result.trackIds);
      if (!ids.length) return { say: 'Nothing is playing' };
      const before = await a.tracks(ids);
      await a.setFavourite(ids, on);
      return {
        say,
        undo: async () => {
          const was = before.filter((t) => t.favourite).map((t) => t.id);
          const wasNot = before.filter((t) => !t.favourite).map((t) => t.id);
          if (was.length) await a.setFavourite(was, true);
          if (wasNot.length) await a.setFavourite(wasNot, false);
        },
      };
    }
    case 'play_next':
    case 'play_later': {
      const ids = await songs(a, r, result.trackIds);
      if (!ids.length) return { say: 'Nothing to add' };
      const p = await a.player();
      const at = i.action === 'play_next' ? (p.index ?? -1) + 1 : p.queueLength;
      await (i.action === 'play_next' ? a.playNext(ids) : a.playLater(ids));
      return {
        say,
        undo: async () => {
          for (let n = 0; n < ids.length; n++) await a.removeFromQueue(at);
        },
      };
    }
    case 'add_to_playlist': {
      const pid = r.playlist ? Number(r.playlist.id) : NaN;
      if (Number.isNaN(pid)) return { say: 'Which playlist?' };
      const ids = await songs(a, r, result.trackIds);
      if (!ids.length) return { say: 'Nothing is playing' };
      const before = new Set((await a.playlist(pid)).items.map((it) => it.itemId));
      await a.addToPlaylist(pid, ids);
      const added = (await a.playlist(pid)).items
        .map((it) => it.itemId)
        .filter((id) => !before.has(id));
      return { say, undo: () => a.removeFromPlaylist(pid, added).then(() => undefined) };
    }
    case 'never_in_mixes': {
      const ex = exclusionFor(r, (await a.player()).trackId);
      if (!ex) return { say: 'Nothing is playing' };
      await a.setExclusion(ex, true);
      return { say, undo: () => a.setExclusion(ex, false).then(() => undefined) };
    }
    case 'stop_after_track':
    case 'stop_after_album': {
      const old = await a.timers();
      const last = await a.stopAfter(i.action === 'stop_after_album');
      if (last === null) return { say: 'Nothing is playing' };
      return {
        say,
        undo: async () => {
          if (old.stopAfterTrack === null) await a.cancelStopAfter();
          else await a.stopAfter(false);
        },
      };
    }
    case 'sleep':
    case 'cancel_sleep': {
      const old = await a.timers();
      await a.setSleepTimer(i.action === 'sleep' ? (i.minutes ?? 30) : null);
      return {
        say,
        undo: () =>
          a
            .setSleepTimer(
              old.sleepAtMs === null ? null : Math.max(0, (old.sleepAtMs - Date.now()) / 60_000),
            )
            .then(() => undefined),
      };
    }
    case 'continue_here': {
      if (!r.device) return { say: 'Continue from which device?' };
      const id = r.device.id;
      return replacing(a, say, () => a.continueFrom(id));
    }
    case 'whats_playing':
    case 'question':
      return { say: say || 'Nothing is playing' };
    case 'play_on_device': {
      if (!r.device) return { say: 'Play on which device?' };
      const id = r.device.id;
      const name = r.device.label;
      await a.remotePlayOn(id);
      return {
        say: say || `Playing on ${name}`,
        // Undo: stop it there and carry on here.
        undo: async () => {
          await a.remotePause(id);
          const now = await a.player();
          if (now.status !== 'playing') await a.toggle();
        },
      };
    }
    case 'pause_device': {
      if (!r.device) return { say: 'Pause which device?' };
      const id = r.device.id;
      await a.remotePause(id);
      return {
        say: say || `Paused ${r.device.label}`,
        undo: () => a.remoteResume(id).then(() => {}),
      };
    }
    case 'resume_device': {
      if (!r.device) return { say: 'Resume which device?' };
      const id = r.device.id;
      await a.remoteResume(id);
      return {
        say: say || `Resumed ${r.device.label}`,
        undo: () => a.remotePause(id).then(() => {}),
      };
    }
    case 'open_repair':
      return { say: say || 'Opening Library Repair', open: 'repair' };
    default:
      return { say: say || 'Can’t do that by voice yet' };
  }
}
