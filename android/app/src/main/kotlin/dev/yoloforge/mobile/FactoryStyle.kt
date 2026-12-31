package dev.yoloforge.mobile

import android.animation.ObjectAnimator
import android.animation.ValueAnimator
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.Typeface
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.InsetDrawable
import android.graphics.drawable.LayerDrawable
import android.graphics.drawable.RippleDrawable
import android.graphics.drawable.RotateDrawable
import android.graphics.drawable.StateListDrawable
import android.os.Build
import android.text.SpannableString
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextUtils
import android.text.style.StyleSpan
import android.view.GestureDetector
import android.view.GestureDetector.SimpleOnGestureListener
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.View.OnAttachStateChangeListener
import android.view.View.OnHoverListener
import android.view.View.OnLongClickListener
import android.view.ViewGroup
import android.view.animation.AlphaAnimation
import android.view.animation.Animation
import android.view.animation.LinearInterpolator
import android.widget.Button
import android.widget.EditText
import android.widget.ImageButton
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.PopupWindow
import android.widget.TextView
import androidx.core.view.size
import androidx.lifecycle.findViewTreeLifecycleOwner
import androidx.lifecycle.setViewTreeLifecycleOwner
import androidx.savedstate.findViewTreeSavedStateRegistryOwner
import androidx.savedstate.setViewTreeSavedStateRegistryOwner
import kotlin.math.max
import kotlin.math.min

/** Android counterparts of the desktop palette and component treatments. */
internal object FactoryStyle {
    const val PANEL: Int = -0xe9e6e1
    const val SHELL: Int = -0xece9e4
    const val INPUT: Int = -0xedeae5
    const val CELL: Int = -0xe4e0d9
    const val SUBAGENT_BACKGROUND: Int = -0xeedcdd
    const val SUBAGENT_ACCENT: Int = -0xb04361
    const val CONTROL: Int = -0xd5cfc5
    const val SELECTED: Int = -0xe1cfbb
    const val HOVER: Int = -0xc9beaf
    const val LINE: Int = -0xd3cdc2
    const val IDLE_AGENT_BORDER: Int = -0x7b6f5b
    private const val NESTED_ACTION_HOVER = -0xb9ae9f
    private const val PILL_ACTION_FILL = -0xbcb7af
    const val TEXT: Int = -0x181510
    const val MUTED: Int = -0x524b40
    const val HINT: Int = -0x8b8376
    const val BLUE: Int = -0xc97419
    const val PRIMARY: Int = -0xd28f4c
    const val GREEN: Int = -0xa23477
    const val RED: Int = -0x78b95
    const val AMBER: Int = -0xb41ac
    const val PURPLE: Int = -0x4b7015
    private const val PRIMARY_HOVER = -0xcf8841
    const val PETROL: Int = -0xbe524b
    const val FACTORY_BACKGROUND: Int = -0xebd5d2

    fun markFactoryOrder(view: View) {
        markFactory(view, false)
    }

    fun markFactoryHandoff(view: View) {
        markFactory(view, true)
    }

    private fun markFactory(view: View, right: Boolean) {
        val width = dp(view.getContext(), 6)
        view.setBackground(
            object : ColorDrawable(FACTORY_BACKGROUND) {
                private val marker = Paint()

                override fun draw(canvas: Canvas) {
                    super.draw(canvas)
                    val bounds = getBounds()
                    marker.setColor(PETROL)
                    canvas.drawRect(
                        (if (right) max(bounds.left, bounds.right - width) else bounds.left)
                            .toFloat(),
                        bounds.top.toFloat(),
                        (if (right) bounds.right else min(bounds.right, bounds.left + width))
                            .toFloat(),
                        bounds.bottom.toFloat(),
                        marker,
                    )
                }
            }
        )
    }

    const val FLOW_HEADER: Int = -0xe2ddd5
    const val FLOW_CARD: Int = -0xdfccb5
    const val FLOW_ACTION_TEXT: Int = -0x522701
    const val FLOW_TITLE_SIZE: Int = 14
    const val FLOW_META_SIZE: Int = 12
    const val LIST_CARD_TITLE_SIZE: Int = 16
    const val LIST_CARD_DETAIL_SIZE: Int = 14

