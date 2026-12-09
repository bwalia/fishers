package com.fishers.app.fixtures

import com.fishers.app.i18n.Strings
import com.fishers.app.i18n.t
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

/** `backend/domain/src/enums.rs` — snake_case on the wire. */
@Serializable
enum class EventStatus {
    @SerialName("draft") Draft,
    @SerialName("scheduled") Scheduled,
    @SerialName("postponed") Postponed,
    @SerialName("cancelled") Cancelled,
    @SerialName("completed") Completed,
}

@Serializable
enum class EventSubtype {
    @SerialName("nets") Nets,
    @SerialName("friendly") Friendly,
    @SerialName("league_match") LeagueMatch,
    @SerialName("tournament") Tournament,
    @SerialName("social") Social,
    @SerialName("training") Training,
    @SerialName("generic") Generic;

    val label: String
        get() = when (this) {
            Nets -> t("ev.nets")
            Friendly -> t("ld.friendly")
            LeagueMatch -> t("ld.league")
            Tournament -> t("tn.tournament")
            Social -> t("ld.social")
            Training -> t("ev.training")
            Generic -> t("ev.event")
        }

    /** Nets or training: a session, not a match. Nobody is picked, there is
     *  no opposition and no scorebook, and the question is "Are you coming?". */
    val isPractice: Boolean
        get() = this == Nets || this == Training
}

/**
 * What a nets or training session says beyond its fields — the note, and its
 * place in a weekly series — from the event's free-form `metadata`.
 *
 * Read leniently, a field at a time: metadata is whatever whoever made the
 * event wrote, and a fixture must never fail to show because of it.
 */
data class PracticeDetails(
    val note: String? = null,
    /** From 0. */
    val seriesIndex: Int? = null,
    val seriesCount: Int? = null,
) {
    /** "Week 3 of 8", for one week of a series; null for a session on its own. */
    val weekOf: String?
        get() {
            val i = seriesIndex ?: return null
            val n = seriesCount ?: return null
            return if (n > 1 && i in 0 until n) t("np.week_of", vars = mapOf("i" to i + 1, "n" to n)) else null
        }

    companion object {
        fun of(metadata: JsonElement?): PracticeDetails {
            val fields = metadata as? JsonObject ?: return PracticeDetails()
            fun field(key: String) = fields[key] as? JsonPrimitive
            return PracticeDetails(
                note = field("note")?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() },
                seriesIndex = field("series_index")?.intOrNull,
                seriesCount = field("series_count")?.intOrNull,
            )
        }
    }
}

@Serializable
enum class RsvpStatus {
    @SerialName("going") Going,
    @SerialName("not_going") NotGoing,
    @SerialName("maybe") Maybe,
    @SerialName("invited") Invited;

    val label: String
        get() = when (this) {
            Going -> t("ld.going")
            NotGoing -> t("ld.can_t")
            Maybe -> t("ev.maybe")
            Invited -> t("rest.asked")
        }
}

@Serializable
data class RsvpRequest(val status: RsvpStatus)

/**
 * One of your fixtures with your own answer to it — `GET /events/mine`.
 *
 * A different shape from [FishersEvent], which is `GET /events/{id}`: keyed
 * `event_id`, with the club and venue names already resolved and your answer
 * as `my_answer`. Decoding this list as [FishersEvent] is what made the
 * Fixtures tab fail with "Field 'id' is required", and the home screen quietly
 * say "Nothing in the diary" — `runCatching` turned the decode error into an
 * empty state. `ios/Fishers/Models/Fixtures.swift` has had the right model all
 * along; Android reused the one for a neighbouring endpoint.
 */
@Serializable
data class MyFixture(
    @SerialName("event_id") val id: String,
    @SerialName("club_id") val clubId: String,
    @SerialName("club_name") val clubName: String? = null,
    val title: String,
    val sport: String? = null,
    @SerialName("event_subtype") val subtype: EventSubtype = EventSubtype.Generic,
    val status: EventStatus = EventStatus.Scheduled,
    @SerialName("start_at") val startAt: String,
    @SerialName("end_at") val endAt: String? = null,
    @SerialName("venue_name") val venueName: String? = null,
    @SerialName("opponent_club_id") val opponentClubId: String? = null,
    @SerialName("opponent_club_name") val opponentClubName: String? = null,
    @SerialName("match_id") val matchId: String? = null,
    /** Your answer. The server calls it `my_answer` here and `my_rsvp` on
     *  `GET /events/{id}` — the one place the two endpoints disagree. */
    @SerialName("my_answer") val myRsvp: RsvpStatus? = null,
    @SerialName("fee_amount_cents") val feeAmountCents: Int? = null,
    @SerialName("ticket_price_cents") val ticketPriceCents: Int? = null,
    /** Not sent by `GET /events/mine` yet; read when it is, for a session's note and week. */
    val metadata: JsonElement? = null,
) {
    val startsAt: Instant? get() = runCatching { Instant.parse(startAt) }.getOrNull()

    /** The note and the week, for nets or training; null for anything else. */
    val practice: PracticeDetails?
        get() = if (subtype.isPractice) PracticeDetails.of(metadata) else null

    /** Ahead of us. An unreadable date counts as upcoming rather than hidden:
     *  a captain would rather see a wrong-looking date than no fixture. */
    fun isUpcoming(now: Instant = Instant.now()): Boolean =
        startsAt?.let { it >= now } ?: true

    /** Called off, and the app must say so loudly. */
    val isOff: Boolean
        get() = status == EventStatus.Cancelled || status == EventStatus.Postponed
}

