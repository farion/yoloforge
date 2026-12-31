package dev.yoloforge.mobile

import org.json.JSONObject

/** Snapshot-only working policy and the original eight-dot desktop wave geometry. */
internal object OpenCodeWorkingDots {
    data class Dot(val x: Float, val y: Float, val radius: Float, val color: Int)

    private val trail =
        intArrayOf(
            0xff7597f4.toInt(),
            0xff5672c1.toInt(),
            0xff3e5391.toInt(),
            0xff2c3c6a.toInt(),
            0xff202c4d.toInt(),
            0xff1b243d.toInt(),
        )

    fun isWorking(
        flow: IntentFlow,
        run: JSONObject?,
        follow: Boolean,
        pending: JSONObject?,
        submitted: Set<String>,
        promptInProgress: Boolean,
    ): Boolean {
        val phase = IntentFlow.phase(run)
        if (
            !promptInProgress &&
                (!IntentFlow.live(run) || phase == "failed" || phase == "interrupted")
        )
            return false
        if (phase == "finalizing") return true
        val root = IntentFlow.root(run)
        val id = IntentFlow.field(run, "id")
        val commands = HashSet<String>()
        if (follow && root.isNotEmpty())
            for (command in flow.sessionRuns(root)) commands.add(command.optString("id"))
        if (id.isNotEmpty()) commands.add(id)
        val session =
            if (follow && root.isNotEmpty()) "ses_factory_" + root.replace("-", "") else null
        val body = IntentFlow.child(pending, "body")
        for (question in flow.list("questions")) {
            if (
                !(question.optString("command_id") in commands ||
                    question.optString("session_id") == session) ||
                    !OpenCodeQuestion.isOpen(question)
            )
                continue
            val questionId = question.optString("id")
            val revision = question.optLong("revision")
            if ("$questionId:$revision" in submitted) continue
            if (
                body != null &&
                    IntentFlow.field(pending, "path") == "/v1/questions/$questionId/answer" &&
                    body.optLong("expected_revision", -1) == revision
            )
                continue
            return false
        }
        val shared = flow.interactiveActivity(run)
        return promptInProgress || shared == null || shared.working
    }

    fun frame(
        timeMs: Long,
        active: Boolean,
        width: Float,
        height: Float,
        density: Float,
    ): List<Dot> {
        val pass = (8 + trail.size - 1) * 50
        val turn = pass + 220
        val phase = if (active) (timeMs % (turn + pass + 450)).toInt() else pass
        val right = phase < turn
        val elapsed = if (right) phase else phase - turn
        val head = elapsed / 50
        val fade = 1f - 0.35f * maxOf(0, elapsed - pass) / if (right) 220 else 450
        val scale = minOf(density, width / 96f)
        return (0 until 8).map { index ->
            val age = head - if (right) index else 7 - index
            val lit = active && age >= 0 && age < trail.size
            val color =
                if (lit) trail[age]
                else {
                    (0xff shl 24) or
                        ((48 * fade).toInt() shl 16) or
                        ((64 * fade).toInt() shl 8) or
                        (102 * fade).toInt()
                }
            Dot((14 + 10 * index) * scale, height / 2f, (if (lit) 4f else 1.5f) * scale, color)
        }
    }
}
