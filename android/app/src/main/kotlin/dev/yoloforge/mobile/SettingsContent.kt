package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.compose.runtime.getValue
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.core.net.toUri
import androidx.lifecycle.compose.collectAsStateWithLifecycle

/**
 * Callbacks preserve the existing Android permission, update and login flows during navigation
 * migration.
 */
internal object SettingsContent {
    fun app(
        page: LinearLayout,
        version: String,
        notifications: () -> Unit,
        updates: () -> Unit,
        login: () -> Unit,
        language: () -> Unit,
    ) {
        mount(page) {
            AppSettingsScreen(version) {
                when (it) {
                    SettingsAction.NOTIFICATIONS -> notifications()
                    SettingsAction.UPDATES -> updates()
                    SettingsAction.LOGIN -> login()
                    SettingsAction.LANGUAGE -> language()
                    else -> error("Not an application setting")
                }
            }
        }
    }

    fun notifications(
        page: LinearLayout,
        model: ConnectionViewModel,
        enable: () -> Unit,
        disable: () -> Unit,
        push: () -> Unit,
    ) {
        mount(page) {
            val connection by model.state.collectAsStateWithLifecycle()
            val authority = connection.endpoint.toUri().authority ?: ""
            NotificationSettingsScreen(authority) {
                when (it) {
                    SettingsAction.ENABLE_NOTIFICATIONS -> enable()
                    SettingsAction.DISABLE_NOTIFICATIONS -> disable()
                    SettingsAction.PUSH -> push()
                    else -> error("Not a notification setting")
                }
            }
        }
    }

    private fun mount(
        page: LinearLayout,
        content: @androidx.compose.runtime.Composable () -> Unit,
    ) {
        page.addView(
            ComposeView(page.context).apply {
                setViewCompositionStrategy(
                    ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
                )
                setContent { YoloTheme(content) }
            },
            LinearLayout.LayoutParams(-1, -2),
        )
    }
}