    fun projectIdentity(
        slot: LinearLayout,
        bitmap: Bitmap?,
        name: String?,
        key: String,
        tooltip: String?,
    ) {
        slot.removeAllViews()
        if (tooltip == null) return
        val context = slot.getContext()
        val identity = HeaderProjectIdentityView(context).apply { show(bitmap, name, key, tooltip) }
        val params = LinearLayout.LayoutParams(-2, -2)
        params.setMarginEnd(dp(context, 10))
        slot.addView(identity, params)
    }

    /** Keep the action genuinely disabled and expose its reason to hover and accessibility. */
    fun actionAvailability(view: View, reason: String?, actionTooltip: CharSequence?) {
        view.setEnabled(reason == null)
        view.setTooltipText(if (reason == null) actionTooltip else reason)
        if (Build.VERSION.SDK_INT >= 30) view.setStateDescription(reason)
    }

    fun infoText(info: InfoTooltip): CharSequence {
        val text = SpannableStringBuilder()
        appendInfoHeading(text, info.title)
        if (!info.description.isEmpty()) text.append("\n").append(info.description)
        for (section in info.sections) {
            text.append("\n\n")
            appendInfoHeading(text, section.title)
            text.append("\n").append(section.body)
        }
        return text
    }

    private fun appendInfoHeading(text: SpannableStringBuilder, heading: String?) {
        val start = text.length
        text.append(heading)
        text.setSpan(StyleSpan(Typeface.BOLD), start, text.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }

    fun infoTooltip(view: View, info: InfoTooltip) {
        view.setContentDescription(info.plainText())
        passiveTooltip(view, { componentTooltipContent(view.getContext(), info) })
    }

    fun componentTooltipContent(context: Context, info: InfoTooltip): View =
        InfoTooltipContent(context, info)

    /** Native tooltips cannot color their text; use an accessible status popup. */
    fun statusTooltip(view: View, detail: String?, color: Int) {
        if (Build.VERSION.SDK_INT >= 30) view.setStateDescription(detail)
        passiveTooltip(view, { InfoTooltipContent(view.context, detail = detail, color = color) })
    }

    private fun passiveTooltip(view: View, content: () -> View?) {
        view.setTooltipText(null)
        val current = arrayOfNulls<PopupWindow>(1)
        val dismiss: () -> Unit = {
            if (current[0] != null) {
                current[0]!!.dismiss()
                current[0] = null
            }
        }
        val show: () -> Unit = {
            dismiss()
            val label = content()
            label!!.setViewTreeLifecycleOwner(view.findViewTreeLifecycleOwner())
            label.setViewTreeSavedStateRegistryOwner(view.findViewTreeSavedStateRegistryOwner())
            val maxWidth =
                min(
                    dp(view.getContext(), 360),
                    view.getResources().getDisplayMetrics().widthPixels - dp(view.getContext(), 32),
                )
            label.measure(
                View.MeasureSpec.makeMeasureSpec(maxWidth, View.MeasureSpec.AT_MOST),
                View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED),
            )
            val popup = PopupWindow(label, -2, -2, false)
            popup.setWidth(label.getMeasuredWidth())
            popup.setTouchable(false)
            popup.setElevation(dp(view.getContext(), 4).toFloat())
            popup.showAsDropDown(view, 0, dp(view.getContext(), 4), Gravity.CENTER_HORIZONTAL)
            current[0] = popup
            label.postDelayed(dismiss, 5000)
        }
        view.setOnLongClickListener(
            OnLongClickListener { v: View? ->
                show()
                true
            }
        )
        view.setOnHoverListener(
            OnHoverListener { v: View?, event: MotionEvent? ->
                if (event!!.getAction() == MotionEvent.ACTION_HOVER_ENTER) show()
                else if (event.getAction() == MotionEvent.ACTION_HOVER_EXIT) dismiss()
                false
            }
        )
        view.addOnAttachStateChangeListener(
            object : OnAttachStateChangeListener {
                override fun onViewAttachedToWindow(v: View) {}

                override fun onViewDetachedFromWindow(v: View) {
                    dismiss()
                }
            }
        )
    }

