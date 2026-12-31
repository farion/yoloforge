package dev.yoloforge.mobile

enum class SkeletonKind {
    ROWS,
    CARDS,
    AGENTS,
    INTENTS,
    CHATS,
    OVERVIEW,
    INFRASTRUCTURE,
    FORM,
    HISTORY,
}

fun contentSkeletonKind(title: String?): SkeletonKind =
    when (title) {
        "Intents" -> SkeletonKind.INTENTS
        "Chats" -> SkeletonKind.CHATS
        "Overview",
        "Projektaktivität" -> SkeletonKind.OVERVIEW
        "Infrastructure" -> SkeletonKind.INFRASTRUCTURE
        "Agenten" -> SkeletonKind.AGENTS
        "Synchronisierung" -> SkeletonKind.CARDS
        "Projekteinstellungen" -> SkeletonKind.FORM
        "OpenCode",
        "Intent",
        "Archiv",
        "Log" -> SkeletonKind.HISTORY
        else -> SkeletonKind.ROWS
    }

object TranscriptInsets {
    const val Horizontal = 10
    const val Top = 8
    const val Bottom = 16
}

internal data class SkeletonShape(
    val x: Float,
    val y: Float,
    val width: Float,
    val height: Float,
    val radius: Float = 4f,
    val panel: Boolean = false,
)

/** Density-independent placeholder geometry; no synthetic messages, roles or statuses. */
internal object SkeletonGeometry {
    fun layout(kind: SkeletonKind, width: Float, height: Float): List<SkeletonShape> = buildList {
        if (kind == SkeletonKind.HISTORY) {
            addAll(
                history(
                    maxOf(0f, width - 2 * TranscriptInsets.Horizontal),
                    maxOf(0f, height - TranscriptInsets.Top - TranscriptInsets.Bottom),
                )
            )
            return@buildList
        }
        fun bar(
            x: Float,
            y: Float,
            w: Float,
            h: Float,
            radius: Float = 4f,
            panel: Boolean = false,
        ) {
            add(SkeletonShape(x, y, w.coerceAtLeast(0f), h, radius, panel))
        }
        fun listCard(x: Float, y: Float, w: Float) {
            bar(x, y, w, 96f, 8f, true)
            val inset = minOf(16f, w * .5f)
            val inner = maxOf(0f, w - 2 * inset)
            val pill = minOf(90f, inner * .42f)
            bar(x + inset, y + 14, pill, 18f, 9f)
            if (kind == SkeletonKind.CHATS) bar(x + w - inset - pill, y + 14, pill, 18f, 9f)
            bar(x + inset, y + 44, inner * .9f, 10f)
            bar(x + inset, y + 64, inner * .6f, 8f)
            if (kind == SkeletonKind.INTENTS) {
                val radius = minOf(8f, inner / 14)
                repeat(5) { index ->
                    bar(
                        x + w - inset - 2 * radius - index * radius * 3,
                        y + 80 - radius,
                        2 * radius,
                        2 * radius,
                        radius,
                    )
                }
            }
        }
        if (kind == SkeletonKind.OVERVIEW || kind == SkeletonKind.INFRASTRUCTURE) {
            val overview = kind == SkeletonKind.OVERVIEW
            val lanes = if (overview) 4 else 3
            val columns = if (width >= 600) lanes else 1
            val columnWidth = maxOf(0f, (width - 32 - 16 * (columns - 1)) / columns)
            repeat(lanes) { lane ->
                val x = 16 + (lane % columns) * (columnWidth + 16)
                val y = 20f + (lane / columns) * if (overview) 300 else 330
                if (overview) {
                    bar(x, y, columnWidth, 54f, 8f, true)
                    bar(x + 12, y + 17, 20f, 20f)
                    bar(x + 42, y + 21, maxOf(0f, columnWidth - 58) * .7f, 12f)
                } else bar(x + columnWidth * .3f, y + 4, columnWidth * .4f, 12f)
                val top = y + if (overview) 68 else 42
                val inner = maxOf(0f, columnWidth - 32)
                repeat(if (overview) 2 else 1) { row ->
                    val cardY = top + row * 110
                    bar(x, cardY, columnWidth, if (overview) 96f else 244f, 8f, true)
                    if (overview) {
                        bar(x + 16, cardY + 16, minOf(inner, 90f), 16f)
                        bar(x + 16, cardY + 44, inner * .9f, 10f)
                        bar(x + 16, cardY + 66, inner * .65f, 10f)
                    } else {
                        bar(x + 16, cardY + 16, 24f, 24f)
                        bar(x + 52, cardY + 22, maxOf(0f, columnWidth - 68) * .8f, 12f)
                        bar(x + 16, cardY + 58, minOf(inner, 100f), 18f)
                        listOf(.85f, .6f, .75f, .5f, .65f).forEachIndexed { index, fraction ->
                            bar(x + 16, cardY + 96 + index * 26, inner * fraction, 10f)
                        }
                    }
                }
            }
        } else {
            val columnWidth = maxOf(0f, width - 32)
            val step =
                when (kind) {
                    SkeletonKind.ROWS -> 64
                    SkeletonKind.FORM -> 84
                    else -> 112
                }
            for (row in 0 until 5) {
                val y = 20f + row * step
                if (y >= height) break
                when (kind) {
                    SkeletonKind.INTENTS,
                    SkeletonKind.CHATS -> listCard(16f, y, columnWidth)
                    SkeletonKind.AGENTS -> {
                        bar(16f, y, columnWidth, 96f, 8f, true)
                        val inner = maxOf(0f, columnWidth - 32)
                        bar(32f, y + 14, minOf(18f, inner), 18f)
                        bar(62f, y + 18, maxOf(0f, inner - 30) * .7f, 12f)
                        bar(32f, y + 42, minOf(90f, inner), 18f, 9f)
                        bar(32f, y + 72, inner * .9f, 10f)
                    }
                    SkeletonKind.CARDS -> {
                        bar(16f, y, columnWidth, 96f, 8f, true)
                        bar(32f, y + 16, maxOf(0f, columnWidth - 32) * .7f, 12f)
                        bar(32f, y + 38, maxOf(0f, columnWidth - 32) * .9f, 10f)
                        bar(32f, y + 62, maxOf(0f, minOf(90f, columnWidth - 32)), 16f)
                    }
                    else -> {
                        bar(16f, y + 4, columnWidth * if (row % 2 == 0) .68f else .46f, 10f)
                        bar(
                            16f,
                            y + 26,
                            columnWidth * .3f,
                            if (kind == SkeletonKind.FORM) 32f else 10f,
                        )
                    }
                }
            }
        }
    }

