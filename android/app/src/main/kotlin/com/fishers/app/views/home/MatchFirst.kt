package com.fishers.app.views.home

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.fishers.app.fixtures.MyFixture
import com.fishers.app.fixtures.RsvpStatus
import com.fishers.app.fixtures.formatWhen
import com.fishers.app.home.HomeState
import com.fishers.app.i18n.t
import com.fishers.app.match.start.FixtureRow
import com.fishers.app.net.MatchStartApi
import com.fishers.app.theme.look
import com.fishers.app.views.components.Plates
import com.fishers.app.views.fixtures.FixtureRoute
import com.fishers.app.views.nav.LocalAppDeps
import com.fishers.app.views.nav.LocalNavigator

/**
 * The first thing on a member's home, for the look with the painted
 * scoreboard: a match being played now, or the next thing in the diary and
 * whether they are in. One question, one tap.
 */
@Composable
fun MatchFirst(state: HomeState, onAnswer: (MyFixture, RsvpStatus) -> Unit) {
    val deps = LocalAppDeps.current
    val nav = LocalNavigator.current
    var live by remember { mutableStateOf<FixtureRow?>(null) }
    LaunchedEffect(Unit) {
        // Not knowing is not worth a message: the next match is still there.
        live = runCatching { deps.service<MatchStartApi>().cricketFixtures(state = "live", perPage = 1).items.firstOrNull() }.getOrNull()
    }
    MatchFirstCard(live, state, onOpen = { nav.push(FixtureRoute(it)) }, onAnswer)
}

@Composable
internal fun MatchFirstCard(
    live: FixtureRow?,
    state: HomeState,
    onOpen: (String) -> Unit,
    onAnswer: (MyFixture, RsvpStatus) -> Unit,
) {
    val board = MaterialTheme.look.board
    Surface(Modifier.fillMaxWidth(), color = board.board, contentColor = board.text, shape = MaterialTheme.shapes.medium) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            when {
                live != null -> Playing(live, onOpen)
                state.next != null -> Next(state.next, state, onOpen, onAnswer)
                state.fixturesFailed -> Text(t("ld.could_not_load_your_fixtures"))
                else -> {
                    Text(t("eng.no_matches"), style = MaterialTheme.typography.titleLarge)
                    Text(t("eng.roller"), color = board.quiet)
                }
            }
        }
    }
}

@Composable
private fun Eyebrow(text: String) = Text(
    text, color = MaterialTheme.look.board.brass,
    style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.Bold,
)

@Composable
private fun Playing(match: FixtureRow, onOpen: (String) -> Unit) {
    val board = MaterialTheme.look.board
    Eyebrow("● ${t("lp.live")}")
    Text(match.sides, style = MaterialTheme.typography.titleLarge)
    val figures = match.figures
    if (figures == null) {
        Text(t("sr.not_started"), color = board.quiet)
    } else {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            Plates(figures.first, size = 40.sp)
            Text(t("eng.overs_n", vars = mapOf("n" to figures.second)), color = board.quiet)
        }
    }
    // Whether they may score it is the fixture's answer to give, so this goes
    // to the fixture and promises only the match.
    BoardButton(t("eng.open_match"), filled = true, Modifier.fillMaxWidth()) { onOpen(match.eventId) }
}

@Composable
private fun Next(event: MyFixture, state: HomeState, onOpen: (String) -> Unit, onAnswer: (MyFixture, RsvpStatus) -> Unit) {
    val board = MaterialTheme.look.board
    Column(
        Modifier.fillMaxWidth().clickable(role = Role.Button) { onOpen(event.id) }.heightIn(min = 48.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Eyebrow(t("rest.next_up"))
        Text(event.title, style = MaterialTheme.typography.titleLarge)
        Text(formatWhen(event.startAt), color = board.quiet)
    }
    Text(t("ev.are_you_playing"), style = MaterialTheme.typography.titleMedium)
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        listOf(RsvpStatus.Going to "ev.playing", RsvpStatus.Maybe to "ev.maybe", RsvpStatus.NotGoing to "ld.can_t").forEach { (status, words) ->
            BoardButton(
                t(words), filled = event.myRsvp == status, Modifier.weight(1f),
                chosen = event.myRsvp == status, enabled = !state.answering,
            ) { onAnswer(event, status) }
        }
    }
    if (state.answerFailed) {
        Text(t("eng.answer_not_saved"), Modifier.semantics { liveRegion = LiveRegionMode.Assertive })
    }
}

/** A button on the dark board: filled in brass, or outlined. Chosen is a tick as well as a colour. */
@Composable
private fun BoardButton(
    text: String,
    filled: Boolean,
    modifier: Modifier = Modifier,
    chosen: Boolean? = null,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    val board = MaterialTheme.look.board
    val colour = if (filled) board.brass else Color.Transparent
    val words = if (filled) board.onBrass else board.text
    val edge = if (filled) null else BorderStroke(1.5.dp, board.quiet)
    val inside: @Composable () -> Unit = {
        Row(
            Modifier.heightIn(min = 48.dp).padding(horizontal = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterHorizontally),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (chosen == true) Icon(Icons.Filled.Check, contentDescription = null, modifier = Modifier.size(18.dp))
            Text(text, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
    val shape = MaterialTheme.shapes.small
    if (chosen == null) {
        Surface(onClick, modifier, enabled, shape, colour, words, border = edge, content = inside)
    } else {
        Surface(chosen, onClick, modifier, enabled, shape, colour, words, border = edge, content = inside)
    }
}
