package dev.yoloforge.mobile

import android.app.Activity
import android.content.Context
import android.view.View
import android.view.Window
import android.widget.LinearLayout
import android.widget.ScrollView
import androidx.activity.ComponentDialog
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.view.OneShotPreDrawListener

internal data class OutputDialogBounds(val width: Int, val height: Int) {
    companion object {
        fun fit(width: Int, height: Int, inset: Int, maxWidth: Int): OutputDialogBounds =
            OutputDialogBounds(minOf(maxWidth, maxOf(1, width - inset)), maxOf(1, height - inset))
    }
}

internal data class OutputScrollRestore(val position: Int, val follow: Boolean) {
    fun target(contentHeight: Int): Int = if (follow) contentHeight else position
}

/** Kotlin placement/scroll boundary shared by output dialogs; all visible content is Compose. */
internal open class OutputDialogWindow(
    context: Context,
    title: String,
    closeLabel: String,
    private val maxWidthDp: Int?,
    inset: Boolean = true,
    contentInsetDp: Int = 24,
    private val fullScreen: Boolean = false,
) : ComponentDialog(context) {
    private val activity = context as? Activity
    protected val scroll =
        ScrollView(context).apply { setBackgroundColor(android.graphics.Color.BLACK) }
    protected val log =
        LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            if (inset)
                setPadding(
                    FactoryStyle.dp(context, contentInsetDp),
                    FactoryStyle.dp(context, 8),
                    FactoryStyle.dp(context, contentInsetDp),
                    FactoryStyle.dp(context, contentInsetDp),
                )
        }
    private var revision = 0L
    private var heading by mutableStateOf(title)
    private var refresh by mutableStateOf<Pair<String, () -> Unit>?>(null)

    init {
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        setTitle(title)
        setCanceledOnTouchOutside(!fullScreen)
        val body =
            LinearLayout(context).apply {
                orientation = LinearLayout.VERTICAL
                background =
                    FactoryStyle.fill(context, FactoryStyle.PANEL, if (fullScreen) 0 else 8)
                clipToOutline = true
                if (fullScreen) ActivityContainer.applyInsets(this)
            }
        val header =
            ComposeView(context).apply {
                setViewCompositionStrategy(
                    ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
                )
                setContent {
                    YoloTheme {
                        Row(
                            Modifier.fillMaxWidth()
                                .padding(
                                    start = if (fullScreen) 4.dp else 24.dp,
                                    top = 12.dp,
                                    end = 8.dp,
                                ),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            if (fullScreen) {
                                IconButton(onClick = ::dismiss) {
                                    Icon(
                                        painterResource(R.drawable.ic_x),
                                        closeLabel,
                                        tint = Color.White,
                                    )
                                }
                            }
                            Text(
                                heading,
                                Modifier.weight(1f).semantics { heading() },
                                color = Color(FactoryStyle.TEXT),
                                fontSize = 20.sp,
                            )
                            refresh?.let { (label, action) ->
                                IconButton(onClick = action) {
                                    Icon(
                                        painterResource(R.drawable.ic_arrow_clockwise),
                                        label,
                                        tint = Color.White,
                                    )
                                }
                            }
                            if (!fullScreen) {
                                IconButton(onClick = ::dismiss) {
                                    Icon(
                                        painterResource(R.drawable.ic_x),
                                        closeLabel,
                                        tint = Color.White,
                                    )
                                }
                            }
                        }
                    }
                }
            }
        body.addView(header, LinearLayout.LayoutParams(-1, -2))
        scroll.addView(log)
        body.addView(scroll, LinearLayout.LayoutParams(-1, 0, 1f))
        setContentView(body)
    }

    override fun show() {
        super.show()
        val metrics = context.resources.displayMetrics
        val viewport = activity?.findViewById<View>(android.R.id.content)
        val width = viewport?.width?.takeIf { it > 0 } ?: metrics.widthPixels
        val height = viewport?.height?.takeIf { it > 0 } ?: metrics.heightPixels
        val bounds =
            OutputDialogBounds.fit(
                width,
                height,
                FactoryStyle.dp(context, 32),
                maxWidthDp?.let { FactoryStyle.dp(context, it) } ?: Int.MAX_VALUE,
            )
        window?.apply {
            setBackgroundDrawableResource(android.R.color.transparent)
            setLayout(if (fullScreen) -1 else bounds.width, if (fullScreen) -1 else bounds.height)
        }
    }

    protected fun atEnd(): Boolean = !scroll.canScrollVertically(1)

    protected fun heading(title: String) {
        heading = title
        setTitle(title)
    }

    protected fun refreshAction(label: String, action: () -> Unit) {
        refresh = label to action
    }

    protected fun replaceContent(view: View, follow: Boolean, restore: Boolean = true) {
        val request = OutputScrollRestore(scroll.scrollY, follow)
        val expected = ++revision
        log.removeAllViews()
        log.addView(view, LinearLayout.LayoutParams(-1, -2))
        if (!restore) return
        val apply: () -> Unit = {
            OneShotPreDrawListener.add(scroll) {
                if (revision == expected) scroll.scrollTo(0, request.target(log.height))
            }
        }
        if (scroll.isAttachedToWindow) apply()
        else
            scroll.addOnAttachStateChangeListener(
                object : View.OnAttachStateChangeListener {
                    override fun onViewAttachedToWindow(view: View) {
                        view.removeOnAttachStateChangeListener(this)
                        apply()
                    }

                    override fun onViewDetachedFromWindow(view: View) = Unit
                }
            )
    }
}
