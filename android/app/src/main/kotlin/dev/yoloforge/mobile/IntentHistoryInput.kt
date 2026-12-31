package dev.yoloforge.mobile

import org.json.JSONObject

internal fun IntentHistoryPolicy.inputState(input: JSONObject): IntentHistoryPolicy.InputState =
    inputState(
        delivered = !input.isNull("delivered_unix_ms"),
        processed = !input.isNull("processed_unix_ms"),
    )
