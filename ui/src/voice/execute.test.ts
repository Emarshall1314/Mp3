import { describe, expect, it } from 'vitest';
import type { PlayerState, TrackRow, VoiceIntent, VoiceResolved, VoiceResult } from '../types';
import { execute, type Api } from './execute';

/// A player with a queue, enough of the API for the executor, and a log of calls.
function fake() {
  const state: PlayerState = {
    status: 'playing',
    queueLength: 3,
    queueVersion: 1,
    index: 1,
    trackId: 11,
    positionMs: 42_000,
    durationMs: 200_000,
    volume: 0.5,
    repeat: 'off',
    shuffle: false,
    stream: null,
    casting: false,
  };
  let queue = [10, 11, 12];
  const favourites = new Set<number>([11]);
  const playlist: { itemId: number; id: number }[] = [{ itemId: 1, id: 99 }];
  const log: string[] = [];
  const row = (id: number) => ({ id, favourite: favourites.has(id) }) as TrackRow;
  const ok = <T>(v: T) => Promise.resolve(v);
  const a = {
    player: () => ok({ ...state, queueLength: queue.length }),
    queueWindow: (o: number, n: number) => ok(queue.slice(o, o + n).map(row)),
    tracks: (ids: number[]) => ok(ids.map(row)),
    playTracks: (ids: number[], start: number) => {
      log.push(`playTracks ${ids.join(',')} @${start}`);
      queue = [...ids];
      state.index = start;
      state.trackId = ids[start] ?? null;
      state.positionMs = 0;
      return ok(null);
    },
    playAlbum: (id: number) => {
      log.push(`playAlbum ${id}`);
      queue = [500, 501];
      state.index = 0;
      return ok(null);
    },
    seek: (ms: number) => {
      log.push(`seek ${ms}`);
      state.positionMs = ms;
      return ok(null);
    },
    toggle: () => {
      state.status = state.status === 'playing' ? 'paused' : 'playing';
      log.push(`toggle ${state.status}`);
      return ok(null);
    },
    next: () => (log.push('next'), ok(null)),
    previous: () => (log.push('previous'), ok(null)),
    setVolume: (v: number) => ((state.volume = v), log.push(`volume ${v}`), ok(null)),
    setShuffle: (on: boolean) => ((state.shuffle = on), ok(null)),
    setRepeat: (r: PlayerState['repeat']) => ((state.repeat = r), ok(null)),
    setFavourite: (ids: number[], on: boolean) => {
      ids.forEach((id) => (on ? favourites.add(id) : favourites.delete(id)));
      return ok(null);
    },
    playNext: (ids: number[]) => {
      queue.splice((state.index ?? 0) + 1, 0, ...ids);
      return ok(null);
    },
    playLater: (ids: number[]) => ((queue = [...queue, ...ids]), ok(null)),
    removeFromQueue: (i: number) => (queue.splice(i, 1), ok(null)),
    playlist: () =>
      ok({ playlist: {}, items: playlist.map((p) => ({ itemId: p.itemId, track: row(p.id) })) }),
    addToPlaylist: (_: number, ids: number[]) => {
      ids.forEach((id) => playlist.push({ itemId: playlist.length + 1, id }));
      return ok(null);
    },
    removeFromPlaylist: (_: number, items: number[]) => {
      for (const it of items)
        playlist.splice(
          playlist.findIndex((p) => p.itemId === it),
          1,
        );
      return ok(null);
    },
    timers: () => ok({ sleepAtMs: null, stopAfterTrack: null }),
    setSleepTimer: (m: number | null) => (log.push(`sleep ${m}`), ok(null)),
    remotePlayOn: (id: string) => (log.push(`remotePlayOn ${id}`), ok(null)),
    remotePause: (id: string) => (log.push(`remotePause ${id}`), ok(null)),
    remoteResume: (id: string) => (log.push(`remoteResume ${id}`), ok(null)),
  } as unknown as Api;
  return { a, state, log, queue: () => queue, favourites, playlist };
}

const undo = (d: { undo?: () => Promise<void> }) => {
  if (!d.undo) throw new Error('no undo');
  return d.undo();
};

const intent = (over: Partial<VoiceIntent>): VoiceIntent => ({
  action: null,
  kind: null,
  name: null,
  artist: null,
  candidate: null,
  number: null,
  minutes: null,
  device: null,
  playlist: null,
  mix: null,
  question: null,
  since_days: null,
  until_days: null,
  colour: null,
  decade: null,
  ask: null,
  ...over,
});

const run = (
  over: Partial<VoiceResolved> & { intent: VoiceIntent },
  trackIds: number[] = [],
): VoiceResult => ({
  transcript: '',
  via: 'grammar',
  answer: null,
  trackIds,
  outcome: {
    kind: 'run',
    target: null,
    playlist: null,
    mix: null,
    device: null,
    say: 'ok',
    ...over,
  },
});

