package dev.yoloforge.mobile

import android.content.Context
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import androidx.core.view.doOnPreDraw
import androidx.core.view.isNotEmpty
import androidx.customview.poolingcontainer.callPoolingContainerOnRelease
import androidx.recyclerview.widget.DiffUtil
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import java.util.WeakHashMap
import org.json.JSONObject

/** A complete local document. Factories are only called by RecyclerView, never by a read. */
internal class TranscriptRows(context: Context) : LinearLayout(context) {
    class Block(val key: String, var content: Any?, val create: () -> View) {
        var children: (() -> List<Block>)? = null
    }

    var expansionChanged: (() -> Unit)? = null

    private val pending = ArrayList<Block>()
    private val occurrences = HashMap<String, Int>()
    // Archive changes replace message objects. Cache pure projections by that identity;
    // neither the values nor the cache keep superseded messages alive.
    private val files = WeakHashMap<JSONObject, List<JSONObject>>()
    private val prompts =
        WeakHashMap<JSONObject, Pair<TranscriptPrompt.Metadata?, TranscriptPrompt.Parts>>()

    fun files(message: JSONObject) = files.getOrPut(message) { transcriptFiles(message) }

    fun prompt(
        message: JSONObject,
        metadata: TranscriptPrompt.Metadata?,
        project: () -> TranscriptPrompt.Parts,
    ): TranscriptPrompt.Parts {
        prompts[message]?.let { if (it.first == metadata) return it.second }
        return project().also { prompts[message] = metadata to it }
    }

    var collecting = false
        private set

    init {
        orientation = VERTICAL
    }

    fun begin() {
        pending.clear()
        occurrences.clear()
        collecting = true
    }

    fun release() {
        expansionChanged = null
        pending.clear()
        occurrences.clear()
        files.clear()
        prompts.clear()
    }

    // Existing controls (retry, settings, composer actions) interleave with native blocks.
    private fun controls() {
        while (isNotEmpty()) {
            val child = getChildAt(0)
            removeViewAt(0)
            append(child.tag as? String ?: "control", child) { child }
        }
    }

    private fun append(key: String, content: Any?, create: () -> View): Block {
        val index = occurrences.getOrDefault(key, 0)
        occurrences[key] = index + 1
        return Block(if (index == 0) key else "$key#$index", content, create).also(pending::add)
    }

    fun defer(key: String, content: Any?, create: () -> View): Block {
        controls()
        return append(key, content, create)
    }

    fun discard(block: Block) {
        pending.remove(block)
    }

    fun finish(): List<Block> {
        controls()
        collecting = false
        occurrences.clear()
        return pending.toList().also { pending.clear() }
    }
}

