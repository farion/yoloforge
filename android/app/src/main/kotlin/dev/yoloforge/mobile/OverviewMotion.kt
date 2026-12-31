package dev.yoloforge.mobile

import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.animation.TimeInterpolator
import android.animation.ValueAnimator
import android.animation.ValueAnimator.AnimatorUpdateListener
import android.graphics.Canvas
import android.graphics.ColorFilter
import android.graphics.PixelFormat
import android.graphics.drawable.Drawable
import android.view.View
import android.view.View.OnAttachStateChangeListener
import android.view.ViewGroup
import androidx.core.graphics.withSave
import androidx.core.view.OneShotPreDrawListener
import kotlin.math.max

/** Animates a live board update without changing the selected pager page. */
internal class OverviewMotion(private val board: ViewGroup, private val laneCount: Int) {
    internal data class Position(val lane: Int, val x: Int, val y: Int)

    internal data class Snapshot(
        val lanes: MutableMap<String, Int>?,
        val positions: MutableMap<String, Position>?,
        val views: MutableMap<String, View>?,
        val opacity: MutableMap<String, Float>?,
    ) {
        private var holds = 0

        fun retain() {
            holds++
            views?.values?.distinct()?.filterIsInstance<WorkCardView>()?.forEach {
                it.retainAnimation()
            }
        }

        fun release() {
            if (holds == 0) return
            holds--
            views?.values?.distinct()?.filterIsInstance<WorkCardView>()?.forEach {
                it.releaseAnimation()
            }
        }
    }

    private data class Card(val lane: Int, val view: View)

    private data class Move(
        val view: View?,
        val from: Position?,
        val to: Position?,
        val ghost: Ghost?,
        val fromAlpha: Float,
        val toAlpha: Float,
    )

    val lanes: MutableMap<String, Int> = HashMap<String, Int>()
    private val cards: MutableMap<String, Card> = LinkedHashMap<String, Card>()
    private val ghosts: MutableMap<String, Ghost> = HashMap<String, Ghost>()
    private val entering: MutableSet<String?> = HashSet<String?>()
    private var pending: OneShotPreDrawListener? = null
    private var animator: ValueAnimator? = null
    private var pendingSnapshot: Snapshot? = null

    init {
        board.addOnAttachStateChangeListener(
            object : OnAttachStateChangeListener {
                override fun onViewAttachedToWindow(view: View) {}

                override fun onViewDetachedFromWindow(view: View) {
                    finish()
                }
            }
        )
    }

    // Phase changes in collapsed cards can still move their visible neighbors.
    fun track(id: String?, lane: Int) {
        lanes.put(id!!, lane)
    }

    fun add(id: String?, lane: Int, view: View) {
        cards.put(id!!, Card(lane, view))
    }

    fun enter(id: String?) {
        entering.add(id)
    }

    fun clear() {
        finish()
        lanes.clear()
        cards.clear()
        entering.clear()
    }

    fun capture(): Snapshot {
        val views: MutableMap<String, View> = HashMap<String, View>()
        val opacity: MutableMap<String, Float> = HashMap<String, Float>()
        cards.forEach { (id: String?, card: Card?) ->
            views.put(id!!, card!!.view)
            opacity.put(id, card.view.getAlpha())
        }
        ghosts.forEach { (id: String?, ghost: Ghost?) ->
            views.put(id!!, ghost!!.card)
            opacity.put(id, ghost.ghostAlpha / 255f)
        }
        return Snapshot(HashMap<String, Int>(lanes), positions(), views, opacity).also {
            it.retain()
        }
    }

