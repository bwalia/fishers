package com.fishers.app.theme

import android.annotation.SuppressLint
import android.content.Context
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.colorResource
import androidx.compose.ui.res.integerResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.fishers.app.R

/**
 * What one brand's look sets and the others leave to Material.
 *
 * Everything here has a default that is exactly what the app drew before, so a
 * brand with no look of its own is unchanged.
 */
@Immutable
data class Look(
    /** The look this build was made with, "" for the brand's usual one. */
    val name: String = "",
    val typography: Typography = Typography(),
    val shapes: Shapes = Shapes(),
    /** Painted figures for a scoreboard. Never a heading face. */
    val figures: FontFamily = FontFamily.Default,
    val board: BoardColours = BoardColours(),
) {
    /** The look with the painted scoreboard and the big scoring keys. */
    val isEngland get() = name == "england"
}

/** The scoreboard's own colours: a dark board in light and dark alike. */
@Immutable
data class BoardColours(
    val board: Color = Color.Unspecified,
    val plate: Color = Color.Unspecified,
    val text: Color = Color.Unspecified,
    val quiet: Color = Color.Unspecified,
    val brass: Color = Color.Unspecified,
    val onBrass: Color = Color.Unspecified,
    val wicket: Color = Color.Unspecified,
    val onWicket: Color = Color.Unspecified,
)

val LocalLook = staticCompositionLocalOf { Look() }

@Composable
internal fun brandLook(dark: Boolean): Look {
    val name = stringResource(R.string.brand_look)
    if (name.isEmpty()) return remember { Look() }

    val context = LocalContext.current
    val card = integerResource(R.integer.brand_corner_card)
    val button = integerResource(R.integer.brand_corner_button)
    val board = BoardColours(
        board = colorResource(if (dark) R.color.brand_primary_700 else R.color.brand_primary_600),
        plate = colorResource(R.color.brand_dark_bg),
        text = colorResource(R.color.brand_dark_fg),
        quiet = colorResource(R.color.brand_dark_fg_muted),
        brass = colorResource(R.color.brand_accent_400),
        onBrass = colorResource(R.color.brand_ink_900),
        wicket = colorResource(if (dark) R.color.brand_dark_alert else R.color.brand_alert),
        onWicket = if (dark) colorResource(R.color.brand_dark_bg) else Color.White,
    )
    return remember(name, dark) {
        Look(
            name = name,
            typography = headings(context.brandFont("heading", FontWeight.Bold), context.brandFont("headinglarge", FontWeight.Normal)),
            shapes = Shapes(
                extraSmall = RoundedCornerShape(card.dp),
                small = RoundedCornerShape(button.dp),
                medium = RoundedCornerShape(card.dp),
                large = RoundedCornerShape(button.dp),
            ),
            figures = context.brandFont("figure", FontWeight.Bold),
            board = board,
        )
    }
}

/**
 * A font the brand brought, or the phone's.
 *
 * By name, because a brand without one has no `R.font` to compile against.
 * `brand_keep.xml` stops the shrinker taking it out of a release build.
 */
@SuppressLint("DiscouragedApi")
private fun Context.brandFont(role: String, weight: FontWeight): FontFamily {
    val id = resources.getIdentifier("brand_$role", "font", packageName)
    return if (id == 0) FontFamily.Default else FontFamily(Font(id, weight))
}

/** Titles in the brand's face. Body text, labels and buttons stay the phone's. */
private fun headings(heading: FontFamily, large: FontFamily): Typography = Typography().run {
    copy(
        headlineLarge = headlineLarge.copy(fontFamily = large),
        headlineMedium = headlineMedium.copy(fontFamily = large),
        headlineSmall = headlineSmall.copy(fontFamily = heading, fontWeight = FontWeight.Bold),
        titleLarge = titleLarge.copy(fontFamily = heading, fontWeight = FontWeight.Bold),
    )
}

/** Shorthand for the look in force, as `MaterialTheme` is for the scheme. */
val MaterialTheme.look: Look
    @Composable get() = LocalLook.current
