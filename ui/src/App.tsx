import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { ChevronLeft, ChevronRight, LayoutTemplate } from 'lucide-react';
import { api, onApiEvent, setPlayListener } from './api';
import { attempt, type Route, useStore } from './store';
import { useAppearance, useLook } from './hooks/useAppearance';
import { useCurrentTrack } from './hooks/useCurrentTrack';
import { useGlobalShortcuts } from './hooks/useGlobalShortcuts';
import { presetMenu } from './components/LayoutSettings';
import { handleShortcut } from './shortcuts';
import { PhoneVoiceButton, VoiceSheet } from './voice/VoiceSheet';
import { Sidebar } from './components/Sidebar';
import { PlayerBar } from './components/PlayerBar';
import { Dock } from './components/Dock';
import { ContextMenu } from './components/ContextMenu';
import { NowPlaying } from './components/NowPlaying';
import { EditFailures, SongInfo } from './components/SongInfo';
import { ArtistPicture } from './components/ArtistPicture';
import { AlbumsView } from './views/AlbumsView';
import { AlbumView } from './views/AlbumView';
import { SongsView } from './views/SongsView';
import { ArtistsView } from './views/ArtistsView';
import { SearchView } from './views/SearchView';
import { FoldersView } from './views/FoldersView';
import { HomeView } from './views/HomeView';
import { SoundView } from './views/SoundView';
import { SettingsView } from './views/SettingsView';
import { SyncView } from './views/SyncView';
import { TrashView } from './views/TrashView';
import { RepairView } from './views/RepairView';
import { LibraryView } from './views/LibraryView';
import { MixPage, MixesView } from './views/Mixes';
import { PlaylistsView, PlaylistView } from './views/PlaylistsView';
import { TextPrompt } from './components/TextPrompt';
import { PhonePlayer } from './components/PhonePlayer';
import { isTabTop, PhoneTabBar } from './components/PhoneTabBar';
import { usePhone } from './hooks/usePhone';
import { useLongPress } from './hooks/useLongPress';
import type { TabId } from './theme/layout';
import { useFullGlass, useGlassLight, useGlassTouch, useLiquid } from './hooks/useGlass';
import { useSwipeBack } from './hooks/useSwipeBack';
import { dockAfterScroll, START } from './hooks/dockScroll';
import { useDockPhysics } from './hooks/useDockPhysics';
import { useAndroidBack } from './hooks/useAndroidBack';

function useCoreEvents() {
  useEffect(() => {
    const s = useStore.getState();
    void api.player().then(s.setPlayer);
    void api.scanStatus().then((scan) => s.setScan(scan));
    void api.loudnessStatus().then(s.setLoudness);
    void api.syncStatus().then(s.setSync);
    // Listens record the UTC offset; it changes with daylight saving and travel.
    void api.setUtcOffset();
    const offsetTimer = setInterval(() => void api.setUtcOffset(), 15 * 60_000);
    // Settings that couldn't be read are said, not silently replaced.
    void api.startupProblems().then((problems) => {
      if (problems.length) s.showToast(`Cadenza started with defaults: ${problems.join('; ')}`);
    });
    const unlisten = onApiEvent((e) => {
      const st = useStore.getState();
      switch (e.kind) {
        case 'player':
          if (e.event.type === 'state') {
            const { type: _type, ...state } = e.event;
            st.setPlayer(state);
          } else if (e.event.type === 'position') {
            st.setPosition(e.event.trackId, e.event.positionMs);
          } else if (e.event.type === 'error') {
            st.showToast(`Could not play a track: ${e.event.message}`);
          }
          break;
        case 'scanProgress':
          st.setScan({ running: e.progress.phase !== 'done', progress: e.progress });
          break;
        case 'scanFinished':
          st.setScan({ running: false, lastReport: e.report });
          if (e.report.added > 0) {
            // New albums with something to fix wait in Library Repair's inbox (if turned on).
            void api
              .repairInbox()
              .then((inbox) => {
                const n = inbox.albums.length;
                if (n > 0)
                  st.showToast(`${n} new album${n === 1 ? '' : 's'} to review in Library Repair`, {
                    label: 'Review',
                    run: () => st.navigate({ name: 'repair' }),
                  });
              })
              .catch(() => undefined);
          }
          break;
        case 'remote': {
          // Another device asked: run it through the same calls the UI makes.
          const act = e.action;
          const from = e.from || 'Another device';
          const run = async () => {
            if (act.kind === 'play') {
              await api.playTracks(act.trackIds, act.index, false);
              if (act.positionMs > 0) await api.seek(act.positionMs);
              st.showToast(`Playing from ${from}`);
            } else {
              const now = await api.player();
              const playing = now.status === 'playing';
              if ((act.kind === 'pause') === playing) await api.toggle();
              st.showToast(act.kind === 'pause' ? `Paused by ${from}` : `Resumed by ${from}`);
            }
          };
          void run().catch(() => undefined);
          break;
        }
        case 'libraryChanged':
          st.libraryChanged();
          break;
        case 'mixesChanged':
          st.mixesChanged();
          break;
        case 'editProgress':
          st.setEdit(e.status);
          break;
        case 'editFinished': {
          const { report } = e;
          st.setEdit({ running: false, batch: report.batch, done: 0, total: 0 });
          if (report.failed.length) st.setEditFailures(report);
          if (report.written > 0) {
            const songs = report.written === 1 ? '1 song' : `${report.written} songs`;
            st.showToast(report.cancelled ? `Stopped after ${songs}` : `Saved ${songs}`, {
              label: 'Undo',
              run: () => void attempt(api.undoEdit(report.batch)),
            });
          }
          break;
        }
        case 'loudness':
          st.setLoudness(e.status);
          break;
        case 'sync':
          st.setSync(e.status);
          break;
      }
    });
    return () => {
      clearInterval(offsetTimer);
      void unlisten.then((f) => f());
    };
  }, []);
}

