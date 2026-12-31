package dev.yoloforge.mobile

import android.content.Context
import android.view.View
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import org.junit.rules.TestRule
import org.junit.runner.Description
import org.junit.runners.model.Statement

/** Java layout-contract tests use a real Activity tree for embedded Compose lifecycle owners. */
class AttachedActivityViews : TestRule {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    override fun apply(base: Statement, description: Description): Statement =
        compose.apply(base, description)

    fun context(): Context = compose.activity

    fun attach(view: View) {
        compose.activity.setContentView(view)
    }
}
