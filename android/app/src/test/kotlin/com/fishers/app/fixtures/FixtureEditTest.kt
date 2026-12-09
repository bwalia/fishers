package com.fishers.app.fixtures

import com.fishers.app.EnglishStrings
import com.fishers.app.motm.MotmPollView
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneOffset

/** Editing and deleting a fixture from its own page. */
@OptIn(ExperimentalCoroutinesApi::class)
class FixtureEditTest {
    @get:Rule val english = EnglishStrings()

    private val dispatcher = StandardTestDispatcher()

    @Before fun setUp() = Dispatchers.setMain(dispatcher)
    @After fun tearDown() = Dispatchers.resetMain()

    private val home = Venue(id = "v1", clubId = "lords", name = "Lord's")
    private val away = Venue(id = "v2", clubId = "lords", name = "The Parks")

    private val league = FishersEvent(
        id = "e1", clubId = "lords", title = "Lords CC v Hemel CC",
        subtype = EventSubtype.LeagueMatch,
        startAt = "2099-09-27T12:30:00Z", endAt = "2099-09-27T17:30:00Z",
        venueId = "v1", canEdit = true,
    )

    /** Everything the page reads answers; a test overrides what it is about. */
    private open inner class Page(private val event: FishersEvent = league) : FakeFixturesApi() {
        override suspend fun event(id: String) = event
        override suspend fun attendees(id: String) = emptyList<Attendee>()
        override suspend fun myRole(clubId: String) = ClubRole(permissions = listOf("respond_as_player"))
        override suspend fun selectionBoard(id: String): SelectionBoard = throw httpError(403)
        override suspend fun venues(clubId: String) = listOf(home, away)
        override suspend fun cricketMatch(eventId: String): FixtureMatch = throw httpError(404)
        override suspend fun motm(eventId: String): MotmPollView = throw httpError(404)
    }

    /** Remembers every save it is sent, and answers with the fixture as changed. */
    private open inner class Saving(event: FishersEvent = league) : Page(event) {
        val sent = mutableListOf<JsonObject>()
        override suspend fun updateEvent(id: String, body: JsonObject): FishersEvent {
            sent += body
            return league.copy(
                title = (body["title"] as? JsonPrimitive)?.content ?: league.title,
                startAt = (body["start_at"] as? JsonPrimitive)?.content ?: league.startAt,
                endAt = (body["end_at"] as? JsonPrimitive)?.content ?: league.endAt,
                venueId = if ("venue_id" in body) (body["venue_id"] as? JsonPrimitive)?.contentOrNull else league.venueId,
            )
        }
    }

    private fun TestScope.opened(api: FakeFixturesApi): FixtureDetailViewModel {
        val model = FixtureDetailViewModel(api, "e1", "me", zone = ZoneOffset.UTC)
        model.load()
        advanceUntilIdle()
        return model
    }

    // ---- who sees the buttons ----

    @Test
    fun `nobody the server does not name can edit or delete`() = runTest(dispatcher.scheduler) {
        var deleted = false
        val model = opened(object : Page(league.copy(canEdit = false)) {
            override suspend fun deleteEvent(id: String) {
                deleted = true
            }
        })
        assertFalse(model.state.value.canEdit)

        model.startEditing()
        model.delete()
        advanceUntilIdle()

        assertNull("no form opens", model.state.value.draft)
        assertFalse("nothing is sent", deleted)
        assertFalse(model.state.value.deleted)
    }

    @Test
    fun `whoever the server names can`() = runTest(dispatcher.scheduler) {
        val model = opened(Page())
        assertTrue(model.state.value.canEdit)

        model.startEditing()
        advanceUntilIdle()

        val draft = model.state.value.draft!!
        assertEquals("Lords CC v Hemel CC", draft.name)
        assertEquals(LocalDate.of(2099, 9, 27).atTime(12, 30), draft.start)
        assertEquals(LocalDate.of(2099, 9, 27).atTime(17, 30), draft.end)
        assertEquals("v1", draft.venueId)
        assertEquals(listOf(home, away), model.state.value.venues)
    }

    // ---- saving ----

    @Test
    fun `a save sends only what changed and shows the fixture as saved`() = runTest(dispatcher.scheduler) {
        val api = Saving()
        val model = opened(api)
        model.startEditing()
        model.updateDraft(model.state.value.draft!!.copy(name = "  Lords CC v Hemel CC 2nd XI "))
        model.updateDraft(model.state.value.draft!!.copy(venueId = "v2"))

        model.saveEdit()
        advanceUntilIdle()

        assertEquals(
            JsonObject(mapOf("title" to JsonPrimitive("Lords CC v Hemel CC 2nd XI"), "venue_id" to JsonPrimitive("v2"))),
            api.sent.single(),
        )
        val state = model.state.value
        assertNull("the form closes", state.draft)
        assertFalse(state.isSaving)
        assertEquals("Lords CC v Hemel CC 2nd XI", state.event!!.title)
        assertEquals(away, state.venue)
        assertEquals("Fixture updated.", state.message)
    }

