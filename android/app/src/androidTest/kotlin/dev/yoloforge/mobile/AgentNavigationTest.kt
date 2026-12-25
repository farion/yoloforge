package dev.yoloforge.mobile

import android.animation.ValueAnimator
import android.app.Instrumentation
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.drawable.Drawable
import android.view.animation.Animation
import android.view.animation.Transformation
import android.widget.ImageView
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith


@RunWith(AndroidJUnit4::class)
class AgentNavigationTest {
    @Test
    fun agentButtonsAreNeutralWhileAddActionsRemainPrimary() {
        val context = InstrumentationRegistry.getInstrumentation().getTargetContext()
        val background = FactoryStyle.agentNavigationBackground(context)
        assertEquals(
            FactoryStyle.CONTROL.toLong(),
            AgentNavigationTest.Companion.centerColor(background, android.R.attr.state_enabled).toLong()
        )
        assertEquals(
            -0xb9ae9f,
            AgentNavigationTest.Companion.centerColor(
                background,
                android.R.attr.state_enabled,
                android.R.attr.state_hovered
            ).toLong()
        )
        assertEquals(
            FactoryStyle.CONTROL.toLong(),
            AgentNavigationTest.Companion.centerColor(background, -android.R.attr.state_enabled).toLong()
        )
        assertEquals(
            FactoryStyle.PRIMARY.toLong(), AgentNavigationTest.Companion.centerColor(
                FactoryStyle.navigationActionBackground(context),
                android.R.attr.state_enabled
            ).toLong()
        )
    }

    @Test
    fun workingIconFadesWithoutRestartingOnEveryRefreshAndStopsWhenIdle() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync(Runnable {
            val icon = ImageView(instrumentation.getTargetContext())
            FactoryStyle.updateAgentNavigationIcon(icon, false)
            assertNull(icon.getAnimation())
            assertEquals(
                FactoryStyle.TEXT.toLong(),
                AgentNavigationTest.Companion.iconColor(icon).toLong()
            )
            FactoryStyle.updateAgentNavigationIcon(icon, true)
            assertEquals(
                FactoryStyle.BLUE.toLong(),
                AgentNavigationTest.Companion.iconColor(icon).toLong()
            )
            if (ValueAnimator.areAnimatorsEnabled()) {
                val pulse = icon.getAnimation()
                assertNotNull(pulse)
                assertEquals(700, pulse.getDuration())
                assertEquals(Animation.REVERSE.toLong(), pulse.getRepeatMode().toLong())
                assertEquals(Animation.INFINITE.toLong(), pulse.getRepeatCount().toLong())
                pulse.setStartTime(0)
                val first = Transformation()
                val faded = Transformation()
                pulse.getTransformation(0, first)
                pulse.getTransformation(700, faded)
                assertEquals(1f, first.getAlpha(), .001f)
                assertEquals(.44f, faded.getAlpha(), .001f)
                FactoryStyle.updateAgentNavigationIcon(icon, true)
                assertSame(pulse, icon.getAnimation())
                icon.clearAnimation()
                FactoryStyle.updateAgentNavigationIcon(icon, true)
                assertNotNull(icon.getAnimation())
                assertNotSame(pulse, icon.getAnimation())
                val restarted = icon.getAnimation()
                restarted.setStartTime(0)
                restarted.getTransformation(0, Transformation())
                restarted.cancel()
                assertTrue(restarted.hasEnded())
                FactoryStyle.updateAgentNavigationIcon(icon, true)
                assertNotSame(restarted, icon.getAnimation())
                assertFalse(icon.getAnimation().hasEnded())
            } else assertNull(icon.getAnimation())
            FactoryStyle.updateAgentNavigationIcon(icon, false)
            assertNull(icon.getAnimation())
            assertEquals(
                FactoryStyle.TEXT.toLong(),
                AgentNavigationTest.Companion.iconColor(icon).toLong()
            )

        })
    }

    companion object {
        fun iconColor(icon: ImageView): Int {
            // Android's public ColorFilter API exposes rendering, not its stored color.
            // Test the applied tint without relying on hidden framework getters.
            val paint = Paint()
            paint.setColor(Color.WHITE)
            assertNotNull(icon.getColorFilter())
            paint.setColorFilter(icon.getColorFilter())
            val bitmap = Bitmap.createBitmap(1, 1, Bitmap.Config.ARGB_8888)
            Canvas(bitmap).drawRect(0f, 0f, 1f, 1f, paint)
            val color = bitmap.getPixel(0, 0)
            bitmap.recycle()
            return color
        }

        private fun centerColor(background: Drawable, vararg state: Int): Int {
            background.setState(state)
            background.setBounds(0, 0, 40, 40)
            val bitmap = Bitmap.createBitmap(40, 40, Bitmap.Config.ARGB_8888)
            background.draw(Canvas(bitmap))
            return bitmap.getPixel(20, 20)
        }

    }
}

