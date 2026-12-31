package dev.yoloforge.mobile

import android.content.res.AssetManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.ColorFilter
import android.graphics.Paint
import android.graphics.PixelFormat
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.drawable.Drawable
import android.util.Log
import androidx.core.graphics.withClip
import java.io.IOException

/** Fixed viewport artwork. Keep only the last bitmap for re-renders of the same view. */
internal class SectionBackground {
    private var cachedAsset: String? = null
    private var cachedBitmap: Bitmap? = null

    fun drawable(assets: AssetManager, asset: String?): Drawable? {
        if (asset == null) return null
        if (asset != cachedAsset) {
            try {
                cachedBitmap = assets.open(asset).use { BitmapFactory.decodeStream(it) }
                if (cachedBitmap == null) throw IOException("Invalid bitmap")
                cachedAsset = asset
            } catch (failure: IOException) {
                cachedAsset = null
                cachedBitmap = null
                Log.w("YoloForge", "Cannot load view artwork: $asset", failure)
                return null
            }
        }
        return CoverDrawable(requireNotNull(cachedBitmap))
    }

    private class CoverDrawable(private val bitmap: Bitmap) : Drawable() {
        private val paint = Paint(Paint.FILTER_BITMAP_FLAG)
        private val target = RectF()

        override fun onBoundsChange(bounds: Rect) {
            val scale =
                maxOf(
                    bounds.width().toFloat() / bitmap.width,
                    bounds.height().toFloat() / bitmap.height,
                )
            val halfWidth = bitmap.width * scale / 2
            val halfHeight = bitmap.height * scale / 2
            target.set(
                bounds.exactCenterX() - halfWidth,
                bounds.exactCenterY() - halfHeight,
                bounds.exactCenterX() + halfWidth,
                bounds.exactCenterY() + halfHeight,
            )
        }

        override fun draw(canvas: Canvas) {
            canvas.withClip(bounds) { drawBitmap(bitmap, null, target, paint) }
        }

        override fun setAlpha(alpha: Int) {
            paint.alpha = alpha
            invalidateSelf()
        }

        override fun setColorFilter(colorFilter: ColorFilter?) {
            paint.colorFilter = colorFilter
            invalidateSelf()
        }

        @Deprecated("Required by Drawable") override fun getOpacity() = PixelFormat.TRANSLUCENT
    }
}
