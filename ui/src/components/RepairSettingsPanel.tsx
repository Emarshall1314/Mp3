import { useEffect, useState } from 'react';
import { api } from '../api';
import { attempt } from '../store';
import { StyleGuide } from './RepairStyle';
import type { RepairSettings } from '../types';

/** Library Repair's settings: online lookups, automation and the style guide. */
export function RepairSettingsPanel({
  settings,
  onChange,
}: {
  settings: RepairSettings;
  onChange: (next: RepairSettings) => void;
}) {
  const [hasKey, setHasKey] = useState(false);
  const [keyDraft, setKeyDraft] = useState('');
  const [contact, setContact] = useState(settings.contact);

  useEffect(() => {
    void api
      .hasAcoustidKey()
      .then(setHasKey)
      .catch(() => undefined);
  }, []);

  return (
    <div className="repair-settings">
      <div className="settings-group">
        <h2>Online lookups</h2>
        <label className="check-row">
          <input
            type="checkbox"
            checked={settings.online}
            onChange={(e) => onChange({ ...settings, online: e.target.checked })}
          />
          <span>Look albums up on MusicBrainz</span>
        </label>
        <p className="muted small">
          Sends each album’s title, artist and number of songs to musicbrainz.org. About 4 seconds
          an album (MusicBrainz asks for one request a second).
        </p>
        {settings.online && (
          <>
            <label className="field-row">
              <span>Contact (optional)</span>
              <input
                value={contact}
                placeholder="an email or web page MusicBrainz can reach you at"
                onChange={(e) => setContact(e.target.value)}
                onBlur={() => onChange({ ...settings, contact })}
              />
            </label>
            <label className="check-row">
              <input
                type="checkbox"
                checked={settings.fingerprints}
                onChange={(e) => onChange({ ...settings, fingerprints: e.target.checked })}
              />
              <span>Also identify songs by their sound (AcoustID)</span>
            </label>
            {settings.fingerprints && (
              <>
                <p className="muted small">
                  Fingerprints three songs an album on this device and sends only the fingerprints
                  and lengths to acoustid.org. Needs a free key from acoustid.org.
                </p>
                <label className="field-row">
                  <span>AcoustID key {hasKey ? '(saved)' : ''}</span>
                  <input
                    type="password"
                    autoComplete="off"
                    value={keyDraft}
                    placeholder={hasKey ? 'Enter a new key to replace it' : 'Paste the key'}
                    onChange={(e) => setKeyDraft(e.target.value)}
                  />
                  <button
                    className="pill"
                    disabled={!keyDraft.trim()}
                    onClick={() =>
                      void attempt(api.setAcoustidKey(keyDraft.trim())).then((ok) => {
                        if (ok !== undefined) setHasKey(ok);
                        setKeyDraft('');
                      })
                    }
                  >
                    Save
                  </button>
                  {hasKey && (
                    <button
                      className="pill"
                      onClick={() =>
                        void attempt(api.setAcoustidKey(null)).then(() => setHasKey(false))
                      }
                    >
                      Remove
                    </button>
                  )}
                </label>
              </>
            )}
          </>
        )}
      </div>
      <div className="settings-group">
        <h2>Automatic</h2>
        <label className="check-row">
          <input
            type="checkbox"
            checked={settings.applySure}
            onChange={(e) => onChange({ ...settings, applySure: e.target.checked })}
          />
          <span>Write sure fixes automatically (the rest wait for Approve or Disapprove)</span>
        </label>
        <label className="check-row">
          <input
            type="checkbox"
            checked={settings.checkImports}
            onChange={(e) => onChange({ ...settings, checkImports: e.target.checked })}
          />
          <span>Check new albums after each library scan</span>
        </label>
      </div>
      <StyleGuide style={settings.style} onChange={(style) => onChange({ ...settings, style })} />
    </div>
  );
}