@Serializable
data class FishersEvent(
    val id: String,
    @SerialName("club_id") val clubId: String,
    val title: String,
    /** `cricket`, `football`… — what the club plays. Only a cricket fixture has a scorebook. */
    val sport: String = "cricket",
    @SerialName("team_id") val teamId: String? = null,
    /** The visiting club, when they are on the app too. */
    @SerialName("opponent_club_id") val opponentClubId: String? = null,
    val capacity: Int? = null,
    @SerialName("event_subtype") val subtype: EventSubtype = EventSubtype.Generic,
    val status: EventStatus = EventStatus.Scheduled,
    @SerialName("start_at") val startAt: String,
    @SerialName("end_at") val endAt: String? = null,
    @SerialName("venue_id") val venueId: String? = null,
    /** "Called off — ground unplayable after Friday's rain." */
    @SerialName("status_note") val statusNote: String? = null,
    @SerialName("rescheduled_to") val rescheduledTo: String? = null,
    @SerialName("fee_amount_cents") val feeAmountCents: Int? = null,
    @SerialName("ticket_price_cents") val ticketPriceCents: Int? = null,
    /** This viewer's answer, when the server sends one with the fixture. */
    @SerialName("my_rsvp") val myRsvp: RsvpStatus? = null,
    /** Free-form. For nets and training: `note`, and `series_index` of `series_count`. */
    val metadata: JsonElement? = null,
    /**
     * Whether this person may edit or delete it: whoever set it up, a captain,
     * the secretary. Sent by `GET` and `PATCH /events/{id}` only, so a fixture
     * read from anywhere else offers neither.
     */
    @SerialName("can_edit") val canEdit: Boolean = false,
    /** Captains, vice captains and the secretary: invite, pick the side, call it off. */
    @SerialName("can_manage_squad") val canManageSquad: Boolean = false,
) {
    val startsAt: Instant? get() = runCatching { Instant.parse(startAt) }.getOrNull()

    /** The note and the week, for nets or training; null for anything else. */
    val practice: PracticeDetails?
        get() = if (subtype.isPractice) PracticeDetails.of(metadata) else null

    /**
     * Whether it is still ahead. A fixture with an unreadable date is treated
     * as upcoming rather than hidden: a captain would rather see a fixture with
     * a wrong-looking date than not see it at all.
     */
    fun isUpcoming(now: Instant = Instant.now()): Boolean =
        startsAt?.let { it >= now } ?: true

    /**
     * Called off, and the app must say so loudly. A cancelled fixture that
     * looks like any other is how a side turns up to an empty ground.
     */
    val isOff: Boolean
        get() = status == EventStatus.Cancelled || status == EventStatus.Postponed

    /** A game of cricket, which is the only kind of fixture with a scorebook.
     *  Nets and a quiz night are fixtures too, and offering to score one is
     *  a button that leads nowhere. `EventDetailView.isCricketFixture`. */
    val isCricketMatch: Boolean
        get() = sport.equals("cricket", ignoreCase = true) && subtype in MATCH_KINDS

    /** Whether somebody picks a side for it. A tournament's sides are picked
     *  on the tournament, so only a friendly or a league game has a board here. */
    val hasSelection: Boolean
        get() = subtype == EventSubtype.Friendly || subtype == EventSubtype.LeagueMatch

    private companion object {
        val MATCH_KINDS = setOf(EventSubtype.Friendly, EventSubtype.LeagueMatch, EventSubtype.Tournament)
    }
}

/**
 * Whether the phone shows 24-hour times. The schedule form's clock follows the
 * phone's own setting, and every other time on screen must agree with it: Home
 * said "18:30" while the form beside it said "6:30 PM". Set from the system
 * when the app starts and whenever it comes back to the front.
 */
object ClockStyle {
    @Volatile var is24Hour: Boolean = true
}

/** "13:30" or "1:30 pm", as the phone's clock is set. */
internal fun clockPattern(): String = if (ClockStyle.is24Hour) "HH:mm" else "h:mm a"

/** "Sat 27 Sep, 13:30" — short, and in the reader's own time zone. */
fun formatWhen(iso: String, zone: ZoneId = ZoneId.systemDefault()): String =
    runCatching {
        DateTimeFormatter
            // The app's own language, not the device's. Someone whose phone is
            // in English but who picked ਪੰਜਾਬੀ in the app was reading Punjabi
            // headings above an English date.
            .ofPattern("EEE d MMM, ${clockPattern()}", Locale.forLanguageTag(Strings.language.code))
            .withZone(zone)
            .format(Instant.parse(iso))
    }.getOrDefault(iso)

/** The app's own language, not the device's — see [formatWhen]. */
internal fun appLocale(): Locale = Locale.forLanguageTag(Strings.language.code)

/** "Saturday 27 September 2026". */
fun formatDay(date: java.time.LocalDate): String =
    DateTimeFormatter.ofPattern("EEEE d MMMM yyyy", appLocale()).format(date)

/** "13:30", or "1:30 pm" on a phone set to 12-hour time. */
fun formatTime(time: java.time.LocalTime): String =
    DateTimeFormatter.ofPattern(clockPattern(), appLocale()).format(time)

/** "Saturday 27 September, 13:30 – 18:30" — a fixture's whole afternoon, in the reader's zone. */
fun formatSpan(startIso: String, endIso: String?, zone: ZoneId = ZoneId.systemDefault()): String =
    runCatching {
        val start = Instant.parse(startIso).atZone(zone)
        val day = DateTimeFormatter.ofPattern("EEEE d MMMM", appLocale()).format(start)
        val from = formatTime(start.toLocalTime())
        val to = endIso?.let { runCatching { formatTime(Instant.parse(it).atZone(zone).toLocalTime()) }.getOrNull() }
        if (to != null) "$day, $from – $to" else "$day, $from"
    }.getOrDefault(startIso)
