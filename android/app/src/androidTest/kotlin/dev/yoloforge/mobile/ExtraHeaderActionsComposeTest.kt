package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.viewinterop.AndroidView
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ExtraHeaderActionsComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun composedOverflowBindingUsesTheLatestCallbackWithoutNativeClickListeners() {
        lateinit var action: NavigationActionView
        val calls = ArrayList<String>()
        compose.setContent {
            AndroidView(
                factory = { context ->
                    LinearLayout(context).apply {
                        action =
                            ActivityHeader.actionButton(
                                context,
                                R.drawable.ic_dots_three,
                                "Zusatzmenü",
                                null,
                            )
                        HeaderNavigation.addAction(this, action, true)
                        OverflowMenu.bind(action) { menu ->
                            menu.action("Eine Aktion", { calls.add("old") })
                        }
                    }
                }
            )
        }
        compose.runOnIdle { assertTrue(calls.isEmpty()) }
        compose.onNodeWithContentDescription("Zusatzmenü").performClick()
        compose.onNodeWithText("Eine Aktion").performClick()
        compose.runOnIdle {
            assertEquals(listOf("old"), calls)
            OverflowMenu.bind(action) { menu -> menu.action("Eine Aktion", { calls.add("new") }) }
        }
        compose.onNodeWithContentDescription("Zusatzmenü").performClick()
        compose.onNodeWithText("Eine Aktion").performClick()
        compose.runOnIdle { assertEquals(listOf("old", "new"), calls) }
    }

    @Test
    fun aPreviouslyComposedCallbackCannotBypassNewBusinessOrLoadingBlockers() {
        lateinit var action: NavigationActionView
        var calls = 0
        compose.setContent {
            AndroidView(
                factory = { context ->
                    ActivityHeader.actionButton(
                            context,
                            R.drawable.ic_check_circle,
                            "Headeraktion",
                            { calls++ },
                        )
                        .also { action = it }
                }
            )
        }
        val cached =
            requireNotNull(
                compose
                    .onNodeWithContentDescription("Headeraktion")
                    .fetchSemanticsNode()
                    .config[SemanticsActions.OnClick]
                    .action
            )
        compose.runOnIdle {
            action.blocked = "Keine Verbindung zur Factory."
            cached()
            assertEquals(0, calls)
            action.blocked = null
            action.loadingReason = "Daten werden geladen."
            cached()
            assertEquals(0, calls)
            action.loadingReason = null
            cached()
            assertEquals(1, calls)
        }
    }
}
