import type { Key } from "@/lib/i18n/en";
/// Club chat, as the API serves it (`backend/domain/src/chat.rs`).
///
/// Every club already lives in a group chat somewhere; this is the one that
/// knows about the fixtures, so the assistant can read "I can't make Sunday"
/// and offer to set that person's availability.

import { api } from "@/lib/api";
import type { T } from "./i18n";

export type ConversationSummary = {
  id: string;
  club_id: string | null;
  team_id: string | null;
  event_id: string | null;
  /// `club` | `team` | `event` | `direct`
  kind: string;
  title: string;
  updated_at: string;
  last_message_body: string | null;
  last_message_at: string | null;
  /// Counted up to 100 by the API and no further, so that a thread nobody has
  /// opened for a fortnight costs the same to list as one read this morning.
  /// Render it with `unreadLabel`, never raw: at the cap the number is a floor,
  /// not a total.
  unread_count: number;
  pending_proposals: number;
};

/// How many unread, for a badge.
///
/// The API counts to 100 and stops, so anything at the cap means "at least
/// this many" — and a badge is the one place that distinction does not matter,
/// because nobody reads 247 as a quantity. They read it as "lots".
export const UNREAD_CAP = 100;

export function unreadLabel(n: number): string {
  return n >= UNREAD_CAP ? "99+" : String(n);
}

export type ChatMessage = {
  id: string;
  conversation_id: string;
  /// Absent when the assistant wrote it.
  sender_id: string | null;
  sender_name: string | null;
  /// `text` | `system` | `agent`
  kind: string;
  body: string;
  metadata: Record<string, unknown>;
  created_at: string;
  edited_at: string | null;
};

/// Something the assistant thinks should happen, waiting on a human.
///
/// Nothing is ever applied on its own: a proposal is a suggestion with its
/// reasoning attached, and somebody with the authority accepts or dismisses it.
export type AgentProposal = {
  id: string;
  conversation_id: string;
  /// `availability` | `rsvp` | `selection` | …
  kind: string;
  subject_user_id: string | null;
  event_id: string | null;
  payload: Record<string, unknown>;
  rationale: string;
  /// `high` | `medium` | `low`
  confidence: string;
  /// `pending` | `applied` | `dismissed` | `failed`
  status: string;
  created_at: string;
};

export type AgentAnalysis = {
  proposals: AgentProposal[];
  summary: string | null;
};

export const CONVERSATION_KIND: Record<string, Key> = {
  club: "nav.club",
  team: "cl.team",
  event: "cl.fixture",
  direct: "le.direct",
};

/// The server's kinds (`ProposalKind` in backend/domain/src/agent.rs).
export const PROPOSAL_KIND: Record<string, Key> = {
  availability: "le.set_availability",
  squad: "le.change_the_squad",
  announcement: "le.post_to_the_thread",
  payment_chase: "le.chase_a_fee",
};

/// "14:32" today, "Tue 14:32" this week, "12 Sep" beyond it.
///
/// A chat list where every row says the full date is unreadable; the useful
/// thing is how long ago, and that changes shape with distance.
export function chatTime(iso: string | null): string {
  if (!iso) return "";
  const at = new Date(iso);
  const now = new Date();
  const sameDay = at.toDateString() === now.toDateString();
  if (sameDay) {
    return at.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
  }
  const days = (now.getTime() - at.getTime()) / 86_400_000;
  if (days < 7) {
    return at.toLocaleString("en-GB", {
      weekday: "short", hour: "2-digit", minute: "2-digit",
    });
  }
  return at.toLocaleDateString("en-GB", { day: "numeric", month: "short" });
}

/// Messages arrive newest-last and are grouped under the day they were sent,
/// because a wall of times with no dates loses the reader by the second scroll.
/// Messages in the order a chat reads: oldest at the top, newest at the bottom.
///
/// The API pages newest-first — "the latest 200" is a LIMIT on a descending
/// query — so what arrives is upside down for reading, and iOS reverses it for
/// the same reason. Every way a message reaches the thread (the first load, the
/// one you just sent, one that arrives live) goes through here, so they cannot
/// disagree about order again. Duplicates collapse by id: a message you sent
/// comes back on the live stream too.
export function mergeMessages(...lists: ChatMessage[][]): ChatMessage[] {
  const byId = new Map<string, ChatMessage>();
  for (const list of lists) for (const m of list) byId.set(m.id, m);
  // As instants, not as text: the API's timestamps vary in fractional
  // precision ("…03.1Z" beside "…03.123Z"), and as strings "Z" sorts after
  // every digit, which would put those two the wrong way round.
  return [...byId.values()].sort(
    (a, b) => Date.parse(a.created_at) - Date.parse(b.created_at) || a.id.localeCompare(b.id)
  );
}

export function byDay(messages: ChatMessage[], t: T): { day: string; messages: ChatMessage[] }[] {
  const out: { day: string; messages: ChatMessage[] }[] = [];
  for (const message of messages) {
    const day = dayLabel(message.created_at, t);
    const last = out[out.length - 1];
    if (last?.day === day) last.messages.push(message);
    else out.push({ day, messages: [message] });
  }
  return out;
}

function dayLabel(iso: string, t: T): string {
  const at = new Date(iso);
  const today = new Date();
  const yesterday = new Date(today);
  yesterday.setDate(today.getDate() - 1);
  if (at.toDateString() === today.toDateString()) return t("le.today");
  if (at.toDateString() === yesterday.toDateString()) return t("le.yesterday");
  return at.toLocaleDateString("en-GB", {
    weekday: "long", day: "numeric", month: "long",
  });
}

/// The one-to-one chat with somebody: opened if you already have one,
/// started if not. Resolves to its id.
export async function messagePerson(userId: string, name: string): Promise<string> {
  const chat = await api<{ id: string }>("POST", "/conversations", {
    kind: "direct",
    member_ids: [userId],
    title: name,
  });
  return chat.id;
}
