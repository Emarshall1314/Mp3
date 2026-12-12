import { describe, expect, it } from 'vitest';
import { wakeLabel } from './wake';

describe('wake word pill', () => {
  it('shows while on, with download progress, and not when off or failed', () => {
    expect(wakeLabel({ phase: 'listening', done: 0, total: 0 })).toBe('Hey Cadenza');
    // Paused while a command is heard: still on, so still shown (and still one tap to turn off).
    expect(wakeLabel({ phase: 'paused', done: 0, total: 0 })).toBe('Hey Cadenza');
    expect(wakeLabel({ phase: 'downloading', done: 20, total: 40 })).toBe('Downloading 50%');
    expect(wakeLabel({ phase: 'downloading', done: 0, total: -1 })).toBe('Downloading model');
    expect(wakeLabel({ phase: 'off', done: 0, total: 0 })).toBeNull();
    expect(wakeLabel({ phase: 'error', done: 0, total: 0 })).toBeNull();
  });
});
