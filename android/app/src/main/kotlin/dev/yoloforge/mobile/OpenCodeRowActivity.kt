package dev.yoloforge.mobile

import android.graphics.Canvas
import android.graphics.ColorFilter
import android.graphics.Paint
import android.graphics.PixelFormat
import android.graphics.Rect
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.os.SystemClock
import android.widget.TextView
import androidx.core.graphics.withTranslation
import kotlin.math.min
import kotlin.math.roundToInt

/** Native drawable boundary: activity markers never enter selectable/copied transcript text. */
internal class OpenCodeRowActivity
private constructor(private val host: TextView, private val marker: Drawable?) : Drawable() {
    private val paint = Paint()
    private val visible = Rect()
    private val cell =
        Paint(host.paint)
            .apply { typeface = Typeface.MONOSPACE }
            .measureText(" ")
            .roundToInt()
            .coerceAtLeast(1)

    init {
        setBounds(
            0,
            0,
            cell + (marker?.let { cell + it.bounds.width() } ?: 0),
            maxOf(host.lineHeight, marker?.bounds?.height() ?: 0),
        )
    }

    override fun draw(canvas: Canvas) {
        var center = bounds.exactCenterY()
        val layout = host.layout
        if (layout != null && layout.lineCount > 0) {
            val drawableCenter =
                (host.height + host.compoundPaddingTop - host.compoundPaddingBottom) / 2f
            val lineCenter =
                host.baseline - layout.getLineBaseline(0) + layout.getLineBottom(0) / 2f
            center += lineCenter - drawableCenter
        }
        val now = SystemClock.uptimeMillis()
        val head = ((now / TICK_MS) % TRAIL.size).toInt()
        val step = min(cell / 2f, host.lineHeight / 3f)
        val radius = step * 0.36f
        for (i in TRAIL.indices) {
            paint.color = TRAIL[(head + TRAIL.size - i) % TRAIL.size]
            val x = bounds.left + cell / 2f + (X[i] - 0.5f) * step
            val y = center + (Y[i] - 1) * step
            canvas.drawRect(x - radius, y - radius, x + radius, y + radius, paint)
        }
        marker?.let {
            canvas.withTranslation(
                (bounds.left + 2 * cell).toFloat(),
                center - it.bounds.height() / 2f,
            ) {
                it.draw(this)
            }
        }
        if (
            host.isShown &&
                host.windowVisibility == TextView.VISIBLE &&
                host.getLocalVisibleRect(visible)
        )
            host.postInvalidateDelayed(TICK_MS - now % TICK_MS)
    }

    override fun setAlpha(alpha: Int) = Unit

    override fun setColorFilter(colorFilter: ColorFilter?) = Unit

    @Deprecated("Required by Drawable") override fun getOpacity() = PixelFormat.TRANSLUCENT

    companion object {
        private const val TICK_MS = 100
        private val TRAIL =
            intArrayOf(
                0xff7597f4.toInt(),
                0xff5672c1.toInt(),
                0xff3e5391.toInt(),
                0xff2c3c6a.toInt(),
                0xff202c4d.toInt(),
                0xff1b243d.toInt(),
            )
        private val X = intArrayOf(0, 1, 1, 1, 0, 0)
        private val Y = intArrayOf(0, 0, 1, 2, 2, 1)

        fun set(host: TextView, active: Boolean, marker: Drawable? = null) {
            host.setCompoundDrawablesRelative(
                if (active) OpenCodeRowActivity(host, marker) else marker,
                null,
                null,
                null,
            )
            if (marker == null)
                host.compoundDrawablePadding =
                    if (active) host.compoundDrawablesRelative[0].bounds.width() else 0
        }

        fun active(host: TextView) = host.compoundDrawablesRelative[0] is OpenCodeRowActivity
    }
}