function useShortcuts() {
  useEffect(() => {
    window.addEventListener('keydown', handleShortcut);
    return () => window.removeEventListener('keydown', handleShortcut);
  }, []);
}

function Main() {
  return <Page route={useStore((s) => s.route)} />;
}

/// The page for a route.
function Page({ route }: { route: Route }) {
  switch (route.name) {
    case 'home':
      return <HomeView />;
    case 'recent':
      return <AlbumsView recent />;
    case 'albums':
      return <AlbumsView />;
    case 'album':
      return <AlbumView id={route.id} />;
    case 'songs':
      return <SongsView />;
    case 'artists':
      return <ArtistsView />;
    case 'artist':
      return <ArtistsView selected={route.artist} />;
    case 'search':
      return <SearchView query={route.query} />;
    case 'folders':
      return <FoldersView />;
    case 'sound':
      return <SoundView />;
    case 'settings':
      return <SettingsView section={route.section} />;
    case 'sync':
      return <SyncView />;
    case 'trash':
      return <TrashView />;
    case 'repair':
      return <RepairView />;
    case 'library':
      return <LibraryView />;
    case 'mix':
      return <MixPage id={route.id} edition={route.edition} />;
    case 'mixes':
      return <MixesView />;
    case 'playlists':
      return <PlaylistsView />;
    case 'playlist':
      return <PlaylistView id={route.id} />;
  }
}

function Toast() {
  const toast = useStore((s) => s.toast);
  if (!toast) return null;
  return (
    <div className="toast" role="status">
      <span>{toast.message}</span>
      {toast.action && (
        <button
          className="link toast-action"
          onClick={() => {
            useStore.setState({ toast: null });
            toast.action?.run();
          }}
        >
          {toast.action.label}
        </button>
      )}
    </div>
  );
}

