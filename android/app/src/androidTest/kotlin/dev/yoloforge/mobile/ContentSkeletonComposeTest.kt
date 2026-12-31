package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.PixelMap
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.unit.dp
import androidx.test.platform.app.InstrumentationRegistry
import kotlin.math.roundToInt
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ContentSkeletonComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun listCardsRetainPillsFooterIconsAndThinTitlesInRealComposeContent() {
        var kind by mutableStateOf(ContentSkeleton.Kind.INTENTS)
        var width by mutableStateOf(96)
        var density = 1f
        compose.mainClock.autoAdvance = false
        compose.setContent {
            density = LocalDensity.current.density
            Box(Modifier.requiredSize(width.dp, 116.dp).testTag("skeleton")) {
                SkeletonScreen(kind)
            }
        }
        for (nextKind in
            listOf(ContentSkeleton.Kind.INTENTS, ContentSkeleton.Kind.CHATS)) for (nextWidth in
            listOf(96, 240)) {
            compose.runOnIdle {
                kind = nextKind
                width = nextWidth
            }
            compose.mainClock.advanceTimeByFrame()
            val pixels = compose.onNodeWithTag("skeleton").captureToImage().toPixelMap()
            assertEquals(
                if (nextKind == ContentSkeleton.Kind.INTENTS) 1 else 2,
                segments(pixels, density, nextWidth, 43),
            )
            assertEquals(
                if (nextKind == ContentSkeleton.Kind.INTENTS) 5 else 0,
                segments(pixels, density, nextWidth, 100),
            )
            assertEquals(
                FactoryStyle.CELL,
                pixels[(24 * density).roundToInt(), (98 * density).roundToInt()].toArgb(),
            )
        }
        val label =
            InstrumentationRegistry.getInstrumentation()
                .targetContext
                .getString(R.string.content_loading)
        compose.onNodeWithContentDescription(label).assertExists()
    }

    private fun segments(pixels: PixelMap, density: Float, width: Int, y: Int): Int {
        var count = 0
        var previous = false
        for (x in (17 * density).roundToInt() until ((width - 17) * density).roundToInt()) {
            val pixel = pixels[x, (y * density).roundToInt()]
            val filled = pixel.alpha > 0 && pixel.toArgb() != FactoryStyle.CELL
            if (filled && !previous) count++
            previous = filled
        }
        return count
    }
}