    private fun history(width: Float, height: Float): List<SkeletonShape> = buildList {
        val inset = minOf(22f, width * .25f)
        val inner = maxOf(0f, width - 2 * inset)
        fun bar(x: Float, y: Float, w: Float, h: Float, panel: Boolean = false) {
            if (y < height && w > 0)
                add(
                    SkeletonShape(
                        TranscriptInsets.Horizontal + x,
                        TranscriptInsets.Top + y,
                        w,
                        minOf(h, height - y),
                        3f,
                        panel,
                    )
                )
        }
        // Same neutral transcript rhythm as desktop; no invented messages or statuses.
        var top = 0f
        while (top < height) {
            for ((offset, h) in listOf(0f to 100f, 200f to 132f, 488f to 56f)) bar(
                0f,
                top + offset,
                width,
                h,
                true,
            )
            bar(0f, top, minOf(width, 6f), 100f)
            for ((offset, fractions) in
                listOf(
                    22f to listOf(.78f, .92f, .56f),
                    124f to listOf(.90f, .73f, .46f),
                    222f to listOf(.32f, .83f, .65f, .48f),
                    356f to listOf(.86f, .96f, .63f, .78f, .42f),
                    510f to listOf(.38f),
                    568f to listOf(.88f, .59f),
                )) fractions.forEachIndexed { index, fraction ->
                bar(inset, top + offset + index * 20, inner * fraction, 10f)
            }
            top += 636f
        }
    }
}
