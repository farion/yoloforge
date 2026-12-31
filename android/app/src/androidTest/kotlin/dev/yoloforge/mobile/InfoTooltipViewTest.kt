package dev.yoloforge.mobile

import android.graphics.Typeface
import android.text.Spanned
import android.text.style.StyleSpan
import android.widget.TextView
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class InfoTooltipViewTest {
    @Test
    fun headingsAreBoldButOriginalBodyIsNotMarkup() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync({
            val info =
                InfoTooltip("Title", "**literal**")
                    .section("Details", "first\n\nlast")
                    .section("Status", "Ready")
            val view = TextView(instrumentation.getTargetContext())
            FactoryStyle.infoTooltip(view, info)
            assertEquals(info.plainText(), view.getContentDescription())
            assertNull(
                "Tooltip content is Compose, not a native text tooltip",
                view.getTooltipText(),
            )
            assertTrue(view.isLongClickable())
            val text = FactoryStyle.infoText(info) as Spanned
            assertEquals(info.plainText(), text.toString())
            val spans = text.getSpans<StyleSpan>(0, text.length, StyleSpan::class.java)
            assertEquals(3, spans.size.toLong())
            val headings = arrayOf<String?>("Title", "Details", "Status")
            for (i in spans.indices) {
                assertEquals(Typeface.BOLD.toLong(), spans[i].getStyle().toLong())
                assertEquals(
                    headings[i],
                    text
                        .subSequence(text.getSpanStart(spans[i]), text.getSpanEnd(spans[i]))
                        .toString(),
                )
            }
        })
    }
}
