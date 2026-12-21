package dev.yoloforge.mobile

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

private val yoloColors = darkColorScheme(
    primary = Color(FactoryStyle.BLUE),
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
    MaterialTheme(colorScheme = yoloColors, content = content)
}