    /** Disabled Android views handle hover, but Android suppresses their native touch tooltips. */
    fun disabledTooltips(context: Context, root: () -> View?): GestureDetector {
        return GestureDetector(
            context,
            object : SimpleOnGestureListener() {
                private var target: View? = null
                private var tooltip: PopupWindow? = null

                override fun onDown(event: MotionEvent): Boolean {
                    if (tooltip != null) {
                        tooltip!!.dismiss()
                        tooltip = null
                    }
                    target = findTooltipTarget(root(), event.getRawX(), event.getRawY())
                    if (
                        target != null &&
                            (target!!.isEnabled() || target!!.getTooltipText() == null)
                    )
                        target = null
                    return target != null
                }

                override fun onLongPress(event: MotionEvent) {
                    val x = event.getRawX()
                    val y = event.getRawY()
                    if (
                        target == null ||
                            target!!.isEnabled() ||
                            target!!.getTooltipText() == null ||
                            target !== findTooltipTarget(root(), x, y)
                    )
                        return
                    val label = TextView(context)
                    label.setText(target!!.getTooltipText())
                    label.setTextColor(TEXT)
                    label.setTextSize(14f)
                    label.setPadding(
                        dp(context, 12),
                        dp(context, 8),
                        dp(context, 12),
                        dp(context, 8),
                    )
                    label.setMaxWidth(min(dp(context, 300), root()!!.getWidth()))
                    label.setBackground(fill(context, INPUT, 4))
                    val popup = PopupWindow(label, -2, -2, false)
                    popup.setTouchable(false)
                    popup.setElevation(dp(context, 4).toFloat())
                    popup.showAsDropDown(target, 0, dp(context, 4), Gravity.CENTER_HORIZONTAL)
                    tooltip = popup
                    label.postDelayed(
                        {
                            popup.dismiss()
                            if (tooltip === popup) tooltip = null
                        },
                        2500,
                    )
                }
            },
        )
    }

    private fun findTooltipTarget(view: View?, x: Float, y: Float): View? {
        if (view == null || !view.isShown()) return null
        val position = IntArray(2)
        view.getLocationOnScreen(position)
        val visible = Rect()
        if (
            !view.getLocalVisibleRect(visible) ||
                !visible.contains((x - position[0]).toInt(), (y - position[1]).toInt())
        )
            return null
        if (view is ViewGroup) {
            for (i in view.size - 1 downTo 0) {
                val target = findTooltipTarget(view.getChildAt(i), x, y)
                if (target != null) return target
            }
        }
        return if (view.isClickable() || view.getTooltipText() != null) view else null
    }

    fun dp(context: Context, n: Int): Int {
        return Math.round(n * context.getResources().getDisplayMetrics().density)
    }

    fun fill(context: Context, color: Int, radius: Int): GradientDrawable {
        val shape = GradientDrawable()
        shape.setColor(color)
        shape.setCornerRadius(dp(context, radius).toFloat())
        return shape
    }

    fun interactive(context: Context, color: Int, radius: Int): Drawable {
        return ripple(context, fill(context, color, radius), radius)
    }

    fun navigationActionBackground(context: Context): Drawable {
        val background = StateListDrawable()
        background.addState(intArrayOf(-android.R.attr.state_enabled), fill(context, 0x00000000, 4))
        background.addState(intArrayOf(), hoverBackground(context, PRIMARY, PRIMARY_HOVER, 4))
        return background
    }

    fun agentNavigationBackground(context: Context): Drawable {
        return hoverBackground(context, CONTROL, NESTED_ACTION_HOVER, 4)
    }

