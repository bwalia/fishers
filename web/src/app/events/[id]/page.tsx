"use client";

import { use, useCallback, useEffect, useMemo, useState } from "react";
import Link from "next/link";
import { useRouter } from "next/navigation";
import {
  api,
  money,
  readErr,
  type ClubMemberRow,
  type EventRow,
  type Venue,
} from "@/lib/api";
import { Avatar } from "@/components/Avatar";
import { Icon } from "@/components/Icon";
import { EventMoney } from "@/components/EventMoney";
import { PeoplePicker, type PeopleTab } from "@/components/PeoplePicker";
import { getStoredUser } from "@/lib/api";
import { useRequireAuth } from "@/lib/require-auth";
import { brand } from "@/brand.generated";
import { useT } from "@/lib/i18n/provider";
import type { Key } from "@/lib/i18n/en";
import { PRACTICE_LABEL, isPractice, seriesWeek, sessionNote, toLocalInput } from "@/lib/sessions";

/// Everyone the fixture knows about, and what they said.
type Attendee = {
  user_id: string;
  name: string;
  /// `going` | `not_going` | `maybe` | `invited`
  status: string;
  availability: string | null;
  paid: boolean;
  /// Which side they are on, and when they last turned out for it.
  club_id: string | null;
  club_name: string | null;
  last_played_at: string | null;
};

/// A fixture asks both clubs, so the answers come back as two squads. Shown as
/// one list they are a column of strangers — on a twenty-a-side league, forty
/// of them, alphabetical, with nothing to say who is on which side. So: a tab
/// per club, yours first, each name carrying the last time they actually
/// turned out for that club.
type Side = { clubId: string; name: string; people: Attendee[] };

/// A search box earns its place somewhere around here; below it, it is one
/// more thing to read past. Same threshold the squad picker uses.
const SEARCH_FROM = 8;

function lastPlayed(at: string | null, t: ReturnType<typeof useT>): string {
  if (!at) return t("ev.not_played_for_them_yet");
  return t("ev.last_played_on", {
    when: new Date(at).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric" }),
  });
}

const RSVP_LABEL: Record<string, Key> = {
  going: "ev.playing",
  not_going: "ld.can_t",
  maybe: "ev.maybe",
  invited: "ev.not_answered",
};

