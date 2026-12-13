import { useCallback, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Cast, Check, Laptop, Smartphone, Speaker, Tv, Users } from 'lucide-react';
import { api } from '../api';
import { attempt, useStore } from '../store';
import { useModal } from '../hooks/useModal';
import { usePhone } from '../hooks/usePhone';
import type { CastDevice } from '../types';
import { Button } from './ui/Button';

/// The Cast button: opens the list of Chromecasts and speakers on the network. Lit while music
/// plays on one of them.
export function CastButton({ className = 'icon-button' }: { className?: string }) {
  const connected = useStore((s) => s.cast?.connected ?? null);
  const connecting = useStore((s) => s.cast?.connecting ?? null);
  const [open, setOpen] = useState(false);
  const label = connected ? `Casting to ${connected.name}` : 'Cast';
  return (
    <>
      <button
        className={`${className}${connected ? ' active' : ''}${connecting ? ' cast-connecting' : ''}`}
        aria-label={label}
        aria-haspopup="dialog"
        aria-pressed={!!connected}
        title={label}
        onClick={() => setOpen(true)}
      >
        <Cast size={18} />
      </button>
      {open && createPortal(<CastSheet onClose={() => setOpen(false)} />, document.body)}
    </>
  );
}

/// Speakers and groups get their own icon; everything else is a screen.
function DeviceIcon({ device }: { device: CastDevice }) {
  const model = device.model.toLowerCase();
  if (model.includes('group')) return <Users size={22} aria-hidden />;
  if (/nest (mini|audio)|home|speaker|audio/.test(model)) return <Speaker size={22} aria-hidden />;
  return <Tv size={22} aria-hidden />;
}

/// Where the music plays: this device, or a Cast device found on the network.
function CastSheet({ onClose }: { onClose: () => void }) {
  const status = useStore((s) => s.cast);
  const ref = useRef<HTMLDivElement>(null);
  const phone = usePhone();
  const close = useCallback(() => onClose(), [onClose]);
  useModal(true, ref, close);

  // Search again every half minute while open; after a while with nothing, say how it's going.
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    const search = () =>
      void attempt(api.castSearch()).then((s) => s && useStore.getState().setCast(s));
    search();
    const again = setInterval(search, 30_000);
    const late = setTimeout(() => setSlow(true), 8_000);
    return () => {
      clearInterval(again);
      clearTimeout(late);
    };
  }, []);

  const connected = status?.connected ?? null;
  const connecting = status?.connecting ?? null;
  const devices = status?.devices ?? [];
  const here = !connected && !connecting;

  return (
    <div className="prompt-scrim" onPointerDown={(e) => e.target === e.currentTarget && close()}>
      <div
        ref={ref}
        className="prompt cast-sheet"
        role="dialog"
        aria-modal="true"
        aria-label="Cast"
      >
        <h2>Play on</h2>
        <ul className="cast-list" role="radiogroup" aria-label="Play on">
          <li>
            <button
              className="big-row cast-row"
              role="radio"
              aria-checked={here}
              onClick={() => {
                if (!here) void attempt(api.castDisconnect());
                close();
              }}
            >
              <span className="big-row-icon" aria-hidden>
                {phone ? <Smartphone size={22} /> : <Laptop size={22} />}
              </span>
              <span className="big-row-label">{phone ? 'This phone' : 'This computer'}</span>
              {here && <Check className="cast-check" size={22} aria-hidden />}
            </button>
          </li>
          {devices.map((d) => {
            const on = connected?.id === d.id;
            const busy = connecting?.id === d.id;
            return (
              <li key={d.id}>
                <button
                  className="big-row cast-row"
                  role="radio"
                  aria-checked={on}
                  aria-busy={busy || undefined}
                  onClick={() => {
                    if (on || busy) return close();
                    void attempt(api.castConnect(d.id));
                  }}
                >
                  <span className="big-row-icon">
                    <DeviceIcon device={d} />
                  </span>
                  <span className="cast-row-text">
                    <span className="big-row-label">{d.name}</span>
                    {busy && <span className="cast-row-state">Connecting</span>}
                  </span>
                  {busy && <span className="ui-spinner" aria-hidden />}
                  {on && <Check className="cast-check" size={22} aria-hidden />}
                </button>
              </li>
            );
          })}
          {devices.length === 0 && (
            <li className="cast-searching" role="status">
              <span className="ui-spinner" aria-hidden />
              {slow ? 'Nothing found yet' : 'Looking for devices'}
            </li>
          )}
        </ul>
        {slow && devices.length === 0 && (status?.details.length ?? 0) > 0 && (
          <ul className="cast-details" aria-label="Search details">
            {status?.details.map((d) => (
              <li key={d}>{d}</li>
            ))}
          </ul>
        )}
        {status?.error && (
          <p className="cast-error" role="alert">
            {status.error}
          </p>
        )}
        <div className="prompt-buttons">
          <Button onClick={close}>Done</Button>
        </div>
      </div>
    </div>
  );
}