    fun updateAgentNavigationIcon(icon: ImageView, working: Boolean) {
        if (icon.getTag() !is Boolean) {
            icon.addOnAttachStateChangeListener(
                object : OnAttachStateChangeListener {
                    override fun onViewAttachedToWindow(view: View) {
                        // Legacy View animations can remain assigned after cancellation.
                        // Start a fresh fade when the icon returns to a window.
                        icon.clearAnimation()
                        updateAgentNavigationIcon(icon, java.lang.Boolean.TRUE == icon.getTag())
                    }

                    override fun onViewDetachedFromWindow(view: View) {
                        icon.clearAnimation()
                    }
                }
            )
        }
        if (working != icon.getTag()) {
            icon.clearAnimation()
            icon.setColorFilter(if (working) BLUE else TEXT)
            icon.setTag(working)
        }
        val animation = icon.getAnimation()
        if (working && (animation == null || animation.hasEnded())) pulseWorkIcon(icon)
    }

    private fun hoverBackground(
        context: Context,
        color: Int,
        hoverColor: Int,
        radius: Int,
    ): Drawable {
        val background = StateListDrawable()
        background.addState(
            intArrayOf(
                android.R.attr.state_enabled,
                android.R.attr.state_hovered,
                -android.R.attr.state_pressed,
            ),
            fill(context, hoverColor, radius),
        )
        background.addState(intArrayOf(), interactive(context, color, radius))
        return background
    }

    fun outlined(context: Context, color: Int, radius: Int, border: Int): GradientDrawable {
        val shape = fill(context, color, radius)
        shape.setStroke(dp(context, 1), border)
        return shape
    }

    fun tileFill(opaqueColor: Int): Int {
        return (opaqueColor and 0x00ffffff) or -0x34000000
    }

    fun intentCardBackground(context: Context, border: Int): Drawable {
        return listCardBackground(context, border, tileFill(FLOW_CARD))
    }

    fun syncCardBackground(context: Context, border: Int, syncing: Boolean): Drawable {
        return listCardBackground(context, border, tileFill(if (syncing) -0xd6ac7f else FLOW_CARD))
    }

    private fun listCardBackground(context: Context, border: Int, color: Int): Drawable {
        val layers =
            LayerDrawable(
                arrayOf<Drawable>(outlined(context, color, 10, border), fill(context, border, 2))
            )
        layers.setLayerWidth(1, dp(context, 3))
        layers.setLayerGravity(1, Gravity.START or Gravity.FILL_VERTICAL)
        layers.setLayerInset(1, 0, dp(context, 12), 0, dp(context, 12))
        return ripple(context, layers, 10)
    }

    private fun ripple(context: Context, background: Drawable?, radius: Int): Drawable {
        val states =
            arrayOf<IntArray>(
                intArrayOf(android.R.attr.state_pressed),
                intArrayOf(android.R.attr.state_focused),
                intArrayOf(android.R.attr.state_hovered),
                intArrayOf(),
            )
        return RippleDrawable(
            ColorStateList(states, intArrayOf(-0x5fc9beaf, -0x7fc9beaf, -0x7fc9beaf, 0x50364151)),
            background,
            fill(context, -0x1, radius),
        )
    }

    fun label(context: Context?, text: CharSequence?, size: Int, color: Int): TextView {
        val view = TextView(context)
        view.setText(text)
        view.setTextSize(size.toFloat())
        view.setTextColor(color)
        return view
    }

    fun button(context: Context, text: String?, primary: Boolean): Button {
        return button(context, text, if (primary) PRIMARY else CONTROL)
    }

    private fun button(context: Context, text: String?, color: Int): Button {
        val button = Button(context)
        // Platform themes must not tint our own backgrounds (including navigation actions).
        button.setBackgroundTintList(null)
        button.setText(text)
        button.setAllCaps(false)
        button.setTextSize(14f)
        button.setTextColor(TEXT)
        button.setTypeface(Typeface.DEFAULT)
        button.setLetterSpacing(0f)
        button.setGravity(Gravity.CENTER)
        button.setMinHeight(0)
        button.setMinimumHeight(dp(context, 44))
        button.setMinWidth(0)
        button.setMinimumWidth(0)
        // Keep the touch area taller than the visible button.
        val verticalInset = dp(context, 6)
        val background =
            if (color == PRIMARY) hoverBackground(context, color, PRIMARY_HOVER, 4)
            else interactive(context, color, 4)
        button.setBackground(InsetDrawable(background, 0, verticalInset, 0, verticalInset))
        val verticalPadding = verticalInset + dp(context, 6)
        button.setPaddingRelative(
            dp(context, 14),
            verticalPadding,
            dp(context, 14),
            verticalPadding,
        )
        return button
    }

