import { useSyncExternalStore } from 'react';
import type { FriendlyError } from '../../shared/types';

/** One problem, kept for the Logs window: a short headline plus the full reason and what to do about it. */
export interface LogEntry {
  id: number;
  at: number;
  /** Where it happened, e.g. "Push". */
  source: string;
  title: string;
  message: string;
  /** Readable reasons, one per line (rule violations, causes…). */
  reasons: string[];
  /** What would make it work, when known. */
  fixes: string[];
  /** Raw output for reference (redacted by the main process). */
  technical?: string;
}

const MAX = 50;
let entries: LogEntry[] = [];
let unseen = 0;
let nextId = 1;
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((l) => l());
let snapshot = { entries, unseen };

/** Records a problem; the newest comes first. */
export function logError(source: string, e: FriendlyError): void {
  const reasons = [...(e.reasons ?? [])];
  const fixes: string[] = [];
  const rules = e.pushRules;
  if (rules) {
    for (const v of rules.violations) {
      reasons.push(`${v.title}${v.explanation ? ` — ${v.explanation}` : ''}`);
      if (v.needed) fixes.push(v.needed);
      if (v.whoCanFix) fixes.push(`Who can change the rule: ${v.whoCanFix}`);
    }
    if (rules.commits.length) reasons.push(`Commits not pushed: ${rules.commits.map((c) => `${c.shortHash} ${c.subject}`).join('; ')}`);
  }
  entries = [
    { id: nextId++, at: Date.now(), source, title: e.title, message: e.message, reasons, fixes: [...new Set(fixes)], technical: e.technical ?? (rules ? rules.raw.join('\n') : undefined) },
    ...entries,
  ].slice(0, MAX);
  unseen++;
  snapshot = { entries, unseen };
  emit();
}

export function clearLogs(): void {
  entries = [];
  unseen = 0;
  snapshot = { entries, unseen };
  emit();
}

export function markLogsSeen(): void {
  if (!unseen) return;
  unseen = 0;
  snapshot = { entries, unseen };
  emit();
}

export function useLogs(): { entries: LogEntry[]; unseen: number } {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => {
        listeners.delete(l);
      };
    },
    () => snapshot,
  );
}