    @Test
    fun `moving the start keeps the length and sends the new times`() = runTest(dispatcher.scheduler) {
        val api = Saving()
        val model = opened(api)
        model.startEditing()
        model.updateDraft(model.state.value.draft!!.withStartTime(LocalTime.of(14, 0)))
        assertEquals(LocalDate.of(2099, 9, 27).atTime(19, 0), model.state.value.draft!!.end)

        model.saveEdit()
        advanceUntilIdle()

        assertEquals(
            JsonObject(mapOf("start_at" to JsonPrimitive("2099-09-27T14:00:00Z"), "end_at" to JsonPrimitive("2099-09-27T19:00:00Z"))),
            api.sent.single(),
        )
    }

    /** The server keeps seconds; the form does not. Opening and saving is not a move that tells everybody. */
    @Test
    fun `times a second off the minute are not sent back as a change`() = runTest(dispatcher.scheduler) {
        val api = Saving(league.copy(startAt = "2099-09-27T12:30:01Z", endAt = "2099-09-27T17:29:59.500Z"))
        val model = opened(api)
        model.startEditing()
        model.updateDraft(model.state.value.draft!!.copy(venueId = null))

        model.saveEdit()
        advanceUntilIdle()

        assertEquals(JsonObject(mapOf("venue_id" to JsonNull)), api.sent.single())
    }

    @Test
    fun `a form saved unchanged closes without asking the server`() = runTest(dispatcher.scheduler) {
        val api = Saving()
        val model = opened(api)
        model.startEditing()

        model.saveEdit()
        advanceUntilIdle()

        assertTrue(api.sent.isEmpty())
        assertNull(model.state.value.draft)
    }

    @Test
    fun `a blank name or a finish before the start is said and not sent`() = runTest(dispatcher.scheduler) {
        val api = Saving()
        val model = opened(api)
        model.startEditing()

        model.updateDraft(model.state.value.draft!!.copy(name = "   "))
        assertEquals("Give the fixture a name.", model.state.value.draft!!.nameProblem)
        model.saveEdit()
        advanceUntilIdle()
        assertTrue(api.sent.isEmpty())

        model.updateDraft(model.state.value.draft!!.copy(name = "Lords CC v Hemel CC").withEndTime(LocalTime.of(12, 30)))
        assertNull(model.state.value.draft!!.nameProblem)
        assertEquals("It has to finish after it starts.", model.state.value.draft!!.timeProblem)
        model.saveEdit()
        advanceUntilIdle()
        assertTrue(api.sent.isEmpty())
        assertNotNull("the form stays open", model.state.value.draft)
    }

    @Test
    fun `a save the server refuses keeps the form open and says why`() = runTest(dispatcher.scheduler) {
        val model = opened(object : Page() {
            override suspend fun updateEvent(id: String, body: JsonObject): FishersEvent =
                throw httpError(403, "Only whoever set this fixture up, a captain or the club secretary can change it")
        })
        model.startEditing()
        model.updateDraft(model.state.value.draft!!.copy(name = "Renamed"))

        model.saveEdit()
        advanceUntilIdle()

        val state = model.state.value
        assertNotNull(state.draft)
        assertFalse(state.isSaving)
        assertEquals("Only whoever set this fixture up, a captain or the club secretary can change it", state.editError)
        assertEquals("Lords CC v Hemel CC", state.event!!.title)
    }

    /** `"venue_id": null` is how "not decided yet" is said, and the app's JSON drops nulls from classes. */
    @Test
    fun `clearing the ground survives the app's JSON`() {
        val appJson = Json { ignoreUnknownKeys = true; explicitNulls = false; encodeDefaults = true }
        val body = FixtureEdit(title = "Nets", venueChanged = true, venueId = null).toJson()
        assertEquals("""{"title":"Nets","venue_id":null}""", appJson.encodeToString(JsonObject.serializer(), body))
        assertEquals("{}", appJson.encodeToString(JsonObject.serializer(), FixtureEdit().toJson()))
    }

    // ---- deleting ----

    @Test
    fun `a delete refused for money shows the server's words as they are`() = runTest(dispatcher.scheduler) {
        val why = "Players have been billed for this fixture, so it can't be deleted. Call it off instead."
        val model = opened(object : Page() {
            override suspend fun deleteEvent(id: String): Unit = throw httpError(409, why)
        })

        model.delete()
        advanceUntilIdle()

        val state = model.state.value
        assertEquals(why, state.deleteError)
        assertFalse(state.deleted)
        assertFalse(state.isDeleting)
        assertNotNull("the page stays", state.event)
    }

    @Test
    fun `a delete that works closes the page`() = runTest(dispatcher.scheduler) {
        var deleted: String? = null
        val model = opened(object : Page() {
            override suspend fun deleteEvent(id: String) {
                deleted = id
            }
        })

        model.delete()
        advanceUntilIdle()

        assertEquals("e1", deleted)
        assertTrue(model.state.value.deleted)
        assertFalse(model.state.value.isDeleting)
        assertNull(model.state.value.deleteError)
    }
}
