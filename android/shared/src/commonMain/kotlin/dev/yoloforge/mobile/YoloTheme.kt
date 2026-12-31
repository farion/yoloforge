package dev.yoloforge.mobile

import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.graphics.Color

private val yoloColors =
    darkColorScheme(
        primary = Color(FactoryColors.BLUE),
        onPrimary = Color(FactoryColors.TEXT),
        secondary = Color(FactoryColors.PETROL),
        background = Color(FactoryColors.SHELL),
        surface = Color(FactoryColors.PANEL),
        onBackground = Color(FactoryColors.TEXT),
        onSurface = Color(FactoryColors.TEXT),
        onSurfaceVariant = Color(FactoryColors.MUTED),
        outline = Color(FactoryColors.LINE),
        error = Color(FactoryColors.RED),
    )

@Composable
fun YoloTheme(content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = yoloColors) {
        CompositionLocalProvider(
            LocalContentColor provides MaterialTheme.colorScheme.onSurface,
            content = content,
        )
    }
}
