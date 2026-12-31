package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.constrainHeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Mounting boundary only: cards, headings, status, animation and all wiring are Compose. */
internal class InfrastructureView(context: Context) : AbstractComposeView(context) {
    private var displayed by mutableStateOf<List<Infrastructure.Node>>(emptyList())
    private var latest: List<Infrastructure.Node> = emptyList()
    private var open: ((Infrastructure.Node) -> Unit)? = null

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    fun show(nodes: List<Infrastructure.Node>, open: (Infrastructure.Node) -> Unit) {
        latest = nodes.toList()
        this.open = open
        if (
            displayed.size == nodes.size &&
                displayed.indices.all { displayed[it].sameDisplay(nodes[it]) }
        )
            return
        displayed = nodes.map { it.copy(facts = it.facts.toList()) }
    }

    fun textBlocks(): List<String> = displayed.flatMap { listOf(it.title, it.status) + it.facts }

    @Composable
    override fun Content() {
        YoloTheme {
            InfrastructureScreen(displayed) { index ->
                latest.getOrNull(index)?.let { open?.invoke(it) }
            }
        }
    }
}

private data class InfrastructureSlot(
    val node: Int? = null,
    val title: String = "",
    val heading: Boolean = false,
)

private fun infrastructureSlots(nodes: List<Infrastructure.Node>): List<InfrastructureSlot> =
    buildList {
        var previous: Infrastructure.Kind? = null
        for ((index, node) in nodes.withIndex()) {
            val group =
                if (node.kind == Infrastructure.Kind.THIS_DEVICE) Infrastructure.Kind.CLIENT
                else node.kind
            if (group != previous) {
                add(
                    InfrastructureSlot(
                        title =
                            when (group) {
                                Infrastructure.Kind.SERVER -> "Factory"
                                Infrastructure.Kind.RUNNER -> "Runner"
                                else -> "Clients"
                            },
                        heading = true,
                    )
                )
                previous = group
            }
            add(InfrastructureSlot(node = index))
        }
        if (previous != Infrastructure.Kind.RUNNER) {
            add(InfrastructureSlot(title = "Runner", heading = true))
            add(InfrastructureSlot(title = "Keine Runner gemeldet."))
        }
    }

@Composable
internal fun InfrastructureScreen(nodes: List<Infrastructure.Node>, open: (Int) -> Unit) {
    val slots = remember(nodes) { infrastructureSlots(nodes) }
    val placement = remember { mutableStateOf<List<InfrastructureTopology.Card>>(emptyList()) }
    Layout(
        modifier =
            Modifier.fillMaxWidth().testTag("infrastructure-topology").drawWithCache {
                val cards = placement.value
                val rails = InfrastructureTopology.route(cards, size.width, 13.dp.toPx())
                onDrawWithContent {
                    drawContent()
                    drawInfrastructureRails(cards, rails)
                }
            },
        content = {
            for (slot in slots) {
                if (slot.node != null) {
                    InfrastructureCard(nodes[slot.node], slot.node) { open(slot.node) }
                } else
                    Text(
                        slot.title,
                        Modifier.padding(bottom = if (slot.heading) 6.dp else 0.dp).semantics {
                            if (slot.heading) heading()
                        },
                        color = Color(FactoryStyle.MUTED),
                        fontSize = if (slot.heading) 13.sp else 14.sp,
                        lineHeight = if (slot.heading) 16.sp else 17.sp,
                    )
            }
        },
    ) { measurables, constraints ->
        val width = constraints.maxWidth
        val cardWidth = width * 2 / 3
        val gap = 12.dp.roundToPx()
        val children =
            measurables.mapIndexed { index, measurable ->
                val fixed = if (slots[index].node == null) null else cardWidth
                measurable.measure(Constraints(minWidth = fixed ?: 0, maxWidth = fixed ?: width))
            }
        var y = 0
        val cards = ArrayList<InfrastructureTopology.Card>()
        val positions = IntArray(children.size)
        for ((index, child) in children.withIndex()) {
            positions[index] = y
            val node = slots[index].node
            if (node != null)
                cards.add(
                    InfrastructureTopology.Card(
                        y.toFloat(),
                        (y + child.height - gap).toFloat(),
                        cardWidth.toFloat(),
                        nodes[node].linkColor,
                    )
                )
            y += child.height
        }
        placement.value = cards
        layout(width, constraints.constrainHeight(y)) {
            // Physical left gutter geometry is independent of locale; card text retains its locale.
            children.forEachIndexed { index, child -> child.place(0, positions[index]) }
        }
    }
}

