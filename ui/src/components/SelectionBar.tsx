import type { ReactNode } from 'react';
import { CheckSquare, ListPlus, Pencil, Play, Trash2, X } from 'lucide-react';
import { api } from '../api';
import { addToPlaylist, moveToTrash, setFavourite } from '../actions';
import { attempt, useStore } from '../store';
import type { Selection } from '../hooks/useSelection';

export interface BarAction {
  label: string;
  icon?: ReactNode;
  run: (e: React.MouseEvent) => void;
  primary?: boolean;
}

/// The bar along the bottom while things are chosen: how many, what to do with them all,
/// Select All and Done.
export function SelectionBar({
  selection,
  noun,
  count,
  actions,
}: {
  selection: Selection;
  /// Plural ("songs", "albums").
  noun: string;
  count: number;
  actions: BarAction[];
}) {
  if (selection.size === 0 && !selection.mode) return null;
  const n = selection.size;
  return (
    <div className="selection-bar" role="toolbar" aria-label={`Actions for chosen ${noun}`}>
      <span className="selection-count" aria-live="polite">
        {n === 0
          ? `Tap ${noun} to choose them`
          : `${n.toLocaleString()} ${n === 1 ? noun.replace(/s$/, '') : noun} chosen`}
      </span>
      <div className="selection-actions">
        {actions.map((a) => (
          <button
            key={a.label}
            className={`pill ${a.primary ? 'primary' : ''}`}
            disabled={n === 0}
            onClick={a.run}
          >
            {a.icon}
            {a.label}
          </button>
        ))}
      </div>
      {n < count && (
        <button className="pill" onClick={selection.all}>
          Select All
        </button>
      )}
      <button className="pill" onClick={selection.clear} aria-label="Done choosing">
        <X size={14} aria-hidden /> Done
      </button>
    </div>
  );
}

/// "Select" in a view's header: taps then choose instead of open (Ctrl/⌘- and Shift-click work
/// without it).
export function SelectButton({ selection }: { selection: Selection }) {
  const on = selection.mode || selection.size > 0;
  return (
    <button
      className={`pill ${on ? 'on' : ''}`}
      aria-pressed={on}
      title="Choose several, to edit or play them together (or Ctrl/⌘-click, Shift-click)"
      onClick={on ? selection.clear : selection.start}
    >
      <CheckSquare size={14} aria-hidden /> {on ? 'Cancel' : 'Select'}
    </button>
  );
}

/// The usual actions for chosen songs, given how to get their ids.
export function songActions(ids: () => Promise<number[]>, what: () => string): BarAction[] {
  const s = () => useStore.getState();
  const withIds = (f: (ids: number[]) => unknown) => () => void attempt(ids().then(f));
  return [
    {
      label: 'Edit Info…',
      icon: <Pencil size={14} aria-hidden />,
      primary: true,
      run: withIds((i) => s().openSongInfo(i)),
    },
    {
      label: 'Play',
      icon: <Play size={14} aria-hidden />,
      run: withIds((i) => api.playTracks(i, 0, false)),
    },
    {
      label: 'Play Next',
      run: withIds((i) => api.playNext(i).then(() => s().showToast(`${what()} will play next`))),
    },
    {
      label: 'Add to Playlist…',
      icon: <ListPlus size={14} aria-hidden />,
      run: (e) => {
        const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
        // The playlist list opens above the button.
        s().openMenu(r.left, r.top, []);
        s().closeMenu();
        addToPlaylist(ids, what()).run();
      },
    },
    {
      label: 'Favourite',
      run: withIds((i) =>
        setFavourite(i, true).then(() => s().showToast(`Added ${what()} to Favourites`)),
      ),
    },
    {
      label: 'Move to Trash',
      icon: <Trash2 size={14} aria-hidden />,
      run: withIds((i) => moveToTrash(i, what())),
    },
  ];
}