    private fun positions(): MutableMap<String, Position> {
        if (!board.isLaidOut()) return java.util.Map.of<String, Position>()
        val positions: MutableMap<String, Position> = LinkedHashMap<String, Position>()
        val origin = IntArray(2)
        val location = IntArray(2)
        board.getLocationInWindow(origin)
        cards.forEach { (id: String?, card: Card?) ->
            if (!card!!.view.isLaidOut()) return@forEach
            val ghost = ghosts.get(id)
            if (ghost != null) {
                val bounds = ghost.getBounds()
                positions.put(id!!, Position(card.lane, bounds.left, bounds.top))
            } else {
                card.view.getLocationInWindow(location)
                positions.put(
                    id!!,
                    Position(card.lane, location[0] - origin[0], location[1] - origin[1]),
                )
            }
        }
        ghosts.forEach { (id: String?, ghost: Ghost?) ->
            val bounds = ghost!!.getBounds()
            positions.put(id!!, Position(ghost.lane, bounds.left, bounds.top))
        }
        return positions
    }

    fun playFrom(previous: Snapshot, laneViewport: View) {
        if (!ValueAnimator.areAnimatorsEnabled()) return
        finish()
        previous.retain()
        pendingSnapshot = previous
        pending =
            OneShotPreDrawListener.add(
                board,
                add@{
                    pending = null
                    pendingSnapshot = null
                    try {
                        val next = positions()
                        val changed: BooleanArray =
                            Companion.changedLanes(previous.lanes!!, lanes, laneCount)
                        for (id in entering) if (lanes.containsKey(id))
                            changed[lanes.get(id)!!] = true
                        val viewport = IntArray(2)
                        val origin = IntArray(2)
                        laneViewport.getLocationInWindow(viewport)
                        board.getLocationInWindow(origin)
                        val top = viewport[1] - origin[1]
                        val moves: MutableList<Move> = ArrayList<Move>()
                        next.forEach { (id: String?, to: Position?) ->
                            var from = previous.positions!!.get(id)
                            val view = cards.get(id)!!.view
                            val enter = entering.contains(id) && from == null
                            if (enter) from = Position(to!!.lane, to.x + view.getWidth(), to.y)
                            if (
                                from == null ||
                                    !enter &&
                                        !changed[to!!.lane] &&
                                        previous.opacity!!.getOrDefault(id, 1f) == 1f ||
                                    from == to && previous.opacity!!.getOrDefault(id, 1f) == 1f
                            )
                                return@forEach
                            var ghost: Ghost? = null
                            if (
                                enter ||
                                    from.lane != to!!.lane ||
                                    previous.opacity!!.getOrDefault(id, 1f) < 1f
                            ) {
                                // The lane or pager would clip a view translated across columns.
                                ghost = Ghost(view, top, to!!.lane)
                                ghosts.put(id!!, ghost)
                                board.getOverlay().add(ghost)
                                view.setVisibility(View.INVISIBLE)
                            }
                            moves.add(
                                OverviewMotion.Move(
                                    view,
                                    from,
                                    to,
                                    ghost,
                                    (if (enter) 0f else previous.opacity!!.getOrDefault(id, 1f)),
                                    1f,
                                )
                            )
                        }
                        previous.positions!!.forEach { (id: String?, from: Position?) ->
                            if (next.containsKey(id) || lanes.containsKey(id)) return@forEach
                            val view = previous.views!!.get(id)
                            if (view == null) return@forEach
                            val ghost = Ghost(view, top, from!!.lane)
                            ghosts.put(id!!, ghost)
                            board.getOverlay().add(ghost)
                            moves.add(
                                OverviewMotion.Move(
                                    view,
                                    from,
                                    Position(from.lane, from.x + view.getWidth(), from.y),
                                    ghost,
                                    previous.opacity!!.getOrDefault(id, 1f),
                                    0f,
                                )
                            )
                        }
                        if (moves.isEmpty()) return@add
                        place(moves, 0f)
                        animator = ValueAnimator.ofFloat(0f, 1f)
                        animator!!.setDuration(650)
                        animator!!.setInterpolator(
                            TimeInterpolator { t: Float -> t * t * (3f - 2f * t) }
                        )
                        animator!!.addUpdateListener(
                            AnimatorUpdateListener { a: ValueAnimator? ->
                                place(moves, a!!.getAnimatedValue() as Float)
                            }
                        )
                        animator!!.addListener(
                            object : AnimatorListenerAdapter() {
                                override fun onAnimationEnd(animation: Animator) {
                                    for (move in moves) {
                                        if (move.ghost != null) {
                                            board.getOverlay().remove(move.ghost)
                                            move.ghost.release()
                                            if (move.toAlpha == 1f)
                                                move.view!!.setVisibility(View.VISIBLE)
                                        } else {
                                            move.view!!.setTranslationX(0f)
                                            move.view.setTranslationY(0f)
                                        }
                                    }
                                    ghosts.clear()
                                    animator = null
                                }
                            }
                        )
                        animator!!.start()
                    } finally {
                        previous.release()
                    }
                },
            )
    }

