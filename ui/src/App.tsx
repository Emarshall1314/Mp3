import { useCallback, useEffect, useLayoutEffect, useRef } from 'react';
import { ChevronLeft, ChevronRight, LayoutTemplate } from 'lucide-react';
import { api, onApiEvent, setPlayListener } from './api';
import { attempt, type Route, useStore } from './store';
import { useAppearance, useLook } from './hooks/useAppearance';
import { useCurrentTrack } from './hooks/useCurrentTrack';
import { useGlobalShortcuts } from './hooks/useGlobalShortcuts';
import { presetMenu } from './components/LayoutSettings';
import { handleShortcut } from './shortcuts';
import { VoiceSheet } from './voice/VoiceSheet';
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
import { isTabTop } from './components/PhoneTabBar';
import { Atmosphere } from './components/shell/Atmosphere';
import { PhoneMiniPlayer } from './components/shell/PhoneMiniPlayer';
import { PhoneNav } from './components/shell/PhoneNav';
import { usePhone } from './hooks/usePhone';
import { useLongPress } from './hooks/useLongPress';
import type { TabId } from './theme/layout';
import { useFullGlass, useGlassLight, useLiquid } from './hooks/useGlass';
import { useSwipeBack } from './hooks/useSwipeBack';
import { useAndroidBack } from './hooks/useAndroidBack';

function useCoreEvents() {
  useEffect(() => {
    const s = useStore.getState();
    void api.player().then(s.setPlayer);
    void api.scanStatus().then((scan) => s.setScan(scan));
    void api.loudnessStatus().then(s.setLoudness);
    void api.syncStatus().then(s.setSync);
    void api.castStatus().then(s.setCast);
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
        case 'cast': {
          const before = st.cast;
          st.setCast(e.status);
          const now = e.status.connected;
          if (now && before?.connected?.id !== now.id) st.showToast(`Playing on ${now.name}`);
          else if (e.status.error && e.status.error !== before?.error) st.showToast(e.status.error);
          else if (!now && before?.connected)
            st.showToast(`Stopped casting to ${before.connected.name}`);
          break;
        }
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

/// The phone: one page at a time over the moving gradient, and at the bottom the playing
/// song and a full-width bar of big tabs. A page reached from a tab's page has a back button.
function PhoneApp() {
  const tabs = useLook((s) => s.look.layout.phoneTabs);
  const app = useRef<HTMLDivElement>(null);
  const bottom = useRef<HTMLDivElement>(null);
  const main = useRef<HTMLElement>(null);
  const atTabTop = useCallback(
    () => isTabTop(useStore.getState().route, useLook.getState().look.layout.phoneTabs),
    [],
  );
  useSwipeBack(main, true, atTabTop);
  useAndroidBack();
  // Remember where music is started from, for Now Playing's swipe back to it.
  useEffect(() => setPlayListener((album) => useStore.getState().notePlaySource(album)), []);
  // Pages leave room at the bottom for the player and tabs.
  useLayoutEffect(() => {
    const el = bottom.current;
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
      <Atmosphere />
      <main className="main phone-main" ref={main}>
        <PageStack tabs={tabs} />
      </main>
      <div className="p-bottom" ref={bottom}>
        <PhoneMiniPlayer />
        <PhoneNav />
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
function PageStack({ tabs }: { tabs: TabId[] }) {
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
                className="p-back"
                aria-label="Back"
                onClick={() => useStore.getState().goBack()}
              >
                <ChevronLeft size={26} />
              </button>
            </div>
          )}
          <Page route={l.route} />
        </div>
      ))}
    </>
  );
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
      <Atmosphere />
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
