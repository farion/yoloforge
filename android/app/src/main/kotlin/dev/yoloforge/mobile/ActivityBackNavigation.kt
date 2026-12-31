package dev.yoloforge.mobile

import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback

/** Drawer consumes Back before the detail route; neither action starts a Factory workflow. */
internal class ActivityBackNavigation(activity: ComponentActivity, dismissDrawer: () -> Unit) :
    AutoCloseable {
    private var detailAction: (() -> Unit)? = null
    private val detail =
        object : OnBackPressedCallback(false) {
            override fun handleOnBackPressed() {
                detailAction?.invoke()
            }
        }
    private val drawer =
        object : OnBackPressedCallback(false) {
            override fun handleOnBackPressed() {
                dismissDrawer()
            }
        }

    init {
        activity.onBackPressedDispatcher.addCallback(activity, detail)
        activity.onBackPressedDispatcher.addCallback(activity, drawer)
    }

    fun detail(action: (() -> Unit)?) {
        detailAction = action
        detail.isEnabled = action != null
    }

    fun hasDetail(): Boolean = detailAction != null

    fun drawer(open: Boolean) {
        drawer.isEnabled = open
    }

    override fun close() {
        detail.remove()
        drawer.remove()
        detailAction = null
    }
}
