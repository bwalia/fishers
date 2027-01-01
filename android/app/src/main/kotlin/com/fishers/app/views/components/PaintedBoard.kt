package com.fishers.app.views.components

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.CloudOff
import androidx.compose.material.icons.filled.Sync
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.fishers.app.cricket.DeliveryView
import com.fishers.app.cricket.SyncStatus
import com.fishers.app.i18n.t
import com.fishers.app.theme.look

/*
 * The pieces of the painted scoreboard, for a brand with that look.
 *
 * They take plain values and know nothing of the view model, so the scorer and
 * the home screen hang the same board.
 *
 * A score runs left to right in every language: 142/4 is read that way in Urdu.
 */

@Composable
private fun LeftToRight(content: @Composable () -> Unit) =
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr, content = content)

/** For words in a space that cannot grow: bigger with the phone's setting, up to here. */
@Composable
fun TextNoBiggerThan(scale: Float, content: @Composable () -> Unit) {
    val now = LocalDensity.current
    CompositionLocalProvider(
        LocalDensity provides if (now.fontScale <= scale) now else Density(now.density, scale),
        content = content,
    )
}

/** A score on plates, one plate a figure. Read out as one score. */
@Composable
fun Plates(score: String, modifier: Modifier = Modifier, size: TextUnit = 48.sp) {
    val board = MaterialTheme.look.board
    LeftToRight {
        Row(
            modifier.clearAndSetSemantics { contentDescription = score },
            horizontalArrangement = Arrangement.spacedBy(3.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            score.forEach { figure ->
                val digit = figure.isDigit()
                Box(
                    if (digit) {
                        Modifier.background(board.plate, RoundedCornerShape(3.dp)).padding(horizontal = 6.dp, vertical = 2.dp)
                    } else {
                        Modifier
                    },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        "$figure",
                        color = board.text,
                        fontFamily = MaterialTheme.look.figures,
                        fontWeight = FontWeight.Bold,
                        fontSize = size,
                        lineHeight = size,
                    )
                    // The split across the middle of a tin plate.
                    if (digit) Box(Modifier.matchParentSize(), Alignment.Center) {
                        Box(Modifier.fillMaxWidth().height(1.dp).background(Color.Black.copy(alpha = 0.35f)))
                    }
                }
            }
        }
    }
}

/** The dark board: who is batting, the score, and what they need. */
@Composable
fun PaintedBoard(
    team: String,
    score: String,
    /** "18.4 of 20 overs" */
    overs: String,
    /** "Target 169", in a chase. */
    target: String? = null,
    /** "27 from 8 balls", in a chase. */
    need: String? = null,
    /** Rates: smaller, for a glance between overs. */
    detail: String? = null,
) {
    val board = MaterialTheme.look.board
    Surface(color = board.board, contentColor = board.text, shape = MaterialTheme.shapes.medium) {
        Column(
            // One thing to a screen reader, and said again after each ball.
            Modifier.fillMaxWidth().padding(14.dp).semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    team, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold,
                    maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f),
                )
                target?.let { Text(it, style = MaterialTheme.typography.titleSmall) }
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                Plates(score)
                Column {
                    need?.let {
                        Text(
                            it, color = board.brass, fontFamily = MaterialTheme.look.figures,
                            fontWeight = FontWeight.Bold, fontSize = 24.sp, lineHeight = 26.sp,
                        )
                    }
                    Text(overs, color = board.quiet, style = MaterialTheme.typography.bodyMedium)
                }
            }
            detail?.let { Text(it, color = board.quiet, style = MaterialTheme.typography.bodySmall) }
        }
    }
}

