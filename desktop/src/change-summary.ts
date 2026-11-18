import type { ReviewChangeClass as ChangeClass, ChangeItem, ChangeSummary, VersionSinceApproval } from './types';

export const changeClassLabel: Record<ChangeClass, string> = {
  unchanged: 'Unchanged', wording_only: 'Wording only', new_capability: 'New capability', suspicious: 'Suspicious',
};

/** Badge colour for a class. Only a gain or a warning sign gets colour. */
export function changeTone(changeClass: ChangeClass): '' | 'positive' | 'warning' | 'danger' {
  return { unchanged: 'positive', wording_only: 'positive', new_capability: 'warning', suspicious: 'danger' }[changeClass] as '' | 'positive' | 'warning' | 'danger';
}

const kindLabel: Record<string, string> = {
  operation: 'Can', resource: 'Touches', host: 'Website', parameter: 'New parameter', required: 'Now required',
  allowed_values: 'More values', default: 'Default', limit: 'Looser limit', extra_fields: 'Extra fields',
  annotation: 'Annotation', type: 'Type', scope: 'Scope', destination: 'Destination', output: 'Result', items: 'List items',
};

/** Short chips for the gains, grouped so a reviewer can scan them. */
export function gainChips(summary: Pick<ChangeSummary, 'added'>): string[] {
  const chips = summary.added.map(item => {
    const label = kindLabel[item.kind] ?? item.kind.replaceAll('_', ' ');
    return item.subject ? `${label}: ${item.subject}` : label;
  });
  return [...new Set(chips)];
}

/** A one-line heading that says what happened, in words. */
export function changeHeadline(summary: ChangeSummary): string {
  switch (summary.class) {
    case 'unchanged': return 'Nothing meaningful changed since you approved it.';
    case 'wording_only': return 'Only the wording changed since you approved it.';
    case 'suspicious': return 'This version looks suspicious compared with the one you approved.';
    default: return summary.added.length
      ? `It gained ${summary.added.length} ${summary.added.length === 1 ? 'thing' : 'things'} since you approved it.`
      : 'Its interface changed since you approved it.';
  }
}

/** All sentences, gains first. */
export function changeSentences(summary: ChangeSummary): { tone: 'added' | 'removed' | 'changed'; item: ChangeItem }[] {
  return [
    ...summary.added.map(item => ({ tone: 'added' as const, item })),
    ...summary.changed.map(item => ({ tone: 'changed' as const, item })),
    ...summary.removed.map(item => ({ tone: 'removed' as const, item })),
  ];
}

/** The path of classes since approval, e.g. "Wording only → New capability". */
export function versionPath(versions: VersionSinceApproval[] | undefined): string {
  if (!versions?.length) return '';
  return versions.map(version => changeClassLabel[version.class] ?? version.class).join(' → ');
}

/** Activity-log title for an event, so automatic approvals stand out. */
export function activityTitle(event: string, detail: Record<string, unknown>, fallback: string): string {
  if (event === 'tool_auto_approved' && detail.mode === 'same_capabilities') return 'Wording change approved automatically';
  if (event === 'change_class' && typeof detail.class === 'string') {
    return `Change since approval: ${changeClassLabel[detail.class as ChangeClass] ?? detail.class}`;
  }
  return fallback;
}
