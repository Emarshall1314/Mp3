import {
  Clock,
  Disc3,
  FolderSync,
  House,
  Library,
  ListMusic,
  Mic2,
  Music2,
  Search,
  Settings,
} from 'lucide-react';
import { useLook } from '../../hooks/useAppearance';
import { useStore } from '../../store';
import { TAB_LABELS, type TabId } from '../../theme/layout';
import { go, tabOf } from '../PhoneTabBar';

const ICONS: Record<TabId, typeof House> = {
  home: House,
  library: Library,
  search: Search,
  albums: Disc3,
  artists: Mic2,
  songs: Music2,
  playlists: ListMusic,
  recent: Clock,
  sync: FolderSync,
  settings: Settings,
};

/// The phone's tabs: one full-width bar fixed to the bottom, big buttons with an icon and a
/// name, the current one filled.
export function PhoneNav() {
  const tabs = useLook((s) => s.look.layout.phoneTabs);
  const route = useStore((s) => s.route);
  const current = tabOf(route, tabs);
  return (
    <nav className="p-tabs" aria-label="Tabs">
      {tabs.map((t) => {
        const Icon = ICONS[t];
        const on = t === current;
        return (
          <button
            key={t}
            className="p-tab"
            aria-current={on ? 'page' : undefined}
            onClick={() => go(t, current, route)}
          >
            <Icon size={24} strokeWidth={on ? 2.4 : 2} aria-hidden />
            <span>{TAB_LABELS[t]}</span>
          </button>
        );
      })}
    </nav>
  );
}
