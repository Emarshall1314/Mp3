// App-wide UI state. The core is the source of truth for library and playback; this store only
// mirrors what the UI needs to render and remembers navigation.
import { create } from 'zustand';
import type {
  CastStatus,
  EditReport,
  EditStatus,
  LoudnessStatus,
  PlayerState,
  ScanStatus,
  SyncStatus,
} from './types';

export type Route =
  | { name: 'home' }
  | { name: 'recent' }
  | { name: 'artists' }
  | { name: 'artist'; artist: string }
  | { name: 'albums' }
  | { name: 'album'; id: number }
  | { name: 'songs' }
  | { name: 'search'; query: string }
  | { name: 'folders' }
  | { name: 'sound' }
  | { name: 'settings'; section?: SettingsSection }
  | { name: 'sync' }
  | { name: 'trash' }
  | { name: 'repair' }
  | { name: 'library' }
  | { name: 'mix'; id: string; edition?: number }
  | { name: 'mixes' }
  | { name: 'playlists' }
  | { name: 'playlist'; id: number };

/// A page of Settings; none is the list of them.
export type SettingsSection =
  'appearance' | 'layout' | 'mixes' | 'voice' | 'ai' | 'shortcuts' | 'css' | 'about' | 'style';

export type DockTab = 'queue' | 'lyrics' | 'info' | 'signal' | 'tags';

export interface MenuItem {
  label: string;
  run: () => void;
  /// A choice in a list (Select): ticked when it's the current one.
  checked?: boolean;
}

interface Store {
  route: Route;
  back: Route[];
  forward: Route[];
  navigate: (r: Route) => void;
  goBack: () => void;
  /// Where the playing music was started from, and the pages behind it then.
  playedFrom: { route: Route; back: Route[] } | null;
  /// Notes the current page as where music started (or the album, if one was played from a
  /// grid or shelf, with the current page behind it).
  notePlaySource: (album?: number) => void;
  /// Goes back to where the music came from, with the history it had then.
  goToPlaySource: () => void;
  goForward: () => void;

  player: PlayerState | null;
  setPlayer: (p: PlayerState) => void;
  /// The playing position, kept apart from `player`: it changes four times a second, and only
  /// what shows it (progress bars, lyrics) should redraw that often.
  position: { trackId: number | null; ms: number };
  setPosition: (trackId: number, positionMs: number) => void;

  scan: ScanStatus;
  setScan: (s: Partial<ScanStatus>) => void;
  /// Bumped when the catalogue changes so views refetch.
  libraryVersion: number;
  libraryChanged: () => void;
  /// Bumped when auto-mix editions change.
  mixesVersion: number;
  mixesChanged: () => void;

  /// The dock's open tab (queue, lyrics, info, signal path), or closed.
  dock: DockTab | null;
  /// Opens the dock on `tab`, or closes it when it already shows that tab.
  toggleDock: (tab: DockTab) => void;
  setDock: (tab: DockTab | null) => void;
  toggleQueue: () => void;

  /// The full-screen Now Playing view, and which side panel it shows.
  nowPlaying: boolean;
  setNowPlaying: (open: boolean, fromLeft?: boolean) => void;
  /// Now Playing is coming in from the left under a finger (a swipe on a tab's page), so it
  /// starts off-screen instead of with its usual entrance.
  nowPlayingFromLeft: boolean;
  nowPlayingPanel: 'lyrics' | 'queue' | null;
  setNowPlayingPanel: (p: 'lyrics' | 'queue' | null) => void;

  loudness: LoudnessStatus | null;
  setLoudness: (s: LoudnessStatus) => void;
  sync: SyncStatus | null;
  setSync: (s: SyncStatus) => void;
  /// Cast devices found, and the one playing (null until casting is first looked at).
  cast: CastStatus | null;
  setCast: (s: CastStatus) => void;
  /// Bumped when output or sound settings change elsewhere (the output menu).
  settingsVersion: number;
  settingsChanged: () => void;

  menu: { x: number; y: number; items: MenuItem[] } | null;
  openMenu: (x: number, y: number, items: MenuItem[]) => void;
  /// Where the last menu opened, for a menu that follows from it (Add to Playlist…).
  menuAt: { x: number; y: number };
  /// A question needing a line of text (a playlist's name), shown as a small dialog.
  prompt: {
    title: string;
    value: string;
    confirm: string;
    run: (value: string) => void;
    /// Tells one question from the next.
    serial: number;
  } | null;
  askText: (title: string, value: string, confirm: string, run: (value: string) => void) => void;
  closePrompt: () => void;
  /// Bumped when playlists change, so pages showing them reload.
  playlistsVersion: number;
  playlistsChanged: () => void;
  closeMenu: () => void;

  toast: { message: string; action?: MenuItem } | null;
  /// A short message at the bottom; `action` adds a button (Undo).
  showToast: (msg: string, action?: MenuItem) => void;