/// One fixture: who is coming, who owes, and — if you run it — calling it off.
export default function EventPage({ params }: { params: Promise<{ id: string }> }) {
  const t = useT();
  const { id } = use(params);
  const authed = useRequireAuth();
  const [event, setEvent] = useState<EventRow | null>(null);
  const [attendees, setAttendees] = useState<Attendee[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [side, setSide] = useState(0);
  const [who, setWho] = useState("");
  /// Whether the money section runs this event with a cost and a bill. When
  /// it does, the older per-fixture fee lines would say something different
  /// from the bill, so they step aside.
  const [billing, setBilling] = useState(false);
  const [editing, setEditing] = useState(false);
  const router = useRouter();

  const load = useCallback(async () => {
    try {
      const [e, a] = await Promise.all([
        api<EventRow>("GET", `/events/${id}`),
        api<Attendee[]>("GET", `/events/${id}/attendees`).catch(() => [] as Attendee[]),
      ]);
      setEvent(e);
      setAttendees(a);
      setError(null);
    } catch (err) {
      setError(readErr(err, t("ld.could_not_load_this_fixture")));
    } finally {
      setLoading(false);
    }
  }, [id, t]);

  useEffect(() => {
    if (!authed) return;
    load();
  }, [authed, load]);

  const act = async (what: string, run: () => Promise<unknown>, said: string) => {
    setBusy(what);
    setError(null);
    setNote(null);
    try {
      await run();
      setNote(said);
      await load();
    } catch (err) {
      setError(readErr(err, t("le.that_did_not_work")));
    } finally {
      setBusy(null);
    }
  };

  // Above the early returns, every one of them: a hook that runs only once the
  // fixture has loaded changes the hook order between renders, and React
  // blanks the page (#310). The fixtures screen carries the same warning.
  const me = getStoredUser();
  const sides: Side[] = useMemo(() => {
    const by = new Map<string, Side>();
    for (const a of attendees) {
      const clubId = a.club_id ?? "";
      const name = a.club_name ?? t("ev.no_club");
      if (!by.has(clubId)) by.set(clubId, { clubId, name, people: [] });
      by.get(clubId)!.people.push(a);
    }
    // Your own side first. You were asked too, so your own row says which it
    // is; failing that, the club staging the fixture leads.
    const mine = attendees.find((a) => a.user_id === me?.id)?.club_id ?? event?.club_id;
    return [...by.values()].sort((x, y) =>
      x.clubId === mine ? -1 : y.clubId === mine ? 1 : x.name.localeCompare(y.name)
    );
  }, [attendees, me?.id, event?.club_id, t]);

  const tab = sides[Math.min(side, Math.max(sides.length - 1, 0))];
  const inTab = useMemo(() => {
    const term = who.trim().toLowerCase();
    if (!tab) return [];
    return term ? tab.people.filter((p) => p.name.toLowerCase().includes(term)) : tab.people;
  }, [tab, who]);

  if (!authed) return <main id="main" />;
  if (error && !event) return <main id="main"><p className="error">{error}</p></main>;
  if (loading || !event)
    return <main id="main"><div className="skeleton" style={{ height: 260 }} /></main>;

  const count = (s: string) => attendees.filter((a) => a.status === s).length;
  const owing = attendees.filter((a) => !a.paid && a.status === "going");
  // Nets or training: a session to turn up to, with nobody to pick a side
  // from — so no squad, and "are you coming?" rather than "are you playing?".
  const session = isPractice(event.event_subtype) ? event.event_subtype : null;
  const week = session ? seriesWeek(event.metadata) : null;
  const sessionText = session ? sessionNote(event.metadata) : null;
  // The server says what this person may do; buttons it would refuse are not
  // shown, rather than shown and then answered with "not allowed".
  const canEdit = event.can_edit === true;
  const canManageSquad = event.can_manage_squad === true;

  return (
    <main id="main">
      <section className="hero">
        <p className="club-eyebrow">
          {new Date(event.start_at).toLocaleString("en-GB", {
            weekday: "long", day: "numeric", month: "long", hour: "2-digit", minute: "2-digit",
          })}
        </p>
        <h1>{event.title}</h1>
        {sessionText && <p>{sessionText}</p>}
        <div className="hero-tags">
          {session && <span className="tag">{t(PRACTICE_LABEL[session])}</span>}
          {week && <span className="tag grey">{t("np.week_of", { i: week.i, n: week.n })}</span>}
          <span className="tag">{t(session ? "np.n_coming" : "ev.n_playing", { n: count("going") })}</span>
          {count("maybe") > 0 && <span className="tag gold">{t("ev.n_maybe", { n: count("maybe") })}</span>}
          {count("invited") > 0 && (
            <span className="tag grey">{t("ev.n_not_answered", { n: count("invited") })}</span>
          )}
          {event.status !== "scheduled" && (
            <span className="tag danger">{event.status}</span>
          )}
        </div>
        {canEdit && !editing && (
          <div className="field-row" style={{ marginTop: "var(--s4)" }}>
            <button className="btn" type="button" onClick={() => { setEditing(true); setNote(null); }}>
              <Icon name="edit" size={16} /> {t("fe.edit")}
            </button>
          </div>
        )}
      </section>

      {error && <p className="error">{error}</p>}
      {note && <p className="notice" role="status">{note}</p>}

      {canEdit && editing && (
        <EditFixture
          event={event}
          onClose={() => setEditing(false)}
          onSaved={async () => {
            // Read back first, so "updated" never sits above the old details.
            await load();
            setEditing(false);
            setNote(t("fe.saved"));
          }}
        />
      )}

      <div className="pro-cols">
        <div className="pro-main">
          <div className="panel">
            <div className="panel-head">
              <h2>{session ? t("np.are_you_coming") : t("ev.are_you_playing")}</h2>
              {event.fee_amount_cents != null && !billing && (
                <span className="tag gold">{t("ev.amount_match_fee", { amount: money(event.fee_amount_cents) })}</span>
              )}
            </div>
            <div className="field-row">
              {(["going", "maybe", "not_going"] as const).map((answer) => (
                <button
                  key={answer}
                  className={answer === "going" ? "btn primary" : "btn"}
                  type="button"
                  disabled={busy !== null}
                  onClick={() =>
                    act(answer, () => api("POST", `/events/${id}/rsvp`, { status: answer }),
                        t("le.told_them", { answer: t(RSVP_LABEL[answer]).toLowerCase() }))
                  }
                >
                  {t(RSVP_LABEL[answer])}
                </button>
              ))}
            </div>
          </div>

          <EventMoney
            eventId={id}
            currency={event.fee_currency ?? "GBP"}
            inSeries={!!week}
            onBilling={setBilling}
          />

          <div className="panel">
            <div className="panel-head">
              <h2>{t("ev.who_is_coming")}</h2>
              {!session && canManageSquad && (
                <Link className="btn ghost sm" href={`/events/${id}/selection`}>
                  {t("ev.pick_the_squad")}
                </Link>
              )}
            </div>
            {attendees.length === 0 ? (
              <p className="muted">{t("ev.nobody_asked_yet_invite_people_below")}</p>
            ) : (
              <>
                {sides.length > 1 && (
                  <div className="people-tabs" role="tablist" aria-label={t("ev.which_side")}>
                    {sides.map((s, i) => (
                      <button
                        key={s.clubId || "none"}
                        type="button"
                        role="tab"
                        aria-selected={i === side}
                        className={i === side ? "on" : undefined}
                        onClick={() => {
                          setSide(i);
                          setWho("");
                        }}
                      >
                        {s.name}
                        <span className="people-count num">{s.people.length}</span>
                      </button>
                    ))}
                  </div>
                )}

                {tab && tab.people.length >= SEARCH_FROM && (
                  <input
                    className="people-search"
                    value={who}
                    onChange={(e) => setWho(e.target.value)}
                    placeholder={t("ev.search_squad", { club: tab.name })}
                    aria-label={t("ev.search_squad", { club: tab.name })}
                  />
                )}

                <ul className="pick-list" aria-label={tab?.name}>
                  {inTab.map((a) => (
                    <li key={a.user_id}>
                      <Avatar name={a.name} size={32} />
                      <div className="pick-who">
                        <strong>{a.name}</strong>
                        <span className="pick-signals">
                          <span className={`tag ${a.status === "going" ? "" : a.status === "not_going" ? "danger" : "grey"}`}>
                            {t(RSVP_LABEL[a.status])}
                          </span>
                          {a.availability && (
                            <span className="subtle">{t("ev.calendar_says", { what: a.availability })}</span>
                          )}
                          {/* Whether this is a regular or a name on a list. */}
                          <span className="subtle">{lastPlayed(a.last_played_at, t)}</span>
                        </span>
                      </div>
                      <div className="pick-actions">
                        {event.fee_amount_cents != null && !billing && (
                          <span className={a.paid ? "tag" : "tag grey"}>
                            {a.paid ? "paid" : "owes"}
                          </span>
                        )}
                      </div>
                    </li>
                  ))}
                </ul>

                {tab && tab.people.length === 0 && (
                  <p className="muted">{t("ev.nobody_from_club_asked", { club: tab.name })}</p>
                )}
                {tab && tab.people.length > 0 && inTab.length === 0 && (
                  <p className="muted">{t("ev.nobody_by_that_name", { club: tab.name })}</p>
                )}
              </>
            )}
          </div>

          {canManageSquad && (
            <Invite eventId={id} clubId={event.club_id} asked={attendees} onInvited={load} />
          )}

          {canEdit ? (
            <Tickets event={event} onSaved={load} />
          ) : (
            event.ticket_price_cents != null && (
              <div className="panel">
                <div className="panel-head">
                  <h2>{t("ev.tickets")}</h2>
                  <Link className="btn ghost sm" href={`/events/${event.id}/tickets`}>
                    {t("ev.see_bookings")}
                  </Link>
                </div>
              </div>
            )
          )}
        </div>

        <aside className="pro-rail">
          {event.fee_amount_cents != null && !billing && owing.length > 0 && (
            <div className="panel">
              <h2>{t("ev.still_to_pay")}</h2>
              <p className="muted">
                {owing.length} of the {count("going")} playing owe{" "}
                {money(event.fee_amount_cents * owing.length)} between them.
              </p>
            </div>
          )}

          {(canEdit || canManageSquad) && (
          <CallOff
            status={event.status}
            busy={busy !== null}
            onDo={(status, note) =>
              act(
                "status",
                () => api("POST", `/events/${id}/status`, { status, note: note || null }),
                status === "cancelled" ? t("ld.called_off_everybody_has_been_told")
                  : status === "postponed" ? t("ld.postponed_everybody_has_been_told")
                  : t("ld.back_on")
              )
            }
          />
          )}

          {canEdit && (
            <DeleteFixture
              eventId={id}
              onDeleted={() => router.replace("/events?removed=1")}
            />
          )}

          <p className="muted">
            <Link href="/events">{t("ev.all_fixtures_back")}</Link>
          </p>
        </aside>
      </div>
    </main>
  );
}

/// Changing a fixture: its name, when, and where.
///
/// A new start moves the finish with it, the way the server does when only a
/// start is sent — moving a match to next Saturday should not leave it ending
/// on this one. Only what changed is sent.
function EditFixture({
  event,
  onClose,
  onSaved,
}: {
  event: EventRow;
  onClose: () => void;
  onSaved: () => void | Promise<void>;
}) {
  const t = useT();
  const firstStart = toLocalInput(new Date(event.start_at));
  const firstEnd = toLocalInput(new Date(event.end_at));
  const [title, setTitle] = useState(event.title);
  const [start, setStart] = useState(firstStart);
  const [end, setEnd] = useState(firstEnd);
  const [venueId, setVenueId] = useState(event.venue_id ?? "");
  const [venues, setVenues] = useState<Venue[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api<Venue[]>("GET", `/clubs/${event.club_id}/venues`)
      .then(setVenues)
      .catch(() => setVenues([]));
  }, [event.club_id]);

  const moveStart = (next: string) => {
    const was = new Date(start).getTime();
    const length = new Date(end).getTime() - was;
    setStart(next);
    const at = new Date(next).getTime();
    if (Number.isFinite(at) && Number.isFinite(length) && length > 0) {
      setEnd(toLocalInput(new Date(at + length)));
    }
  };

  const nameMissing = title.trim() === "";
  const startAt = new Date(start);
  const endAt = new Date(end);
  const timesBad =
    !start || !end || !(endAt.getTime() > startAt.getTime());
  // The current ground may be one the club has since taken off its list; keep
  // it on offer so opening the editor does not quietly change it.
  const choices = venues ?? [];
  const keepsUnlisted = !!event.venue_id && venues !== null && !choices.some((v) => v.id === event.venue_id);

  const save = async () => {
    if (nameMissing || timesBad) return;
    const body: Record<string, unknown> = {};
    if (title.trim() !== event.title) body.title = title.trim();
    if (start !== firstStart) body.start_at = startAt.toISOString();
    if (end !== firstEnd) body.end_at = endAt.toISOString();
    if (venueId !== (event.venue_id ?? "")) body.venue_id = venueId || null;
    if (Object.keys(body).length === 0) {
      onClose();
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api("PATCH", `/events/${event.id}`, body);
      await onSaved();
    } catch (err) {
      setError(readErr(err, t("fe.could_not_save")));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="panel setup-panel">
      <h2>{t("fe.edit")}</h2>
      <p className="muted">{t("fe.edit_hint")}</p>

      <div className="setup-fields">
        <label htmlFor="fixture-name">
          {t("fe.name")}
          <input
            id="fixture-name"
            value={title}
            maxLength={200}
            onChange={(e) => setTitle(e.target.value)}
            aria-invalid={nameMissing ? true : undefined}
            aria-describedby={nameMissing ? "fixture-name-error" : undefined}
          />
          {nameMissing && (
            <span className="field-error" id="fixture-name-error">{t("fe.name_needed")}</span>
          )}
        </label>
        <label htmlFor="fixture-starts">
          {t("fe.starts")}
          <input
            id="fixture-starts"
            type="datetime-local"
            value={start}
            onChange={(e) => moveStart(e.target.value)}
          />
        </label>
        <label htmlFor="fixture-finishes">
          {t("fe.finishes")}
          <input
            id="fixture-finishes"
            type="datetime-local"
            value={end}
            min={start || undefined}
            onChange={(e) => setEnd(e.target.value)}
            aria-invalid={timesBad ? true : undefined}
            aria-describedby={timesBad ? "fixture-times-error" : undefined}
          />
          {timesBad && (
            <span className="field-error" id="fixture-times-error">{t("fe.finish_after_start")}</span>
          )}
        </label>
        <label htmlFor="fixture-ground">
          {t("fe.ground")}
          <select
            id="fixture-ground"
            value={venueId}
            disabled={venues === null}
            onChange={(e) => setVenueId(e.target.value)}
          >
            <option value="">{t("fe.no_ground")}</option>
            {keepsUnlisted && <option value={event.venue_id ?? ""}>{t("fe.ground")}</option>}
            {choices.map((v) => <option key={v.id} value={v.id}>{v.name}</option>)}
          </select>
        </label>
      </div>

      {error && <p className="error" role="alert">{error}</p>}

      <div className="field-row" style={{ marginTop: "var(--s4)" }}>
        <button
          className="btn primary"
          type="button"
          disabled={busy || nameMissing || timesBad}
          onClick={save}
        >
          {busy ? t("fe.saving") : t("fe.save")}
        </button>
        <button className="btn" type="button" disabled={busy} onClick={onClose}>
          {t("fe.cancel")}
        </button>
      </div>
    </div>
  );
}

/// Taking a fixture out of the diary for good — a duplicate, a wrong date.
///
/// Asked twice, in the page rather than in a browser dialog: the second press
/// is right next to a line saying what it does and what to do instead. The
/// server refuses one with money or a scorecard on it, and says so.
function DeleteFixture({ eventId, onDeleted }: { eventId: string; onDeleted: () => void }) {
  const t = useT();
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const remove = async () => {
    setBusy(true);
    setError(null);
    try {
      await api("DELETE", `/events/${eventId}`);
      onDeleted();
    } catch (err) {
      setError(readErr(err, t("fe.could_not_delete")));
      setBusy(false);
    }
  };

  if (!asking) {
    return (
      <div className="panel">
        <button className="btn ghost" type="button" onClick={() => setAsking(true)}>
          <Icon name="trash" size={16} /> {t("fe.delete")}
        </button>
      </div>
    );
  }

  return (
    <div className="panel" role="group" aria-labelledby="delete-fixture-title">
      <h2 id="delete-fixture-title">{t("fe.delete_title")}</h2>
      <p className="muted">{t("fe.delete_body")}</p>
      {error && <p className="error" role="alert">{error}</p>}
      <div className="field-row" style={{ marginTop: "var(--s4)" }}>
        <button className="btn danger" type="button" disabled={busy} onClick={remove}>
          {busy ? t("fe.deleting") : t("fe.delete_confirm")}
        </button>
        <button
          className="btn"
          type="button"
          disabled={busy}
          onClick={() => {
            setAsking(false);
            setError(null);
          }}
        >
          {t("fe.cancel")}
        </button>
      </div>
    </div>
  );
}

/// Ask more people. Only offers club members who have not been asked yet —
/// inviting somebody twice is noise for them and a duplicate row here.
function Invite({
  eventId,
  clubId,
  asked,
  onInvited,
}: {
  eventId: string;
  clubId: string;
  asked: Attendee[];
  onInvited: () => void;
}) {
  const t = useT();
  const [members, setMembers] = useState<ClubMemberRow[]>([]);
  const [open, setOpen] = useState(false);
  const [chosen, setChosen] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open || members.length > 0) return;
    api<ClubMemberRow[]>("GET", `/clubs/${clubId}/members`)
      .then(setMembers)
      .catch(() => setError(t("ld.only_a_captain_or_secretary_can_invite")));
  }, [open, members.length, clubId, t]);

  const already = new Set(asked.map((a) => a.user_id));
  const tabs: PeopleTab[] = [
    {
      label: t("ld.not_asked_yet"),
      people: members
        .filter((m) => !already.has(m.user_id))
        .map((m) => ({ id: m.user_id, name: m.name, note: m.position_role ?? undefined })),
    },
  ];

  const invite = async () => {
    if (!chosen) return;
    setBusy(true);
    setError(null);
    try {
      await api("POST", `/events/${eventId}/invite`, { user_id: chosen });
      setChosen(null);
      onInvited();
    } catch (err) {
      setError(readErr(err, t("ld.could_not_invite_them")));
    } finally {
      setBusy(false);
    }
  };

  if (!open) {
    return (
      <button className="btn" type="button" onClick={() => setOpen(true)}>
        <Icon name="plus" size={16} /> {t("ev.ask_somebody_else")}
      </button>
    );
  }

  return (
    <div className="panel">
      <h2>{t("ev.ask_somebody_else")}</h2>
      <PeoplePicker
        tabs={tabs}
        chosen={chosen}
        onChoose={setChosen}
        empty={t("ld.everybody_in_the_club_has_already_been")}
      />
      {error && <p className="error">{error}</p>}
      <div className="field-row" style={{ marginTop: "var(--s4)" }}>
        <button className="btn primary" type="button" disabled={busy || !chosen} onClick={invite}>
          {busy ? "Asking…" : t("ld.ask_them")}
        </button>
        <button className="btn" type="button" onClick={() => { setOpen(false); setChosen(null); }}>
          {t("ev.done")}
        </button>
      </div>
    </div>
  );
}

