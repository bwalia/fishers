package com.fishers.app.net

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import retrofit2.http.Body
import retrofit2.http.DELETE
import retrofit2.http.GET
import retrofit2.http.PATCH
import retrofit2.http.POST
import retrofit2.http.PUT
import retrofit2.http.Path
import retrofit2.http.Query

/**
 * The server's own shapes, from `backend/domain/src/user.rs`. Named as the wire
 * names them: these are a contract, not a place to improve on someone's
 * spelling, and a rename here is a bug the compiler cannot see.
 */
@Serializable
data class LoginRequest(
    /** An email or a mobile number — the server takes either. */
    val identifier: String,
    val password: String,
)

/**
 * One of `email` or `phone` is required — the server says which is missing
 * rather than insisting on an address somebody may not have.
 */
@Serializable
data class SignupRequest(
    val name: String,
    val email: String? = null,
    val phone: String? = null,
    val password: String,
)

/**
 * `GET /auth/google`: whether this server offers Google sign-in, and the public
 * client ids to ask Google with. Android needs the *web* one — see
 * [com.fishers.app.session.requestGoogleIdToken]. The iPhone's is carried so the
 * shape matches the server's and nobody has to wonder where it went.
 */
@Serializable
data class GoogleConfig(
    val enabled: Boolean = false,
    @SerialName("client_id") val clientId: String? = null,
    @SerialName("ios_client_id") val iosClientId: String? = null,
)

/** `POST /auth/google`. The server calls the ID token `credential`. */
@Serializable
data class GoogleSignInRequest(
    val credential: String,
)

/**
 * `POST /me/delete`. Absent for an account with no password — one that signs in
 * with Google — where the live session is the proof. POST rather than DELETE
 * because the password travels in the body.
 */
@Serializable
data class DeleteAccountRequest(
    val password: String? = null,
)

/** `PATCH /me` leaves everything it is not sent alone, so this is the one field. */
@Serializable
data class RoleIntentPatch(
    @SerialName("role_intent") val roleIntent: String,
)

@Serializable
data class RefreshRequest(
    @SerialName("refresh_token") val refreshToken: String,
)

@Serializable
data class AuthTokens(
    @SerialName("access_token") val accessToken: String,
    @SerialName("refresh_token") val refreshToken: String,
    @SerialName("token_type") val tokenType: String = "Bearer",
    @SerialName("expires_in") val expiresIn: Long = 0,
    val user: PublicUser? = null,
) {
    fun asTokens() = Tokens(access = accessToken, refresh = refreshToken)
}

/**
 * Only what signing in needs for now. The server sends a good deal more, and
 * `ignoreUnknownKeys` means the rest arriving early breaks nothing — a field
 * added server-side should never take the app down.
 */
@Serializable
data class PublicUser(
    val id: String,
    val name: String,
    val email: String? = null,
    val phone: String? = null,
    @SerialName("avatar_url") val avatarUrl: String? = null,
    @SerialName("role_intent") val roleIntent: String? = null,
)

interface FishersApi {
    @POST("auth/login")
    suspend fun login(@Body body: LoginRequest): AuthTokens

    @POST("auth/signup")
    suspend fun signup(@Body body: SignupRequest): AuthTokens

    @POST("auth/refresh")
    suspend fun refresh(@Body body: RefreshRequest): AuthTokens

    @GET("auth/google")
    suspend fun googleConfig(): GoogleConfig

    /**
     * One button signs in or registers. The reply is the usual tokens plus a
     * `created` flag the website uses to ask a new player what they are here
     * for; ignored here, because `ignoreUnknownKeys` says it may be.
     */
    @POST("auth/google")
    suspend fun googleSignIn(@Body body: GoogleSignInRequest): AuthTokens

    /** 204 on success. Cannot be undone; the account is anonymised, not parked. */
    @POST("me/delete")
    suspend fun deleteAccount(@Body body: DeleteAccountRequest)

    @GET("me")
    suspend fun me(): PublicUser

    @PATCH("me")
    suspend fun setRoleIntent(@Body body: RoleIntentPatch): PublicUser

    // ---- Reporting something, and blocking somebody ----

    @POST("reports")
    suspend fun report(@Body body: com.fishers.app.safety.ReportRequest)

    @POST("me/blocks")
    suspend fun block(@Body body: com.fishers.app.safety.BlockRequest)

    @DELETE("me/blocks/{userId}")
    suspend fun unblock(@Path("userId") userId: String)

    @GET("me/blocks")
    suspend fun blockedUsers(): List<com.fishers.app.safety.BlockedUser>

    // ---- Umpiring ----