/** A batter or the bowler, small. On strike is a dot and an outline, as well as being first. */
@Composable
fun CreaseCard(name: String, figures: String, spoken: String, modifier: Modifier = Modifier, onStrike: Boolean = false) {
    val scheme = MaterialTheme.colorScheme
    Column(
        modifier
            .background(scheme.surfaceContainerHigh, MaterialTheme.shapes.medium)
            .border(if (onStrike) 2.dp else 1.dp, if (onStrike) scheme.primary else scheme.outline, MaterialTheme.shapes.medium)
            .padding(8.dp)
            .clearAndSetSemantics { contentDescription = spoken },
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
            if (onStrike) Box(Modifier.size(8.dp).background(scheme.primary, CircleShape))
            Text(
                name, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis,
                fontWeight = if (onStrike) FontWeight.Bold else FontWeight.Normal,
            )
        }
        TextNoBiggerThan(1.3f) {
            Text(
                figures, fontFamily = MaterialTheme.look.figures, fontWeight = FontWeight.Bold,
                fontSize = 20.sp, maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/**
 * The over as boxes: what was bowled, and the balls still to come. The letter
 * is always there, so a wicket is a "W" as well as a colour.
 */
@Composable
fun OverBoxes(title: String, balls: List<DeliveryView>, toCome: Int) {
    val scheme = MaterialTheme.colorScheme
    val board = MaterialTheme.look.board
    val spoken = "$title: ${balls.joinToString(", ") { it.label }}"
    Row(
        Modifier.clearAndSetSemantics { contentDescription = spoken },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(title, style = MaterialTheme.typography.labelLarge, color = scheme.onSurfaceVariant)
        LeftToRight {
            Row(
                Modifier.horizontalScroll(rememberScrollState(), reverseScrolling = true),
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                balls.forEach { ball ->
                    val boundary = !ball.isWicket && (ball.label == "4" || ball.label == "6")
                    val (fill, words) = when {
                        ball.isWicket -> board.wicket to board.onWicket
                        boundary -> scheme.primary to scheme.onPrimary
                        else -> scheme.surfaceVariant to scheme.onSurface
                    }
                    Box(
                        Modifier.sizeIn(minWidth = 32.dp, minHeight = 32.dp)
                            .background(fill, MaterialTheme.shapes.medium).padding(horizontal = 4.dp),
                        Alignment.Center,
                    ) {
                        Text(ball.label, color = words, fontFamily = MaterialTheme.look.figures, fontWeight = FontWeight.Bold, fontSize = 18.sp)
                    }
                }
                repeat(toCome.coerceAtLeast(0)) {
                    Box(Modifier.size(32.dp).border(1.dp, scheme.outline, MaterialTheme.shapes.medium))
                }
            }
        }
    }
}

/**
 * Whether the balls have gone up. Loud only when there is no signal, and then
 * it says to carry on, because that is the question a scorer has.
 */
@Composable
fun SignalStrip(sync: SyncStatus, waiting: Boolean, ballsWaiting: Int) {
    val board = MaterialTheme.look.board
    if (sync == SyncStatus.Offline) {
        Row(
            Modifier.fillMaxWidth().background(board.brass, MaterialTheme.shapes.medium).padding(horizontal = 12.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Icon(Icons.Filled.CloudOff, contentDescription = null, tint = board.onBrass, modifier = Modifier.size(20.dp))
            Text(
                if (ballsWaiting == 0) {
                    t("eng.no_signal")
                } else {
                    t("eng.no_signal_balls", count = ballsWaiting, vars = mapOf("n" to ballsWaiting))
                },
                color = board.onBrass, style = MaterialTheme.typography.titleSmall,
            )
        }
        return
    }
    val sending = sync == SyncStatus.Syncing || waiting
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        val quiet = MaterialTheme.colorScheme.onSurfaceVariant
        Icon(if (sending) Icons.Filled.Sync else Icons.Filled.CheckCircle, null, tint = quiet, modifier = Modifier.size(16.dp))
        Text(if (sending) t("le.syncing") else t("sync.saved"), color = quiet, style = MaterialTheme.typography.bodySmall)
    }
}

enum class KeyKind { Plain, Boundary, Wicket }

/**
 * A key for the scoring pad. Flat, square and outlined: an edge is what is left
 * to see by in full sun.
 */
@Composable
fun ScoringKey(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    kind: KeyKind = KeyKind.Plain,
    enabled: Boolean = true,
    height: Dp = 64.dp,
    spoken: String? = null,
    content: @Composable () -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val board = MaterialTheme.look.board
    val (fill, words) = when (kind) {
        KeyKind.Plain -> scheme.surfaceContainerHigh to scheme.onSurface
        KeyKind.Boundary -> scheme.primary to scheme.onPrimary
        KeyKind.Wicket -> board.wicket to board.onWicket
    }
    Surface(
        onClick = onClick,
        enabled = enabled,
        color = fill,
        contentColor = words,
        shape = MaterialTheme.shapes.small,
        border = if (kind == KeyKind.Plain) BorderStroke(1.5.dp, scheme.onSurfaceVariant) else null,
        modifier = modifier.heightIn(min = height).alpha(if (enabled) 1f else 0.45f).semantics {
            role = Role.Button
            spoken?.let { contentDescription = it }
        },
    ) {
        Box(Modifier.heightIn(min = height).widthIn(min = 48.dp).padding(horizontal = 4.dp), Alignment.Center) { content() }
    }
}
