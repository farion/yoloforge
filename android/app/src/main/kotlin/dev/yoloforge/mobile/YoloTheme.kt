package dev.yoloforge.mobile

import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.graphics.Color

private val yoloColors =
    darkColorScheme(
        primary = Color(FactoryStyle.BLUE),
        onPrimary = Color(FactoryStyle.TEXT),
        secondary = Color(FactoryStyle.PETROL),
        background = Color(FactoryStyle.SHELL),
        surface = Color(FactoryStyle.PANEL),
        onBackground = Color(FactoryStyle.TEXT),
        onSurface = Color(FactoryStyle.TEXT),
        onSurfaceVariant = Color(FactoryStyle.MUTED),
        outline = Color(FactoryStyle.LINE),
        error = Color(FactoryStyle.RED),
    )

@Composable
internal fun YoloTheme(content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = yoloColors) {
        CompositionLocalProvider(
            LocalContentColor provides MaterialTheme.colorScheme.onSurface,
            content = content,
        )
    }
}