/// Postponing or calling a fixture off.
///
/// Both tell everybody who was asked, so the reason is worth typing — "ground
/// unplayable after Friday's rain" saves a captain fifteen replies.
function CallOff({
  status,
  busy,
  onDo,
}: {
  status: string;
  busy: boolean;
  onDo: (status: string, note: string) => void;
}) {
  const t = useT();
  const [note, setNote] = useState("");
  const off = status === "cancelled" || status === "postponed";

  return (
    <div className="panel">
      <h2>{off ? t("ld.this_fixture_is_off") : t("ld.call_it_off")}</h2>
      {off ? (
        <>
          <p className="muted">{t("ev.it_is_marked_status", { status })}</p>
          <button className="btn" type="button" disabled={busy}
                  onClick={() => onDo("scheduled", "")}>
            {t("ev.put_it_back_on")}
          </button>
        </>
      ) : (
        <>
          <p className="muted">
            {t("ev.everybody_who_was_asked_gets_told_so_t")}
          </p>
          <label>
            {t("ev.why")}
            <input
              value={note}
              onChange={(e) => setNote(e.target.value)}
              placeholder={t("ev.ground_unplayable_after_friday_s_rain")}
            />
          </label>
          <div className="field-row" style={{ marginTop: "var(--s4)" }}>
            <button className="btn" type="button" disabled={busy}
                    onClick={() => onDo("postponed", note)}>
              {t("ev.postpone")}
            </button>
            <button className="btn danger" type="button" disabled={busy}
                    onClick={() => onDo("cancelled", note)}>
              {t("ev.cancel_it")}
            </button>
          </div>
        </>
      )}
    </div>
  );
}

