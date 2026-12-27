package dev.nyx.android.notify

import android.Manifest
import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.service.notification.StatusBarNotification
import androidx.core.app.RemoteInput
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.MainActivity
import dev.nyx.android.NyxApplication
import dev.nyx.android.sampleLink
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Run
import dev.nyx.android.link.fake.FakeAgentSession
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakeLink.Scene
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.controller.ServiceController
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowLooper
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.runTest

/** The service with the fake Mac behind it: what goes up in the shade, and what the buttons there do. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class LinkServiceTest {
    private val app = ApplicationProvider.getApplicationContext<NyxApplication>()
    private val container = app.container
    private val link = container.sampleLink()
    private val manager = app.getSystemService(NotificationManager::class.java)
    private lateinit var service: ServiceController<LinkService>

    @Before
    fun allow() {
        shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
    }

    private fun pass(millis: Long = 300) = ShadowLooper.idleMainLooper(millis, TimeUnit.MILLISECONDS)

    private fun start(scene: Scene) {
        link.show(scene)
        pass()
        service = Robolectric.buildService(LinkService::class.java).create().startCommand(0, 1)
        // The conversation is read, and the details of the question with it.
        pass(FakeAgentSession.READ_MS + 300)
    }

    private fun up(pane: Long = CLAUDE): StatusBarNotification? = manager.activeNotifications.find { it.tag == "pane:$pane" }

    private val StatusBarNotification.title get() = notification.extras.getCharSequence(Notification.EXTRA_TITLE)?.toString()

    private fun press(label: String, typed: String? = null) =
        press(checkNotNull(up()).notification.actions.first { it.title.toString() == label }, typed)

    private fun press(action: Notification.Action, typed: String?) {
        val intent = shadowOf(action.actionIntent).savedIntent
        if (typed != null) {
            val inputs = arrayOf(RemoteInput.Builder(NoticeLinks.ReplyKey).build())
            RemoteInput.addResultsToIntent(inputs, intent, android.os.Bundle().apply { putString(NoticeLinks.ReplyKey, typed) })
        }
        deliver(intent)
        pass(50)
    }

    /** Robolectric only delivers what an intent filter asks for, and this receiver has none: nobody else may call it. */
    private fun deliver(intent: Intent) = NoticeReceiver().onReceive(app, intent)

    private fun claude(): Pane = checkNotNull(link.workspace.value).windows.flatMap { it.tabs }.flatMap { it.panes }.first { it.id == CLAUDE }

    @Test
    fun `pairing starts the service, and it is of the type for a connected device`() {
        assertNull(shadowOf(app).nextStartedService)
        link.show(Scene.Paired)
        pass()
        assertEquals(LinkService::class.java.name, shadowOf(app).nextStartedService.component?.className)

        start(Scene.NothingWaiting)
        val shadow = shadowOf(service.get())
        assertEquals("Connected to MacBook Pro", shadow.lastForegroundNotification.extras.getString(Notification.EXTRA_TITLE))
        assertEquals(ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE, service.get().foregroundServiceType)
    }

    @Test
    fun `a waiting agent goes up with its details, in the group of the Mac`() {
        start(Scene.AgentWaiting)
        val shown = checkNotNull(up())
        assertEquals("claude needs an answer", shown.title)
        assertEquals(listOf("Approve", "Deny", "Open"), shown.notification.actions.map { it.title.toString() })
        assertTrue(manager.activeNotifications.any { it.tag == "mac" && it.notification.group == shown.notification.group })
    }

    @Test
    fun `approving sends the answer, says so, and clears`() {
        start(Scene.AgentWaiting)
        press("Approve")
        assertEquals("Sending “Approve”", up()?.title)
        assertNotNull(container.notices.card.value)
        pass(FakeLink.CHANGE_MS + 200)
        assertEquals(Pane.State.Working, claude().state)
        assertNull(up())
        assertNull(container.notices.card.value)
        assertTrue(manager.activeNotifications.none { it.tag == "mac" })
    }

    @Test
    fun `an answer from the shade goes on in the open conversation`() {
        start(Scene.AgentWaiting)
        val conversation = container.agents.open(CLAUDE)
        press("Approve")
        assertNull(conversation.ask.value)
        assertTrue(conversation.status.value is AgentStatus.Working)
        assertEquals("Sending “Approve”", up()?.title)
        conversation.close()
    }

    @Test
    fun `before the details are read the plain question takes a typed answer`() {
        link.show(Scene.AgentWaiting)
        service = Robolectric.buildService(LinkService::class.java).create().startCommand(0, 1)
        pass(LinkService.SETTLE_MS + 50)
        press("Reply", typed = "Only on my branch")
        assertEquals("Sending “Only on my branch”", up()?.title)
        pass(FakeLink.CHANGE_MS + 200)
        assertEquals(Pane.State.Working, claude().state)
        assertNull(up())
    }

    @Test
    fun `an answer without a link did not arrive, and can be sent again`() {
        start(Scene.AgentWaiting)
        link.show(Scene.Reconnecting)
        pass()
        press("Approve")
        assertEquals("Your answer didn’t arrive", up()?.title)
        assertEquals(Pane.State.Waiting, claude().state)

        // Pressing the button also tried the link again.
        pass(FakeLink.RECONNECT_MS)
        press("Send again")
        assertEquals("Sending “Approve”", up()?.title)
        pass(FakeLink.CHANGE_MS + 200)
        assertNull(up())
        assertEquals(Pane.State.Working, claude().state)
    }

    @Test
    fun `an answer the Mac refuses is told at once, with its reason`() {
        start(Scene.AgentWaiting)
        val talk = container.agents.open(CLAUDE)
        (talk as FakeAgentSession).refuses = "Couldn’t send the answer: it asks something else now."
        press("Approve")
        assertEquals("Your answer didn’t arrive", up()?.title)
        assertEquals("Couldn’t send the answer: it asks something else now.", up()?.notification?.extras?.getCharSequence(Notification.EXTRA_TEXT)?.toString())
        press("Send again")
        pass(FakeLink.CHANGE_MS + 200)
        assertNull(up())
        talk.close()
    }

    @Test
    fun `a typed answer that did not arrive is shown, and kept once the question is gone`() {
        link.show(Scene.AgentWaiting)
        service = Robolectric.buildService(LinkService::class.java).create().startCommand(0, 1)
        pass(LinkService.SETTLE_MS + 50)
        link.show(Scene.Reconnecting)
        pass()
        press("Reply", typed = "Only on my branch")
        assertEquals("Your answer didn’t arrive", up()?.title)
        val big = up()?.notification?.extras?.getCharSequence(Notification.EXTRA_BIG_TEXT).toString()
        assertTrue(big, "“Only on my branch”" in big)
        assertEquals("", container.outbox.agent(CLAUDE).draft.text)
        link.show(Scene.NothingWaiting)
        pass(1_000)
        assertNull(up())
        assertEquals("Only on my branch", container.outbox.agent(CLAUDE).draft.text)
    }

    @Test
    fun `a typed answer is kept when its question went before the Mac refused it`() {
        link.show(Scene.AgentWaiting)
        service = Robolectric.buildService(LinkService::class.java).create().startCommand(0, 1)
        pass(LinkService.SETTLE_MS + 50)
        link.answerRefusal = "It asks nothing any more."
        press("Reply", typed = "Only on my branch")
        assertEquals("Sending “Only on my branch”", up()?.title)
        // Somebody answered at the Mac.
        link.show(Scene.NothingWaiting)
        pass(FakeLink.CHANGE_MS + 1_000)
        assertNull(up())
        assertEquals("Only on my branch", container.outbox.agent(CLAUDE).draft.text)
    }

    @Test
    fun `an answer typed to a question that has gone meanwhile is kept, and goes nowhere by itself`() {
        link.show(Scene.AgentWaiting)
        service = Robolectric.buildService(LinkService::class.java).create().startCommand(0, 1)
        pass(LinkService.SETTLE_MS + 50)
        val action = checkNotNull(up()).notification.actions.first { it.title.toString() == "Reply" }
        // Somebody answers at the Mac while it is typed.
        link.show(Scene.NothingWaiting)
        pass(FakeLink.CHANGE_MS + 1_000)
        press(action, typed = "Only on my branch")
        assertNull(up())
        assertEquals("Only on my branch", container.outbox.agent(CLAUDE).draft.text)
    }

    @Test
    fun `an answer that is sent again as its question goes is kept once`() {
        link.show(Scene.AgentWaiting)
        service = Robolectric.buildService(LinkService::class.java).create().startCommand(0, 1)
        pass(LinkService.SETTLE_MS + 50)
        link.show(Scene.Reconnecting)
        pass()
        press("Reply", typed = "Only on my branch")
        val again = checkNotNull(up()).notification.actions.first { it.title.toString() == "Send again" }
        link.show(Scene.NothingWaiting)
        press(again, typed = null)
        pass(1_000)
        assertNull(up())
        assertEquals("Only on my branch", container.outbox.agent(CLAUDE).draft.text)
    }

    @Test
    fun `what the panes of an earlier NyX had to say goes with them`() {
        start(Scene.NothingWaiting)
        fun turn(state: Pane.State) = link.change { old ->
            old.copy(windows = old.windows.map { window ->
                window.copy(tabs = window.tabs.map { tab -> tab.copy(panes = tab.panes.map { if (it.id == CLAUDE) it.copy(state = state, question = null) else it }) })
            })
        }
        turn(Pane.State.Working)
        pass()
        turn(Pane.State.Finished)
        pass()
        assertEquals("claude finished", up()?.title)
        // The one with this number is idle in the next NyX, which alone would leave it up.
        link.run.value = Run(1)
        turn(Pane.State.Idle)
        pass()
        assertNull(up())
        assertTrue(manager.activeNotifications.none { it.tag == "mac" })
    }

    @Test
    fun `an answer typed to an agent of an earlier NyX is not written to the one that has its pane now`() {
        link.run.value = Run(1, word = "a")
        link.show(Scene.AgentWaiting)
        service = Robolectric.buildService(LinkService::class.java).create().startCommand(0, 1)
        pass(LinkService.SETTLE_MS + 50)
        val outgoing = container.outbox.agent(CLAUDE)
        outgoing.runs("a")
        link.show(Scene.Reconnecting)
        pass()
        press("Reply", typed = "only on staging")
        assertEquals("Your answer didn’t arrive", up()?.title)
        outgoing.runs("b")
        link.run.value = Run(2, word = "b")
        link.show(Scene.NothingWaiting)
        pass()
        assertNull(up())
        assertEquals("" to "only on staging", outgoing.draft.text to outgoing.left?.text)
    }

    /** The system ended the app and started it anew: what was up stays up, and nothing is known of it. */
    private fun startedAgain(scene: Scene, kept: MutableList<String> = mutableListOf()): NoticeBoard {
        service.destroy()
        link.show(scene)
        pass()
        return NoticeBoard(app, container.link, container.asks, container.settings) { _, text, _, _ -> kept += text }
    }

    private fun NoticeBoard.press(action: Notification.Action, typed: String? = null) {
        val press = NoticeLinks.press(shadowOf(action.actionIntent).savedIntent, typed) as NoticeLinks.Press.Answer
        container.scope.launch { answer(press.pane, press.questionKey, press.answer) }
        pass(50)
    }

    @Test
    fun `an answer given before the Mac is reached again after a new start says that it did not arrive`() {
        start(Scene.AgentWaiting)
        val asked = up()?.notification?.extras?.getCharSequence(Notification.EXTRA_TEXT)?.toString()
        startedAgain(Scene.NotKnown).press(checkNotNull(up()).notification.actions.first { it.title.toString() == "Approve" })
        assertEquals("Your answer didn’t arrive", up()?.title)
        assertEquals(asked, up()?.notification?.extras?.getCharSequence(Notification.EXTRA_TEXT)?.toString())
        assertEquals(listOf("Approve", "Deny", "Open"), up()?.notification?.actions?.map { it.title.toString() })
    }

    @Test
    fun `a typed answer is kept too when the Mac is not reached after a new start`() {
        link.show(Scene.AgentWaiting)
        service = Robolectric.buildService(LinkService::class.java).create().startCommand(0, 1)
        pass(LinkService.SETTLE_MS + 50)
        val kept = mutableListOf<String>()
        val reply = checkNotNull(up()).notification.actions.first { it.title.toString() == "Reply" }
        startedAgain(Scene.NotKnown, kept).press(reply, typed = "Only on my branch")
        assertEquals("Your answer didn’t arrive", up()?.title)
        assertEquals(listOf("Only on my branch"), kept)
    }

    @Test
    fun `an answer given while the first word of the Mac is on its way after a new start is sent then`() {
        link.show(Scene.AgentWaiting)
        service = Robolectric.buildService(LinkService::class.java).create().startCommand(0, 1)
        pass(LinkService.SETTLE_MS + 50)
        val reply = checkNotNull(up()).notification.actions.first { it.title.toString() == "Reply" }
        val waiting = link.workspace.value
        val kept = mutableListOf<String>()
        startedAgain(Scene.Loading, kept).press(reply, typed = "Only on my branch")
        assertEquals("Sending “Only on my branch”", up()?.title)
        assertEquals(null, up()?.notification?.actions?.map { it.title.toString() })
        link.show(Scene.AgentWaiting)
        link.change { checkNotNull(waiting) }
        pass(2 * LinkService.SETTLE_MS + 50)
        assertEquals("Sending “Only on my branch”", up()?.title)
        pass(FakeLink.CHANGE_MS + 200)
        assertEquals(Pane.State.Working, claude().state)
        assertNull(up())
        assertEquals(emptyList<String>(), kept)
    }

    @Test
    fun `an answer pressed again before it could go is sent once, and what else was typed is kept`() {
        link.show(Scene.AgentWaiting)
        service = Robolectric.buildService(LinkService::class.java).create().startCommand(0, 1)
        pass(LinkService.SETTLE_MS + 50)
        val reply = checkNotNull(up()).notification.actions.first { it.title.toString() == "Reply" }
        val waiting = link.workspace.value
        val kept = mutableListOf<String>()
        val again = startedAgain(Scene.Loading, kept)
        again.press(reply, typed = "Only on my branch")
        again.press(reply, typed = "Only on my branch")
        assertEquals(emptyList<String>(), kept)
        again.press(reply, typed = "And on main")
        assertEquals(listOf("And on main"), kept)
        assertEquals("Sending “Only on my branch”", up()?.title)
        link.show(Scene.AgentWaiting)
        link.change { checkNotNull(waiting) }
        pass(2 * LinkService.SETTLE_MS + 50)
        // A second one would be refused, as the question has its answer.
        link.answerRefusal = "It asks nothing any more."
        pass(FakeLink.CHANGE_MS + 200)
        assertEquals(listOf("And on main"), kept)
    }

    @Test
    fun `an answer that was on its way when the app was ended says that nobody knows of it, and is kept`() {
        link.show(Scene.AgentWaiting)
        service = Robolectric.buildService(LinkService::class.java).create().startCommand(0, 1)
        pass(LinkService.SETTLE_MS + 50)
        press("Reply", typed = "Only on my branch")
        val sending = checkNotNull(up()).notification
        val kept = mutableListOf<String>()
        val again = startedAgain(Scene.NotKnown, kept)
        // The one that sent it is gone in the middle of it.
        manager.notify("pane:$CLAUDE", NoticeBoard.NOTICE, sending)
        assertEquals("Sending “Only on my branch”", up()?.title)
        repeat(2) {
            container.scope.launch { again.endLeftSending() }
            pass(NoticeBoard.ARRIVE_MS)
        }
        assertEquals("Your answer may have been sent", up()?.title)
        assertEquals(false, up()?.notification?.extras?.getBoolean(Notification.EXTRA_PROGRESS_INDETERMINATE))
        assertEquals(listOf("Only on my branch"), kept)
    }

    @Test
    fun `an answer that waits for the Mac after a new start is kept when the app is ended once more`() {
        link.show(Scene.AgentWaiting)
        service = Robolectric.buildService(LinkService::class.java).create().startCommand(0, 1)
        pass(LinkService.SETTLE_MS + 50)
        val reply = checkNotNull(up()).notification.actions.first { it.title.toString() == "Reply" }
        val first = startedAgain(Scene.Loading)
        first.press(reply, typed = "Only on my branch")
        // It is on its way, and not left behind.
        container.scope.launch { first.endLeftSending() }
        pass(50)
        val sending = checkNotNull(up()).notification
        assertEquals("Sending “Only on my branch”", up()?.title)

        link.show(Scene.NotKnown)
        pass()
        val kept = mutableListOf<String>()
        val second = NoticeBoard(app, container.link, container.asks, container.settings) { _, text, _, _ -> kept += text }
        manager.notify("pane:$CLAUDE", NoticeBoard.NOTICE, sending)
        container.scope.launch { second.endLeftSending() }
        pass(NoticeBoard.ARRIVE_MS)
        assertEquals("Your answer may have been sent", up()?.title)
        assertEquals("The Mac did not confirm it. Look at claude before you answer again.", up()?.notification?.extras?.getCharSequence(Notification.EXTRA_TEXT)?.toString())
        assertEquals(listOf("Only on my branch"), kept)
    }

    @Test
    fun `unlocking shows the question again, also while Android still calls the phone locked`() {
        start(Scene.AgentWaiting)
        val keyguard = shadowOf(app.getSystemService(KeyguardManager::class.java))
        keyguard.setIsDeviceSecure(true)
        app.sendBroadcast(Intent(Intent.ACTION_SCREEN_OFF))
        pass()
        assertEquals("An agent needs an answer", up()?.title)
        keyguard.setIsDeviceLocked(true)
        app.sendBroadcast(Intent(Intent.ACTION_SCREEN_ON))
        pass()
        assertEquals("An agent needs an answer", up()?.title)
        app.sendBroadcast(Intent(Intent.ACTION_USER_PRESENT))
        pass()
        assertEquals("claude needs an answer", up()?.title)
        // The one who says so on a phone is neither this app nor the system, which this test cannot show.
        val lock = shadowOf(app).registeredReceivers.first { it.intentFilter.hasAction(Intent.ACTION_USER_PRESENT) }
        assertEquals(Context.RECEIVER_EXPORTED, lock.flags and (Context.RECEIVER_EXPORTED or Context.RECEIVER_NOT_EXPORTED))
    }

    @Test
    fun `a screen that is on again before it was locked shows the question`() {
        start(Scene.AgentWaiting)
        container.notices.locked = true
        assertEquals("An agent needs an answer", up()?.title)
        app.sendBroadcast(Intent(Intent.ACTION_SCREEN_ON))
        pass()
        assertEquals("claude needs an answer", up()?.title)
    }

    @Test
    fun `an answer that got no word from the Mac may have been sent, whatever the reason says`() {
        start(Scene.AgentWaiting)
        val talk = container.agents.open(CLAUDE) as FakeAgentSession
        talk.refuses = "Couldn’t send the answer: the Mac took too long."
        talk.unsure = true
        press("Approve")
        assertEquals("Your answer may have been sent", up()?.title)
        assertEquals(listOf("Open"), up()?.notification?.actions?.map { it.title.toString() })
        assertNotNull(container.notices.card.value)
        // They do what it asks for: it does not stand over the page as well.
        container.notices.opened(CLAUDE)
        assertNull(container.notices.card.value)
        assertNotNull(up())
        talk.close()
    }

    @Test
    fun `after the phone was started the link is kept once Android allows it`() {
        link.show(Scene.NothingWaiting)
        pass()
        // What the app asked for while it started was refused.
        while (shadowOf(app).nextStartedService != null) Unit
        StartReceiver().onReceive(app, Intent(Intent.ACTION_BOOT_COMPLETED))
        assertEquals(LinkService::class.java.name, shadowOf(app).nextStartedService?.component?.className)
        container.link.unpair()
        pass()
        while (shadowOf(app).nextStartedService != null) Unit
        StartReceiver().onReceive(app, Intent(Intent.ACTION_BOOT_COMPLETED))
        assertNull(shadowOf(app).nextStartedService)
    }

    @Test
    fun `a link that drops under an answer is told`() {
        start(Scene.AgentWaiting)
        val approve = shadowOf(checkNotNull(up()).notification.actions[0].actionIntent).savedIntent
        // The fake answers after a moment. The link is gone before that, and the pane never changes.
        deliver(approve)
        link.show(Scene.Reconnecting)
        pass(100)
        assertEquals("Your answer may have been sent", up()?.title)
        assertEquals("not to be sent again unseen", listOf("Open"), up()?.notification?.actions?.map { it.title.toString() })
    }

    @Test
    fun `the system is let go before it calls the app hanging, however long the Mac takes`() = runTest {
        val answering = launch { delay(20_000) }
        letGoAfter(answering) { assertTrue(testScheduler.currentTime < 10_000) }
        assertTrue(answering.isActive)
        answering.join()
        letGoAfter(launch { delay(300) }) { assertEquals(20_300, testScheduler.currentTime) }
    }

    @Test
    fun `a tap that was meant for the question before does not answer the one that took its place`() {
        start(Scene.AgentWaiting)
        pass(NoticeBoard.RISE_MS)
        // As one that only just came.
        container.notices.apply(listOf(NoticeChange.Raise(container.notices.snapshot().waitingNotices().first { it.pane == CLAUDE })))
        press("Approve")
        assertEquals("claude needs an answer", up()?.title)
        assertEquals(Pane.State.Waiting, claude().state)
        pass(NoticeBoard.RISE_MS)
        press("Approve")
        assertEquals("Sending “Approve”", up()?.title)
    }

    @Test
    fun `an old button does not answer a newer question`() {
        start(Scene.AgentWaiting)
        val old = shadowOf(checkNotNull(up()).notification.actions[0].actionIntent).savedIntent
        runBlocking { link.answer(CLAUDE, "No") }
        pass(FakeLink.CHANGE_MS + 200)
        link.show(Scene.NothingWaiting)
        pass()
        deliver(old)
        pass(FakeLink.CHANGE_MS + 200)
        assertNull(up())
        assertNull(container.notices.card.value)
    }

    @Test
    fun `a Mac with another version stays paired, but is not connected`() {
        start(Scene.NothingWaiting)
        link.show(Scene.VersionMismatch)
        pass()
        val connection = shadowOf(service.get()).lastForegroundNotification
        assertEquals("Not connected to MacBook Pro", connection.extras.getString(Notification.EXTRA_TITLE))
        assertTrue(!shadowOf(service.get()).isStoppedBySelf)
    }

    @Test
    fun `a dropped link is told after a while, and forgotten when it is back`() {
        start(Scene.AgentWaiting)
        link.show(Scene.Reconnecting)
        pass(LinkService.OFFLINE_AFTER_MS - 1_000)
        assertEquals("claude needs an answer", up()?.title)
        val connection = shadowOf(service.get()).lastForegroundNotification
        assertEquals("Reconnecting to MacBook Pro", connection.extras.getString(Notification.EXTRA_TITLE))
        pass(2_000)
        assertEquals("Mac offline while claude waits", up()?.title)

        press("Check now")
        pass(FakeLink.RECONNECT_MS + 300)
        assertEquals("claude needs an answer", up()?.title)
    }

    @Test
    fun `the open pane is not told, but its question stays up when it was there before`() {
        container.notices.openPane.value = CLAUDE
        start(Scene.AgentWaiting)
        assertNull(up())

        container.notices.openPane.value = null
        link.show(Scene.NothingWaiting)
        pass(LinkService.LEAVE_MS)
        pass()
        link.show(Scene.AgentWaiting)
        pass()
        container.notices.openPane.value = CLAUDE
        pass()
        assertNotNull(up())
    }

    @Test
    fun `a question that came while its page was open is told when the page is left`() {
        container.notices.openPane.value = CLAUDE
        start(Scene.AgentWaiting)
        // Turned, or on the way to the other side of the pane.
        container.notices.openPane.value = null
        pass(200)
        container.notices.openPane.value = CLAUDE
        pass(1_000)
        assertNull(up())
        container.notices.openPane.value = null
        pass(1_000)
        assertNotNull(up())
    }

    @Test
    fun `turning answers off takes them down, and a choice changes the buttons at once`() {
        start(Scene.AgentWaiting)
        container.settings.changeNotifications { it.copy(answerFromNotification = false) }
        pass()
        assertEquals(listOf("Open"), up()?.notification?.actions?.map { it.title.toString() })
        container.settings.changeNotifications { it.copy(needsAnswer = false) }
        pass()
        assertNull(up())
    }

    @Test
    fun `a locked phone keeps the question to itself`() {
        start(Scene.AgentWaiting)
        container.notices.locked = true
        assertEquals("An agent needs an answer", up()?.title)
        container.notices.locked = false
        assertEquals("claude needs an answer", up()?.title)
    }

    @Test
    fun `what was swept away does not come back`() {
        start(Scene.AgentWaiting)
        val swept = shadowOf(checkNotNull(up()).notification.deleteIntent).savedIntent
        manager.cancel("pane:$CLAUDE", NoticeBoard.NOTICE)
        deliver(swept)
        pass()
        container.notices.locked = true
        assertTrue(manager.activeNotifications.none { it.id == NoticeBoard.NOTICE || it.id == NoticeBoard.SUMMARY })
    }

    @Test
    fun `unpairing takes everything down and stops the service`() {
        start(Scene.AgentWaiting)
        link.unpair()
        pass()
        assertTrue(manager.activeNotifications.none { it.id != NoticeBoard.CONNECTION })
        assertTrue(shadowOf(service.get()).isStoppedBySelf)
        assertTrue(shadowOf(service.get()).isForegroundStopped)
    }

    @Test
    fun `a notification leads to its pane, once`() {
        val agent = OpenRequest.Agent(1, 2, 3)
        val intent = NoticeLinks.openIntent(app, agent)
        assertEquals(MainActivity::class.java.name, intent.component?.className)
        assertEquals(agent, NoticeLinks.openRequest(intent))
        val terminal = OpenRequest.Terminal(1, 2, 3)
        assertEquals(terminal, NoticeLinks.openRequest(NoticeLinks.openIntent(app, terminal)))
        assertEquals(OpenRequest.Changes(3), NoticeLinks.openRequest(NoticeLinks.openIntent(app, OpenRequest.Changes(3))))
        assertNull(NoticeLinks.openRequest(Intent(Intent.ACTION_MAIN)))
        assertNull(NoticeLinks.openRequest(intent.addFlags(Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY)))
    }

    private companion object {
        const val CLAUDE = 11L
    }
}