/// The phone: one page at a time, the mini player and the tabs. A page reached from a tab's
/// page has a back button.
function PhoneApp() {
  const route = useStore((s) => s.route);
  const tabs = useLook((s) => s.look.layout.phoneTabs);
  const liquid = useLiquid();
  const playing = useStore((s) => s.player?.trackId != null);
  const searching = liquid && tabs.includes('search') && route.name === 'search';
  // The tilt-following light restyles the page many times a second: only with full glass.
  const full = useFullGlass();
  useGlassLight(liquid && full);
  useGlassTouch(liquid);
  const collapsed = useCollapseOnScroll(liquid, route);
  const app = useRef<HTMLDivElement>(null);
  const dock = useRef<HTMLDivElement>(null);
  const main = useRef<HTMLElement>(null);
  const atTabTop = useCallback(
    () => isTabTop(useStore.getState().route, useLook.getState().look.layout.phoneTabs),
    [],
  );
  useSwipeBack(main, true, atTabTop);
  useDockPhysics(dock, liquid);
  useAndroidBack();
  // Remember where music is started from, for Now Playing's swipe back to it.
  useEffect(() => setPlayListener((album) => useStore.getState().notePlaySource(album)), []);
  // Pages leave room at the bottom for the dock floating over them.
  useLayoutEffect(() => {
    const el = dock.current;
    if (!el) return;
    const fit = () =>
      app.current?.style.setProperty('--dock-height', `${Math.ceil(el.offsetHeight)}px`);
    fit();
    const observer = new ResizeObserver(fit);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  return (
    <div className="app" data-phone="" ref={app}>
      {liquid && <div className="phone-edge" aria-hidden />}
      <main className="main phone-main" ref={main}>
        <PageStack liquid={liquid} tabs={tabs} />
      </main>
      <div
        className="phone-dock"
        ref={dock}
        data-collapsed={collapsed.value || searching || undefined}
        data-searching={searching || undefined}
        data-search={(liquid && tabs.includes('search')) || undefined}
        data-player={playing || undefined}
      >
        <div className="phone-dock-top">
          <PhonePlayer liquid={liquid} />
          <PhoneVoiceButton liquid={liquid} />
        </div>
        <PhoneTabBar
          liquid={liquid}
          collapsed={collapsed.value || searching}
          onExpand={collapsed.expand}
        />
      </div>
      <NowPlaying />
      <ContextMenu />
      <SongInfo />
      <ArtistPicture />
      <EditFailures />
      <Toast />
      <VoiceSheet />
      <TextPrompt />
    </div>
  );
}

/// The phone's pages: the current one, and the one before it kept alive underneath (hidden),
/// so swiping back reveals it already there, scrolled where it was, rather than building it
/// afresh. Keys follow each page's place in the history, so React keeps the same instance as
/// a page moves between current and underneath.
function PageStack({ liquid, tabs }: { liquid: boolean; tabs: TabId[] }) {
  const route = useStore((s) => s.route);
  const back = useStore((s) => s.back);
  const before = back.at(-1);
  const layers: { route: Route; depth: number; under: boolean }[] = [];
  if (before) layers.push({ route: before, depth: back.length - 1, under: true });
  layers.push({ route, depth: back.length, under: false });
  return (
    <>
      {layers.map((l) => (
        <div
          key={`${l.depth}:${JSON.stringify(l.route)}`}
          className="page-layer"
          data-under={l.under || undefined}
          aria-hidden={l.under || undefined}
          inert={l.under || undefined}
        >
          {l.depth > 0 && !isTabTop(l.route, tabs) && (
            <div className="phone-top">
              <button
                className={`icon-button${liquid ? ' glass-button glass-lit' : ''}`}
                aria-label="Back"
                onClick={() => useStore.getState().goBack()}
              >
                <ChevronLeft size={22} />
              </button>
            </div>
          )}
          <Page route={l.route} />
        </div>
      ))}
    </>
  );
}

/// In liquid glass, scrolling a page down shrinks the tab bar (and brings the player alongside
/// it); scrolling up, reaching the top or changing page opens it again, as on an iPhone.
function useCollapseOnScroll(on: boolean, route: unknown) {
  // The page the bar was shrunk on: on any other page it's open.
  const [shrunkOn, setShrunkOn] = useState<unknown>(null);
  const value = on && shrunkOn === route;
  const page = useRef(route);
  const current = useRef(value);
  useLayoutEffect(() => {
    page.current = route;
    current.current = value;
  });
  const change = useCallback((next: boolean) => {
    if (current.current === next) return;
    current.current = next;
    // The dock animates between its two arrangements itself (main.css), so this only flips it.
    setShrunkOn(next ? page.current : null);
  }, []);
  useEffect(() => {
    if (!on) return;
    const last = new WeakMap<EventTarget, number>();
    let travel = START;
    const onScroll = (e: Event) => {
      const el = e.target;
      if (!(el instanceof HTMLElement) || !el.closest('.phone-main')) return;
      const top = el.scrollTop;
      const before = last.get(el);
      last.set(el, top);
      // Only up-and-down scrolling counts: a shelf scrolled sideways keeps scrollTop 0, which
      // would read as "back at the top".
      if (before === undefined || before === top) return;
      const next = dockAfterScroll(current.current, travel, before, top, e.timeStamp);
      travel = next.travel;
      change(next.collapsed);
    };
    document.addEventListener('scroll', onScroll, true);
    return () => document.removeEventListener('scroll', onScroll, true);
  }, [on, change]);
  return { value, expand: useCallback(() => change(false), [change]) };
}

export function App() {
  useCoreEvents();
  useShortcuts();
  const playing = useCurrentTrack();
  useAppearance(playing?.artHash ?? null);
  useGlobalShortcuts();
  useLongPress();
  const phone = usePhone();
  // Desktop glass: rims lit from the pointer (the phone shell does its own, from the tilt).
  const liquid = useLiquid();
  const fullGlass = useFullGlass();
  useGlassLight(liquid && !phone && fullGlass);
  const back = useStore((s) => s.back.length > 0);
  const forward = useStore((s) => s.forward.length > 0);
  const dockPosition = useLook((s) => s.look.layout.dock.position);

  if (phone) return <PhoneApp />;
  return (
    <div className="app">
      <Sidebar />
      <div className="workspace" data-dock={dockPosition}>
        <main className="main">
          <div className="toolbar">
            <button
              className="icon-button small"
              aria-label="Back"
              disabled={!back}
              onClick={() => useStore.getState().goBack()}
            >
              <ChevronLeft size={18} />
            </button>
            <button
              className="icon-button small"
              aria-label="Forward"
              disabled={!forward}
              onClick={() => useStore.getState().goForward()}
            >
              <ChevronRight size={18} />
            </button>
            <span className="toolbar-spacer" />
            <button
              className="icon-button small"
              aria-label="Layouts"
              title="Layouts (Ctrl+Shift+L)"
              onClick={(e) => {
                const r = e.currentTarget.getBoundingClientRect();
                useStore.getState().openMenu(r.left, r.bottom + 4, presetMenu());
              }}
            >
              <LayoutTemplate size={16} />
            </button>
          </div>
          <Main />
        </main>
        <Dock />
      </div>
      <PlayerBar />
      <NowPlaying />
      <ContextMenu />
      <SongInfo />
      <ArtistPicture />
      <EditFailures />
      <Toast />
      <VoiceSheet />
      <TextPrompt />
    </div>
  );
}
