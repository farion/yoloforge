package dev.yoloforge.mobile

import android.graphics.Color
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge

/** Insets are applied once by the host; embedded Compose content must not add them again. */
internal object AndroidWindowPolicy {
    @JvmStatic
    fun install(activity: ComponentActivity) {
        activity.enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(FactoryStyle.SHELL),
        )
    }
}
