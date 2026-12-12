import { describe, expect, it } from 'vitest';
import type { VoiceChoice } from '../types';
import { askWhich, matchChoice, reply } from './choose';

const opts: VoiceChoice[] = [
  { kind: 'album', id: '1', label: 'Back In Black', detail: 'AC/DC · 1980 · 10 songs' },
  { kind: 'track', id: '2', label: 'Back In Black', detail: 'AC/DC' },
  { kind: 'album', id: '3', label: 'Back to Black', detail: 'Amy Winehouse · 2007 · 10 songs' },
  { kind: 'track', id: '4', label: 'Back To Black', detail: 'Amy Winehouse' },
];
const asked = 'play back in black';
const id = (s: string) => matchChoice(s, opts, asked)?.id ?? null;

describe('spoken answers to "which one?"', () => {
  it('takes the kind, using what was asked to break the tie', () => {
    expect(id('play the album')).toBe('1');
    expect(id('the song')).toBe('2');
  });
  it('takes positions', () => {
    expect(id('the first one')).toBe('1');
    expect(id('second')).toBe('2');
    expect(id('number three')).toBe('3');
    expect(id('the last one')).toBe('4');
    expect(id('two')).toBe('2');
  });
  it('takes names, artists and years', () => {
    expect(id('the Amy Winehouse album')).toBe('3');
    expect(id('the 1980 one')).toBe('1');
    // The Amy Winehouse album and song are equally likely: ask again.
    expect(id('Amy Winehouse')).toBeNull();
  });
  it('gives up when it could be either', () => {
    expect(matchChoice('hmm', opts)).toBeNull();
    expect(matchChoice('the album', opts)).toBeNull();
  });
});

describe('asking', () => {
  it('names only what tells the options apart', () => {
    expect(askWhich(opts.slice(0, 2))).toBe('Which one: the album, or the song?');
    expect(askWhich([opts[0], opts[2]] as VoiceChoice[])).toBe(
      'Which one: Back In Black by AC/DC, or Back to Black by Amy Winehouse?',
    );
  });
  it('replies briefly when it simply worked', () => {
    const undo = async () => undefined;
    expect(reply({ say: 'Playing Back In Black by AC/DC', undo })).toBe(
      'Here’s Back In Black by AC/DC.',
    );
    expect(['Got it.', 'Sure.', 'OK.', 'You got it.']).toContain(reply({ say: 'Paused', undo }));
    expect(reply({ say: 'Nothing is playing' })).toBe('Nothing is playing');
    expect(reply({ say: 'Volume 40%', undo })).toBe('Volume 40%');
  });
});