    fun filterTab(context: Context, title: String?, count: Int): Button {
        val tab = button(context, title + " (" + count + ")", false)
        tab.setPaddingRelative(dp(context, 6), 0, dp(context, 6), 0)
        return tab
    }

    fun sessionTab(context: Context, title: String?, active: Boolean): Button {
        val tab = button(context, title, false)
        tab.setSingleLine(true)
        tab.setPaddingRelative(dp(context, 10), 0, dp(context, 10), 0)
        selectFilterTab(tab, active)
        return tab
    }

    fun intentDetailsTab(context: Context, active: Boolean): Button {
        val tab = sessionTab(context, "Intent", active)
        tab.setTooltipText(tab.getText())
        val glyph = context.getDrawable(dev.yoloforge.mobile.R.drawable.ic_lightbulb)!!.mutate()
        glyph.setTint(tab.getCurrentTextColor())
        setPhaseTabIcon(tab, glyph)
        return tab
    }

    fun phaseTab(
        context: Context,
        title: String?,
        active: Boolean,
        status: IntentFlow.PhaseStatus,
    ): Button {
        val tab = sessionTab(context, title, active)
        val description = title + " — " + context.getString(status.label)
        tab.setTooltipText(description)
        tab.setContentDescription(description)
        if (status.icon == 0) return tab
        var glyph = context.getDrawable(status.icon)!!.mutate()
        glyph.setTint(status.color)
        if (status == IntentFlow.PhaseStatus.WORKING) {
            val rotation = RotateDrawable()
            rotation.setDrawable(glyph)
            val spin = spin(rotation)
            glyph = rotation
            tab.addOnAttachStateChangeListener(
                object : OnAttachStateChangeListener {
                    override fun onViewAttachedToWindow(view: View) {
                        spin.start()
                    }

                    override fun onViewDetachedFromWindow(view: View) {
                        spin.cancel()
                    }
                }
            )
        }
        setPhaseTabIcon(tab, glyph)
        return tab
    }

    private fun setPhaseTabIcon(tab: Button, glyph: Drawable) {
        val size = dp(tab.getContext(), 16)
        glyph.setBounds(0, 0, size, size)
        tab.setCompoundDrawablesRelative(glyph, null, null, null)
        tab.setCompoundDrawablePadding(dp(tab.getContext(), 6))
    }

    fun selectFilterTab(tab: Button, active: Boolean) {
        val context = tab.getContext()
        tab.setSelected(active)
        tab.setTextColor(if (active) TEXT else MUTED)
        tab.setBackground(interactive(context, if (active) SELECTED else 0, 2))
        var stripe: LayerDrawable? = null
        if (active) {
            stripe = LayerDrawable(arrayOf<Drawable>(fill(context, BLUE, 0)))
            stripe.setLayerHeight(0, dp(context, 3))
            stripe.setLayerGravity(0, Gravity.BOTTOM or Gravity.FILL_HORIZONTAL)
        }
        tab.setForeground(stripe)
    }

    fun input(field: EditText, hint: String) {
        val context = field.getContext()
        inputText(field, hint, 15)
        val background = StateListDrawable()
        background.addState(intArrayOf(android.R.attr.state_focused), fieldShape(context, BLUE))
        background.addState(intArrayOf(), fieldShape(context, LINE))
        field.setBackground(background)
        field.setPaddingRelative(dp(context, 13), dp(context, 11), dp(context, 13), dp(context, 11))
        field.setMinHeight(dp(context, 44))
    }

