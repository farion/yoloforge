package dev.yoloforge.mobile

import android.graphics.Bitmap
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.res.painterResource
import dev.yoloforge.mobile.IntentFlow.OverviewAttention
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

internal data class ProjectChoice(
    override val id: String,
    override val name: String,
    val logo: Bitmap? = null,
    val attention: OverviewAttention? = null,
    val loadLogo: (() -> Bitmap?)? = null,
) : ProjectOption

@Composable
internal fun ProjectChooserScreen(
    options: List<ProjectChoice>,
    selectedId: String?,
    beforeOpen: () -> Boolean,
    select: (String) -> Unit,
) {
    ProjectChooserScreen(
        options,
        selectedId,
        beforeOpen,
        select,
        caret = painterResource(R.drawable.ic_caret_down),
        logo = { choice ->
            val logo by
                produceState(choice?.logo, choice?.id, choice?.logo) {
                    if (value == null)
                        value = withContext(Dispatchers.IO) { choice?.loadLogo?.invoke() }
                }
            logo?.asImageBitmap()
        },
        attention = { choice ->
            choice.attention?.let {
                val rotating =
                    it == OverviewAttention.WORKING ||
                        it == OverviewAttention.WAITING ||
                        it == OverviewAttention.WAITING_NORMAL
                ProjectAttention(
                    painterResource(it.icon()),
                    it.hint,
                    it.color,
                    workRotation(rotating),
                )
            }
        },
    )
}
