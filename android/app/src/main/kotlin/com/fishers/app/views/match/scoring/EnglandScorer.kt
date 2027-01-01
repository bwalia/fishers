package com.fishers.app.views.match.scoring

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Undo
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.fishers.app.cricket.InningsView
import com.fishers.app.cricket.MatchView
import com.fishers.app.cricket.ScorerState
import com.fishers.app.cricket.rate
import com.fishers.app.i18n.t
import com.fishers.app.theme.look
import com.fishers.app.views.components.CreaseCard
import com.fishers.app.views.components.KeyKind
import com.fishers.app.views.components.OverBoxes
import com.fishers.app.views.components.PaintedBoard
import com.fishers.app.views.components.ScoringKey
import com.fishers.app.views.components.SignalStrip
import com.fishers.app.views.components.TextNoBiggerThan

/** The painted scoreboard, and who is in the middle. */
@Composable
internal fun EnglandScore(state: ScorerState, view: MatchView, badges: @Composable (InningsView) -> Unit) {
    val inn = view.current
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        if (inn == null) {
            Text(
                "${view.homeName} v ${view.awayName}",
                style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold,
            )
        } else {
            val chasing = view.isLive && inn.index > 0
            val need = view.runsNeeded.takeIf { chasing && inn.ballsRemaining > 0 }
            PaintedBoard(
                team = view.sideName(inn.batting),
                score = inn.score,
                overs = if (inn.oversAvailable > 0) {
                    t("eng.overs_of", vars = mapOf("n" to inn.overs, "total" to inn.oversAvailable))
                } else {
                    t("eng.overs_n", vars = mapOf("n" to inn.overs))
                },
                target = view.target?.takeIf { inn.index > 0 }?.let { t("eng.target", vars = mapOf("n" to it)) },
                need = need?.let {
                    t("eng.runs_from", count = inn.ballsRemaining, vars = mapOf("runs" to it, "n" to inn.ballsRemaining))
                },
                detail = t("sc.crr", vars = mapOf("rate" to rate(inn.runRate))) +
                    (view.requiredRunRate?.takeIf { chasing }?.let { t("sc.rrr", vars = mapOf("rate" to rate(it))) } ?: ""),
            )
        }
        SignalStrip(state.sync, waiting = state.unsent > 0, ballsWaiting = state.unsentBalls)
        state.syncProblem?.let {
            Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
        }
        if (inn != null && view.isLive) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Crease(view, inn, inn.strikerId, onStrike = true, Modifier.weight(1f))
                Crease(view, inn, inn.nonStrikerId, onStrike = false, Modifier.weight(1f))
                inn.bowlerId?.let { id ->
                    val figures = inn.bowler(id)?.figures ?: "0.0-0-0-0"
                    CreaseCard(
                        view.name(id), figures, "${t("sc.bowler")}, ${view.name(id)}, $figures", Modifier.weight(1f),
                    )
                }
            }
            val between = inn.thisOver.isEmpty() && inn.lastOver.isNotEmpty()
            OverBoxes(
                title = if (between) t("sc.last_over") else t("rest.this_over"),
                balls = if (between) inn.lastOver else inn.thisOver,
                toCome = if (between) 0 else 6 - inn.ballsInCurrentOver,
            )
            badges(inn)
        }
    }
}

@Composable
private fun Crease(view: MatchView, inn: InningsView, id: String?, onStrike: Boolean, modifier: Modifier) {
    val batter = inn.batter(id)
    val runs = batter?.runs ?: 0
    val balls = batter?.balls ?: 0
    CreaseCard(
        name = view.name(id),
        figures = "$runs ($balls)",
        spoken = t(
            if (onStrike) "eng.striker_aria" else "eng.batter_aria",
            vars = mapOf("name" to view.name(id), "runs" to runs, "balls" to balls),
        ),
        modifier = modifier,
        onStrike = onStrike,
    )
}

