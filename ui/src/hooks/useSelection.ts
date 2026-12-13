import { createContext, useContext, useEffect, useMemo, useState } from 'react';

/// Choosing several items in a list or grid, by position. Ctrl/⌘-click adds or removes one,
/// Shift-click adds a run, and in select mode (the Select button, for touch) a plain tap
/// toggles. Ctrl/⌘-A selects everything and Escape ends it.
export interface Selection {
  size: number;
  /// Select mode: taps choose rather than open.
  mode: boolean;
  has: (i: number) => boolean;
  /// For an item's click: true if the click was a selection (the caller does nothing else).
  click: (i: number, e: { ctrlKey: boolean; metaKey: boolean; shiftKey: boolean }) => boolean;
  start: () => void;
  all: () => void;
  clear: () => void;
  /// Chosen positions, in order.
  indexes: () => number[];
}

interface State {
  key: string;
  set: ReadonlySet<number>;
  mode: boolean;
  anchor: number | null;
}

/// `resetKey`: when it changes (a new order, a changed library), what was chosen is let go.
export function useSelection(count: number, resetKey: string): Selection {
  const [raw, setRaw] = useState<State>({
    key: resetKey,
    set: new Set(),
    mode: false,
    anchor: null,
  });
  const state: State =
    raw.key === resetKey ? raw : { key: resetKey, set: new Set(), mode: false, anchor: null };
  const update = (f: (s: State) => Partial<State>) =>
    setRaw((prev) => {
      const base =
        prev.key === resetKey
          ? prev
          : { key: resetKey, set: new Set<number>(), mode: false, anchor: null };
      return { ...base, ...f(base) };
    });

  const selection = useMemo<Selection>(() => {
    const clear = () => update(() => ({ set: new Set(), mode: false, anchor: null }));
    const all = () => update(() => ({ set: new Set(Array.from({ length: count }, (_, i) => i)) }));
    return {
      size: state.set.size,
      mode: state.mode,
      has: (i) => state.set.has(i),
      click: (i, e) => {
        if (e.shiftKey && state.anchor !== null) {
          const [a, b] = [Math.min(state.anchor, i), Math.max(state.anchor, i)];
          update((s) => {
            const next = new Set(s.set);
            for (let k = a; k <= b; k++) next.add(k);
            return { set: next };
          });
          return true;
        }
        if (e.ctrlKey || e.metaKey || state.mode) {
          update((s) => {
            const next = new Set(s.set);
            if (next.has(i)) next.delete(i);
            else next.add(i);
            return { set: next, anchor: i };
          });
          return true;
        }
        return false;
      },
      start: () => update(() => ({ mode: true })),
      all,
      clear,
      indexes: () => [...state.set].sort((a, b) => a - b),
    };
    // `update` only closes over resetKey.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [state.set, state.mode, state.anchor, count, resetKey]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const typing = (e.target as HTMLElement | null)?.closest(
        'input, textarea, select, [role=dialog]',
      );
      if (typing) return;
      if (e.key === 'Escape' && (selection.size > 0 || selection.mode)) selection.clear();
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a' && count > 0) {
        e.preventDefault();
        selection.all();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [selection, count]);

  return selection;
}

/// For cards deep in a grid: the grid's selection, if it has one.
export const SelectionContext = createContext<Selection | null>(null);
export const useGridSelection = () => useContext(SelectionContext);
