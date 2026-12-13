import { type ReactNode, useEffect, useState } from 'react';
import { Disc3, Heart, ListMusic, Play, Plus, Sparkles } from 'lucide-react';
import { previewTheme } from '../hooks/useAppearance';
import { BUILT_IN_THEMES } from '../theme/look';
import { Artwork } from '../components/Artwork';
import { Slider } from '../components/Slider';
import { ArtworkTile } from '../components/ui/ArtworkTile';
import { Button } from '../components/ui/Button';
import { Card } from '../components/ui/Card';
import { Chip } from '../components/ui/Chip';
import { EmptyState } from '../components/ui/EmptyState';
import { IconButton } from '../components/ui/IconButton';
import { Segmented } from '../components/ui/Segmented';
import { type Mood, StatTile } from '../components/ui/StatTile';

// The style guide: every design token and shared component, in Aurora or Night. A reference
// for building screens (see .claude/skills/ui-style/tokens.md). Nothing here is saved: the
// theme switch is a preview that ends when you leave the page.

const COLOURS = [
  'color-bg',
  'color-surface',
  'color-surface-glass',
  'color-surface-solid',
  'color-surface-raised',
  'color-glass-edge',
  'color-text',
  'color-text-secondary',
  'color-accent',
  'color-accent-text',
  'color-accent-soft',
  'color-separator',
  'color-hover',
  'color-selected',
  'color-badge',
  'color-placeholder',
  'color-danger',
  'color-success',
  'color-warning',
  'color-scrim',
  'color-on-art',
  'color-knob',
];

const MOODS: Mood[] = ['focus', 'calm', 'stress', 'distraction', 'sunny'];

const GRADIENTS = ['background-gradient', 'gradient-accent'];

const TYPE: [string, string][] = [
  ['font-size-900', 'Hero letter'],
  ['font-size-700', 'Display: greetings, big moments'],
  ['font-size-500', 'Title: screen titles'],
  ['font-size-400', 'Large'],
  ['font-size-300', 'Heading: sections'],
  ['font-size-200', 'Body: song titles, default text'],
  ['font-size-100', 'Label: buttons, chips, tabs'],
  ['font-size-75', 'Caption: metadata, times'],
];

const SPACES = [
  'space-1',
  'space-2',
  'space-3',
  'space-4',
  'space-5',
  'space-6',
  'space-8',
  'space-12',
];

const RADII = ['radius-s', 'radius-m', 'radius-l', 'radius-xl', 'radius-pill'];

const SHADOWS = [
  'shadow-soft',
  'shadow-float',
  'shadow-artwork',
  'shadow-menu',
  'shadow-control',
  'shadow-knob',
];

const MOTION = [
  'duration-fast',
  'duration-normal',
  'duration-slow',
  'duration-ambient',
  'ease-standard',
  'press-scale',
];

type Preview = 'aurora' | 'night';

const v = (name: string) => `var(--${name})`;