    @GET("me/umpiring")
    suspend fun myUmpiring(): com.fishers.app.umpire.UmpireProfile

    @GET("users/{id}/umpiring")
    suspend fun umpiringOf(@Path("id") userId: String): com.fishers.app.umpire.UmpireProfile

    @PATCH("me/umpiring")
    suspend fun setUmpiring(
        @Body body: com.fishers.app.umpire.UmpiringPatch,
    ): com.fishers.app.umpire.UmpireProfile

    @GET("me/umpiring/pending")
    suspend fun pendingUmpireReviews(): List<com.fishers.app.umpire.PendingUmpireReview>

    @GET("cricket/matches/{id}/umpires")
    suspend fun matchUmpires(@Path("id") matchId: String): List<com.fishers.app.umpire.MatchUmpire>

    @PUT("cricket/matches/{id}/umpires/{userId}/review")
    suspend fun reviewUmpire(
        @Path("id") matchId: String,
        @Path("userId") umpireId: String,
        @Body body: com.fishers.app.umpire.UmpireReviewBody,
    ): com.fishers.app.umpire.UmpireReview

    @DELETE("cricket/matches/{id}/umpires/{userId}/review")
    suspend fun withdrawUmpireReview(
        @Path("id") matchId: String,
        @Path("userId") umpireId: String,
    )

    @GET("clubs/{id}/umpires")
    suspend fun clubUmpires(@Path("id") clubId: String): List<com.fishers.app.umpire.AvailableUmpire>

    // ---- chat ----

    @GET("conversations")
    suspend fun conversations(): List<com.fishers.app.chat.ConversationSummary>

    @GET("conversations/{id}/messages")
    suspend fun messages(@Path("id") id: String): List<com.fishers.app.chat.ChatMessage>

    @POST("conversations/{id}/messages")
    suspend fun postMessage(
        @Path("id") id: String,
        @Body body: com.fishers.app.chat.PostMessageRequest,
    ): com.fishers.app.chat.ChatMessage

    @GET("conversations/{id}/proposals")
    suspend fun proposals(@Path("id") id: String): List<com.fishers.app.chat.AgentProposal>

    @POST("agent/proposals/{id}/apply")
    suspend fun applyProposal(@Path("id") id: String): com.fishers.app.chat.AgentProposal

    @POST("agent/proposals/{id}/dismiss")
    suspend fun dismissProposal(@Path("id") id: String): com.fishers.app.chat.AgentProposal

    // ---- cricket ----

    @GET("events/{id}/cricket-match")
    suspend fun cricketMatch(@Path("id") eventId: String): com.fishers.app.cricket.CricketMatch

    @GET("cricket/matches/{id}/events")
    suspend fun scoringEvents(
        @Path("id") matchId: String,
    ): List<com.fishers.app.cricket.ScoringEvent>

    @POST("cricket/matches/{id}/events")
    suspend fun postScoringEvents(
        @Path("id") matchId: String,
        @Body body: com.fishers.app.cricket.EventsBatch,
    ): com.fishers.app.cricket.CricketMatch

    // ---- the shop ----

    /**
     * What is for sale across every club, not just one. A club with a spare set
     * of pads needs a bigger room than its own membership.
     */
    @GET("marketplace")
    suspend fun marketplace(
        @Query("condition") condition: String? = null,
        @Query("q") search: String? = null,
    ): List<com.fishers.app.shop.Product>

    @GET("marketplace/{id}")
    suspend fun marketItem(@Path("id") id: String): com.fishers.app.shop.MarketListing

    /**
     * Open a conversation with whoever is selling it. Asking twice returns the
     * same thread rather than a second one, so the button is safe to press again.
     */
    @POST("marketplace/{id}/enquire")
    suspend fun enquire(@Path("id") id: String): com.fishers.app.shop.EnquiryStarted

    /** Reserving it. No money changes hands — the seller is told, and that is all. */
    @POST("orders")
    suspend fun placeOrder(
        @Body body: com.fishers.app.shop.PlaceOrderRequest,
    ): com.fishers.app.shop.OrderResponse

    // ---- scores from the wider game ----

    /**
     * Internationals and domestic cricket.
     *
     * Answered from our own database. The feed behind it allows a hundred
     * requests a day for the whole deployment, so it is read by a background
     * job and never by a phone — which is why this can be called as freely as
     * any other endpoint.
     */
    @GET("cricket/world-scores")
    suspend fun worldScores(): com.fishers.app.scores.WorldScores

    /**
     * One outside match in full. Costs the server a request for this one match,
     * where the list costs one for every match being played anywhere — guarded
     * there: a finished card is fetched once and never again.
     */
    @GET("cricket/world-scores/{id}")
    suspend fun worldMatch(@Path("id") id: String): com.fishers.app.scores.WorldMatchDetailView

