import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Check } from 'lucide-react';
import { useStore } from '../store';

/// The single context menu (right-click / long-press), positioned to stay on screen.
export function ContextMenu() {
  const menu = useStore((s) => s.menu);
  const close = useStore((s) => s.closeMenu);
  const ref = useRef<HTMLDivElement>(null);
  // Where this menu was placed; a placement for an earlier menu doesn't count.
  const [placed, setPos] = useState<{ for: unknown; x: number; y: number } | null>(null);
  const pos = placed && placed.for === menu ? placed : null;
  // Where focus was when the menu opened; it goes back there when the menu closes.
  const opener = useRef<Element | null>(null);

  useLayoutEffect(() => {
    if (!menu) {
      if (opener.current instanceof HTMLElement && opener.current.isConnected)
        opener.current.focus();
      opener.current = null;
      return;
    }
    if (!ref.current) return;
    opener.current ??= document.activeElement;
    // The layout size, not the on-screen rect: the pop-in animation starts the menu scaled
    // down, which would let a tall menu hang off the bottom of a phone.
    const { offsetWidth: w, offsetHeight: h } = ref.current;
    setPos({
      for: menu,
      x: Math.max(8, Math.min(menu.x, window.innerWidth - w - 8)),
      y: Math.max(8, Math.min(menu.y, window.innerHeight - h - 8)),
    });
    ref.current.querySelector('button')?.focus();
  }, [menu]);

  useEffect(() => {
    if (!menu) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' || e.key === 'Tab') {
        e.preventDefault();
        close();
        return;
      }
      const items = [...(ref.current?.querySelectorAll('button') ?? [])];
      const at = items.indexOf(document.activeElement as HTMLButtonElement);
      const to =
        e.key === 'ArrowDown'
          ? (at + 1) % items.length
          : e.key === 'ArrowUp'
            ? (at - 1 + items.length) % items.length
            : e.key === 'Home'
              ? 0
              : e.key === 'End'
                ? items.length - 1
                : null;
      if (to !== null) {
        e.preventDefault();
        items[to]?.focus();
      }
    };
    const onDown = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) close();
    };
    window.addEventListener('keydown', onKey);
    window.addEventListener('mousedown', onDown);
    window.addEventListener('blur', close);
    return () => {
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('mousedown', onDown);
      window.removeEventListener('blur', close);
    };
  }, [menu, close]);

  useEffect(() => {
    // Shift+F10 and the Menu key open the focused item's menu, placed by the item.
    const onKey = (e: KeyboardEvent) => {
      if (!(e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10'))) return;
      const target = document.activeElement;
      if (!(target instanceof HTMLElement) || target === document.body) return;
      e.preventDefault();
      const r = target.getBoundingClientRect();
      target.dispatchEvent(
        new MouseEvent('contextmenu', {
          bubbles: true,
          cancelable: true,
          clientX: r.left + Math.min(24, r.width / 2),
          clientY: r.top + r.height / 2,
        }),
      );
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  if (!menu) return null;
  return (
    <div
      ref={ref}
      className="context-menu"
      role="menu"
      style={{
        // Measured at the corner first, where nothing squeezes it, then placed.
        left: pos?.x ?? 0,
        top: pos?.y ?? 0,
        visibility: pos ? 'visible' : 'hidden',
      }}
    >
      {menu.items.map((item, i) => (
        <button
          key={`${i}:${item.label}`}
          role={item.checked === undefined ? 'menuitem' : 'menuitemradio'}
          aria-checked={item.checked}
          data-checked={item.checked || undefined}
          onClick={() => {
            close();
            item.run();
          }}
        >
          {item.label}
          {item.checked && <Check size={16} aria-hidden className="menu-check" />}
        </button>
      ))}
    </div>
  );
}