    private fun inputText(field: EditText, hint: String, size: Int) {
        val placeholder = SpannableString(hint)
        placeholder.setSpan(
            StyleSpan(Typeface.ITALIC),
            0,
            hint.length,
            Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
        )
        field.setHint(placeholder)
        field.setHintTextColor(HINT)
        field.setTextColor(TEXT)
        field.setTextSize(size.toFloat())
    }

    private fun fieldShape(context: Context, stroke: Int): Drawable {
        val shape = GradientDrawable()
        shape.setColor(INPUT)
        shape.setCornerRadius(dp(context, 4).toFloat())
        shape.setStroke(dp(context, 1), stroke)
        return shape
    }

    fun pill(context: Context, text: String?, color: Int): TextView {
        val view = label(context, text, 12, Color.WHITE)
        view.setBackground(fill(context, pillFill(color), 6))
        view.setPaddingRelative(dp(context, 9), dp(context, 4), dp(context, 9), dp(context, 4))
        view.setMaxLines(1)
        view.setEllipsize(TextUtils.TruncateAt.END)
        return view
    }

    fun statusIcon(color: Int): Int {
        return if (color == GREEN) dev.yoloforge.mobile.R.drawable.ic_check_circle
        else if (color == BLUE) dev.yoloforge.mobile.R.drawable.ic_gear_six
        else if (color == AMBER) dev.yoloforge.mobile.R.drawable.ic_clock
        else if (color == PURPLE) dev.yoloforge.mobile.R.drawable.ic_question
        else if (color == RED) dev.yoloforge.mobile.R.drawable.ic_warning_circle
        else dev.yoloforge.mobile.R.drawable.ic_minus
    }

    fun statusPill(context: Context, text: String?, color: Int): TextView {
        return statusPill(context, text, color, labeledStatusIcon(text, color))
    }

    fun labeledStatusIcon(status: String?, color: Int): Int {
        if (color == PURPLE && status == "Bereit") return R.drawable.ic_chat_circle_text
        if (
            IntentState.entries.any {
                it.pillStatus == "technical" && (it.de == status || it.en == status)
            }
        )
            return R.drawable.ic_clock
        val acceptance = IntentState.WaitingAcceptance
        return if (color == PURPLE && (acceptance.de == status || acceptance.en == status))
            dev.yoloforge.mobile.R.drawable.ic_check_circle
        else statusIcon(color)
    }

    fun intentCardStatusPill(
        context: Context,
        reference: String,
        status: String?,
        color: Int,
    ): TextView {
        return statusPill(
            context,
            if (reference.isEmpty()) status else reference + ": " + status,
            color,
            if (color == MUTED) 0 else labeledStatusIcon(status, color),
        )
    }

    fun pulseWorkIcon(icon: ImageView) {
        if (!ValueAnimator.areAnimatorsEnabled()) return
        val pulse = AlphaAnimation(1f, .44f)
        pulse.setDuration(700)
        pulse.setRepeatMode(Animation.REVERSE)
        pulse.setRepeatCount(Animation.INFINITE)
        icon.startAnimation(pulse)
    }

    private fun statusPill(context: Context, text: String?, color: Int, icon: Int): TextView {
        val view: TextView = StatusPill(context)
        view.setTextSize(12f)
        view.setIncludeFontPadding(false)
        view.setGravity(Gravity.START or Gravity.CENTER_VERTICAL)
        view.setPaddingRelative(dp(context, 9), dp(context, 4), dp(context, 9), dp(context, 4))
        view.setMaxLines(1)
        view.setEllipsize(TextUtils.TruncateAt.END)
        updateStatusPill(view, text, color, icon)
        return view
    }

    fun updateStatusPill(view: TextView, text: String?, color: Int) {
        updateStatusPill(view, text, color, labeledStatusIcon(text, color))
    }

    fun updatePhasePill(view: TextView, text: String?, status: IntentFlow.PhaseStatus) {
        updateStatusPill(view, text, status.color, status.icon)
    }

