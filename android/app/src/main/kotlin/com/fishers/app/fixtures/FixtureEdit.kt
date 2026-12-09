package com.fishers.app.fixtures

import com.fishers.app.i18n.t
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.time.Duration
import java.time.Instant
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.ZoneId
import java.time.temporal.ChronoUnit

/**
 * The edit form: the name, when it starts and finishes, and the ground. Times
 * are in the reader's own zone and to the minute, as the pickers show them.
 */
data class FixtureDraft(
    val name: String,
    val start: LocalDateTime,
    val end: LocalDateTime,
    /** Null for "not decided yet". */
    val venueId: String?,
) {
    val nameProblem: String? get() = if (name.isBlank()) t("fe.name_needed") else null
    val timeProblem: String? get() = if (end.isAfter(start)) null else t("fe.finish_after_start")
    val isValid: Boolean get() = nameProblem == null && timeProblem == null

    /**
     * Moving the start moves the finish with it, so the fixture keeps its
     * length: a match moved to next Saturday still finishes on that Saturday.
     */
    fun withStartDate(date: LocalDate): FixtureDraft = startingAt(LocalDateTime.of(date, start.toLocalTime()))
    fun withStartTime(time: LocalTime): FixtureDraft = startingAt(LocalDateTime.of(start.toLocalDate(), time))
    fun withEndDate(date: LocalDate): FixtureDraft = copy(end = LocalDateTime.of(date, end.toLocalTime()))
    fun withEndTime(time: LocalTime): FixtureDraft = copy(end = LocalDateTime.of(end.toLocalDate(), time))

    private fun startingAt(newStart: LocalDateTime): FixtureDraft =
        copy(start = newStart, end = end.plus(Duration.between(start, newStart)))

    companion object {
        /**
         * The fixture as the form shows it. Cut to the minute, so a start the
         * server keeps as 12:30:01 reads as 12:30 and, left alone, is not
         * sent back as a change.
         */
        fun of(event: FishersEvent, zone: ZoneId = ZoneId.systemDefault()): FixtureDraft {
            fun local(at: Instant) = at.atZone(zone).toLocalDateTime().truncatedTo(ChronoUnit.MINUTES)
            val start = local(event.startsAt ?: Instant.now())
            val end = event.endAt?.let { runCatching { Instant.parse(it) }.getOrNull() }?.let(::local)
                ?: start.plus(UNKNOWN_LENGTH)
            return FixtureDraft(event.title, start, end, event.venueId)
        }

        /** For a fixture the server sent without a finish: what scheduling one assumes. */
        private val UNKNOWN_LENGTH: Duration = Duration.ofHours(5)
    }
}

/**
 * What saving the form sends: only what changed, so an edit to the name does
 * not tell everybody the fixture has moved.
 */
data class FixtureEdit(
    val title: String? = null,
    /** RFC 3339, UTC. */
    val startAt: String? = null,
    val endAt: String? = null,
    val venueChanged: Boolean = false,
    /** The new ground when [venueChanged]; null takes it off. */
    val venueId: String? = null,
) {
    val isEmpty: Boolean get() = title == null && startAt == null && endAt == null && !venueChanged

    /**
     * The `PATCH /events/{id}` body. Built by hand rather than from a class:
     * the app's JSON leaves nulls out, and an explicit `"venue_id": null` is
     * how "not decided yet" is said. A key left out is left alone.
     */
    fun toJson(): JsonObject = buildJsonObject {
        title?.let { put("title", it) }
        startAt?.let { put("start_at", it) }
        endAt?.let { put("end_at", it) }
        if (venueChanged) put("venue_id", venueId?.let(::JsonPrimitive) ?: JsonNull)
    }

    companion object {
        /** From what the form opened with to what it holds now. */
        fun between(before: FixtureDraft, after: FixtureDraft, zone: ZoneId = ZoneId.systemDefault()): FixtureEdit {
            fun instant(at: LocalDateTime) = at.atZone(zone).toInstant().toString()
            val name = after.name.trim()
            val venueChanged = after.venueId != before.venueId
            return FixtureEdit(
                title = name.takeIf { it != before.name.trim() },
                startAt = after.start.takeIf { it != before.start }?.let(::instant),
                endAt = after.end.takeIf { it != before.end }?.let(::instant),
                venueChanged = venueChanged,
                venueId = after.venueId.takeIf { venueChanged },
            )
        }
    }
}
