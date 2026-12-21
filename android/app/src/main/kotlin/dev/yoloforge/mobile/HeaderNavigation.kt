package dev.yoloforge.mobile

import android.view.View
import android.widget.LinearLayout

/** Header placement boundary; the overflow action stays last regardless of insertion order. */
internal object HeaderNavigation {
    private const val OVERFLOW = "header-overflow"

    @JvmStatic
    fun addAction(header: LinearLayout, action: View, overflow: Boolean) {
        if (overflow) action.tag = OVERFLOW
        val menu = header.findViewWithTag<View>(OVERFLOW)
        val index = if (menu == null) -1 else header.indexOfChild(menu)
        val size = FactoryStyle.dp(header.context, 46)
        header.addView(action, index, LinearLayout.LayoutParams(size, size))
    }
}
