/// The whole log of a match, as this device knows it.
///
/// An undo cannot be applied to a state. The engine's undo stack is rebuilt by
/// replaying and never travels in the JSON, so a state handed back to it has
/// nothing to undo, and it says so. An undo is folded from the whole log
/// instead, which is what the server and the Android app do with it.

export type LogEvent = { seq: number; client_event_id: string; kind: Record<string, unknown>; at?: string };

/// The log up to `lastSeq`, from what was kept and what is still waiting to be
/// sent. Null when any event is missing: undoing from half a log would put up
/// a score nobody made.
export function wholeLog(kept: LogEvent[], waiting: LogEvent[], lastSeq: number): LogEvent[] | null {
  const bySeq = new Map<number, LogEvent>();
  for (const e of [...kept, ...waiting]) if (e.seq <= lastSeq) bySeq.set(e.seq, e);
  const log = [...bySeq.values()].sort((a, b) => a.seq - b.seq);
  return log.length === lastSeq && log.every((e, i) => e.seq === i + 1) ? log : null;
}