    fun isRunning(): Boolean = animator != null

    fun finish() {
        if (pending != null) {
            pending!!.removeListener()
            pending = null
        }
        pendingSnapshot?.release()
        pendingSnapshot = null
        if (animator != null) animator!!.cancel()
    }

    private class Ghost(val card: View, private val top: Int, val lane: Int) : Drawable() {
        init {
            (card as? WorkCardView)?.retainAnimation()
        }

        fun release() {
            (card as? WorkCardView)?.releaseAnimation()
        }

        var ghostAlpha = 255

        override fun draw(canvas: Canvas) {
            val bounds = getBounds()
            canvas.withSave {
                if (
                    canvas.clipRect(bounds.left, max(top, bounds.top), bounds.right, bounds.bottom)
                ) {
                    canvas.translate(bounds.left.toFloat(), bounds.top.toFloat())
                    val layer =
                        canvas.saveLayerAlpha(
                            0f,
                            0f,
                            card.getWidth().toFloat(),
                            card.getHeight().toFloat(),
                            ghostAlpha,
                        )
                    card.draw(canvas)
                    canvas.restoreToCount(layer)
                }
            }
        }

        override fun setAlpha(alpha: Int) {
            this.ghostAlpha = alpha
            invalidateSelf()
        }

        override fun setColorFilter(filter: ColorFilter?) {}

        // Still abstract on Drawable; required even though Android no longer uses it.
        @Deprecated("Required by Drawable; Android no longer uses opacity")
        override fun getOpacity(): Int {
            return PixelFormat.TRANSLUCENT
        }
    }

    companion object {
        fun changedLanes(
            previous: MutableMap<String, Int>,
            next: MutableMap<String, Int>,
            count: Int,
        ): BooleanArray {
            val changed = BooleanArray(count)
            next.forEach { (id: String?, to: Int?) ->
                val from = previous.get(id)
                if (from != null && from != to) {
                    changed[to!!] = true
                    changed[from] = changed[to]
                }
            }
            previous.forEach { (id: String?, from: Int?) ->
                if (!next.containsKey(id)) changed[from!!] = true
            }
            return changed
        }

        private fun place(moves: MutableList<Move>, t: Float) {
            for (move in moves) {
                val dx = (move.from!!.x - move.to!!.x) * (1f - t)
                val dy = (move.from.y - move.to.y) * (1f - t)
                if (move.ghost != null) {
                    val x = move.to.x + Math.round(dx)
                    val y = move.to.y + Math.round(dy)
                    move.ghost.setBounds(
                        x,
                        y,
                        x + move.view!!.getWidth(),
                        y + move.view.getHeight(),
                    )
                    move.ghost.setAlpha(
                        Math.round(255 * (move.fromAlpha + (move.toAlpha - move.fromAlpha) * t))
                    )
                    move.ghost.invalidateSelf()
                } else {
                    move.view!!.setTranslationX(dx)
                    move.view.setTranslationY(dy)
                }
            }
        }
    }
}
