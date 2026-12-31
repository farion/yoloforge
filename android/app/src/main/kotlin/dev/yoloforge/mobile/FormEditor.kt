package dev.yoloforge.mobile

import android.content.Context
import android.widget.LinearLayout
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import org.json.JSONArray
import org.json.JSONObject

/** Java boundary for schema forms; values and rendering no longer depend on native widgets. */
internal class FormEditor(
    context: Context,
    parent: LinearLayout,
    schemas: JSONArray,
    draft: JSONObject?,
) {
    private val model = FormModel(schemas, draft)

    init {
        parent.addView(
            ComposeView(context).apply {
                setViewCompositionStrategy(
                    ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
                )
                setContent { YoloTheme { FormScreen(model.state) } }
            },
            LinearLayout.LayoutParams(-1, -2),
        )
    }

    fun draft(): JSONObject = model.draft()

    fun answer(): JSONObject = model.answer()
}