describe('voice commands', () => {
  it('play replaces the queue, and undo puts back the queue, song and position', async () => {
    const f = fake();
    const done = await execute(
      run(
        { intent: intent({ action: 'play' }), target: { kind: 'artist', id: 'X', label: 'X' } },
        [7, 8],
      ),
      f.a,
    );
    expect(f.queue()).toEqual([7, 8]);
    await undo(done);
    expect(f.queue()).toEqual([10, 11, 12]);
    expect(f.state.index).toBe(1);
    expect(f.state.positionMs).toBe(42_000);
    expect(f.state.status).toBe('playing');
  });

  it('albums play through the album call', async () => {
    const f = fake();
    await execute(
      run(
        { intent: intent({ action: 'play' }), target: { kind: 'album', id: '5', label: 'A' } },
        [500, 501],
      ),
      f.a,
    );
    expect(f.log).toContain('playAlbum 5');
  });

  it('volume changes in steps and undoes', async () => {
    const f = fake();
    const done = await execute(run({ intent: intent({ action: 'volume_up' }) }), f.a);
    expect(f.state.volume).toBeCloseTo(0.6);
    expect(done.say).toBe('Volume 60%');
    await undo(done);
    expect(f.state.volume).toBe(0.5);
    await execute(run({ intent: intent({ action: 'set_volume', number: 150 }) }), f.a);
    expect(f.state.volume).toBe(1);
  });

  it('pause undoes to playing; a spoken pause when paused changes nothing', async () => {
    const f = fake();
    const done = await execute(run({ intent: intent({ action: 'pause' }) }), f.a);
    expect(f.state.status).toBe('paused');
    expect((await execute(run({ intent: intent({ action: 'pause' }) }), f.a)).undo).toBeUndefined();
    await undo(done);
    expect(f.state.status).toBe('playing');
  });

  it('favourites restore each song as it was', async () => {
    const f = fake();
    const done = await execute(
      run(
        {
          intent: intent({ action: 'unfavourite' }),
          target: { kind: 'album', id: '1', label: 'A' },
        },
        [11, 12],
      ),
      f.a,
    );
    expect([...f.favourites]).toEqual([]);
    await undo(done);
    expect([...f.favourites]).toEqual([11]);
  });

  it('a rating of 4 or 5 favourites the song playing', async () => {
    const f = fake();
    f.favourites.clear();
    await execute(
      run({
        intent: intent({ action: 'rate', number: 5, kind: 'current_track' }),
        target: { kind: 'current_track', id: '', label: '' },
      }),
      f.a,
    );
    expect(f.favourites.has(11)).toBe(true);
  });

  it('play next inserts after the current song and undo removes exactly those', async () => {
    const f = fake();
    const done = await execute(run({ intent: intent({ action: 'play_next' }) }, [70, 71]), f.a);
    expect(f.queue()).toEqual([10, 11, 70, 71, 12]);
    await undo(done);
    expect(f.queue()).toEqual([10, 11, 12]);
    const later = await execute(run({ intent: intent({ action: 'play_later' }) }, [80]), f.a);
    expect(f.queue()).toEqual([10, 11, 12, 80]);
    await undo(later);
    expect(f.queue()).toEqual([10, 11, 12]);
  });

  it('adding to a playlist undoes by removing the new items only', async () => {
    const f = fake();
    const done = await execute(
      run({
        intent: intent({ action: 'add_to_playlist' }),
        playlist: { kind: 'playlist', id: '3', label: 'Gym' },
      }),
      f.a,
    );
    expect(f.playlist.map((p) => p.id)).toEqual([99, 11]);
    await undo(done);
    expect(f.playlist.map((p) => p.id)).toEqual([99]);
  });

  it('a sleep timer undoes to no timer', async () => {
    const f = fake();
    const done = await execute(run({ intent: intent({ action: 'sleep', minutes: 20 }) }), f.a);
    await undo(done);
    expect(f.log).toEqual(['sleep 20', 'sleep null']);
  });

  it('answers are said, not run', async () => {
    const f = fake();
    const r = run({ intent: intent({ action: 'question', question: 'year' }) });
    r.answer = 'It’s from 2010';
    const done = await execute(r, f.a);
    expect(done).toEqual({ say: 'It’s from 2010' });
    expect(f.log).toEqual([]);
  });

  it('sends play, pause and resume to another device, each with an undo', async () => {
    const f = fake();
    const desk = { kind: 'device', id: 'dev-1', label: 'Desktop' } as VoiceResolved['device'];
    const played = await execute(
      run({ intent: intent({ action: 'play_on_device' }), device: desk }),
      f.a,
    );
    expect(f.log).toEqual(['remotePlayOn dev-1']);
    f.state.status = 'paused';
    await undo(played);
    expect(f.log).toEqual(['remotePlayOn dev-1', 'remotePause dev-1', 'toggle playing']);

    f.log.length = 0;
    const paused = await execute(
      run({ intent: intent({ action: 'pause_device' }), device: desk }),
      f.a,
    );
    await undo(paused);
    const resumed = await execute(
      run({ intent: intent({ action: 'resume_device' }), device: desk }),
      f.a,
    );
    await undo(resumed);
    expect(f.log).toEqual([
      'remotePause dev-1',
      'remoteResume dev-1',
      'remoteResume dev-1',
      'remotePause dev-1',
    ]);
    const none = await execute(run({ intent: intent({ action: 'pause_device' }) }), f.a);
    expect(none.say).toBe('Pause which device?');
  });
});
