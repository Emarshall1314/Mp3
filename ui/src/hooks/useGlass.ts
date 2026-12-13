// Liquid glass on the phone (D58): lenses sized to each glass shape, light on the rims that
// follows how the phone is tilted, and a glow where a finger presses the glass.

import { type RefObject, useEffect } from 'react';
import { fullGlass, useLook } from './useAppearance';
import { lensFilter } from '../theme/liquid';
import { isAndroid } from '../api';

const motionQuery = '(prefers-reduced-motion: reduce)';

/// Whether panels are liquid glass right now (the look asks for it and nothing turns it off).
export function useLiquid(): boolean {
  // Phones get the plain frosted look: the lens and its live refraction are too heavy for
  // mid-range phones behind the moving gradient.
  return useLook(
    (s) =>
      !isAndroid &&
      s.look.panels === 'liquid' &&
      !s.appearance.reduceTransparency &&
      !matchMedia('(prefers-reduced-transparency: reduce)').matches,
  );
}

/// Whether the costly glass effects are on (see `fullGlass`).
export function useFullGlass(): boolean {
  return useLook((s) => fullGlass(s.appearance));
}

function reducedMotion(): boolean {
  return (
    document.documentElement.hasAttribute('data-reduce-motion') || matchMedia(motionQuery).matches
  );
}

/// Gives the element a lens filter fitted to its size and corner radius, as `--lens`, which the
/// liquid glass styles put in its `backdrop-filter` (Chromium only; nothing happens elsewhere).
export function useLens(ref: RefObject<HTMLElement | null>, wanted: boolean) {
  const full = useFullGlass();
  const on = wanted && full;
  useEffect(() => {
    const el = ref.current;
    if (!el || !on) return;
    const fit = () => {
      const { width, height } = el.getBoundingClientRect();
      const radius = parseFloat(getComputedStyle(el).borderTopLeftRadius) || 0;
      const id = lensFilter(width, height, Math.min(radius, width / 2, height / 2));
      if (id) el.style.setProperty('--lens', `url(#${id})`);
      else el.style.removeProperty('--lens');
    };
    fit();
    // While a shape is animating (the tab bar narrowing) it resizes every frame; a new lens is
    // drawn once it has settled, not on each frame.
    let timer: ReturnType<typeof setTimeout> | undefined;
    const observer = new ResizeObserver(() => {
      clearTimeout(timer);
      timer = setTimeout(fit, 140);
    });
    observer.observe(el);
    return () => {
      clearTimeout(timer);
      observer.disconnect();
      el.style.removeProperty('--lens');
    };
  }, [ref, on]);
}

/// Moves the light on glass rims as the phone tilts (`--glass-light`, an angle). Still when
/// Reduce Motion is on or the device has no motion sensor.
export function useGlassLight(on: boolean) {
  useEffect(() => {
    if (!on || reducedMotion()) return;
    const root = document.documentElement;
    let frame = 0;
    let angle = 135;
    const onTilt = (e: DeviceOrientationEvent) => {
      if (e.gamma === null || e.beta === null) return;
      // Left-right tilt swings the light round; holding the phone upright is the rest angle.
      const swing = Math.max(-60, Math.min(60, e.gamma * 1.5 + (e.beta - 50) * 0.4));
      angle = 135 + swing;
      if (!frame)
        frame = requestAnimationFrame(() => {
          frame = 0;
          root.style.setProperty('--glass-light', `${angle.toFixed(1)}deg`);
        });
    };
    // With a mouse (the desktop), the light comes from the pointer: the rims' bright side
    // turns toward it.
    const onMouse = (e: PointerEvent) => {
      if (e.pointerType !== 'mouse') return;
      const dx = innerWidth / 2 - e.clientX;
      const dy = innerHeight / 2 - e.clientY;
      // A CSS gradient angle pointing from the pointer toward the middle: its start (the
      // bright end) is on the pointer's side.
      angle = (Math.atan2(dx, -dy) * 180) / Math.PI;
      if (!frame)
        frame = requestAnimationFrame(() => {
          frame = 0;
          root.style.setProperty('--glass-light', `${angle.toFixed(1)}deg`);
        });
    };
    window.addEventListener('deviceorientation', onTilt);
    window.addEventListener('pointermove', onMouse, { passive: true });
    return () => {
      window.removeEventListener('deviceorientation', onTilt);
      window.removeEventListener('pointermove', onMouse);
      cancelAnimationFrame(frame);
      root.style.removeProperty('--glass-light');
    };
  }, [on]);
}

/// Pressing glass (anything `.glass-lit`) lights it from the point of contact and lets it swell
/// a little, as Apple's does: `data-pressed` and `--touch-x` / `--touch-y` on the element.
export function useGlassTouch(on: boolean) {
  useEffect(() => {
    if (!on) return;
    let pressed: HTMLElement | null = null;
    const place = (el: HTMLElement, e: PointerEvent) => {
      const box = el.getBoundingClientRect();
      el.style.setProperty('--touch-x', `${e.clientX - box.left}px`);
      el.style.setProperty('--touch-y', `${e.clientY - box.top}px`);
    };
    const down = (e: PointerEvent) => {
      const el = (e.target as Element | null)?.closest<HTMLElement>('.glass-lit');
      if (!el) return;
      pressed = el;
      place(el, e);
      el.setAttribute('data-pressed', '');
    };
    const move = (e: PointerEvent) => {
      if (pressed) place(pressed, e);
    };
    const up = () => {
      pressed?.removeAttribute('data-pressed');
      pressed = null;
    };
    document.addEventListener('pointerdown', down, true);
    document.addEventListener('pointermove', move, true);
    document.addEventListener('pointerup', up, true);
    document.addEventListener('pointercancel', up, true);
    return () => {
      up();
      document.removeEventListener('pointerdown', down, true);
      document.removeEventListener('pointermove', move, true);
      document.removeEventListener('pointerup', up, true);
      document.removeEventListener('pointercancel', up, true);
    };
  }, [on]);
}
