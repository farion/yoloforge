package dev.yoloforge.mobile

import android.content.Context
import android.graphics.Bitmap
import android.view.Gravity
import android.view.View
import android.widget.LinearLayout

internal data class ActivityHeaderActions(
    val navigation: Boolean,
    val createChat: Boolean,
    val refresh: Boolean,
    val createIntent: Boolean = false,
) {
    companion object {
        fun forScreen(
            title: String,
            hasSnapshot: Boolean,
            hasProject: Boolean,
            separateSync: Boolean,
        ) =
            ActivityHeaderActions(
                title != "Anmeldung" && (hasSnapshot || title == "Verbinden"),
                title == "Chats" && hasProject,
                title in
                    setOf(
                        "Overview",
                        "Intents",
                        "Chats",
                        "Agenten",
                        "Releases",
                        "Infrastructure",
                    ) || title == "Synchronisierung" && !separateSync,
                title == "Intents" && hasProject,
            )
    }
}

/** Native placement boundary for header actions; owns no navigation or network work. */
internal class ActivityHeader(context: Context) : LinearLayout(context) {
    val project = LinearLayout(context).apply { gravity = Gravity.CENTER_VERTICAL }
    val heading = HeaderTitleView(context)
    var back: View? = null
    internal var navigation: View? = null

    interface Actions {
        fun navigation()

        fun createChat()

        fun createIntent()

        fun refresh()
    }

    init {
        gravity = Gravity.CENTER_VERTICAL
        setBackgroundColor(FactoryStyle.SHELL)
        setPadding(FactoryStyle.dp(context, 4), 0, FactoryStyle.dp(context, 12), 0)
    }

    fun bind(
        title: String,
        conversation: Boolean,
        policy: ActivityHeaderActions,
        backAction: (() -> Unit)?,
        actions: Actions,
        dialog: Boolean = false,
    ) {
        removeAllViews()
        back = null
        navigation = null
        if (backAction != null) {
            back =
                if (dialog) button(R.drawable.ic_x, "Schließen", backAction)
                else button(R.drawable.ic_arrow_left, "Zurück", backAction)
            navigation = back
        } else if (policy.navigation)
            navigation = button(R.drawable.ic_menu, "Navigation öffnen", actions::navigation)
        else
            addView(
                CollectionContent(context).apply {
                    show(emptyList()) {
                        androidx.compose.material3.Icon(
                            androidx.compose.ui.res.painterResource(R.drawable.ic_factory),
                            null,
                            tint = androidx.compose.ui.graphics.Color(FactoryStyle.TEXT),
                        )
                    }
                },
                LayoutParams(FactoryStyle.dp(context, 22), FactoryStyle.dp(context, 22)).apply {
                    setMargins(FactoryStyle.dp(context, 12), 0, FactoryStyle.dp(context, 10), 0)
                },
            )
        addView(project, LayoutParams(-2, -2))
        project.visibility =
            if (conversation || title == "OpenCode" || title == "Archiv") View.GONE
            else View.VISIBLE
        heading.show(
            if (title == "Anmeldung") context.getString(R.string.page_title, title) else title,
            null,
        )
        addView(heading, LayoutParams(0, -2, 1f))
        if (policy.refresh) button(R.drawable.ic_arrow_clockwise, "Aktualisieren", actions::refresh)
        if (policy.createChat)
            button(R.drawable.ic_chat_circle_text, "Neuer Chat", actions::createChat)
        if (policy.createIntent) button(R.drawable.ic_plus, "Neuer Intent", actions::createIntent)
    }

    fun identity(bitmap: Bitmap?, name: String, key: String, tooltip: String?) {
        FactoryStyle.projectIdentity(project, bitmap, name, key, tooltip)
    }

    private fun button(icon: Int, label: String, action: () -> Unit): NavigationActionView =
        NavigationActionView(context).also {
            it.icon = icon
            it.label = label
            it.action = action
            HeaderNavigation.addAction(this, it, false)
        }

    companion object {
        fun actionButton(
            context: Context,
            icon: Int,
            label: String,
            action: (() -> Unit)?,
        ): NavigationActionView =
            NavigationActionView(context).also {
                it.icon = icon
                it.label = label
                it.action = { action?.invoke() }
            }
    }
}