    private fun updateStatusPill(view: TextView, text: String?, color: Int, icon: Int) {
        if (view is StatusPill) {
            if (view.spin != null) {
                view.spin!!.cancel()
                view.spin = null
            }
        }
        view.setText(text)
        view.setTextColor(Color.WHITE)
        view.setBackground(fill(view.getContext(), pillFill(color), 6))
        view.setTooltipText(text)
        if (icon == 0) {
            view.setCompoundDrawablesRelative(null, null, null, null)
            return
        }
        var glyph = view.getContext().getDrawable(icon)!!.mutate()
        glyph.setTint(Color.WHITE)
        if (color == BLUE && view is StatusPill) {
            val rotation = RotateDrawable()
            rotation.setDrawable(glyph)
            glyph = rotation
            view.spin = spin(rotation)
        }
        val size = dp(view.getContext(), 12)
        glyph.setBounds(0, 0, size, size)
        view.setCompoundDrawablesRelative(glyph, null, null, null)
        view.setCompoundDrawablePadding(dp(view.getContext(), 4))
        if (view is StatusPill) view.updateAnimation()
    }

    private fun spin(rotation: RotateDrawable): ObjectAnimator {
        rotation.setFromDegrees(0f)
        rotation.setToDegrees(360f)
        val spin = ObjectAnimator.ofInt(rotation, "level", 0, 10000)
        spin.setDuration(2400)
        spin.setRepeatCount(ValueAnimator.INFINITE)
        spin.setInterpolator(LinearInterpolator())
        return spin
    }

    fun intentCardAcceptAction(context: Context, resource: Int, label: String?): ImageButton {
        val button = ImageButton(context)
        button.setImageResource(resource)
        button.setColorFilter(Color.WHITE)
        button.setContentDescription(label)
        button.setTooltipText(label)
        button.setBackground(hoverBackground(context, PURPLE, HOVER, 10))
        button.setPadding(dp(context, 12), dp(context, 12), dp(context, 12), dp(context, 12))
        button.setScaleType(ImageView.ScaleType.FIT_CENTER)
        button.setMinimumHeight(dp(context, 48))
        button.setLayoutParams(LinearLayout.LayoutParams(dp(context, 48), -1))
        return button
    }

    fun attachIntentCardAction(
        list: LinearLayout,
        card: LinearLayout,
        action: ImageButton?,
    ): LinearLayout {
        val context = list.getContext()
        val index = list.indexOfChild(card)
        val rowParams = card.getLayoutParams()
        list.removeView(card)
        val row = LinearLayout(context)
        row.setOrientation(LinearLayout.HORIZONTAL)
        row.setBaselineAligned(false)
        row.addView(card, LinearLayout.LayoutParams(0, -2, 1f))
        val actionParams = LinearLayout.LayoutParams(dp(context, 48), -1)
        actionParams.setMarginStart(dp(context, 8))
        row.addView(action, actionParams)
        list.addView(row, index, rowParams)
        return row
    }

    fun pillFill(color: Int): Int {
        // Same opaque light card-pill fill as desktop, regardless of its surface.
        return (-0x1000000 or
            (((color shr 16 and 255) * 45 + (FLOW_CARD shr 16 and 255) * 55) / 100 shl 16) or
            (((color shr 8 and 255) * 45 + (FLOW_CARD shr 8 and 255) * 55) / 100 shl 8) or
            ((color and 255) * 45 + (FLOW_CARD and 255) * 55) / 100)
    }

    private class StatusPill(context: Context?) : TextView(context) {
        var spin: ObjectAnimator? = null

        fun updateAnimation() {
            if (spin == null) return
            if (isAttachedToWindow() && isShown()) {
                if (!spin!!.isStarted()) spin!!.start()
            } else spin!!.cancel()
        }

        override fun onAttachedToWindow() {
            super.onAttachedToWindow()
            updateAnimation()
        }

        override fun onDetachedFromWindow() {
            if (spin != null) spin!!.cancel()
            super.onDetachedFromWindow()
        }

        override fun onVisibilityChanged(view: View, visibility: Int) {
            super.onVisibilityChanged(view, visibility)
            updateAnimation()
        }
    }
}
