// The AI settings page asks three plain questions (use AI? where? which model?) and turns the
// answers into the core's per-feature settings (`AiSettings`), and back.
import type { AiProvider, AiSettings, FeatureAi, ProviderSettings } from '../types';

export type Where = 'device' | 'network' | 'cloud';

export interface Setup {
  on: boolean;
  where: Where | null;
  provider: ProviderSettings | null;
  voice: boolean;
  repair: boolean;
}

/// Servers that run a model on a computer you own.
export const SERVERS: { kind: AiProvider; name: string; port: number }[] = [
  { kind: 'ollama', name: 'Ollama', port: 11434 },
  { kind: 'open-ai-compatible', name: 'LM Studio or another OpenAI-compatible server', port: 1234 },
];

/// Cloud services. DeepSeek is an OpenAI-compatible service with its address and model known.
export interface Cloud {
  id: string;
  kind: AiProvider;
  name: string;
  needsUrl: boolean;
  base_url?: string;
  model?: string;
}

export const CLOUDS: Cloud[] = [
  { id: 'anthropic', kind: 'anthropic', name: 'Anthropic (Claude)', needsUrl: false },
  { id: 'open-ai', kind: 'open-ai', name: 'OpenAI', needsUrl: false },
  { id: 'gemini', kind: 'gemini', name: 'Google Gemini', needsUrl: false },
  {
    id: 'deepseek',
    kind: 'open-ai-compatible',
    name: 'DeepSeek',
    needsUrl: false,
    base_url: 'https://api.deepseek.com',
    model: 'deepseek-flash',
  },
  {
    id: 'other',
    kind: 'open-ai-compatible',
    name: 'Another service (OpenAI-compatible)',
    needsUrl: true,
  },
];

/// Which of `CLOUDS` a provider is.
const OTHER: Cloud = CLOUDS.find((c) => c.id === 'other') as Cloud;

export function cloudOf(p: ProviderSettings): Cloud {
  const known = CLOUDS.find((c) => c.base_url && hostOf(c.base_url) === hostOf(p.base_url));
  if (p.kind === 'open-ai-compatible') return known ?? OTHER;
  return CLOUDS.find((c) => c.kind === p.kind) ?? OTHER;
}

/// What still has to be filled in before AI can run, in words; empty when nothing is missing.
export function missing(where: Where, p: ProviderSettings, keys: AiProvider[]): string[] {
  const out: string[] = [];
  if (where === 'cloud') {
    if (cloudOf(p).needsUrl && !p.base_url?.trim()) out.push('the service’s address');
    if (!keys.includes(p.kind)) out.push('an API key (paste it, then press Save)');
  }
  if (where === 'network' && !p.base_url?.trim()) out.push('the computer’s address');
  if (!p.model.trim()) out.push('a model name');
  return out;
}

export function hostOf(url: string | null | undefined): string {
  if (!url) return '';
  const rest = (url.includes('://') ? url.split('://')[1] : url) ?? '';
  const authority = (rest.split('/')[0] ?? '').split('@').pop() ?? '';
  if (authority.startsWith('[')) return (authority.slice(1).split(']')[0] ?? '').toLowerCase();
  return (authority.split(':')[0] ?? '').toLowerCase();
}

const onThisDevice = (host: string) =>
  host === 'localhost' || host === '127.0.0.1' || host === '::1' || host === '';

export function localAddress(kind: AiProvider, host = 'localhost'): string {
  const port = SERVERS.find((s) => s.kind === kind)?.port ?? 11434;
  return `http://${host}:${port}/v1`;
}

/// What the current settings amount to, as answers to the page's questions.
export function readSetup(s: AiSettings): Setup {
  const voice = s.voice.mode !== 'off';
  const repair = s.repair.mode !== 'off';
  const f: FeatureAi = voice ? s.voice : s.repair;
  if (!voice && !repair) return { on: false, where: null, provider: null, voice, repair };
  if (f.mode === 'cloud' && f.cloud) {
    return { on: true, where: 'cloud', provider: f.cloud, voice, repair };
  }
  if (f.local) {
    const where = onThisDevice(hostOf(f.local.base_url)) ? 'device' : 'network';
    return { on: true, where, provider: f.local, voice, repair };
  }
  // Nothing to use (the core's default is "cloud" with no provider): that's no AI.
  return { on: false, where: null, provider: null, voice: true, repair: true };
}

/// The settings for a set of answers. Features left out are off; nothing else is touched.
export function writeSetup(s: AiSettings, a: Setup): AiSettings {
  const feature = (use: boolean): FeatureAi => {
    if (!a.on || !use || !a.where || !a.provider) return { mode: 'off', cloud: null, local: null };
    return a.where === 'cloud'
      ? { mode: 'cloud', cloud: a.provider, local: null }
      : { mode: 'local', cloud: null, local: a.provider };
  };
  return { ...s, voice: feature(a.voice), repair: feature(a.repair) };
}

/// A sensible first provider for each place, with a suggested model where one is known.
export function startingProvider(
  where: Where,
  suggested: [AiProvider, string][],
): ProviderSettings {
  const model = (k: AiProvider) => suggested.find(([p]) => p === k)?.[1] ?? '';
  if (where === 'cloud') return { kind: 'anthropic', model: model('anthropic'), base_url: null };
  return {
    kind: 'ollama',
    model: model('ollama'),
    base_url: where === 'device' ? localAddress('ollama') : null,
  };
}
