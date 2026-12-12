// The spoken side of the conversation: asking "which one?" in words, understanding the answer
// ("the album", "the second one", "the Amy Winehouse one"), and the short spoken replies.
import type { VoiceChoice, VoiceKind } from '../types';
import type { Done } from './execute';

const KIND_WORDS: [RegExp, VoiceKind][] = [
  [/\b(album|record|lp)\b/, 'album'],
  [/\b(song|track|single|tune)\b/, 'track'],
  [/\b(artist|band|singer|group)\b/, 'artist'],
  [/\bplaylist\b/, 'playlist'],
  [/\bmix\b/, 'mix'],
  [/\bgenre\b/, 'genre'],
];

const KIND_NAMES: Partial<Record<VoiceKind, string>> = {
  album: 'album',
  track: 'song',
  artist: 'artist',
  playlist: 'playlist',
  mix: 'mix',
  genre: 'genre',
  decade: 'decade',
  mood: 'mood',
  device: 'device',
};

const ORDINALS: [RegExp, number][] = [
  [/\b(first|1st)\b/, 0],
  [/\b(second|2nd)\b/, 1],
  [/\b(third|3rd)\b/, 2],
  [/\b(fourth|4th)\b/, 3],
  [/\b(fifth|5th)\b/, 4],
];

const NUMBERS: Record<string, number> = { one: 0, two: 1, three: 2, four: 3, five: 4 };

const FILLER = new Set(
  'the a an by one please play that this it of from with version just yeah yes um uh i want'.split(
    ' ',
  ),
);

function words(s: string): string[] {
  return s
    .toLowerCase()
    .replace(/&/g, ' and ')
    .replace(/[^\p{L}\p{N}\s]/gu, ' ')
    .split(/\s+/)
    .filter(Boolean);
}

function artistOf(c: VoiceChoice): string {
  return (c.detail ?? '').split(' · ')[0]?.trim() ?? '';
}

/// How much of `target` the words cover (0–1).
function cover(said: string[], target: string): number {
  const t = words(target).filter((w) => !FILLER.has(w));
  if (!t.length) return 0;
  const set = new Set(said);
  return t.filter((w) => set.has(w)).length / t.length;
}

/// Which option a spoken answer means, or null when it could be more than one (or none).
/// `asked` is what was said first ("play back in black"), used to break a tie.
export function matchChoice(
  answer: string,
  options: VoiceChoice[],
  asked = '',
): VoiceChoice | null {
  if (!options.length) return null;
  const text = ` ${words(answer).join(' ')} `;
  // "the first one", "number two", "the last one"
  if (/\blast\b/.test(text)) return options[options.length - 1] ?? null;
  for (const [re, i] of ORDINALS) if (re.test(text)) return options[i] ?? null;
  const num = /\b(?:number|option)\s+(one|two|three|four|five|\d)\b/.exec(text);
  const bare = /^\s*(one|two|three|four|five)\s*$/.exec(text);
  const n = num?.[1] ?? bare?.[1];
  if (n) return options[NUMBERS[n] ?? Number(n) - 1] ?? null;

  let pool = options;
  for (const [re, kind] of KIND_WORDS) {
    if (re.test(text)) {
      const ofKind = pool.filter((o) => o.kind === kind);
      if (ofKind.length) pool = ofKind;
    }
  }
  const said = words(answer).filter((w) => !FILLER.has(w));
  if (said.length) {
    const scored = pool.map((o) => ({
      o,
      s:
        cover(said, o.label) +
        cover(said, artistOf(o)) +
        (said.some((w) => /^\d{4}$/.test(w) && (o.detail ?? '').includes(w)) ? 1 : 0),
    }));
    const best = Math.max(...scored.map((x) => x.s));
    if (best > 0) pool = scored.filter((x) => x.s === best).map((x) => x.o);
  }
  if (pool.length === 1) return pool[0] ?? null;
  if (pool.length === options.length && !said.length) return null;
  // Still more than one: the one closest to what was asked for in the first place.
  const first = words(asked);
  const close = pool.map((o) => ({ o, s: cover(first, o.label) }));
  const top = Math.max(...close.map((x) => x.s));
  const winners = close.filter((x) => x.s === top);
  return top > 0 && winners.length === 1 ? (winners[0]?.o ?? null) : null;
}

/// Whether something heard while the question was being read out is just the question itself
/// coming back through the microphone: "which one…", a run of its own words, "… or the song".
export function isEcho(heard: string, prompt: string): boolean {
  const h = words(heard);
  if (!h.length) return true;
  if (h.includes('which') || h.includes('or')) return true;
  const p = words(prompt);
  if (h.length < 3) return false;
  // Its words, in its order, somewhere in the question.
  for (let i = 0; i + h.length <= p.length; i++) if (h.every((w, j) => p[i + j] === w)) return true;
  return false;
}

/// A request with nothing after "play" ("play…" cut short): with music already on, ask what.
export function bareplay(heard: string): boolean {
  return /^(play|put on|listen to|play something|play some music|play music|play me)$/.test(
    words(heard).join(' '),
  );
}

/// "Which one: the album by AC/DC, or the song by AC/DC?" Names only what tells them apart.
export function askWhich(options: VoiceChoice[]): string {
  const shown = options.slice(0, 4);
  if (shown.length < 2) return 'Which one?';
  const same = (f: (c: VoiceChoice) => string) =>
    new Set(shown.map((c) => f(c).toLowerCase())).size === 1;
  const sameKind = same((c) => c.kind);
  const sameLabel = same((c) => c.label);
  const sameArtist = same(artistOf);
  const parts = shown.map((c) => {
    const bits: string[] = [];
    if (!sameKind || (sameLabel && sameArtist)) bits.push(`the ${KIND_NAMES[c.kind] ?? 'one'}`);
    if (!sameLabel) bits.push(c.label);
    if (!sameArtist && artistOf(c)) bits.push(`by ${artistOf(c)}`);
    if (!bits.length) bits.push(c.label);
    return bits.join(' ');
  });
  const list =
    parts.length === 2
      ? `${parts[0]}, or ${parts[1]}`
      : `${parts.slice(0, -1).join(', ')}, or ${parts[parts.length - 1]}`;
  return `Which one: ${list}?`;
}

const ACKS = ['Got it.', 'Sure.', 'OK.', 'You got it.'];
let ackTurn = 0;

/// What to say once a command has run, the way a person would: "Here's Kind of Blue" when
/// something starts playing, a brief "Got it" when it simply worked, otherwise the thing worth
/// hearing ("Volume 40%", "Nothing is playing").
export function reply(done: Done): string {
  const playing = /^Playing (.+)$/.exec(done.say);
  if (done.undo && playing?.[1] && playing[1].length < 60) return `Here’s ${playing[1]}.`;
  if (done.undo && !/^volume|^muted/i.test(done.say)) {
    ackTurn += 1;
    return ACKS[ackTurn % ACKS.length] ?? 'OK.';
  }
  return done.say || 'OK.';
}