export function StyleGuideView() {
  const [preview, setPreview] = useState<Preview>('aurora');
  const [slider, setSlider] = useState(0.4);
  const [chips, setChips] = useState<Set<Mood>>(new Set(['calm']));
  useEffect(() => {
    previewTheme(BUILT_IN_THEMES.find((t) => t.id === preview) ?? null);
  }, [preview]);
  useEffect(() => () => previewTheme(null), []);

  return (
    <section className="view scroll style-guide">
      <header className="view-header">
        <h1>Style guide</h1>
        <Segmented<Preview>
          label="Theme"
          value={preview}
          options={[
            { value: 'aurora', label: 'Aurora' },
            { value: 'night', label: 'Night' },
          ]}
          onChange={setPreview}
        />
      </header>

      <Group title="Colours">
        <div className="sg-grid">
          {COLOURS.map((c) => (
            <Swatch key={c} name={c} background={v(c)} />
          ))}
        </div>
      </Group>

      <Group title="Mood colours">
        <div className="sg-grid">
          {MOODS.map((m) => (
            <Swatch key={m} name={`color-mood-${m}`} background={v(`color-mood-${m}`)} />
          ))}
        </div>
      </Group>

      <Group title="Gradients">
        <div className="sg-grid wide">
          {GRADIENTS.map((g) => (
            <Swatch key={g} name={g} background={v(g)} />
          ))}
        </div>
      </Group>

      <Group title="Type">
        <Card>
          {TYPE.map(([size, use]) => (
            <div key={size} className="sg-type">
              <span style={{ fontSize: v(size) }}>Good morning, Ely</span>
              <code>
                --{size} · {use}
              </code>
            </div>
          ))}
          <div className="sg-type">
            <span>
              Weights: <span className="sg-w-regular">regular</span>,{' '}
              <span className="sg-w-medium">medium</span>,{' '}
              <span className="sg-w-semibold">semibold</span>,{' '}
              <span className="sg-w-bold">bold</span>
            </span>
            <code>--font-weight-*</code>
          </div>
          <div className="sg-type">
            <span className="tabular">1:16 · 2:16 · 11:11</span>
            <code>.tabular: times and durations</code>
          </div>
        </Card>
      </Group>

      <Group title="Spacing">
        <Card>
          {SPACES.map((s) => (
            <div key={s} className="sg-row">
              <span className="sg-space" style={{ width: v(s) }} />
              <code>--{s}</code>
            </div>
          ))}
        </Card>
      </Group>

      <Group title="Corners">
        <div className="sg-grid">
          {RADII.map((r) => (
            <div key={r} className="sg-item">
              <span className="sg-shape" style={{ borderRadius: v(r) }} />
              <code>--{r}</code>
            </div>
          ))}
        </div>
      </Group>

      <Group title="Shadows">
        <div className="sg-grid">
          {SHADOWS.map((s) => (
            <div key={s} className="sg-item">
              <span className="sg-shape sg-raised" style={{ boxShadow: v(s) }} />
              <code>--{s}</code>
            </div>
          ))}
        </div>
      </Group>

      <Group title="Glass, blur and grain">
        <div className="sg-glass">
          <Card>
            <strong>Frosted card</strong>
            <p className="muted">--color-surface-glass, --blur-glass, --color-glass-edge</p>
          </Card>
          <Card solid>
            <strong>Solid card</strong>
            <p className="muted">--color-surface-solid, for text-heavy areas</p>
          </Card>
        </div>
      </Group>

      <Group title="Motion">
        <Card>
          {MOTION.map((m) => (
            <div key={m} className="sg-row">
              <code>--{m}</code>
            </div>
          ))}
          <p className="muted">Reduce motion turns durations to zero and stops ambient drift.</p>
        </Card>
      </Group>

      <Group title="Buttons">
        <div className="sg-flow">
          <Button variant="primary" icon={<Play size={16} aria-hidden />}>
            Play
          </Button>
          <Button icon={<Plus size={16} aria-hidden />}>Add to playlist</Button>
          <Button variant="quiet">See all</Button>
          <Button variant="primary" loading>
            Saving
          </Button>
          <Button disabled>Not available</Button>
        </div>
        <p className="muted">One primary button per screen.</p>
      </Group>

      <Group title="Icon buttons">
        <div className="sg-flow">
          <IconButton label="Favourite">
            <Heart size={20} />
          </IconButton>
          <IconButton label="Queue" chip>
            <ListMusic size={20} />
          </IconButton>
          <IconButton label="Mixes" chip active>
            <Sparkles size={20} />
          </IconButton>
          <IconButton label="Not available" chip disabled>
            <Disc3 size={20} />
          </IconButton>
        </div>
      </Group>

      <Group title="Chips">
        <div className="sg-flow">
          {MOODS.map((m) => (
            <Chip
              key={m}
              selected={chips.has(m)}
              onClick={() =>
                setChips((s) => {
                  const next = new Set(s);
                  if (!next.delete(m)) next.add(m);
                  return next;
                })
              }
            >
              {m[0]?.toUpperCase() + m.slice(1)}
            </Chip>
          ))}
        </div>
      </Group>

      <Group title="Segmented control">
        <Segmented<Preview>
          label="Example"
          value={preview}
          options={[
            { value: 'aurora', label: 'Aurora' },
            { value: 'night', label: 'Night' },
          ]}
          onChange={setPreview}
        />
      </Group>

      <Group title="Slider">
        <Card className="sg-slider">
          <Slider
            value={slider}
            label="Example"
            step={0.05}
            onInput={setSlider}
            onCommit={setSlider}
          />
        </Card>
      </Group>

      <Group title="Artwork">
        <div className="sg-flow">
          {['Glass Gardens', 'Night Swim', 'Paper Moons', 'Slow Tides', 'Blue Hour'].map((a) => (
            <Artwork key={a} hash={null} size={96} alt={a} />
          ))}
        </div>
        <p className="muted">With no artwork, each album gets one of five grainy gradients.</p>
      </Group>

      <Group title="Artwork tiles">
        <div className="sg-flow">
          <ArtworkTile
            hash={null}
            title="Calm"
            subtitle="24 songs"
            size={180}
            action={
              <IconButton label="Play Calm" active>
                <Play size={18} />
              </IconButton>
            }
          />
          <ArtworkTile hash={null} title="Late night" subtitle="12 songs" size={180} />
        </div>
      </Group>

      <Group title="Stat tiles">
        <div className="sg-stats">
          <StatTile value="4,210" label="Songs" icon={<Disc3 size={18} />} mood="stress" />
          <StatTile value="312" label="Albums" icon={<ListMusic size={18} />} mood="distraction" />
          <StatTile value="18 h" label="This week" icon={<Sparkles size={18} />} mood="calm" />
        </div>
      </Group>

      <Group title="Empty state">
        <Card>
          <EmptyState
            title="No playlists yet"
            action={<Button variant="primary">New playlist</Button>}
          >
            Make one from any song’s menu, or start an empty one here.
          </EmptyState>
        </Card>
      </Group>
    </section>
  );
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="sg-group">
      <h2>{title}</h2>
      {children}
    </section>
  );
}

function Swatch({ name, background }: { name: string; background: string }) {
  return (
    <div className="sg-item">
      <span className="sg-swatch" style={{ background }} />
      <code>--{name}</code>
    </div>
  );
}
