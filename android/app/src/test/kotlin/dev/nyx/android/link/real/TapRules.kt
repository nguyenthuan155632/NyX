package dev.nyx.android.link.real

import dev.nyx.android.link.CouncilTap
import dev.nyx.android.link.WorkspaceJson
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.encodeToJsonElement
import kotlinx.serialization.json.jsonObject

/** The rules of `council_steps.rs` in short. What is named by an act is still in force unless the view has `"stale":true`. */
internal fun tapRules(kept: String, step: CouncilStep): Answer<CouncilStepped> {
    val before = if (kept.isEmpty()) emptyList() else WorkspaceJson.decodeFromString<KeptTaps>(kept).taps
    var send: CouncilTap? = null
    fun turn(op: String, to: CouncilTap.State) = before.map { if (it.op == op) it.copy(state = to) else it }
    val after = when (step) {
        CouncilStep.Reopened -> before.map { if (it.state == CouncilTap.State.Sent) it.copy(state = CouncilTap.State.Lost) else it }
        is CouncilStep.Tap -> before + CouncilTap("op_${step.now}_${before.size}", step.council, step.branch, step.what, step.now, CouncilTap.State.Sent).also { send = it }
        is CouncilStep.Answered -> before.filter { it.op != step.op }
        is CouncilStep.Lost -> turn(step.op, CouncilTap.State.Lost)
        is CouncilStep.Forget -> before.filter { it.op != step.op }
        is CouncilStep.Seen -> before.map {
            val isOther = it.council != step.council || it.branch != step.branch || it.state == CouncilTap.State.Sent
            val stale = (step.view as JsonObject)["stale"] == JsonPrimitive(true)
            if (isOther) it else it.copy(state = if (stale) CouncilTap.State.Stale else CouncilTap.State.Asks)
        }
        is CouncilStep.Again -> turn(step.op, CouncilTap.State.Sent).also { all -> send = all.find { it.op == step.op } }
    }
    val request = send?.let { Request.CouncilAct(it.council, it.op, it.made, it.branch, it.what) }
    return Answer.Ok(CouncilStepped(WorkspaceJson.encodeToJsonElement(KeptTaps(after)).jsonObject, request))
}