@Composable
private fun InfrastructureCard(node: Infrastructure.Node, index: Int, open: () -> Unit) {
    InfrastructureProblemHelp(node) {
        Column(
            Modifier.padding(bottom = 12.dp)
                .testTag("infrastructure-card-$index")
                .clip(RoundedCornerShape(8.dp))
                .background(Color(FactoryStyle.tileFill(FactoryStyle.CELL)))
                .semantics {
                    contentDescription = node.title
                    stateDescription = node.status
                }
                .clickable(role = Role.Button, onClick = open)
                .padding(12.dp)
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(
                    painterResource(node.icon),
                    null,
                    Modifier.padding(end = 8.dp).size(20.dp),
                    tint = Color(node.color),
                )
                Text(
                    node.title,
                    color = Color(FactoryStyle.TEXT),
                    fontSize = 16.sp,
                    lineHeight = 20.sp,
                    fontWeight = FontWeight.Bold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            if (node.card?.starting == true) {
                androidx.compose.material3.CircularProgressIndicator(
                    Modifier.align(Alignment.CenterHorizontally)
                        .padding(vertical = 12.dp)
                        .size(32.dp),
                    color = Color(FactoryStyle.BLUE),
                )
                Text(
                    node.status,
                    Modifier.align(Alignment.CenterHorizontally),
                    color = Color(node.color),
                )
                return@Column
            }
            val address = node.card?.address ?: node.facts.firstOrNull().orEmpty()
            if (address.isNotEmpty())
                Text(
                    address,
                    Modifier.padding(top = 6.dp),
                    color = Color(FactoryStyle.MUTED),
                    fontSize = 13.sp,
                    lineHeight = 16.sp,
                )
            Text(
                node.status,
                Modifier.padding(top = 6.dp),
                color = Color(node.color),
                fontSize = 14.sp,
                lineHeight = 17.sp,
            )
            val card = node.card
            if (card != null) {
                RunnerInfrastructureFacts(card)
            } else
                for (fact in node.facts.drop(1)) if (!TextPolicy.blank(fact)) {
                    Text(
                        fact,
                        color = Color(FactoryStyle.MUTED),
                        fontSize = 13.sp,
                        lineHeight = 16.sp,
                    )
                }
        }
    }
}

@Composable
private fun RunnerInfrastructureFacts(card: RunnerCard) {
    Text(
        card.versions,
        Modifier.padding(top = 6.dp),
        color = Color(FactoryStyle.MUTED),
        fontSize = 13.sp,
        lineHeight = 17.sp,
    )
    Text(
        card.type,
        Modifier.padding(top = 6.dp),
        color = Color(FactoryStyle.MUTED),
        fontSize = 13.sp,
        lineHeight = 17.sp,
    )
    Text(
        card.sync,
        Modifier.padding(top = 6.dp),
        color = Color(card.syncColor),
        fontSize = 13.sp,
        lineHeight = 17.sp,
    )
    Text(
        card.problemSummary,
        Modifier.padding(top = 8.dp),
        color = Color(card.problemColor),
        fontSize = 13.sp,
        lineHeight = 17.sp,
    )
    card.problems
        .filter {
            it.message.startsWith("Intent-Bereinigung: ") ||
                it.message.startsWith("Weitere Runner-Meldungen: ")
        }
        .distinctBy { it.message.substringBefore('\n') }
        .forEach { problem ->
            Text(
                problem.message.substringBefore('\n'),
                Modifier.padding(top = 8.dp),
                color = Color(problem.color),
                fontSize = 13.sp,
                lineHeight = 17.sp,
            )
        }
    if (card.resources.isNotEmpty()) {
        for (line in card.resources) Text(
            line,
            Modifier.padding(top = 8.dp),
            color = Color(FactoryStyle.MUTED),
            fontSize = 13.sp,
            lineHeight = 17.sp,
        )
    }
}

private fun DrawScope.drawInfrastructureRails(
    cards: List<InfrastructureTopology.Card>,
    rails: List<InfrastructureTopology.Rail>,
) {
    if (cards.size < 2) return
    val left = cards.first().right
    val radius = 4.dp.toPx()
    val stroke = 2.dp.toPx()
    for (rail in rails) drawLine(
        Color(rail.color),
        Offset(rail.x, rail.startY),
        Offset(rail.x, rail.endY),
        stroke,
    )
    fun connector(right: Float, y: Float, color: Int) {
        var start = left
        for (other in rails) {
            val cross = other.x
            if (cross >= right) break
            if (y <= other.startY || y >= other.endY) continue
            drawLine(Color(color), Offset(start, y), Offset(cross - radius, y), stroke)
            val topLeft = Offset(cross - radius, y - radius)
            val arcSize = Size(radius * 2, radius * 2)
            drawArc(
                Color(FactoryStyle.PANEL),
                180f,
                180f,
                false,
                topLeft,
                arcSize,
                style = Stroke(stroke + 3.dp.toPx()),
            )
            drawArc(Color(color), 180f, 180f, false, topLeft, arcSize, style = Stroke(stroke))
            start = cross + radius
        }
        drawLine(Color(color), Offset(start, y), Offset(right, y), stroke)
    }
    for (rail in rails) {
        connector(rail.x, rail.startY, rail.color)
        for (branch in rail.branches) connector(rail.x, branch.y, branch.color)
    }
    for (rail in rails) {
        drawCircle(Color(rail.color), radius * .7f, Offset(left, rail.startY))
        for (branch in rail.branches) {
            drawCircle(Color(branch.color), radius * .7f, Offset(left, branch.y))
            if (branch.y < rail.endY)
                drawCircle(Color(branch.color), radius * .65f, Offset(rail.x, branch.y))
        }
    }
}
