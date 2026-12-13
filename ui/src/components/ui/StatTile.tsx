import type { ReactNode } from 'react';

export type Mood = 'focus' | 'calm' | 'stress' | 'distraction' | 'sunny';

/// A card with a big number, a small label and an icon chip in the corner: a soft pastel in
/// one of the mood colours, or frosted glass like the panels around it.
export function StatTile({
  value,
  label,
  icon,
  mood = 'stress',
}: {
  value: string;
  label: string;
  icon: ReactNode;
  mood?: Mood | 'glass';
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
