package dev.yoloforge.mobile

import android.content.Context
import android.widget.LinearLayout
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.compose.runtime.getValue
import org.json.JSONArray
import org.json.JSONObject

/** Java boundary for schema forms; values and rendering no longer depend on native widgets. */
internal class FormEditor @Throws(Exception::class) constructor(
    context: Context,
    parent: LinearLayout,
    schemas: JSONArray,
    draft: JSONObject?,
) {
    private val model = FormModel(schemas, draft)

    init {
        parent.addView(ComposeView(context).apply {
            setViewCompositionStrategy(ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool)
            setContent {
                val state by model.state.collectAsStateWithLifecycle()
                YoloTheme { FormScreen(state, model::text, model::check, model::select) }
            }
        }, LinearLayout.LayoutParams(-1, -2))
    }

    @Throws(Exception::class)
    fun draft(): JSONObject = model.draft()

    @Throws(Exception::class)
    fun answer(): JSONObject = model.answer()
}
