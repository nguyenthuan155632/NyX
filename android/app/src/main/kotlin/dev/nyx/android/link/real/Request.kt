package dev.nyx.android.link.real

import dev.nyx.android.link.GitRefusal
import dev.nyx.android.link.LookKey
import dev.nyx.android.link.LookTarget
import dev.nyx.android.link.LookWay
import dev.nyx.android.link.TermKey
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonClassDiscriminator
import kotlinx.serialization.json.JsonElement

/** What the app asks of the Mac, as the protocol writes it. `docs/remote.md` says what each of them does. */
@OptIn(ExperimentalSerializationApi::class)
@Serializable
@JsonClassDiscriminator("t")
internal sealed interface Request {
    @Serializable
    @SerialName("watch")
    data object Watch : Request

    @Serializable
    @SerialName("ping")
    data object Ping : Request

    @Serializable
    @SerialName("forget")
    data object Forget : Request

    @Serializable
    @SerialName("new_tab")
    data class NewTab(val window: Long) : Request

    @Serializable
    @SerialName("session_options")
    data object SessionOptions : Request

    @Serializable
    @SerialName("new_session")
    data class NewSession(
        val window: Long,
        val folder: String,
        val program: String,
        val model: String? = null,
        val effort: String? = null,
        val mode: String? = null,
        val prompt: String? = null,
    ) : Request

    @Serializable
    @SerialName("workspaces")
    data object Workspaces : Request

    @Serializable
    @SerialName("workspace_add")
    data class WorkspaceAdd(val path: String) : Request

    /** [workspace] is the id of one. */
    @Serializable
    @SerialName("workspace_remove")
    data class WorkspaceRemove(val workspace: String) : Request

    @Serializable
    @SerialName("usage")
    data class Usage(val fresh: Boolean = false) : Request

    @Serializable
    @SerialName("rename_tab")
    data class RenameTab(val tab: Long, val name: String) : Request

    @Serializable
    @SerialName("close_tab")
    data class CloseTab(val tab: Long, val force: Boolean, val listed: String? = null) : Request

    @Serializable
    @SerialName("answer")
    data class Answer(val pane: Long, val text: String) : Request

    @Serializable
    @SerialName("term_open")
    data class TermOpen(val pane: Long) : Request

    @Serializable
    @SerialName("term_close")
    data class TermClose(val pane: Long) : Request

    @Serializable
    @SerialName("term_history")
    data class TermHistory(val pane: Long, val before: Long, val count: Int) : Request

    /** [max] is the most pixels the longest side may have. */
    @Serializable
    @SerialName("term_picture")
    data class TermPicture(val pane: Long, val picture: String, val max: Int) : Request

    @Serializable
    @SerialName("term_type")
    data class TermType(val pane: Long, val text: String) : Request

    @Serializable
    @SerialName("term_key")
    data class TermKeyPress(
        val pane: Long,
        val key: TermKey,
        val ctrl: Boolean,
        val alt: Boolean,
        val shift: Boolean,
    ) : Request

    @Serializable
    @SerialName("term_paste")
    data class TermPaste(val pane: Long, val text: String) : Request

    /** [file] is what the Mac calls a picture that was uploaded. */
    @Serializable
    @SerialName("term_paste_file")
    data class TermPasteFile(val pane: Long, val file: String) : Request

    @Serializable
    @SerialName("pane_split")
    data class PaneSplit(val pane: Long, val right: Boolean) : Request

    @Serializable
    @SerialName("pane_close")
    data class PaneClose(val pane: Long, val force: Boolean, val listed: String? = null) : Request

    @Serializable
    @SerialName("agent_open")
    data class AgentOpen(val pane: Long) : Request

    @Serializable
    @SerialName("agent_close")
    data class AgentClose(val pane: Long) : Request

    /** The conversation of the subagent that the step [item] started. */
    @Serializable
    @SerialName("agent_sub")
    data class AgentSub(val pane: Long, val item: String) : Request

    @Serializable
    @SerialName("agent_sub_close")
    data class AgentSubClose(val pane: Long, val item: String) : Request

    @Serializable
    @SerialName("agent_older")
    data class AgentOlder(val pane: Long, val before: String, val count: Int, val sub: String? = null) : Request

    @Serializable
    @SerialName("agent_detail")
    data class AgentDetail(val pane: Long, val item: String, val sub: String? = null) : Request

    /** [max] is the most pixels the longest side may have. */
    @Serializable
    @SerialName("agent_picture")
    data class AgentPicture(val pane: Long, val item: String, val picture: String, val max: Int, val sub: String? = null) : Request

    @Serializable
    @SerialName("agent_reply")
    data class AgentReply(val pane: Long, val text: String, val files: List<String> = emptyList()) : Request

    @Serializable
    @SerialName("agent_commands")
    data class AgentCommands(val pane: Long) : Request

    @Serializable
    @SerialName("agent_approve")
    data class AgentApprove(val pane: Long, val ask: String) : Request

    @Serializable
    @SerialName("agent_deny")
    data class AgentDeny(val pane: Long, val ask: String) : Request

    @Serializable
    @SerialName("agent_choose")
    data class AgentChoose(val pane: Long, val ask: String, val index: Int) : Request

    @Serializable
    @SerialName("agent_restart")
    data class AgentRestart(val pane: Long) : Request

    @Serializable
    @SerialName("agent_like")
    data class AgentLike(val pane: Long) : Request

