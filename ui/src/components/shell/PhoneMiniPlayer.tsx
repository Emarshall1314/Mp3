import { Mic, Pause, Play, SkipForward } from 'lucide-react';
import { api } from '../../api';
import { attempt, useStore } from '../../store';
import { useCurrentTrack } from '../../hooks/useCurrentTrack';
import { usePosition } from '../../hooks/usePosition';
import { startVoice } from '../../voice/VoiceSheet';
import { Artwork } from '../Artwork';

/// The playing song above the tabs: cover, title and artist (tap for Now Playing), then big
/// play and next buttons. Voice sits at the end, so it's always one tap away.
export function PhoneMiniPlayer() {
  const track = useCurrentTrack();
  const player = useStore((s) => s.player);
  if (!track || !player) {
    return (
      <div className="p-mini empty">
        <button className="p-mini-voice" aria-label="Voice" onClick={startVoice}>
          <Mic size={22} aria-hidden /> <span>Ask Cadenza</span>
        </button>
      </div>
    );
  }
  const playing = player.status === 'playing';
  return (
    <div className="p-mini">
      <button
        className="p-mini-open"
        aria-label={`Now playing: ${track.title}. Open`}
        onClick={() => useStore.getState().setNowPlaying(true)}
      >
        <Artwork hash={track.artHash} size={48} alt="" />
        <span className="p-mini-text">
          <span className="p-mini-title">{track.title}</span>
          <span className="p-mini-artist">{track.artist}</span>
        </span>
      </button>
      <button
        className="p-mini-button main"
        aria-label={playing ? 'Pause' : 'Play'}
        onClick={() => void attempt(api.toggle())}
      >
        {playing ? <Pause size={24} fill="currentColor" /> : <Play size={24} fill="currentColor" />}
      </button>
      <button className="p-mini-button" aria-label="Next" onClick={() => void attempt(api.next())}>
        <SkipForward size={24} fill="currentColor" />
      </button>
      <button className="p-mini-button" aria-label="Voice" onClick={startVoice}>
        <Mic size={22} />
      </button>
      <Progress />
    </div>
  );
}

function Progress() {
  const position = usePosition();
  const duration = useStore((s) => s.player?.durationMs ?? 0);
  const pct = duration > 0 ? Math.min(100, (position / duration) * 100) : 0;
  return <span className="p-mini-progress" style={{ width: `${pct}%` }} aria-hidden />;
}
