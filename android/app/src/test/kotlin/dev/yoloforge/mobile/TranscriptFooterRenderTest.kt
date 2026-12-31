package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class TranscriptFooterRenderTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun outcomeStaysWithTheLastFooterWordInsteadOfWrappingIntoAnIconOnlyLine() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val footer = TranscriptFooter("native-model · 8.8 s · 17.7 tok/s").mark("succeeded")
        val description = footer.description { context.getString(it) }
        val label = context.getString(R.string.open_code_turn_completed)
        compose.setContent {
            Box(Modifier.width(220.dp)) { YoloTheme { TranscriptFooterScreen(footer) } }
        }
        val layouts = mutableListOf<TextLayoutResult>()
        compose.onNodeWithContentDescription(description).performSemanticsAction(
            SemanticsActions.GetTextLayoutResult
        ) {
            it(layouts)
        }
        val layout = layouts.single()
        val source = layout.layoutInput.text.text
        val icon = source.indexOf(label)
        assertTrue(icon > 0)
        val previous = (icon - 1 downTo 0).first { !source[it].isWhitespace() }
        assertEquals(layout.getLineForOffset(previous), layout.getLineForOffset(icon))
        assertFalse(layout.hasVisualOverflow)
    }
}
