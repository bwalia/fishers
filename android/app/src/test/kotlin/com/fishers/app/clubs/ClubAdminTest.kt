package com.fishers.app.clubs

import com.fishers.app.EnglishStrings
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import kotlinx.serialization.json.Json
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class ClubAdminTest {
    @get:Rule val english = EnglishStrings()

    private val dispatcher = StandardTestDispatcher()

    @Before fun setUp() = Dispatchers.setMain(dispatcher)
    @After fun tearDown() = Dispatchers.resetMain()

    private val policy = ClubSettings("suggest", confirmLeadHours = 48, dropLeadHours = 24, feeChaseAfterHours = 24, feeChaseMaxReminders = 3)

    private open class Admin : FakeClubsApi() {
        val calls = mutableListOf<String>()
        var added: AddMemberBody? = null
        var role: RoleBody? = null
        var invited: CreateInviteBody? = null
        val saved = mutableListOf<ClubSettings>()
        override suspend fun addMember(clubId: String, body: AddMemberBody) {
            calls += "add"
            added = body
        }
        override suspend fun setRole(clubId: String, userId: String, body: RoleBody) {
            calls += "role:$userId"
            role = body
        }
        override suspend fun removeMember(clubId: String, userId: String) {
            calls += "remove:$userId"
        }
        override suspend fun createInvite(body: CreateInviteBody): ClubInvite {
            invited = body
            return ClubInvite("i1", "club", body.targetId, "tok123")
        }
        override suspend fun updateSettings(clubId: String, body: ClubSettings): ClubSettings {
            saved += body
            return body
        }
    }

    @Test
    fun `adding somebody sends what they signed up with and the role, then the roster is re-read`() =
        runTest(dispatcher.scheduler) {
            val api = Admin()
            val model = ClubAdminViewModel(api, "c1", "https://x")

            model.addMember("  +44 7700 900123 ", UserRole.TeamCaptain)
            advanceUntilIdle()

            assertEquals(AddMemberBody("+44 7700 900123", "team_captain"), api.added)
            assertEquals(1, model.state.value.changed)
            assertNull(model.state.value.error)
        }

    @Test
    fun `nothing typed is nothing sent`() = runTest(dispatcher.scheduler) {
        val api = Admin()
        val model = ClubAdminViewModel(api, "c1", "https://x")
        model.addMember("   ", UserRole.Member)
        advanceUntilIdle()
        assertTrue(api.calls.isEmpty())
    }

    /** The API's words are the whole answer here, and "HTTP 409" is not. */
    @Test
    fun `standing down the last secretary is refused in the server's words`() = runTest(dispatcher.scheduler) {
        val model = ClubAdminViewModel(object : Admin() {
            override suspend fun setRole(clubId: String, userId: String, body: RoleBody) =
                throw refused(409, "this is the club's last secretary — appoint another one first")
        }, "c1", "https://x")
        val ravi = ClubMemberDetail("u1", "Ravi", role = UserRole.ClubAdmin)

        model.setRole(ravi, RoleChoice(UserRole.Member))
        advanceUntilIdle()

        assertEquals("this is the club's last secretary — appoint another one first", model.state.value.error)
        assertEquals("the roster did not change, so it is not re-read", 0, model.state.value.changed)
        model.dismissError()
        assertNull(model.state.value.error)
    }

    @Test
    fun `nobody but a stranger to the club is told it could not find them`() = runTest(dispatcher.scheduler) {
        val model = ClubAdminViewModel(object : Admin() {
            override suspend fun addMember(clubId: String, body: AddMemberBody) =
                throw refused(404, "nobody with that email or number has a Fishers account yet")
        }, "c1", "https://x")
        model.addMember("someone@example.com", UserRole.Member)
        advanceUntilIdle()
        assertEquals("nobody with that email or number has a Fishers account yet", model.state.value.error)
    }

    @Test
    fun `a secretary who captains is sent as one, and a captain flag means nothing on anyone else`() =
        runTest(dispatcher.scheduler) {
            val api = Admin()
            val model = ClubAdminViewModel(api, "c1", "https://x")
            val tom = ClubMemberDetail("u2", "Tom")

            model.setRole(tom, RoleChoice(UserRole.ClubAdmin, isCaptain = true))
            advanceUntilIdle()
            assertEquals(RoleBody("club_admin", captain = true), api.role)

            model.setRole(tom, RoleChoice(UserRole.TeamViceCaptain, isCaptain = true))
            advanceUntilIdle()
            assertEquals(RoleBody("team_vice_captain", captain = false), api.role)
            assertEquals(2, model.state.value.changed)
        }

    @Test
    fun `choosing the role somebody already has sends nothing`() = runTest(dispatcher.scheduler) {
        val api = Admin()
        val model = ClubAdminViewModel(api, "c1", "https://x")
        val ravi = ClubMemberDetail("u1", "Ravi", role = UserRole.ClubAdmin, isCaptain = true)
        model.setRole(ravi, RoleChoice(UserRole.ClubAdmin, isCaptain = true))
        advanceUntilIdle()
        assertTrue(api.calls.isEmpty())
    }

    @Test
    fun `removing somebody re-reads the roster`() = runTest(dispatcher.scheduler) {
        val api = Admin()
        val model = ClubAdminViewModel(api, "c1", "https://x")
        model.remove(ClubMemberDetail("u9", "Gone Gary"))
        advanceUntilIdle()
        assertEquals(listOf("remove:u9"), api.calls)
        assertEquals(1, model.state.value.changed)
    }

    /**
     * A one-person link opens on the website, which is where the App Link
     * lands too. An address goes with it only when it is one: a mobile number
     * typed in the same box is not an email to look somebody up by.
     */
    @Test
    fun `a one-person invite makes a link on the site, with an address only when there is one`() =
        runTest(dispatcher.scheduler) {
            val api = Admin()
            val model = ClubAdminViewModel(api, "c1", "https://www.gullycricket.app/")

            model.makeInvite(" new@player.com ")
            advanceUntilIdle()
            assertEquals(CreateInviteBody("club", "c1", "new@player.com"), api.invited)
            assertEquals("https://www.gullycricket.app/invite/tok123", model.state.value.inviteUrl)

            model.makeInvite("07700 900123")
            advanceUntilIdle()
            assertNull(api.invited!!.invitedEmail)

            model.clearInvite()
            assertNull(model.state.value.inviteUrl)
        }

    @Test
    fun `loading reads the role, the policy and the fees, and a 403 on fees is no error`() =
        runTest(dispatcher.scheduler) {
            val model = ClubAdminViewModel(object : Admin() {
                override suspend fun myRole(clubId: String) = ClubRoleInfo(UserRole.Member)
                override suspend fun settings(clubId: String) = policy
                override suspend fun outstandingFees(clubId: String): OutstandingFees =
                    throw refused(403, "captains only")
            }, "c1", "https://x")
            model.load()
            advanceUntilIdle()

            val state = model.state.value
            assertEquals(policy, state.settings)
            assertNull(state.fees)
            assertNull(state.error)
            assertFalse(state.canManage)
            assertFalse(state.canChase)
        }

    /** A stepper fires on every press, and each press should not be a round trip. */
    @Test
    fun `quick changes to the policy are saved once, with the last values`() = runTest(dispatcher.scheduler) {
        val api = object : Admin() {
            override suspend fun myRole(clubId: String) = ClubRoleInfo(UserRole.ClubAdmin, isSecretary = true)
            override suspend fun settings(clubId: String) = policy
            override suspend fun outstandingFees(clubId: String) = OutstandingFees()
        }
        val model = ClubAdminViewModel(api, "c1", "https://x")
        model.load()
        advanceUntilIdle()

        model.changeSettings { it.copy(confirmLeadHours = it.confirmLeadHours + 6) }
        advanceTimeBy(100)
        model.changeSettings { it.copy(confirmLeadHours = it.confirmLeadHours + 6) }
        advanceTimeBy(100)
        model.changeSettings { it.copy(selectionAutonomy = "auto_publish") }
        assertEquals("shown at once", 60, model.state.value.settings!!.confirmLeadHours)
        assertTrue("not saved yet", api.saved.isEmpty())

        advanceUntilIdle()
        assertEquals(listOf(policy.copy(confirmLeadHours = 60, selectionAutonomy = "auto_publish")), api.saved)
    }

    @Test
    fun `the policy is held to what the server accepts`() = runTest(dispatcher.scheduler) {
        val api = object : Admin() {
            override suspend fun settings(clubId: String) = policy
            override suspend fun myRole(clubId: String) = ClubRoleInfo(UserRole.ClubAdmin, isSecretary = true)
            override suspend fun outstandingFees(clubId: String) = OutstandingFees()
        }
        val model = ClubAdminViewModel(api, "c1", "https://x", saveDelayMs = 0)
        model.load()
        advanceUntilIdle()

        model.changeSettings { it.copy(dropLeadHours = -6, feeChaseMaxReminders = 11, feeChaseAfterHours = 400) }
        advanceUntilIdle()

        val sent = api.saved.single()
        assertEquals(0, sent.dropLeadHours)
        assertEquals(10, sent.feeChaseMaxReminders)
        assertEquals(336, sent.feeChaseAfterHours)
    }

    @Test
    fun `a refused policy shows what is actually in force`() = runTest(dispatcher.scheduler) {
        val api = object : Admin() {
            override suspend fun settings(clubId: String) = policy
            override suspend fun myRole(clubId: String) = ClubRoleInfo(UserRole.Member)
            override suspend fun outstandingFees(clubId: String) = OutstandingFees()
            override suspend fun updateSettings(clubId: String, body: ClubSettings): ClubSettings =
                throw refused(403, "you need manage_club_ops for that")
        }
        val model = ClubAdminViewModel(api, "c1", "https://x", saveDelayMs = 0)
        model.load()
        advanceUntilIdle()

        model.changeSettings { it.copy(selectionAutonomy = "off") }
        advanceUntilIdle()

        assertEquals(policy, model.state.value.settings)
        assertEquals("you need manage_club_ops for that", model.state.value.error)
    }

    @Test
    fun `chasing fees says it went, and shows the counts after`() = runTest(dispatcher.scheduler) {
        var chased = false
        val owed = OutstandingFee("u1", "Tom", "e1", "Watford away", "2026-11-08T13:00:00Z", 1200, "GBP", 1)
        val model = ClubAdminViewModel(object : Admin() {
            override suspend fun chaseFees(clubId: String) {
                chased = true
            }
            override suspend fun outstandingFees(clubId: String) =
                OutstandingFees(1200, 1, listOf(owed.copy(remindersSent = if (chased) 2 else 1)))
        }, "c1", "https://x")

        model.chaseFees()
        advanceUntilIdle()

        assertTrue(chased)
        assertEquals("Reminders sent.", model.state.value.note)
        assertEquals(2, model.state.value.fees!!.owed.single().remindersSent)
        assertFalse(model.state.value.isChasing)
    }

    @Test
    fun `an API from before plans answers 404, and the rest still loads`() = runTest(dispatcher.scheduler) {
        val model = ClubAdminViewModel(object : Admin() {
            override suspend fun myRole(clubId: String) = ClubRoleInfo(UserRole.ClubAdmin, isSecretary = true)
            override suspend fun settings(clubId: String) = policy
            override suspend fun outstandingFees(clubId: String) = OutstandingFees()
            override suspend fun plan(clubId: String): ClubPlan = throw refused(404, "not found")
        }, "c1", "https://x")
        model.load()
        advanceUntilIdle()

        assertNull(model.state.value.plan)
        assertEquals(policy, model.state.value.settings)
        assertTrue(model.state.value.canManage)
    }

    /** Status only, in the website's order — and never anything to buy. */
    @Test
    fun `the club plan says where it stands`() {
        val json = Json { ignoreUnknownKeys = true; explicitNulls = false }
        fun plan(source: String?, subscription: String = "null", left: String = "null") = json.decodeFromString<ClubPlan>(
            """{"for_sale":true,"has_plan":true,"source":${source?.let { "\"$it\"" }},
               "free_until":"2027-03-31T22:59:59Z","features":["assistant","statement_import","books"],
               "can_manage":true,"is_officer":true,"assistant_free_left":$left,"free_assistant_runs":5,
               "intervals":["month","year"],"subscription":$subscription}""",
        )
        fun sub(status: String, cancel: Boolean = false) =
            """{"status":"$status","interval":"year","current_period_end":"2027-06-30T23:30:00Z","cancel_at_period_end":$cancel}"""

        assertTrue(plan("free_period").shown)
        assertFalse("a ring that doesn't sell it", plan("free_period").copy(forSale = false).shown)
        assertFalse("not an officer", plan("free_period").copy(isOfficer = false).shown)

        // The founding date is the end of 31 March in the UK, not 1 April anywhere.
        assertEquals("Free until 31 March 2027.", plan("free_period").status)
        assertEquals("The last payment didn't go through.", plan("subscription", sub("past_due", cancel = true)).status)
        // UK time, not UTC: 23:30Z on 30 June is 1 July in London.
        assertEquals("Subscribed, yearly. Ends on 1 July 2027.", plan("subscription", sub("active", cancel = true)).status)
        assertEquals("Subscribed, yearly. The first payment is on 1 July 2027.", plan("subscription", sub("trialing")).status)
        assertEquals("Subscribed, yearly. Renews on 1 July 2027.", plan("subscription", sub("active")).status)
        assertNull("officers aren't told the billing", plan("subscription").status)
        assertEquals("This club doesn't have the Club plan.", plan(null).status)

        assertNull(plan(null).assistantLeft)
        assertEquals(
            "Without the plan, the assistant has 2 of 5 free runs left this month.",
            plan(null, left = "2").assistantLeft,
        )
    }

    @Test
    fun `an API from before card payments answers 404, and there is no row`() = runTest(dispatcher.scheduler) {
        val model = ClubAdminViewModel(object : Admin() {
            override suspend fun myRole(clubId: String) = ClubRoleInfo(UserRole.ClubAdmin, isSecretary = true)
            override suspend fun stripe(clubId: String): ClubStripe = throw refused(404, "not found")
        }, "c1", "https://x")
        model.load()
        advanceUntilIdle()

        assertNull(model.state.value.stripe)
        assertTrue(model.state.value.canManage)
    }

    @Test
    fun `the card payments status is read with the rest`() = runTest(dispatcher.scheduler) {
        val model = ClubAdminViewModel(object : Admin() {
            override suspend fun stripe(clubId: String) = ClubStripe(state = "connected", accountName = "Fishers CC")
        }, "c1", "https://x")
        model.load()
        advanceUntilIdle()

        assertEquals(StripeLink.Connected, model.state.value.stripe?.link)
    }

    /** Status only, in the website's words, and never anything to tap or pay. */
    @Test
    fun `card payments say where they stand`() {
        val json = Json { ignoreUnknownKeys = true; explicitNulls = false }
        fun stripe(body: String) = json.decodeFromString<ClubStripe>(body)

        val connected = stripe(
            """{"state":"connected","account_name":"Fishers CC","connected_at":"2027-01-02T10:00:00Z",
               "cards_enabled":true,"platform_cards":false,"can_manage":true,"something_new":[1,2]}""",
        )
        assertEquals(StripeLink.Connected, connected.link)
        assertEquals("Connected: card payments go to Fishers CC", connected.status)
        assertTrue(connected.cardsEnabled)
        assertTrue(connected.canManage)

        assertEquals(
            "Connected: card payments go to the club's own Stripe account",
            stripe("""{"state":"connected","account_name":null}""").status,
        )
        assertEquals("Stripe needs more details", stripe("""{"state":"needs_details"}""").status)
        assertEquals(StripeLink.NeedsDetails, stripe("""{"state":"needs_details"}""").link)
        assertEquals("Not connected", stripe("""{"state":"not_connected"}""").status)
        // Nothing said at all is the same as not connected.
        assertEquals(StripeLink.NotConnected, stripe("{}").link)
        assertFalse(stripe("{}").canManage)
        // A state from a newer server: no row, rather than a wrong one.
        assertFalse(stripe("""{"state":"restricted"}""").shown)
        assertNull(stripe("""{"state":"restricted"}""").status)

        // The brand's site, the way people type it.
        assertEquals("Manage card payments on gullycricket.app.", stripeManageNote("www.gullycricket.app"))
        assertEquals("Manage card payments on fishers.cloud.", stripeManageNote("www.fishers.cloud"))
    }

    @Test
    fun `a fee reads in its own currency`() {
        assertEquals("£12.00", money(1200, "GBP"))
        assertEquals("₹600.00", money(60000, "INR"))
        assertEquals("no currency is the club's pounds", "£0.50", money(50, null))
    }
}