/** Six big keys, the wicket across the full width, and the four everyday extras. */
@Composable
internal fun EnglandKeys(
    enabled: Boolean,
    canUndo: Boolean,
    /** A phone on its side: lower keys, still 48dp or more, so Undo is in sight. */
    low: Boolean,
    onScore: (Int) -> Unit,
    onExtra: (String) -> Unit,
    onWicket: () -> Unit,
    onUndo: () -> Unit,
    onBowler: () -> Unit,
    onEndInnings: () -> Unit,
    /** At the end of an over, in the place of the extras, so no key moves. */
    nextBowler: (@Composable () -> Unit)?,
) {
    val figures = MaterialTheme.look.figures
    Column(verticalArrangement = Arrangement.spacedBy(if (low) 6.dp else 8.dp)) {
        listOf(listOf(0, 1, 2), listOf(3, 4, 6)).forEach { row ->
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                row.forEach { runs ->
                    ScoringKey(
                        onClick = { onScore(runs) },
                        modifier = Modifier.weight(1f),
                        kind = if (runs >= 4) KeyKind.Boundary else KeyKind.Plain,
                        enabled = enabled,
                        height = if (low) 50.dp else 64.dp,
                        spoken = t("la.over_runs", count = runs, vars = mapOf("n" to runs)),
                    ) {
                        Text(
                            "$runs", fontFamily = figures, fontWeight = FontWeight.Bold, fontSize = 34.sp,
                            modifier = Modifier.clearAndSetSemantics {},
                        )
                    }
                }
            }
        }
        ScoringKey(onWicket, Modifier.fillMaxWidth(), KeyKind.Wicket, enabled, if (low) 48.dp else 54.dp) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    "W", fontFamily = figures, fontWeight = FontWeight.Bold, fontSize = 28.sp,
                    modifier = Modifier.clearAndSetSemantics {},
                )
                Spacer(Modifier.width(10.dp))
                Text(t("sc.wicket"), style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold)
            }
        }
        if (nextBowler != null) nextBowler() else Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            listOf("wide", "no_ball", "bye", "leg_bye").forEach { kind ->
                ScoringKey({ onExtra(kind) }, Modifier.weight(1f), enabled = enabled, height = 48.dp) {
                    // Four to a row: past this the word is cut, and "No b…" is
                    // harder to read than a smaller "No ball".
                    TextNoBiggerThan(1.3f) {
                        Text(
                            t("extra.$kind"), style = MaterialTheme.typography.labelLarge,
                            maxLines = 1, overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            // Alive even when the over is done: the ball that ended it is as
            // easy to mis-tap as any other.
            ScoringKey(onUndo, Modifier.weight(1f), enabled = canUndo, height = if (low) 48.dp else 50.dp) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.AutoMirrored.Filled.Undo, contentDescription = null)
                    Spacer(Modifier.width(8.dp))
                    Text(t("eng.undo_last"), style = MaterialTheme.typography.titleMedium)
                }
            }
            Box {
                var open by remember { mutableStateOf(false) }
                ScoringKey({ open = true }, Modifier.width(104.dp), height = if (low) 48.dp else 50.dp) {
                    Text(t("sc.more"), style = MaterialTheme.typography.titleMedium)
                }
                DropdownMenu(open, onDismissRequest = { open = false }) {
                    DropdownMenuItem({ Text(t("eng.five")) }, { open = false; onScore(5) }, enabled = enabled)
                    DropdownMenuItem({ Text(t("sc.change_bowler")) }, { open = false; onBowler() })
                    DropdownMenuItem({ Text(t("sc.end_innings")) }, { open = false; onEndInnings() })
                }
            }
        }
    }
}

/**
 * Asks before the scorer goes. Nothing would be lost, but a stray thumb on the
 * boundary should not cost the next ball.
 */
@Composable
internal fun AskBeforeLeaving(onStay: () -> Unit, onLeave: () -> Unit) {
    AlertDialog(
        onDismissRequest = onStay,
        text = { Text(t("eng.leave_scoring"), style = MaterialTheme.typography.bodyLarge) },
        confirmButton = { TextButton(onStay) { Text(t("sc.keep_scoring")) } },
        dismissButton = { TextButton(onLeave) { Text(t("eng.leave")) } },
    )
}
