package dev.yoloforge.mobile

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Rect
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.InsetDrawable
import android.view.View
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.util.concurrent.atomic.AtomicBoolean
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class AppAppearanceTest : AppFlowFixture() {
    @Test
    fun conversationStartsWithSkeletonInsteadOfPromptInvitation() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync({
            val viewport = ConversationViewport(instrumentation.getTargetContext())
            val loading = viewport.getChildAt(1)
            assertTrue(loading is ContentSkeleton)
            assertEquals(View.VISIBLE.toLong(), loading.getVisibility().toLong())
            assertEquals(View.GONE.toLong(), viewport.startPanel.getVisibility().toLong())
            viewport.showLoading(false)
            viewport.showPromptHint(true)
            assertEquals(View.VISIBLE.toLong(), viewport.startPanel.getVisibility().toLong())
            viewport.showLoading(true)
            assertEquals(View.VISIBLE.toLong(), loading.getVisibility().toLong())
            assertEquals(View.GONE.toLong(), viewport.startPanel.getVisibility().toLong())
        })
    }

    @Test
    fun pillsKeepWhiteTextAndIconsForEveryStatusColor() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.getTargetContext()
        instrumentation.runOnMainSync({
            val status = FactoryStyle.statusPill(context, "Status", FactoryStyle.BLUE)
            for (color in
                intArrayOf(
                    FactoryStyle.GREEN,
                    FactoryStyle.BLUE,
                    FactoryStyle.PURPLE,
                    FactoryStyle.AMBER,
                    FactoryStyle.RED,
                    FactoryStyle.MUTED,
                )) {
                assertWhitePill(FactoryStyle.pill(context, "Pill", color), color, false)
                assertWhitePill(FactoryStyle.statusPill(context, "Status", color), color, true)
                FactoryStyle.updateStatusPill(status, "Neuer Status", color)
                assertWhitePill(status, color, true)
                assertWhitePill(
                    FactoryStyle.intentCardStatusPill(context, "INT-1", "Status", color),
                    color,
                    color != FactoryStyle.MUTED,
                )
            }
            for (phase in IntentFlow.PhaseStatus.values()) {
                FactoryStyle.updatePhasePill(status, "Phase", phase)
                assertWhitePill(status, phase.color, phase.icon != 0)
            }
            assertWhiteDrawable(
                FactoryStyle.intentCardAcceptAction(context, R.drawable.ic_check_circle, "Accept")
                    .getDrawable()
            )
        })
    }

    @Test
    fun acceptanceActionSitsOutsideCardAtFullHeightOnPhoneAndDesktopWidths() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync({
            val context = instrumentation.getTargetContext()
            for (width in intArrayOf(320, 960)) {
                val list = LinearLayout(context)
                list.setOrientation(LinearLayout.VERTICAL)
                val card = LinearLayout(context)
                card.setMinimumHeight(FactoryStyle.dp(context, 120))
                val params = LinearLayout.LayoutParams(-1, -2)
                params.bottomMargin = FactoryStyle.dp(context, 10)
                list.addView(card, params)
                val action =
                    FactoryStyle.intentCardAcceptAction(
                        context,
                        R.drawable.ic_check_circle,
                        "Accept",
                    )
                val background = Bitmap.createBitmap(48, 48, Bitmap.Config.ARGB_8888)
                action.getBackground().setBounds(0, 0, 48, 48)
                action.getBackground().draw(Canvas(background))
                assertEquals(FactoryStyle.PURPLE.toLong(), background.getPixel(24, 24).toLong())
                background.recycle()
                assertWhiteDrawable(action.getDrawable())
                assertEquals(ImageView.ScaleType.FIT_CENTER, action.getScaleType())
                assertEquals(action.getPaddingLeft().toLong(), action.getPaddingRight().toLong())
                assertEquals(action.getPaddingTop().toLong(), action.getPaddingBottom().toLong())
                val opened = AtomicBoolean()
                val accepted = AtomicBoolean()
                card.setOnClickListener(View.OnClickListener { v: View? -> opened.set(true) })
                action.setOnClickListener(View.OnClickListener { v: View? -> accepted.set(true) })
                val row = FactoryStyle.attachIntentCardAction(list, card, action)
                list.measure(
                    View.MeasureSpec.makeMeasureSpec(
                        FactoryStyle.dp(context, width),
                        View.MeasureSpec.EXACTLY,
                    ),
                    View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED),
                )
                list.layout(0, 0, list.getMeasuredWidth(), list.getMeasuredHeight())
                assertSame(card.getParent(), action.getParent())
                assertSame(row, card.getParent())
                assertSame(list, row.getParent())
                assertEquals(
                    FactoryStyle.dp(context, 10).toLong(),
                    (row.getLayoutParams() as LinearLayout.LayoutParams).bottomMargin.toLong(),
                )
                assertEquals(
                    FactoryStyle.dp(context, 8).toLong(),
                    (action.getLeft() - card.getRight()).toLong(),
                )
                assertEquals(FactoryStyle.dp(context, 48).toLong(), action.getWidth().toLong())
                assertEquals(card.getHeight().toLong(), action.getHeight().toLong())
                assertEquals(card.getTop().toLong(), action.getTop().toLong())
                assertFalse(action.getBackground() is InsetDrawable)
                row.setTranslationX(24f)
                row.setAlpha(0.5f)
                assertEquals(24f, (action.getParent() as View).getTranslationX(), 0f)
                assertEquals(0.5f, (action.getParent() as View).getAlpha(), 0f)
                action.performClick()
                assertTrue(accepted.get())
                assertFalse(opened.get())
            }
        })
    }

    @Test
    fun intentTitleUsesAStaticPlaceholderUntilGenerated() {
        val task = JSONObject().put("prompt", "Original prompt")
        assertEquals("Intent wird bearbeitet...", IntentText.title(task))
        task.put("intent_title_requested_unix_ms", System.currentTimeMillis())
        assertEquals("Intent wird bearbeitet...", IntentText.title(task))
        task.put("intent_title", "Originalauftrag zusammenfassen")
        assertEquals("Originalauftrag zusammenfassen", IntentText.title(task))
    }

    @Test
    fun untitledSubmittedIntentShowsAnalysisUntilNamed() {
        val flow = IntentFlow(null)
        val ticket = JSONObject().put("prompt", "Original prompt")
        for (state in arrayOf<String>("backlog", "ready", "dispatch_preparing", "dispatching")) {
            ticket.put("status", state)
            assertTrue(IntentFlow.analyzing(ticket))
            assertEquals("Analysiere Intent", flow.status(ticket))
        }
        for (state in arrayOf<String>("draft", "waiting_runner", "dispatch_blocked")) {
            ticket.put("status", state)
            assertFalse(IntentFlow.analyzing(ticket))
            assertEquals(IntentFlow.state(ticket).label(true), flow.status(ticket))
        }
        ticket.put("status", "backlog").put("intent_title", "Generierter Name")
        assertFalse(IntentFlow.analyzing(ticket))
        assertEquals(IntentState.Backlog.label(true), flow.status(ticket))
        ticket.remove("intent_title")
        ticket.remove("prompt")
        assertFalse(IntentFlow.analyzing(ticket))
    }

    @Test
    fun actionButtonsKeepAHitAreaTallerThanTheirBackground() {
        instrument.runOnMainSync({
            val context = instrument.getTargetContext()
            for (label in arrayOf<String>("Neuer Prompt", "Intents", "Projekt pausieren")) {
                val button = FactoryStyle.button(context, label, label == "Neuer Prompt")
                val unspecified = View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED)
                button.measure(unspecified, unspecified)
                val width = button.getMeasuredWidth()
                val height = button.getMeasuredHeight()
                button.layout(0, 0, width, height)
                val background = button.getBackground() as InsetDrawable
                background.setBounds(0, 0, width, height)
                val visible = requireNotNull(background.getDrawable()).getBounds()
                assertTrue(height >= FactoryStyle.dp(context, 44))
                assertEquals(FactoryStyle.dp(context, 6).toLong(), visible.top.toLong())
                assertEquals(visible.top.toLong(), (height - visible.bottom).toLong())
                assertTrue(
                    (visible.height() - button.getLayout().getHeight()) / 2 <
                        button.getPaddingStart()
                )
            }
        })
    }

    private fun assertWhitePill(pill: TextView, color: Int, hasIcon: Boolean) {
        assertEquals(Color.WHITE.toLong(), pill.getCurrentTextColor().toLong())
        val expectedFill =
            (-0x1000000 or
                (((color shr 16 and 255) * 45 + 32 * 55) / 100 shl 16) or
                (((color shr 8 and 255) * 45 + 51 * 55) / 100 shl 8) or
                ((color and 255) * 45 + 75 * 55) / 100)
        assertEquals(
            expectedFill.toLong(),
            requireNotNull((pill.getBackground() as GradientDrawable).getColor())
                .getDefaultColor()
                .toLong(),
        )
        val icon = pill.getCompoundDrawablesRelative()[0]
        if (hasIcon) assertWhiteDrawable(icon) else assertNull(icon)
    }

    private fun assertWhiteDrawable(icon: Drawable?) {
        assertNotNull(icon)
        val bounds = Rect(requireNotNull(icon).getBounds())
        val bitmap = Bitmap.createBitmap(48, 48, Bitmap.Config.ARGB_8888)
        requireNotNull(icon).setBounds(0, 0, 48, 48)
        requireNotNull(icon).draw(Canvas(bitmap))
        requireNotNull(icon).setBounds(bounds)
        var opaquePixels = 0
        for (y in 0..47) for (x in 0..47) {
            val pixel = bitmap.getPixel(x, y)
            if (Color.alpha(pixel) == 255) {
                assertEquals(Color.WHITE.toLong(), pixel.toLong())
                opaquePixels++
            }
        }
        bitmap.recycle()
        assertTrue("Icon must contain visible white pixels", opaquePixels > 0)
    }
}