    // ---- clubs ----

    /** The clubs this person is in. `/clubs` rather than `/me/clubs`: the
     *  latter is the paged, searchable one and answers `{"items": [...]}`,
     *  which decoded as a bare list left the home screen saying "You are not
     *  in a club yet" to someone who runs one. Nothing here pages or filters. */
    @GET("clubs")
    suspend fun myClubs(): List<com.fishers.app.clubs.Club>

    @GET("clubs/{id}/members")
    suspend fun clubMembers(@Path("id") id: String): List<com.fishers.app.clubs.ClubMemberDetail>

    @GET("clubs/{id}/teams")
    suspend fun clubTeams(@Path("id") id: String): List<com.fishers.app.clubs.Team>

    /** What this person may do in one club. The close-the-season box asks
     *  before it shows itself, as the website's club page does. */
    @GET("clubs/{id}/my-role")
    suspend fun myClubRole(@Path("id") id: String): com.fishers.app.season.MyClubRole

    /** The club's open link, or a bare JSON `null` while it is off — which the
     *  converter cannot decode into a class, hence the raw element. */
    @GET("clubs/{id}/join-link")
    suspend fun clubJoinLink(@Path("id") id: String): kotlinx.serialization.json.JsonElement

    /** Switch it on, or get the one already on; `fresh` replaces it. */
    @POST("clubs/{id}/join-link")
    suspend fun makeClubJoinLink(
        @Path("id") id: String,
        @Body body: com.fishers.app.clubs.MakeJoinLink,
    ): com.fishers.app.clubs.ClubJoinLink

    @DELETE("clubs/{id}/join-link")
    suspend fun stopClubJoinLink(@Path("id") id: String)

    // ---- the season ----

    /** This person's season. Both optional: the API picks the latest season
     *  they played, and all their clubs, when left out. */
    @GET("me/game")
    suspend fun myGame(
        @Query("season") season: Int? = null,
        @Query("club_id") clubId: String? = null,
    ): com.fishers.app.season.PlayerGame

    /** A club-mate's season. 403 for anyone who shares no club with them. */
    @GET("users/{id}/game")
    suspend fun playerGame(
        @Path("id") userId: String,
        @Query("season") season: Int? = null,
    ): com.fishers.app.season.PlayerGame

    /** Members only. */
    @GET("clubs/{id}/season")
    suspend fun clubSeason(
        @Path("id") clubId: String,
        @Query("season") season: Int? = null,
    ): com.fishers.app.season.ClubSeason

    /** What closing would do. Refused for anyone without `manage_club_ops`. */
    @GET("clubs/{id}/seasons/{year}/close")
    suspend fun closeSeasonPreview(
        @Path("id") clubId: String,
        @Path("year") season: Int,
    ): com.fishers.app.season.ClosePreview

    /** Once, and for good: every member is emailed their season. 409 if it
     *  was closed already — by this secretary on another device, say. */
    @POST("clubs/{id}/seasons/{year}/close")
    suspend fun closeSeason(
        @Path("id") clubId: String,
        @Path("year") season: Int,
    ): com.fishers.app.season.SeasonClosed

    // ---- fixtures ----

    /** Everything this person is involved in, across their clubs. */
    @GET("events/mine")
    suspend fun myFixtures(): List<com.fishers.app.fixtures.MyFixture>

    @GET("events/{id}")
    suspend fun event(@Path("id") id: String): com.fishers.app.fixtures.FishersEvent

    @POST("events/{id}/rsvp")
    suspend fun rsvp(
        @Path("id") id: String,
        @Body body: com.fishers.app.fixtures.RsvpRequest,
    )

    // ---- man of the match ----

    @GET("motm/polls/{id}")
    suspend fun motmPoll(@Path("id") id: String): com.fishers.app.motm.MotmPollView

    @GET("events/{id}/motm")
    suspend fun motmForEvent(@Path("id") eventId: String): com.fishers.app.motm.MotmPollView

    @POST("motm/polls/{id}/vote")
    suspend fun castMotmVote(
        @Path("id") id: String,
        @Body body: com.fishers.app.motm.CastMotmVoteRequest,
    ): com.fishers.app.motm.MotmPollView

    @DELETE("motm/polls/{id}/vote")
    suspend fun withdrawMotmVote(@Path("id") id: String): com.fishers.app.motm.MotmPollView

    @POST("conversations/{id}/read")
    suspend fun markRead(
        @Path("id") id: String,
        @Body body: com.fishers.app.chat.MarkReadRequest = com.fishers.app.chat.MarkReadRequest(),
    )
}
