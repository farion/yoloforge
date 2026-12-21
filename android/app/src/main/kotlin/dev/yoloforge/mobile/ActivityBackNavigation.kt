package dev.yoloforge.mobile

import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback

/** Drawer consumes Back before the detail route; neither action starts a Factory workflow. */
internal class ActivityBackNavigation(activity: ComponentActivity, dismissDrawer: Runnable) : AutoCloseable {
    private var detailAction: Runnable? = null
    private val detail = object : OnBackPressedCallback(false) {
        override fun handleOnBackPressed() { detailAction?.run() }
    }
    private val drawer = object : OnBackPressedCallback(false) {
        override fun handleOnBackPressed() { dismissDrawer.run() }
    }

    init {
        activity.onBackPressedDispatcher.addCallback(activity, detail)
        activity.onBackPressedDispatcher.addCallback(activity, drawer)
    }

    fun detail(action: Runnable?) {
        detailAction = action
        detail.isEnabled = action != null
    }

    fun hasDetail(): Boolean = detailAction != null
    fun drawer(open: Boolean) { drawer.isEnabled = open }

    override fun close() {
        detail.remove()
        drawer.remove()
        detailAction = null
    }
}
