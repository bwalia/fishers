package com.fishers.app.home

import com.fishers.app.FakeFishersApi
import com.fishers.app.chat.ConversationSummary
import com.fishers.app.clubs.Club
import com.fishers.app.fixtures.EventStatus
import com.fishers.app.fixtures.MyFixture
import com.fishers.app.fixtures.RsvpRequest
import com.fishers.app.fixtures.RsvpStatus
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.io.IOException
import java.time.Instant

@OptIn(ExperimentalCoroutinesApi::class)
class HomeTest {

    // `runTest` builds its own TestCoroutineScheduler unless it is handed
    // one, and a bare StandardTestDispatcher() builds a second. Work launched
    // on viewModelScope then sits on the dispatcher's scheduler while
    // advanceUntilIdle() drains runTest's, so the assertions run before the
    // view model has done anything — sometimes. It passed on every machine
    // here and failed in CI, which is the worst way to find out.
    private val dispatcher = StandardTestDispatcher()

    @Before fun setUp() = Dispatchers.setMain(dispatcher)
    @After fun tearDown() = Dispatchers.resetMain()

    private val now = Instant.parse("2026-09-23T12:00:00Z")

    private fun event(id: String, at: String, status: EventStatus = EventStatus.Scheduled) =
        MyFixture(id = id, clubId = "c", title = id, startAt = at, status = status)

    private fun chat(unread: Long) = ConversationSummary(
        id = "c$unread", kind = "club", title = "t",
        updatedAt = "2026-09-23T10:00:00Z", unreadCount = unread,
    )

    @Test
    fun `next up is the soonest fixture that is still on`() = runTest(dispatcher.scheduler) {
        val model = HomeViewModel(object : FakeFishersApi() {
            override suspend fun myFixtures() = listOf(
                event("later", "2026-10-01T12:00:00Z"),
                // Sooner, but called off — turning up to this is the mistake.
                event("cancelled", "2026-09-24T12:00:00Z", EventStatus.Cancelled),
                event("past", "2026-09-01T12:00:00Z"),
                event("soonest", "2026-09-26T12:00:00Z"),
            )
            override suspend fun conversations() = emptyList<ConversationSummary>()
            override suspend fun myClubs() = emptyList<Club>()
        })

        model.load(now)
        advanceUntilIdle()

        assertEquals("soonest", model.state.value.next?.id)
    }

    @Test
    fun `unread counts are added up across every thread`() = runTest(dispatcher.scheduler) {
        val model = HomeViewModel(object : FakeFishersApi() {
            override suspend fun myFixtures() = emptyList<MyFixture>()
            override suspend fun conversations() = listOf(chat(2), chat(0), chat(5))
            override suspend fun myClubs() = listOf(Club("1", "Lords"), Club("2", "Hemel"))
        })

        model.load(now)
        advanceUntilIdle()

        assertEquals(7L, model.state.value.unreadChats)
        assertEquals(2, model.state.value.clubCount)
    }

    /**
     * Each tile stands on its own. An overview that goes blank because the
     * chat service is unhappy is worse than one that is a tile short.
     */
    @Test
    fun `one endpoint failing costs its own tile and nothing else`() = runTest(dispatcher.scheduler) {
        val model = HomeViewModel(object : FakeFishersApi() {
            override suspend fun myFixtures() = listOf(event("next", "2026-09-26T12:00:00Z"))
            override suspend fun conversations(): List<ConversationSummary> =
                throw IOException("chat is down")
            override suspend fun myClubs() = listOf(Club("1", "Lords"))
        })

        model.load(now)
        advanceUntilIdle()

        assertEquals("next", model.state.value.next?.id)
        assertEquals(1, model.state.value.clubCount)
        assertNull("the tile that failed is unknown, not zero", model.state.value.unreadChats)
        assertNull("and nothing shouts about it", model.state.value.error)
    }

    /**
     * Opening the app at a ground with no signal: a secretary is not told
     * they are in no club, and nobody is told there is nothing in the diary.
     */
    @Test
    fun `no signal is unknown, not none, and offers the matches on this phone`() = runTest(dispatcher.scheduler) {
        val model = HomeViewModel(object : FakeFishersApi() {
            override suspend fun myFixtures(): List<MyFixture> = throw IOException("no signal")
            override suspend fun conversations(): List<ConversationSummary> = throw IOException("no signal")
            override suspend fun myClubs(): List<Club> = throw IOException("no signal")
        })

        model.load(now)
        advanceUntilIdle()

        val state = model.state.value
        assertNull("not \"you're not in a club yet\"", state.clubCount)
        assertNull(state.unreadChats)
        assertTrue("not \"nothing in the diary\"", state.fixturesFailed)
        assertTrue(state.offline)
    }

    /** Everything failing is worth saying, because the screen is then empty. */
    @Test
    fun `everything failing does say so`() = runTest(dispatcher.scheduler) {
        val model = HomeViewModel(object : FakeFishersApi() {
            override suspend fun myFixtures(): List<MyFixture> = throw IOException("down")
            override suspend fun conversations(): List<ConversationSummary> =
                throw IOException("down")
            override suspend fun myClubs(): List<Club> = throw IOException("down")
        })

        model.load(now)
        advanceUntilIdle()

        assertTrue(model.state.value.error!!.contains("connection"))
    }

    private fun answering(sent: suspend (RsvpRequest) -> Unit) = HomeViewModel(object : FakeFishersApi() {
        override suspend fun myFixtures() = listOf(event("next", "2026-09-26T12:00:00Z"))
        override suspend fun conversations() = emptyList<ConversationSummary>()
        override suspend fun myClubs() = emptyList<Club>()
        override suspend fun rsvp(id: String, body: RsvpRequest) = sent(body)
    })

    @Test
    fun `one tap answers the next match`() = runTest(dispatcher.scheduler) {
        val sent = mutableListOf<RsvpStatus>()
        val model = answering { sent += it.status }
        model.load(now); advanceUntilIdle()
        model.answer(model.state.value.next!!, RsvpStatus.Going)
        assertEquals("shown before it is sent", RsvpStatus.Going, model.state.value.next?.myRsvp)
        advanceUntilIdle()
        assertEquals(listOf(RsvpStatus.Going), sent)
        assertEquals(RsvpStatus.Going, model.state.value.next?.myRsvp)
        assertTrue(!model.state.value.answerFailed && !model.state.value.answering)
    }

    @Test
    fun `an answer that did not arrive is taken back`() = runTest(dispatcher.scheduler) {
        val model = answering { throw IOException("no signal") }
        model.load(now); advanceUntilIdle()
        model.answer(model.state.value.next!!, RsvpStatus.Going); advanceUntilIdle()
        assertNull(model.state.value.next?.myRsvp)
        assertTrue(model.state.value.answerFailed)
    }
}
