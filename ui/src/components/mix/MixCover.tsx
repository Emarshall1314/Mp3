import type { CSSProperties } from 'react';
import type { EditionSummary, MixGroup } from '../../types';
import { Artwork } from '../Artwork';

/// The look a mix's cover takes, from what the mix is.
export type CoverStyle =
  | 'dawn' // mornings: a sunrise of warm light, the covers rising like the sun
  | 'night' // late at night: deep blue, stars, covers glowing like lit windows
  | 'dusk' // winding down: a slow violet sunset, covers sinking
  | 'pulse' // tempo and energy: covers cut into a beat of bars
  | 'tint' // a colour mix: a flat field of that colour, covers set in it
  | 'thread' // a shared label, producer or place: a tidy 2×2 of its records
  | 'timeline' // a career: covers along a line, first year to last
  | 'memory' // from your history: covers as snapshots on a date
  | 'crate'; // rediscover: covers flipped up out of a record crate

const BY_ID: Record<string, CoverStyle> = {
  mornings: 'dawn',
  'late-night': 'night',
  'wind-down': 'dusk',
  'steady-tempo': 'pulse',
  'colour-mix': 'tint',
  'common-thread': 'thread',
  'career-retrospective': 'timeline',
};

const BY_GROUP: Record<MixGroup, CoverStyle> = {
  timeOfDay: 'dusk',
  tempoEnergy: 'pulse',
  theme: 'thread',
  history: 'memory',
  rediscover: 'crate',
};

export function coverStyle(mixId: string, group: MixGroup): CoverStyle {
  return BY_ID[mixId] ?? BY_GROUP[group];
}

/// A short word or two for the cover, from the edition: its years, its BPM, its date.
function stamp(style: CoverStyle, e: EditionSummary): string | null {
  if (style === 'timeline') return e.header;
  if (style === 'pulse') return e.subtitle.match(/\d+\s*[–-]\s*\d+\s*BPM/)?.[0] ?? null;
  // A memory is stamped with the time it's from, when its subtitle names a year.
  if (style === 'memory') return /\b(19|20)\d\d\b/.test(e.subtitle) ? e.subtitle : null;
  return null;
}

/// A mix's cover, made from its own records and shaped by the kind of mix it is, so a glance
/// says what's inside. Flat shapes and gradients only, no live blur: cheap on phones.
export function MixCover({
  mixId,
  group,
  e,
  size,
  title = true,
}: {
  mixId: string;
  group: MixGroup;
  e: EditionSummary;
  size: number;
  title?: boolean;
}) {
  const style = coverStyle(mixId, group);
  const art = e.art.length ? e.art : [null];
  const pick = (i: number) => art[i % art.length] ?? null;
  const n = style === 'timeline' ? Math.min(4, art.length) : style === 'thread' ? 4 : 3;
  const s = stamp(style, e);
  // "Career retrospective: Mira Vale" → "Mira Vale": the cover names what it's about.
  const name = e.title.includes(': ') ? e.title.slice(e.title.indexOf(': ') + 2) : e.title;
  return (
    <div
      className="mix-cover-x"
      data-style={style}
      style={e.tint ? ({ '--cover-tint': e.tint } as CSSProperties) : undefined}
      aria-hidden
    >
      <span className="mxc-field" />
      <span className="mxc-art">
        {Array.from({ length: n }, (_, i) => (
          <span key={i} className={`mxc-rec r${i}`}>
            <Artwork hash={pick(i)} size={Math.round(size * 0.55)} alt="" />
          </span>
        ))}
      </span>
      {s && <span className="mxc-stamp tabular">{s}</span>}
      {title && <span className="mxc-title">{name}</span>}
    </div>
  );
}