internal class TranscriptList(context: Context, private val changed: () -> Unit) :
    RecyclerView(context) {
    constructor(context: Context) : this(context, {})

    private val manager = LinearLayoutManager(context).apply { stackFromEnd = true }
    private val rows = Rows()
    var following = true
        private set

    init {
        layoutManager = manager
        itemAnimator = null
        adapter = rows
        setBackgroundColor(android.graphics.Color.BLACK)
        addOnScrollListener(
            object : OnScrollListener() {
                override fun onScrolled(recyclerView: RecyclerView, dx: Int, dy: Int) {
                    if (dy != 0) {
                        following = !canScrollVertically(1)
                        changed()
                    }
                }
            }
        )
    }

    fun install(header: LinearLayout, page: LinearLayout) {
        rows.header = header
        rows.footer = page
        rows.notifyItemRangeInserted(0, 2)
    }

    fun publish(messages: TranscriptRows) {
        messages.expansionChanged = {
            pauseFollowing()
            rows.refreshExpansion()
        }
        rows.replace(messages.finish())
        if (following) jumpToEnd()
    }

    fun keys() = rows.blocks.mapTo(LinkedHashSet()) { it.key }

    fun release() {
        adapter = null
        rows.clear()
    }

    fun endOffset() = (computeVerticalScrollRange() - height).coerceAtLeast(0)

    fun pauseFollowing() {
        following = false
        changed()
    }

    fun jumpToEnd() {
        following = true
        if (rows.itemCount > 0) manager.scrollToPosition(rows.itemCount - 1)
        changed()
    }

    fun capture(): TranscriptAnchors.Anchor? {
        for (index in 0 until childCount) {
            val child = getChildAt(index)
            if (child.bottom <= 0 || child.top >= height) continue
            val position = getChildAdapterPosition(child)
            if (position == NO_POSITION) continue
            return TranscriptAnchors.Anchor(rows.key(position), child.top)
        }
        return null
    }

    fun restore(
        anchor: TranscriptAnchors.Anchor,
        current: () -> Boolean,
        complete: (Boolean) -> Unit,
    ) {
        val index = (0 until rows.itemCount).firstOrNull { rows.key(it) == anchor.key }
        if (index == null || !current()) {
            complete(false)
            return
        }
        pauseFollowing()
        manager.scrollToPositionWithOffset(index, anchor.y)
        doOnPreDraw { complete(current()) }
    }

    private class Holder(val container: LinearLayout) : ViewHolder(container) {
        fun clear() {
            container.callPoolingContainerOnRelease()
            container.removeAllViews()
        }
    }

    private class Rows : Adapter<Holder>() {
        lateinit var header: LinearLayout
        lateinit var footer: LinearLayout
        var blocks = emptyList<TranscriptRows.Block>()
        private var document = emptyList<TranscriptRows.Block>()

        fun clear() {
            document = emptyList()
            blocks = emptyList()
        }

        override fun getItemCount() = if (::header.isInitialized) blocks.size + 2 else 0

        fun key(position: Int) =
            when (position) {
                0 -> "history-header"
                itemCount - 1 -> "history-footer"
                else -> blocks[position - 1].key
            }

        override fun getItemViewType(position: Int) =
            when (position) {
                0 -> 1
                itemCount - 1 -> 2
                else -> 0
            }

        override fun onCreateViewHolder(parent: ViewGroup, viewType: Int) =
            Holder(
                LinearLayout(parent.context).apply {
                    orientation = LinearLayout.VERTICAL
                    layoutParams = RecyclerView.LayoutParams(-1, -2)
                    if (viewType == 0) {
                        val inset = FactoryStyle.dp(context, TranscriptInsets.Horizontal)
                        setPadding(inset, 0, inset, 0)
                    }
                }
            )

        override fun onBindViewHolder(holder: Holder, position: Int) {
            val host = holder.container
            holder.clear()
            val view =
                when (position) {
                    0 -> header
                    itemCount - 1 -> footer
                    else -> blocks[position - 1].create()
                }
            (view.parent as? ViewGroup)?.removeView(view)
            host.tag = key(position)
            host.addView(view, view.layoutParams ?: LinearLayout.LayoutParams(-1, -2))
        }

        override fun onViewRecycled(holder: Holder) {
            holder.clear()
        }

        fun replace(next: List<TranscriptRows.Block>) {
            document = next
            refreshExpansion()
        }

        fun refreshExpansion() {
            val next = buildList {
                for (block in document) {
                    add(block)
                    block.children?.let { addAll(it()) }
                }
            }
            val old = blocks
            val diff =
                DiffUtil.calculateDiff(
                    object : DiffUtil.Callback() {
                        override fun getOldListSize() = old.size + 2

                        override fun getNewListSize() = next.size + 2

                        override fun areItemsTheSame(a: Int, b: Int): Boolean =
                            when {
                                a == 0 || b == 0 -> a == b
                                a > old.size || b > next.size -> a > old.size && b > next.size
                                else -> old[a - 1].key == next[b - 1].key
                            }

                        override fun areContentsTheSame(a: Int, b: Int): Boolean =
                            a == 0 || a > old.size || old[a - 1].content == next[b - 1].content
                    },
                    false,
                )
            blocks = next
            diff.dispatchUpdatesTo(this)
        }
    }
}
