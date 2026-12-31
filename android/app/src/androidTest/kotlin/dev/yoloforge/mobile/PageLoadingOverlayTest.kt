package dev.yoloforge.mobile

import android.graphics.drawable.ColorDrawable
import android.view.View
import android.widget.Button
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class PageLoadingOverlayTest {
    @get:Rule val host: AttachedActivityViews = AttachedActivityViews()

    @Test
    fun contentLoadingIsOpaqueAndNeutralForEveryLayout() {
        InstrumentationRegistry.getInstrumentation()
            .runOnMainSync({
                val context = host.context()
                for (kind in ContentSkeleton.Kind.values()) {
                    val frame = FrameLayout(context)
                    val surface = LinearLayout(context)
                    surface.setOrientation(LinearLayout.VERTICAL)
                    frame.addView(surface, FrameLayout.LayoutParams(-1, -1))
                    val header = LinearLayout(context)
                    surface.addView(header, LinearLayout.LayoutParams(-1, 54))
                    val back = Button(context)
                    header.addView(back)
                    val old = TextView(context)
                    old.setText("Previous project")
                    surface.addView(old)
                    val overlay = PageLoadingOverlay(frame, surface, header, back, kind)
                    host.attach(frame)
                    frame.measure(
                        View.MeasureSpec.makeMeasureSpec(360, View.MeasureSpec.EXACTLY),
                        View.MeasureSpec.makeMeasureSpec(640, View.MeasureSpec.EXACTLY),
                    )
                    frame.layout(0, 0, 360, 640)
                    assertEquals(
                        FactoryStyle.PANEL.toLong(),
                        (overlay.getBackground() as ColorDrawable).getColor().toLong(),
                    )
                    assertTrue(overlay.getChildAt(0) is ContentSkeleton)
                    assertFalse(overlay.getChildAt(0).isClickable())
                    assertTrue(back.isEnabled())
                    overlay.dismiss()
                    assertNull(overlay.getParent())
                }
            })
    }

    @Test
    fun dimsContentOnlyAndRestoresHeaderAvailability() {
        InstrumentationRegistry.getInstrumentation()
            .runOnMainSync({
                val context = host.context()
                val frame = FrameLayout(context)
                frame.setPadding(5, 20, 5, 12)
                val surface = LinearLayout(context)
                surface.setOrientation(LinearLayout.VERTICAL)
                frame.addView(surface, FrameLayout.LayoutParams(-1, -1))
                val header = LinearLayout(context)
                surface.addView(header, LinearLayout.LayoutParams(-1, 54))
                val back = Button(context)
                header.addView(back)
                val title = TextView(context)
                title.setText("Intents")
                header.addView(title)
                val refresh = Button(context)
                header.addView(refresh)
                val unavailable = Button(context)
                unavailable.setEnabled(false)
                header.addView(unavailable)
                val body = View(context)
                surface.addView(body, LinearLayout.LayoutParams(-1, 0, 1f))
                host.attach(frame)
                val layout: () -> Unit = {
                    frame.measure(
                        View.MeasureSpec.makeMeasureSpec(360, View.MeasureSpec.EXACTLY),
                        View.MeasureSpec.makeMeasureSpec(640, View.MeasureSpec.EXACTLY),
                    )
                    frame.layout(0, 0, 360, 640)
                }
                layout()
                val overlay = PageLoadingOverlay(frame, surface, header, back)
                layout()
                assertEquals("Intents", title.getText().toString())
                assertTrue(back.isEnabled())
                assertFalse(refresh.isEnabled())
                assertFalse(unavailable.isEnabled())
                assertTrue(overlay.getTop() >= surface.getTop() + header.getBottom())
                assertEquals(surface.getBottom().toLong(), overlay.getBottom().toLong())
                assertEquals(surface.getWidth().toLong(), overlay.getWidth().toLong())
                assertEquals(1, overlay.getChildCount().toLong())
                refresh.setEnabled(true)
                val lateAction = Button(context)
                header.addView(lateAction)
                header.getViewTreeObserver().dispatchOnPreDraw()
                assertFalse(refresh.isEnabled())
                assertFalse(lateAction.isEnabled())
                assertTrue(back.isEnabled())
                overlay.dismiss()
                assertNull(overlay.getParent())
                assertTrue(refresh.isEnabled())
                assertFalse(unavailable.isEnabled())
                assertTrue(lateAction.isEnabled())
            })
    }
}
