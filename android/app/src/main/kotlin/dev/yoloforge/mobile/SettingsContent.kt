package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.core.net.toUri

/** Callbacks preserve the existing Android permission, update and login flows during navigation migration. */
internal object SettingsContent {
    @JvmStatic
    fun app(page: LinearLayout, version: String, notifications: Runnable, updates: Runnable, login: Runnable) {
        mount(page) {
            AppSettingsScreen(version) {
                when (it) {
                    SettingsAction.NOTIFICATIONS -> notifications.run()
                    SettingsAction.UPDATES -> updates.run()
                    SettingsAction.LOGIN -> login.run()
                    else -> error("Not an application setting")
                }
            }
        }
    }

    @JvmStatic
    fun notifications(page: LinearLayout, model: ConnectionViewModel, enable: Runnable, disable: Runnable, push: Runnable) {
        mount(page) {
            val connection by model.state.collectAsStateWithLifecycle()
            val authority = connection.endpoint.toUri().authority ?: ""
            NotificationSettingsScreen(authority) {
                when (it) {
                    SettingsAction.ENABLE_NOTIFICATIONS -> enable.run()
                    SettingsAction.DISABLE_NOTIFICATIONS -> disable.run()
                    SettingsAction.PUSH -> push.run()
                    else -> error("Not a notification setting")
                }
            }
        }
    }

    private fun mount(page: LinearLayout, content: @androidx.compose.runtime.Composable () -> Unit) {
        page.addView(
            ComposeView(page.context).apply {
                setViewCompositionStrategy(ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool)
                setContent { YoloTheme(content) }
            },
            LinearLayout.LayoutParams(-1, -2),
        )
    }
}
