// Android's listening view: no card, just glowing waves along the bottom of the screen that
// follow your voice, the words as they're heard, and, when asked "which one?", the choices as
// small chips (tap one, or say it). It disappears as soon as the request is done.
import { X } from 'lucide-react';
import { useEffect, useRef } from 'react';
import { stopVoice, tapChoice, useVoice, micLevel } from './VoiceSheet';

const KINDS: Partial<Record<string, string>> = {
  album: 'Album',
  track: 'Song',
  artist: 'Artist',
  playlist: 'Playlist',
  mix: 'Mix',
  genre: 'Genre',
  device: 'Device',
};

const WAVES = [
  { color: '255, 64, 129', speed: 0.11, freq: 1.6, amp: 1 },
  { color: '64, 156, 255', speed: 0.08, freq: 2.2, amp: 0.8 },
  { color: '48, 209, 168', speed: 0.06, freq: 1.2, amp: 0.65 },
  { color: '191, 90, 242', speed: 0.13, freq: 2.8, amp: 0.5 },
];

function Waves() {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const el = canvas.current;
    const ctx = el?.getContext('2d');
    if (!el || !ctx) return;
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    let w = 0;
    let h = 0;
    const fit = () => {
      w = el.clientWidth;
      h = el.clientHeight;
      el.width = Math.round(w * dpr);
      el.height = Math.round(h * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    };
    fit();
    const observer = new ResizeObserver(fit);
    observer.observe(el);
    let level = 0;
    let t = 0;
    let frame = 0;
    const draw = () => {
      const p = useVoice.getState().phase;
      // Voice moves the waves; thinking and speaking keep a gentle breathing motion.
      // Many recognisers (on-device ones especially) report no microphone level: then the
      // waves follow the words arriving instead, lively while they keep coming.
      const now = performance.now();
      const live =
        now - micLevel.at < 400
          ? micLevel.current
          : now - micLevel.wordsAt < 700
            ? 0.45 + 0.4 * Math.abs(Math.sin(t * 0.21) * Math.sin(t * 0.13 + 1))
            : 0.06 + 0.05 * Math.abs(Math.sin(t * 0.05));
      const target =
        p === 'listening'
          ? 0.1 + live * 0.9
          : p === 'thinking'
            ? 0.18
            : p === 'speaking'
              ? 0.3 + 0.12 * Math.sin(t * 0.35)
              : 0.08;
      level += (target - level) * 0.18;
      t += still ? 0 : 1;
      ctx.clearRect(0, 0, w, h);
      ctx.globalCompositeOperation = 'lighter';
      const mid = h * 0.55;
      for (const [i, wave] of WAVES.entries()) {
        const amp = h * 0.42 * level * wave.amp;
        const grad = ctx.createLinearGradient(0, mid - amp, 0, mid + amp);
        grad.addColorStop(0, `rgba(${wave.color}, 0)`);
        grad.addColorStop(0.5, `rgba(${wave.color}, 0.55)`);
        grad.addColorStop(1, `rgba(${wave.color}, 0)`);
        ctx.fillStyle = grad;
        ctx.beginPath();
        ctx.moveTo(0, mid);
        const steps = 64;
        const pts: number[] = [];
        for (let s = 0; s <= steps; s++) {
          const x = s / steps;
          // Tapered at the ends (Siri's attenuation), moving along at its own speed.
          const k = 2 * x - 1;
          const taper = Math.pow(4 / (4 + Math.pow(k * 2.2, 4)), 2);
          pts.push(Math.sin(x * Math.PI * 2 * wave.freq + t * wave.speed + i) * amp * taper);
        }
        pts.forEach((y, s) => ctx.lineTo((s / steps) * w, mid - Math.abs(y)));
        for (let s = steps; s >= 0; s--) ctx.lineTo((s / steps) * w, mid + Math.abs(pts[s] ?? 0));
        ctx.closePath();
        ctx.fill();
      }
      ctx.globalCompositeOperation = 'source-over';
      frame = requestAnimationFrame(draw);
    };
    frame = requestAnimationFrame(draw);
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
    };
  }, []);
  return <canvas ref={canvas} className="assistant-waves" aria-hidden />;
}

export function Assistant() {
  const { open, phase, heard, result } = useVoice();
  if (!open) return null;
  const options = result?.outcome.kind === 'choose' ? result.outcome.options : [];
  const status =
    options.length > 0 ? 'Which one?' : phase === 'listening' && !heard ? 'Listening…' : '';
  return (
    <div
      className="assistant"
      role="dialog"
      aria-label="Voice"
      data-choosing={options.length > 0 || undefined}
    >
      <button className="assistant-scrim" aria-label="Stop" onClick={stopVoice} />
      <div className="assistant-panel">
        <button className="assistant-close icon-button" aria-label="Close" onClick={stopVoice}>
          <X size={18} />
        </button>
        <p className="assistant-words" aria-live="polite">
          {((phase === 'listening' || phase === 'thinking') && heard) || status}
        </p>
        {options.length > 0 && (
          <ul className="assistant-choices">
            {options.slice(0, 6).map((c, i) => (
              <li key={`${c.kind}:${c.id}`}>
                <button onClick={() => tapChoice(c)}>
                  <b aria-hidden>{i + 1}</b>
                  <span>{c.label}</span>
                  <small>
                    {[KINDS[c.kind], ...(c.detail ?? '').split(' · ').slice(0, 2)]
                      .filter(Boolean)
                      .join(' · ')}
                  </small>
                </button>
              </li>
            ))}
          </ul>
        )}
        <Waves />
      </div>
    </div>
  );
}