    @Serializable
    @SerialName("git_watch")
    data class GitWatch(val repo: String? = null) : Request

    @Serializable
    @SerialName("git_unwatch")
    data class GitUnwatch(val repo: String? = null) : Request

    @Serializable
    @SerialName("git_refresh")
    data class GitRefresh(val repo: String) : Request

    @Serializable
    @SerialName("git_diff")
    data class GitDiff(val repo: String, val path: String, val staged: Boolean) : Request

    @Serializable
    @SerialName("git_stage")
    data class GitStage(val repo: String, val paths: List<String>) : Request

    @Serializable
    @SerialName("git_unstage")
    data class GitUnstage(val repo: String, val paths: List<String>) : Request

    @Serializable
    @SerialName("git_discard")
    data class GitDiscard(val repo: String, val paths: List<String>) : Request

    @Serializable
    @SerialName("git_undo_discard")
    data class GitUndoDiscard(val repo: String, val undo: String) : Request

    @Serializable
    @SerialName("git_commit")
    data class GitCommit(val repo: String, val message: String) : Request

    @Serializable
    @SerialName("git_write_message")
    data class GitWriteMessage(val repo: String) : Request

    @Serializable
    @SerialName("git_ask_to_mend")
    data class GitAskToMend(val repo: String, val refusal: GitRefusal) : Request

    @Serializable
    @SerialName("findings_watch")
    data object FindingsWatch : Request

    @Serializable
    @SerialName("findings_unwatch")
    data object FindingsUnwatch : Request

    @Serializable
    @SerialName("findings_refresh")
    data object FindingsRefresh : Request

    @Serializable
    @SerialName("findings_lines")
    data class FindingsLines(val finding: String) : Request

    @Serializable
    @SerialName("findings_lines_now")
    data class FindingsLinesNow(val finding: String) : Request

    @Serializable
    @SerialName("findings_repair_diff")
    data class FindingsRepairDiff(val finding: String) : Request

    @Serializable
    @SerialName("findings_acknowledge")
    data class FindingsAcknowledge(val finding: String) : Request

    @Serializable
    @SerialName("findings_dismiss")
    data class FindingsDismiss(val finding: String) : Request

    @Serializable
    @SerialName("findings_reopen")
    data class FindingsReopen(val finding: String) : Request

    @Serializable
    @SerialName("findings_repair_text")
    data class FindingsRepairText(val findings: List<String>) : Request

    @Serializable
    @SerialName("findings_ask_repair")
    data class FindingsAskRepair(val findings: List<String>, val pane: Long?, val note: String?) : Request

    @Serializable
    @SerialName("findings_ask_review")
    data class FindingsAskReview(val pane: Long?, val note: String?) : Request

    @Serializable
    @SerialName("findings_review_again")
    data class FindingsReviewAgain(val finding: String) : Request

    @Serializable
    @SerialName("findings_continue_review")
    data class FindingsContinueReview(val review: String) : Request

    @Serializable
    @SerialName("look_targets")
    data object LookTargets : Request

    /** [max] is the most pixels the longest side may have. */
    @Serializable
    @SerialName("look_shot")
    data class LookShot(val target: LookTarget, val max: Int) : Request

    /** [every] is in milliseconds. */
    @Serializable
    @SerialName("look_watch")
    data class LookWatch(val target: LookTarget, val max: Int, val every: Long) : Request

    @Serializable
    @SerialName("look_unwatch")
    data class LookUnwatch(val target: LookTarget) : Request

    @Serializable
    @SerialName("look_tap")
    data class LookTap(val target: LookTarget, val x: Float, val y: Float) : Request

    @Serializable
    @SerialName("look_scroll")
    data class LookScroll(val target: LookTarget, val dx: Float, val dy: Float) : Request

    @Serializable
    @SerialName("look_text")
    data class LookText(val target: LookTarget, val text: String) : Request

    @Serializable
    @SerialName("look_key")
    data class LookPress(val target: LookTarget, val key: LookKey) : Request

    @Serializable
    @SerialName("look_nav")
    data class LookGo(val target: LookTarget, @SerialName("do") val way: LookWay) : Request

    @Serializable
    @SerialName("notes_watch")
    data object NotesWatch : Request

    @Serializable
    @SerialName("note_picture")
    data class NotePicture(val note: Long, val max: Int) : Request

    @Serializable
    @SerialName("notes_clear")
    data object NotesClear : Request

    /** All Councils, or one of them, in the branch [branch] when it is not the main one. */
    @Serializable
    @SerialName("council_watch")
    data class CouncilWatch(val council: String? = null, val branch: String? = null) : Request

    @Serializable
    @SerialName("council_unwatch")
    data class CouncilUnwatch(val council: String? = null, val branch: String? = null) : Request

    @Serializable
    @SerialName("council_turns")
    data class CouncilTurns(val council: String, val branch: String? = null, val decision: String, val before: Long? = null, val count: Int) : Request

    /** [max] bytes of one thing, as JSON, from byte [from] on. */
    @Serializable
    @SerialName("council_thing")
    data class CouncilThing(val council: String, val branch: String? = null, val thing: String, val from: Long, val max: Int) : Request

    /** The library makes these. [op] is the same when it is sent again. */
    @Serializable
    @SerialName("council_act")
    data class CouncilAct(val council: String, val op: String, val made: Long, val branch: String? = null, @SerialName("do") val what: JsonElement) : Request
}
