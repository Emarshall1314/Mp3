import { describe, expect, it } from 'vitest';
import type { AiSettings, FeatureAi } from '../types';
import { hostOf, readSetup, startingProvider, writeSetup } from './setup';

const off: FeatureAi = { mode: 'off', cloud: null, local: null };
const base: AiSettings = { voice: off, repair: off, config: null, syncKeys: false };

describe('AI setup answers', () => {
  it('reads everything off, or nothing configured, as no AI', () => {
    expect(readSetup(base).on).toBe(false);
    const unset: FeatureAi = { mode: 'cloud', cloud: null, local: null };
    expect(readSetup({ ...base, voice: unset, repair: unset }).on).toBe(false);
  });

  it('tells this device from the network by the address', () => {
    const at = (base_url: string | null) =>
      readSetup({
        ...base,
        voice: { mode: 'local', cloud: null, local: { kind: 'ollama', model: 'm', base_url } },
      });
    expect(at(null).where).toBe('device');
    expect(at('http://localhost:11434/v1').where).toBe('device');
    expect(at('http://192.168.1.20:11434/v1').where).toBe('network');
    expect(at('http://studio.local:1234/v1').where).toBe('network');
  });

  it('writes the chosen place to the chosen features only, and round-trips', () => {
    const provider = startingProvider('cloud', [['anthropic', 'claude-x']]);
    expect(provider).toEqual({ kind: 'anthropic', model: 'claude-x', base_url: null });
    const s = writeSetup(base, { on: true, where: 'cloud', provider, voice: false, repair: true });
    expect(s.voice.mode).toBe('off');
    expect(s.repair).toEqual({ mode: 'cloud', cloud: provider, local: null });
    expect(readSetup(s)).toEqual({
      on: true,
      where: 'cloud',
      provider,
      voice: false,
      repair: true,
    });
    const none = writeSetup(s, { ...readSetup(s), on: false });
    expect(none.repair.mode).toBe('off');
    expect(none.config).toBe(s.config);
  });

  it('reads hosts out of addresses', () => {
    expect(hostOf('http://[::1]:11434/v1')).toBe('::1');
    expect(hostOf('HTTP://User@Studio.local:1/v1')).toBe('studio.local');
    expect(hostOf('10.0.0.2:11434')).toBe('10.0.0.2');
  });
});

describe('cloud services', () => {
  it('knows DeepSeek by its address and lists what is missing', async () => {
    const { cloudOf, missing } = await import('./setup');
    const ds = {
      kind: 'open-ai-compatible' as const,
      model: 'deepseek-flash',
      base_url: 'https://api.deepseek.com',
    };
    expect(cloudOf(ds).id).toBe('deepseek');
    expect(cloudOf({ ...ds, base_url: null }).id).toBe('other');
    expect(cloudOf({ kind: 'anthropic', model: 'm' }).id).toBe('anthropic');
    expect(missing('cloud', ds, [])).toEqual(['an API key (paste it, then press Save)']);
    expect(missing('cloud', ds, ['open-ai-compatible'])).toEqual([]);
    expect(missing('cloud', { ...ds, base_url: null, model: ' ' }, ['open-ai-compatible'])).toEqual(
      ['the service’s address', 'a model name'],
    );
  });
});
