package com.fishers.app.clubs

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.fishers.app.i18n.t
import com.fishers.app.net.ClubsApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/**
 * The secretary's side of the club — `ClubAdminStore.swift`: adding people,
 * appointing a captain, the policy and the fees.
 *
 * The roster itself and the club's open link are [ClubDetailViewModel]'s,
 * which had them first. A change here bumps [ClubAdminState.changed], and the
 * screen re-reads the roster from there.
 */
data class ClubAdminState(
    /** What this person may do here: only a secretary changes the roster. */
    val role: ClubRoleInfo? = null,
    val settings: ClubSettings? = null,
    /** Captains and above. Null for anyone else, and the tab says so. */
    val fees: OutstandingFees? = null,
    /** Null until read, and for good from an API from before plans. */
    val plan: ClubPlan? = null,
    /** Card payments into the club's own Stripe. Null until read, and for good from an older API. */
    val stripe: ClubStripe? = null,
    /** Stripe's onboarding page to open in the browser, once; the screen clears it. */
    val stripeOnboarding: String? = null,
    val stripeBusy: Boolean = false,
    /** The add / replace / remove dialog for the club's own Stripe key. */
    val ownKey: OwnKeyForm = OwnKeyForm(),
    val isLoading: Boolean = false,
    val isSaving: Boolean = false,
    val isChasing: Boolean = false,
    /** A one-person invite, once made, and the link it makes. */
    val invite: ClubInvite? = null,
    val inviteUrl: String? = null,
    /** In the server's words: "this is the club's last secretary — appoint another one first". */
    val error: String? = null,
    /** "Reminders sent." */
    val note: String? = null,
    /** Bumped each time the roster changed on the server. */
    val changed: Int = 0,
) {
    /** `require_secretary` guards adding, appointing and removing. */
    val canManage: Boolean get() = role?.isSecretary == true
    /** The policy is `manage_club_ops`. */
    val canSetPolicy: Boolean get() = role?.runsClubOps == true
    /** Chasing fees is for whoever picks sides — captains and above. */
    val canChase: Boolean get() = role?.isCaptain == true
}