  /// The Song Info editor, for these tracks.
  songInfo: number[] | null;
  openSongInfo: (ids: number[]) => void;
  closeSongInfo: () => void;
  /// The artist picture chooser, for these artists.
  artistPicture: string[] | null;
  openArtistPicture: (names: string[]) => void;
  closeArtistPicture: () => void;
  /// Tag writing in progress, and the last finished batch with failures (shown until dismissed).
  edit: EditStatus | null;
  setEdit: (s: EditStatus) => void;
  editFailures: EditReport | null;
  setEditFailures: (r: EditReport | null) => void;
}

export const useStore = create<Store>((set, get) => ({
  route: { name: 'home' },
  back: [],
  forward: [],
  navigate: (r) => {
    const cur = get().route;
    if (JSON.stringify(cur) === JSON.stringify(r)) return;
    set({ route: r, back: [...get().back, cur].slice(-50), forward: [] });
  },
  playedFrom: null,
  notePlaySource: (album) => {
    const { route, back } = get();
    if (album !== undefined && !(route.name === 'album' && route.id === album))
      set({
        playedFrom: { route: { name: 'album', id: album }, back: [...back, route].slice(-50) },
      });
    else set({ playedFrom: { route, back } });
  },
  goToPlaySource: () => {
    const from = get().playedFrom;
    if (!from) return;
    const { route } = get();
    if (JSON.stringify(route) === JSON.stringify(from.route)) return;
    set({ route: from.route, back: from.back, forward: [] });
  },
  goBack: () => {
    const back = get().back;
    const prev = back.at(-1);
    if (!prev) return;
    set({ route: prev, back: back.slice(0, -1), forward: [get().route, ...get().forward] });
  },
  goForward: () => {
    const [next, ...rest] = get().forward;
    if (!next) return;
    set({ route: next, forward: rest, back: [...get().back, get().route] });
  },

  player: null,
  setPlayer: (p) => set({ player: p, position: { trackId: p.trackId, ms: p.positionMs } }),
  position: { trackId: null, ms: 0 },
  setPosition: (trackId, positionMs) => {
    if (get().player?.trackId === trackId) set({ position: { trackId, ms: positionMs } });
  },

  scan: { running: false, progress: null, lastReport: null },
  setScan: (s) => set({ scan: { ...get().scan, ...s } }),
  libraryVersion: 0,
  libraryChanged: () => set({ libraryVersion: get().libraryVersion + 1 }),
  mixesVersion: 0,
  mixesChanged: () => set({ mixesVersion: get().mixesVersion + 1 }),

  dock: null,
  toggleDock: (tab) => set({ dock: get().dock === tab ? null : tab }),
  setDock: (dock) => set({ dock }),
  toggleQueue: () => get().toggleDock('queue'),

  nowPlaying: false,
  // Now Playing always opens on the artwork; lyrics and the queue are a tap away.
  setNowPlaying: (open, fromLeft = false) =>
    set(
      open
        ? { nowPlaying: true, nowPlayingFromLeft: fromLeft, nowPlayingPanel: null }
        : { nowPlaying: false, nowPlayingFromLeft: false },
    ),
  nowPlayingFromLeft: false,
  nowPlayingPanel: null,
  setNowPlayingPanel: (p) => set({ nowPlayingPanel: p }),

  loudness: null,
  setLoudness: (s) => set({ loudness: s }),
  sync: null,
  setSync: (s) => set({ sync: s }),
  cast: null,
  setCast: (s) => set({ cast: s }),
  settingsVersion: 0,
  settingsChanged: () => set({ settingsVersion: get().settingsVersion + 1 }),

  menu: null,
  openMenu: (x, y, items) => set({ menu: { x, y, items }, menuAt: { x, y } }),
  menuAt: { x: 0, y: 0 },
  prompt: null,
  askText: (title, value, confirm, run) =>
    set((s) => ({ prompt: { title, value, confirm, run, serial: (s.prompt?.serial ?? 0) + 1 } })),
  closePrompt: () => set({ prompt: null }),
  playlistsVersion: 0,
  playlistsChanged: () => set((s) => ({ playlistsVersion: s.playlistsVersion + 1 })),
  closeMenu: () => set({ menu: null }),

  toast: null,
  showToast: (message, action) => {
    const toast = { message, action };
    set({ toast });
    setTimeout(
      () => {
        if (get().toast === toast) set({ toast: null });
      },
      action ? 8000 : 4000,
    );
  },

  songInfo: null,
  openSongInfo: (ids) => set({ songInfo: ids.length ? ids : null, menu: null }),
  closeSongInfo: () => set({ songInfo: null }),
  artistPicture: null,
  openArtistPicture: (names) => set({ artistPicture: names.length ? names : null, menu: null }),
  closeArtistPicture: () => set({ artistPicture: null }),
  edit: null,
  setEdit: (edit) => set({ edit }),
  editFailures: null,
  setEditFailures: (editFailures) => set({ editFailures }),
}));

/// Runs a core call; failures surface as a toast instead of vanishing.
export function attempt<T>(p: Promise<T>): Promise<T | undefined> {
  return p.catch((e: unknown) => {
    useStore.getState().showToast(String(e));
    return undefined;
  });
}
