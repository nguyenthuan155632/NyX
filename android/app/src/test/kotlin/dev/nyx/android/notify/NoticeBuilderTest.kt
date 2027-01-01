package dev.nyx.android.notify

import android.app.Application
import android.app.Notification
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.test.core.app.ApplicationProvider
import androidx.compose.ui.graphics.toArgb
import dev.nyx.android.design.LightColors
import dev.nyx.android.design.themes.RadarPalette
import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.fake.SampleConversation
import dev.nyx.android.link.fake.SampleSubAgents
import dev.nyx.android.settings.NotificationChoices
import dev.nyx.android.settings.ThemeChoice
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The built notifications against design/android/notifications and the notification states. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class NoticeBuilderTest {
    private val app = ApplicationProvider.getApplicationContext<Application>()
    private val builder = NoticeBuilder(app) { theme }
    private var theme = ThemeChoice.System
    private val choices = NotificationChoices()
    private val migration = SampleConversation.permission(1_800_000_000)
    private val sessions = SampleConversation.choice(1_800_000_000)
    private val push = SampleConversation.risky(1_800_000_000)

    private fun notice(says: Says, name: String = "claude", place: String = "api-server") =
        Notice(1, 2, 11, place, name, says, 1_800_000_000)

    private fun asks(ask: AgentAsk) = Says.Asks(ask.question, ask)

    @Test
    fun `a question of a subagent says whose it is`() {
        val ask = SampleSubAgents.ask(1)
        assertEquals("Read the cart asks: Read the cart of a customer? pnpm db:show carts --limit 1", build(asks(ask)).text)
        assertEquals("claude needs an answer", build(asks(ask)).title)
        assertEquals("Read the cart wants to run a command", build(asks(ask.copy(risky = true))).title)
    }

    private fun build(says: Says, choices: NotificationChoices = this.choices, phase: Phase = Phase.Plain, name: String = "claude") =
        builder.build(notice(says, name), "MacBook Pro", choices, phase)

    private val Notification.title get() = extras.getCharSequence(Notification.EXTRA_TITLE)?.toString()
    private val Notification.text get() = extras.getCharSequence(Notification.EXTRA_TEXT)?.toString()
    private val Notification.big get() = extras.getCharSequence(Notification.EXTRA_BIG_TEXT)?.toString()
    private val Notification.place get() = extras.getCharSequence(Notification.EXTRA_SUB_TEXT)?.toString()
    private val Notification.buttons get() = actions.orEmpty().map { it.title.toString() }

    @Test
    fun `a named theme colours it, the others leave that to the phone`() {
        assertEquals(LightColors.accent.toArgb(), build(asks(migration)).color)
        theme = ThemeChoice.Dark
        assertEquals(LightColors.accent.toArgb(), build(asks(migration)).color)
        theme = ThemeChoice.Radar
        assertEquals(RadarPalette.colors.accent.toArgb(), build(asks(migration)).color)
    }

    @Test
    fun `a permission question`() {
        val built = build(asks(migration))
        assertEquals("claude needs an answer", built.title)
        assertEquals("Run the database migration on staging? pnpm db:migrate --env staging", built.text)
        assertEquals("Run the database migration on staging?\npnpm db:migrate --env staging", built.big)
        assertEquals("api-server", built.place)
        assertEquals(listOf("Approve", "Deny", "Open"), built.buttons)
        assertEquals(Channels.Answer, built.channelId)
        assertEquals(1_800_000_000_000, built.`when`)
        assertEquals(0xFFA94A2A.toInt(), built.color)
        assertTrue(built.actions[0].isAuthenticationRequired)
        assertTrue(built.actions[1].isAuthenticationRequired)
        assertFalse(built.actions[2].isAuthenticationRequired)
    }

    @Test
    fun `a long command is cut, and one that the question has is not said twice`() {
        val long = migration.copy(command = "echo\n  " + "x".repeat(5_000))
        val built = build(asks(long))
        assertEquals("Run the database migration on staging? echo " + "x".repeat(74) + "…", built.text)
        assertTrue("${built.big?.length}", checkNotNull(built.big).length < 1_100)
        assertEquals("Run ls?", build(asks(migration.copy(question = "Run ls?", command = "ls"))).text)
    }

    @Test
    @Config(qualifiers = "night")
    fun `the accent of the dark theme`() = assertEquals(0xFFE2906C.toInt(), build(asks(migration)).color)

    @Test
    fun `a choice shows two answers and says where the rest is`() {
        val built = build(asks(sessions))
        assertEquals("claude asks you to choose", built.title)
        assertEquals("How should expired sessions behave?\nA third answer is in the app.", built.big)
        assertEquals(listOf("Refresh quietly", "Ask them to sign in", "Open"), built.buttons)

        val five = sessions.copy(options = List(5) { AgentAsk.Option("Way $it") })
        assertTrue(build(asks(five)).big!!.endsWith("Three more answers are in the app."))
        val two = sessions.copy(options = sessions.options.take(2))
        assertEquals(two.question, build(asks(two)).big)
    }

    @Test
    fun `a risky command can only be opened`() {
        val built = build(asks(push), name = "codex")
        assertEquals("codex wants to push", built.title)
        assertEquals("git push --force origin main", built.text)
        assertTrue(built.big!!.endsWith("This can’t be undone, so it can’t be approved from here."))
        assertEquals(listOf("Open to answer"), built.buttons)
    }

    @Test
    fun `a plain question takes a typed answer`() {
        val built = build(Says.Asks("Which name?"))
        assertEquals(listOf("Reply", "Open"), built.buttons)
        assertEquals(NoticeLinks.ReplyKey, built.actions[0].remoteInputs.single().resultKey)
        assertTrue(built.actions[0].isAuthenticationRequired)
        assertEquals("It needs an answer from you", build(Says.Asks(null)).text)
    }

    @Test
    fun `what is kept on the Mac can only be opened`() {
        val kept = build(Says.Asks(null, kept = true))
        assertEquals("It needs an answer on the Mac, where this pane is kept", kept.text)
        assertEquals(listOf("Open"), kept.buttons)
    }

    @Test
    fun `a dialog in the terminal is told in plain words, and only leads there`() {
        val dialog = build(Says.Asks(null, dialog = true))
        assertEquals("claude needs you", dialog.title)
        assertEquals("A dialog is open in its terminal on the Mac", dialog.text)
        assertEquals(listOf("See terminal"), dialog.buttons)
        assertEquals(OpenRequest.Terminal(1, 2, 11), notice(Says.Asks(null, dialog = true)).target)
        assertTrue(build(Says.Asks("Which database?", dialog = true)).big!!.endsWith("\nWhich database?"))
    }

    @Test
    fun `without answers in the shade everything only opens the app`() {
        val open = choices.copy(answerFromNotification = false)
        for (says in listOf(asks(migration), asks(sessions), Says.Asks("Which name?"))) {
            assertEquals(listOf("Open"), build(says, open).buttons)
        }
    }

    @Test
    fun `finished work is silent, a failure is not`() {
        val finished = build(Says.Finished("New checkout form, 6 files changed. All 41 tests pass."), name = "codex")
        assertEquals("codex finished", finished.title)
        assertEquals("New checkout form, 6 files changed. All 41 tests pass.", finished.text)
        assertEquals(listOf("Open", "See changes"), finished.buttons)
        assertEquals(Channels.Finished, finished.channelId)
        // How a silent notification of a group is marked: only its summary would sound, and that one never does.
        assertEquals(Notification.GROUP_ALERT_SUMMARY, finished.groupAlertBehavior)
        assertTrue(finished.flags and Notification.FLAG_AUTO_CANCEL != 0)

        val failed = build(Says.StoppedWithError("The build failed twice. It is waiting for you."), name = "codex")
        assertEquals("codex stopped with an error", failed.title)
        assertEquals(listOf("Open"), failed.buttons)
        assertEquals(Notification.GROUP_ALERT_CHILDREN, failed.groupAlertBehavior)
        assertEquals("claude failed", build(Says.CommandEnded(null, failed = true)).title)
    }

    @Test
    fun `the lock screen tells that, not what`() {
        val public = build(asks(migration)).publicVersion
        assertEquals("An agent needs an answer", public.title)
        assertEquals("Unlock to see the question", public.text)
        assertEquals(listOf("Unlock and open"), public.buttons)
        assertNull(public.place)
        assertEquals(Notification.VISIBILITY_PRIVATE, build(asks(migration)).visibility)

        val finished = build(Says.Finished("Secret")).publicVersion
        assertEquals("An agent finished", finished.title)
        assertNull(finished.text)
        assertEquals(Notification.VISIBILITY_PUBLIC, build(Says.Finished(null), choices.copy(questionsOnLockScreen = true)).visibility)
    }

    @Test
    fun `a locked phone gets nothing else at all`() {
        val hidden = builder.build(notice(asks(migration)), "MacBook Pro", choices, hidden = true)
        assertEquals("An agent needs an answer", hidden.title)
        assertEquals("Unlock to see the question", hidden.big)
        assertEquals(listOf("Unlock and open"), hidden.buttons)
        assertNull(hidden.place)
    }

    @Test
    @Config(sdk = [30])
    fun `a phone that would not ask to be unlocked has no answers while it is locked`() {
        val open = choices.copy(questionsOnLockScreen = true)
        fun buttons(phase: Phase, locked: Boolean) = builder.build(notice(asks(migration)), "MacBook Pro", open, phase, locked = locked).buttons
        val failed = Phase.Failed(NoticeAction.Answer("Approve", Gives.Approval))
        assertEquals(listOf("Open"), buttons(Phase.Plain, locked = true))
        assertEquals(listOf("Open"), buttons(failed, locked = true))
        assertEquals(listOf("Approve", "Deny", "Open"), buttons(Phase.Plain, locked = false))
        assertEquals(listOf("Send again", "Open"), buttons(failed, locked = false))
    }

    @Test
    fun `an answer on its way, lost, or impossible`() {
        val sending = build(asks(migration), phase = Phase.Sending("Approve"))
        assertEquals("Sending “Approve”", sending.title)
        assertEquals("Run the database migration on staging?", sending.text)
        assertTrue(sending.extras.getBoolean(Notification.EXTRA_PROGRESS_INDETERMINATE))
        assertEquals(emptyList<String>(), sending.buttons)

        val refused = build(asks(migration), phase = Phase.Failed(NoticeAction.Answer("login", Gives.Text("login")), "The Mac says why."))
        assertEquals("The Mac says why.", refused.text)
        assertEquals(listOf("Send again", "Open"), refused.buttons)

        val failed = build(asks(migration), phase = Phase.Failed(NoticeAction.Answer("Approve", Gives.Approval)))
        assertEquals("Your answer didn’t arrive", failed.title)
        assertEquals("claude is still waiting: Run the database migration on staging?", failed.text)
        assertEquals(listOf("Send again", "Open"), failed.buttons)

        val offline = build(asks(migration), phase = Phase.Offline)
        assertEquals("Mac offline while claude waits", offline.title)
        assertEquals("Open it when your Mac is back.", offline.text)
        assertEquals(listOf("Check now", "Open"), offline.buttons)
    }

    @Test
    fun `notices of one Mac are one group, the connection is not in it`() {
        val summary = builder.summary("MacBook Pro", listOf(notice(Says.Finished(null))))
        assertEquals(build(Says.Asks("A?")).group, summary.group)
        assertTrue(NotificationCompat.isGroupSummary(summary))
        assertFalse(builder.connection(LinkState.Connected("MacBook Pro")).group == summary.group)
    }

    @Test
    fun `the connection`() {
        val up = builder.connection(LinkState.Connected("MacBook Pro"))
        assertEquals("Connected to MacBook Pro", up.title)
        assertEquals("Connected", up.publicVersion.title)
        assertEquals("Reconnecting to MacBook Pro", builder.connection(LinkState.Reconnecting("MacBook Pro")).title)
        assertTrue(up.flags and Notification.FLAG_ONGOING_EVENT != 0)
        assertNull(up.actions)
        assertNotNull(up.contentIntent)
    }

    @Test
    fun `the channels`() {
        Channels.create(app)
        val manager = NotificationManagerCompat.from(app)
        fun importance(id: String) = manager.getNotificationChannelCompat(id)?.importance
        assertEquals(NotificationManagerCompat.IMPORTANCE_HIGH, importance(Channels.Answer))
        assertEquals(NotificationManagerCompat.IMPORTANCE_DEFAULT, importance(Channels.Finished))
        assertEquals(NotificationManagerCompat.IMPORTANCE_MIN, importance(Channels.Connection))
    }
}