class ClubAdminViewModel(
    private val api: ClubsApi,
    private val clubId: String,
    /** The brand's site, which is where an invite link opens. */
    private val webBase: String,
    /** How long the policy waits for the taps to stop before it saves. */
    private val saveDelayMs: Long = 600,
) : ViewModel() {

    private val _state = MutableStateFlow(ClubAdminState())
    val state: StateFlow<ClubAdminState> = _state.asStateFlow()

    private var saving: Job? = null

    fun load() {
        viewModelScope.launch {
            _state.update { it.copy(isLoading = true) }
            val role = runCatching { api.myRole(clubId) }.getOrNull()
            val settings = runCatching { api.settings(clubId) }.getOrNull()
            // A 403 for a plain member: no fees to show them, and nothing wrong.
            val fees = runCatching { api.outstandingFees(clubId) }.getOrNull()
            // A 404 from an older API, or anything else: no plan section, and the rest loads.
            val plan = runCatching { api.plan(clubId) }.getOrNull()
            // The same for card payments: an API from before it says 404, and the row is just not there.
            val stripe = runCatching { api.stripe(clubId) }.getOrNull()
            _state.update {
                it.copy(
                    isLoading = false,
                    role = role ?: it.role,
                    settings = settings ?: it.settings,
                    fees = fees,
                    plan = plan ?: it.plan,
                    stripe = stripe ?: it.stripe,
                )
            }
        }
    }

    // ---- card payments: the secretary sets up the club's own Stripe (plan §4.6) ----

    /** Connect, or finish a half-done connection: the server answers with Stripe's page. */
    fun connectStripe() = stripeCall(t("cardpay.could_not_connect")) {
        val link = api.connectStripe(clubId, StripeConnectBody())
        _state.update { it.copy(stripeOnboarding = link.url) }
    }

    /** The browser has the page now. */
    fun stripeOpened() = _state.update { it.copy(stripeOnboarding = null) }

    /**
     * Back in front, after Stripe's page or anything else: ask Stripe again, so
     * "needs details" turns to "connected" without a pull to refresh. Only the
     * secretary may, and only once there is an account to ask about.
     */
    fun refreshStripe() {
        val now = _state.value.stripe ?: return
        if (!now.canManage || now.link == StripeLink.NotConnected) return
        viewModelScope.launch {
            runCatching { api.refreshStripe(clubId) }
                .onSuccess { fresh -> _state.update { it.copy(stripe = fresh) } }
        }
    }

    fun disconnectStripe() = stripeCall(t("cardpay.could_not_disconnect")) {
        val fresh = api.disconnectStripe(clubId)
        _state.update { it.copy(stripe = fresh) }
    }

    // ---- the club's own Stripe key (docs/CLUB_OWN_STRIPE_KEY_PLAN.md §7) ----

    fun openOwnKey(action: OwnKeyAction) = _state.update { it.copy(ownKey = OwnKeyForm(open = action)) }

    fun closeOwnKey() = _state.update { it.copy(ownKey = OwnKeyForm()) }

    fun sendStepUpCode() {
        val form = _state.value.ownKey
        if (form.busy) return
        viewModelScope.launch {
            _state.update { it.copy(ownKey = it.ownKey.copy(busy = true, error = null)) }
            runCatching { api.sendStepUpCode() }
                .onSuccess { sent -> _state.update { it.copy(ownKey = it.ownKey.copy(busy = false, codeSentTo = sent.sentTo)) } }
                .onFailure { e ->
                    val why = refusalOf(e)?.message ?: t("ownkey.could_not_send_code")
                    _state.update { it.copy(ownKey = it.ownKey.copy(busy = false, error = why)) }
                }
        }
    }

    /**
     * Re-authenticate, then save or remove. The key is only a parameter here:
     * it is never put in state, so nothing keeps it once this returns.
     */
    fun submitOwnKey(key: String, password: String, code: String) {
        val form = _state.value.ownKey
        val action = form.open ?: return
        if (form.busy) return
        viewModelScope.launch {
            _state.update { it.copy(ownKey = it.ownKey.copy(busy = true, error = null)) }
            runCatching {
                val token = api.stepUp(
                    if (form.useCode) StepUpBody(code = code.trim()) else StepUpBody(password = password)
                ).stepUpToken
                if (action == OwnKeyAction.Remove) {
                    api.removeStripeKey(clubId, token)
                } else {
                    api.saveStripeKey(clubId, token, ClubStripeKeyBody(key.trim()))
                }
                api.stripe(clubId)
            }.onSuccess { fresh ->
                _state.update { it.copy(stripe = fresh, ownKey = OwnKeyForm()) }
            }.onFailure { e ->
                val why = refusalOf(e)
                val noPassword = why?.code == "no_password"
                _state.update {
                    it.copy(ownKey = it.ownKey.copy(
                        busy = false,
                        useCode = it.ownKey.useCode || noPassword,
                        error = if (noPassword) t("ownkey.no_password") else why?.message ?: t("ownkey.could_not_save"),
                    ))
                }
            }
        }
    }

    private fun stripeCall(failed: String, call: suspend () -> Unit) {
        if (_state.value.stripeBusy) return
        viewModelScope.launch {
            _state.update { it.copy(stripeBusy = true, error = null) }
            runCatching { call() }
                .onFailure { _state.update { it.copy(error = failed) } }
            _state.update { it.copy(stripeBusy = false) }
        }
    }

    fun dismissError() = _state.update { it.copy(error = null) }
    fun dismissNote() = _state.update { it.copy(note = null) }

    // ---- the roster ----

    /**
     * By email or mobile number. Somebody who registered with a number has no
     * address to be looked up by, so either is taken.
     */
    fun addMember(identifier: String, role: UserRole) {
        val who = identifier.trim()
        if (who.isEmpty()) return
        rosterChange { api.addMember(clubId, AddMemberBody(identifier = who, role = role.wireName)) }
    }

    fun setRole(member: ClubMemberDetail, choice: RoleChoice) {
        if (choice == member.roleChoice) return
        rosterChange { api.setRole(clubId, member.userId, choice.body) }
    }

    /** Their past availability, fees and appearances stay on record. */
    fun remove(member: ClubMemberDetail) = rosterChange { api.removeMember(clubId, member.userId) }

    private fun rosterChange(call: suspend () -> Unit) {
        viewModelScope.launch {
            runCatching { call() }
                .onSuccess { _state.update { it.copy(changed = it.changed + 1, error = null) } }
                .onFailure { e -> _state.update { it.copy(error = saidWhy(e)) } }
        }
    }

    /**
     * A link for one person: they open it, sign up if they have to, and land
     * in the club. Spent by the first account through it — the club's open
     * link is the one for a WhatsApp group. An address, when given, is who
     * gets told about it if they already have an account.
     */
    fun makeInvite(email: String?) {
        viewModelScope.launch {
            val address = email?.trim()?.takeIf { it.contains('@') }
            runCatching { api.createInvite(CreateInviteBody(targetId = clubId, invitedEmail = address)) }
                .onSuccess { invite ->
                    _state.update {
                        it.copy(invite = invite, inviteUrl = "${webBase.trimEnd('/')}/invite/${invite.token}", error = null)
                    }
                }
                .onFailure { e -> _state.update { it.copy(error = saidWhy(e)) } }
        }
    }

    /** The add sheet closed: the next person gets a link of their own. */
    fun clearInvite() = _state.update { it.copy(invite = null, inviteUrl = null) }

    // ---- policy ----

    /**
     * Applied at once, saved once the taps stop: a stepper fires on every
     * press, and each press should not be a round trip. Out-of-range values
     * are pulled back to what the server accepts rather than sent to be
     * refused.
     */
    fun changeSettings(change: (ClubSettings) -> ClubSettings) {
        val current = _state.value.settings ?: return
        val next = change(current).let {
            it.copy(
                confirmLeadHours = it.confirmLeadHours.coerceIn(0, MAX_HOURS),
                dropLeadHours = it.dropLeadHours.coerceIn(0, MAX_HOURS),
                feeChaseAfterHours = it.feeChaseAfterHours.coerceIn(0, MAX_HOURS),
                feeChaseMaxReminders = it.feeChaseMaxReminders.coerceIn(0, MAX_REMINDERS),
            )
        }
        if (next == current) return
        _state.update { it.copy(settings = next) }
        saving?.cancel()
        saving = viewModelScope.launch {
            delay(saveDelayMs)
            _state.update { it.copy(isSaving = true) }
            runCatching { api.updateSettings(clubId, next) }
                .onSuccess { saved -> _state.update { it.copy(isSaving = false, settings = saved) } }
                .onFailure { e ->
                    // Put back what the server actually holds, so the screen
                    // does not show a policy that is not in force.
                    val held = runCatching { api.settings(clubId) }.getOrNull()
                    _state.update {
                        it.copy(isSaving = false, error = saidWhy(e), settings = held ?: current)
                    }
                }
        }
    }

    // ---- fees ----

    /** The scheduler does this on its own; this is the do-it-now button. */
    fun chaseFees() {
        if (_state.value.isChasing) return
        _state.update { it.copy(isChasing = true) }
        viewModelScope.launch {
            runCatching { api.chaseFees(clubId) }
                .onSuccess {
                    val fees = runCatching { api.outstandingFees(clubId) }.getOrNull()
                    _state.update {
                        it.copy(isChasing = false, fees = fees ?: it.fees, note = t("lc.reminders_sent"))
                    }
                }
                .onFailure { e -> _state.update { it.copy(isChasing = false, error = saidWhy(e)) } }
        }
    }

    private companion object {
        /** `update_settings` in clubs.rs refuses anything outside these. */
        const val MAX_HOURS = 336
        const val MAX_REMINDERS = 10
    }
}

/** The own-key dialog: which action is open, and how it is going. Never the key. */
data class OwnKeyForm(
    val open: OwnKeyAction? = null,
    val busy: Boolean = false,
    val error: String? = null,
    /** No password on the account: confirm with a code instead. */
    val useCode: Boolean = false,
    val codeSentTo: String? = null,
)
