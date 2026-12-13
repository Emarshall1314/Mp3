import { useEffect, useState } from 'react';
import {
  ChevronRight,
  Code2,
  FolderOpen,
  FolderSync,
  Info,
  Keyboard,
  BrainCircuit,
  Mic,
  LayoutTemplate,
  Palette,
  SlidersHorizontal,
  Sparkles,
  Trash2,
  Wrench,
} from 'lucide-react';
import { AppearanceSettings } from '../components/AppearanceSettings';
import { LayoutSettings } from '../components/LayoutSettings';
import { MixesSettings } from '../components/MixesSettings';
import { AiSettings } from '../components/AiSettings';
import { VoiceSettings } from '../components/VoiceSettings';
import { GlobalShortcutSettings, ShortcutSettings } from '../components/ShortcutSettings';
import { CustomCssSettings } from '../components/CustomCssSettings';
import { StyleGuideView } from './StyleGuideView';
import { api, isAndroid } from '../api';
import { type Route, type SettingsSection, useStore } from '../store';
import type { BuildInfo } from '../types';
import type { Mood } from '../components/ui/StatTile';

interface Entry {
  label: string;
  /// A short line under the label.
  detail: string;
  icon: typeof Palette;
  /// The mood colour of the icon's chip.
  tint: Mood | 'neutral';
  to: Route;
}

const TITLES: Record<SettingsSection, string> = {
  appearance: 'Appearance',
  layout: 'Layout',
  mixes: 'Mixes',
  voice: 'Voice',
  ai: 'AI',
  shortcuts: 'Keyboard',
  css: 'Custom CSS',
  about: 'About',
  style: 'Style guide',
};

function entries(): Entry[][] {
  const look: Entry[] = [
    {
      label: 'Appearance',
      detail: 'Theme, accent, glass, text',
      icon: Palette,
      tint: 'stress',
      to: { name: 'settings', section: 'appearance' },
    },
    {
      label: 'Layout',
      detail: 'Tabs, player, Home shelves',
      icon: LayoutTemplate,
      tint: 'calm',
      to: { name: 'settings', section: 'layout' },
    },
    {
      label: 'Mixes',
      detail: 'Which mixes, their times, what’s kept out, history',
      icon: Sparkles,
      tint: 'stress',
      to: { name: 'settings', section: 'mixes' },
    },
    {
      label: 'Voice',
      detail: 'Spoken replies, other names for things',
      icon: Mic,
      tint: 'sunny',
      to: { name: 'settings', section: 'voice' },
    },
    {
      label: 'AI',
      detail: 'Optional models for voice and repair, keys, budget, log',
      icon: BrainCircuit,
      tint: 'calm',
      to: { name: 'settings', section: 'ai' },
    },
  ];
  if (!isAndroid)
    look.push(
      {
        label: 'Keyboard',
        detail: 'Shortcuts in the app and system-wide',
        icon: Keyboard,
        tint: 'neutral',
        to: { name: 'settings', section: 'shortcuts' },
      },
      {
        label: 'Custom CSS',
        detail: 'Your own styles over the theme',
        icon: Code2,
        tint: 'focus',
        to: { name: 'settings', section: 'css' },
      },
    );
  return [
    look,
    [
      {
        label: 'Sound',
        detail: 'Output, EQ, ReplayGain, crossfade',
        icon: SlidersHorizontal,
        tint: 'distraction',
        to: { name: 'sound' },
      },
      {
        label: 'Music folders',
        detail: 'Where your music is',
        icon: FolderOpen,
        tint: 'sunny',
        to: { name: 'folders' },
      },
      {
        label: 'Sync',
        detail: 'Other devices',
        icon: FolderSync,
        tint: 'focus',
        to: { name: 'sync' },
      },
      {
        label: 'Library Repair',
        detail: 'Fix tags: broken characters, album artists, split albums',
        icon: Wrench,
        tint: 'calm',
        to: { name: 'repair' },
      },
      {
        label: 'Trash',
        detail: 'Songs kept for 30 days',
        icon: Trash2,
        tint: 'neutral',
        to: { name: 'trash' },
      },
    ],
    [
      {
        label: 'About',
        detail: 'Version',
        icon: Info,
        tint: 'calm',
        to: { name: 'settings', section: 'about' },
      },
      {
        label: 'Style guide',
        detail: 'Every colour, size and component in the app',
        icon: Palette,
        tint: 'calm',
        to: { name: 'settings', section: 'style' },
      },
    ],
  ];
}

/// Settings, as on an iPhone: a list of sections in rounded groups, each opening its own page
/// (with a back button and swipe back). Settings that only apply to the desktop or the phone
/// show only there.
export function SettingsView({ section }: { section?: SettingsSection }) {
  if (section === 'style') return <StyleGuideView />;
  if (section) {
    return (
      <section className="view scroll settings-page" data-section={section}>
        <header className="view-header">
          <h1>{TITLES[section]}</h1>
        </header>
        {section === 'appearance' && <AppearanceSettings />}
        {section === 'layout' && <LayoutSettings />}
        {section === 'mixes' && <MixesSettings />}
        {section === 'voice' && <VoiceSettings />}
        {section === 'ai' && <AiSettings />}
        {section === 'shortcuts' && (
          <>
            <ShortcutSettings />
            <GlobalShortcutSettings />
          </>
        )}
        {section === 'css' && <CustomCssSettings />}
        {section === 'about' && <About />}
      </section>
    );
  }
  const navigate = useStore.getState().navigate;
  return (
    <section className="view scroll settings-page">
      <header className="view-header">
        <h1>Settings</h1>
      </header>
      {entries().map((group, i) => (
        <ul key={i} className="settings-list">
          {group.map((e) => (
            <li key={e.label}>
              <button className="settings-row" onClick={() => navigate(e.to)}>
                <span className="settings-icon" data-mood={e.tint} aria-hidden>
                  <e.icon size={17} />
                </span>
                <span className="settings-row-text">
                  <span className="title">{e.label}</span>
                  <span className="subtitle">{e.detail}</span>
                </span>
                <ChevronRight size={18} className="chevron" aria-hidden />
              </button>
            </li>
          ))}
        </ul>
      ))}
    </section>
  );
}

function About() {
  const [info, setInfo] = useState<BuildInfo | null>(null);
  useEffect(() => {
    void api.buildInfo().then(setInfo);
  }, []);
  return (
    <div className="settings-group">
      <h2>Cadenza</h2>
      {info && (
        <dl className="about-list">
          <dt>Version</dt>
          <dd>
            {info.version}
            {info.debug ? ' (development build)' : ''}
          </dd>
          <dt>Platform</dt>
          <dd>
            {info.targetOs} · {info.targetArch}
          </dd>
        </dl>
      )}
      <p className="muted small">
        A music player for your own files. Your library, listening and settings stay on your
        devices.
      </p>
    </div>
  );
}
