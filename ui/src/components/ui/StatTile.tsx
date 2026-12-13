import type { ReactNode } from 'react';

export type Mood = 'focus' | 'calm' | 'stress' | 'distraction' | 'sunny';

/// A soft pastel card with a big number, a small label and a white icon chip in the corner.
export function StatTile({
  value,
  label,
  icon,
  mood = 'stress',
}: {
  value: string;
  label: string;
  icon: ReactNode;
  mood?: Mood;
}) {
  return (
    <div className="ui-stat" data-mood={mood}>
      <span className="ui-stat-label">{label}</span>
      <span className="ui-stat-icon" aria-hidden>
        {icon}
      </span>
      <span className="ui-stat-value tabular">{value}</span>
    </div>
  );
}