/// Selling tickets to this one.
///
/// Every field here has been on the API since ticketing was built; until now
/// nothing in the product set any of them, so the booking screen existed and
/// no event could ever reach it.
function Tickets({ event, onSaved }: { event: EventRow; onSaved: () => void }) {
  const t = useT();
  const selling = event.ticket_price_cents != null;
  const [open, setOpen] = useState(selling);
  const [pounds, setPounds] = useState(
    event.ticket_price_cents != null ? (event.ticket_price_cents / 100).toFixed(2) : ""
  );
  const [capacity, setCapacity] = useState(event.ticket_capacity?.toString() ?? "");
  const [guests, setGuests] = useState(event.guests_allowed ?? 0);
  const [isPublic, setIsPublic] = useState(event.tickets_public ?? false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);

  // Pounds in, pence out. A price typed as "7.50" that reaches the API as 7
  // is the kind of bug nobody notices until the takings are short.
  //
  // Anything that is not a plain amount is refused rather than coerced: a
  // stray "abc" used to strip to "" and save the event as free.
  const typed = pounds.trim().replace(/^£/, "");
  const pence = /^\d+(\.\d{1,2})?$/.test(typed) ? Math.round(Number(typed) * 100) : NaN;
  // The payments API refuses anything over £1,000 as a fat finger, so a price
  // above it could be set and then never paid.
  const tooMuch = pence > 100_000;
  const priceOk = Number.isFinite(pence) && !tooMuch;

  const save = async () => {
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await api("PATCH", `/events/${event.id}`, {
        ticket_price_cents: pence,
        ticket_capacity: capacity.trim() === "" ? null : Number(capacity),
        guests_allowed: guests,
        tickets_public: isPublic,
      });
      setNote(selling ? t("ld.ticket_settings_saved") : t("ld.tickets_are_on_sale"));
      onSaved();
    } catch (err) {
      setError(readErr(err, t("ld.could_not_save_that")));
    } finally {
      setBusy(false);
    }
  };

  if (!open) {
    return (
      <div className="panel">
        <div className="panel-head">
          <h2>{t("ev.tickets")}</h2>
          <button className="btn ghost sm" type="button" onClick={() => setOpen(true)}>
            {t("ev.sell_tickets")}
          </button>
        </div>
        <p className="muted">
          {t("ev.not_selling_tickets_to_this_one_turn_i")}
        </p>
      </div>
    );
  }

  return (
    <div className="panel">
      <div className="panel-head">
        <h2>{t("ev.tickets")}</h2>
        {selling && (
          <Link className="btn ghost sm" href={`/events/${event.id}/tickets`}>
            {t("ev.see_bookings")}
          </Link>
        )}
      </div>

      <div className="setup-fields">
        <label>
          {t("ev.price_each")}
          <span className="subtle">{t("ev.zero_for_a_free_event_you_still_want_a")}</span>
          <input
            inputMode="decimal"
            value={pounds}
            onChange={(e) => setPounds(e.target.value)}
            placeholder={t("ev.7_50")}
          />
        </label>
        <label>
          {t("ev.how_many_can_come")}
          <span className="subtle">{t("ev.leave_empty_for_no_limit")}</span>
          <input
            type="number"
            min={1}
            value={capacity}
            onChange={(e) => setCapacity(e.target.value)}
            placeholder={t("ev.80")}
          />
        </label>
        <label>
          {t("ev.guests_each_member_may_bring")}
          <input
            type="number"
            min={0}
            max={10}
            value={guests}
            onChange={(e) => setGuests(Math.max(0, Math.min(10, Number(e.target.value))))}
          />
        </label>
      </div>

      <label className="check-row">
        <input
          type="checkbox"
          checked={isPublic}
          onChange={(e) => setIsPublic(e.target.checked)}
        />
        <span>
          <strong>{t("ev.anyone_on_brand_can_buy", { brand: brand.name })}</strong>
          <span className="subtle">
            {isPublic
              ? t("ld.visiting_clubs_and_their_supporters_ca")
              : t("ld.members_of_this_club_only_leave_this_o")}
          </span>
        </span>
      </label>

      {pounds.trim() !== "" && !Number.isFinite(pence) && (
        <p className="error">{t("ev.give_the_price_as_an_amount_like_7_50")}</p>
      )}
      {tooMuch && <p className="error">That is over £1,000 — payments are refused above it.</p>}
      {error && <p className="error">{error}</p>}
      {note && <p className="notice">{note}</p>}

      <div className="field-row" style={{ marginTop: "var(--s4)" }}>
        <button className="btn primary" type="button" disabled={busy || !priceOk} onClick={save}>
          {busy ? "Saving…" : selling ? "Save" : t("ld.put_them_on_sale")}
        </button>
        {!selling && (
          <button className="btn" type="button" onClick={() => setOpen(false)}>
            Cancel
          </button>
        )}
      </div>
    </div>
  );
}
