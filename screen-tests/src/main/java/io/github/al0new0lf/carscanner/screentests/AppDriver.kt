package io.github.al0new0lf.carscanner.screentests

import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.view.accessibility.AccessibilityNodeInfo
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.BySelector
import androidx.test.uiautomator.Configurator
import androidx.test.uiautomator.Direction
import androidx.test.uiautomator.StaleObjectException
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.UiObject2
import java.util.Locale
import java.util.regex.Pattern

private const val APP = "io.github.al0new0lf.carscanner"
private const val DEFAULT_TIMEOUT_MS = 15_000L

/** Finds, taps and scrolls to what the app shows, and notices when its process stops. */
class AppDriver {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(instrumentation)
    private var pid = ""

    init {
        // The live values never stop moving, and by default every action first waits for a screen at rest.
        Configurator.getInstance().waitForIdleTimeout = 0
    }

    /** Starts the app afresh, in English, whatever it was doing. */
    fun start() {
        shell("am force-stop $APP")
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            shell("pm grant $APP android.permission.POST_NOTIFICATIONS") // asked for when a trip starts
            shell("cmd locale set-app-locales $APP --locales en")
        } else {
            check(Locale.getDefault().language == "en") { "On Android 12 the app follows the phone's language: set it to English" }
        }
        val started = shell("am start -W -n $APP/.MainActivity")
        pid = shell("pidof $APP")
        check(pid.isNotEmpty()) { "The app didn't start: $started" }
    }

    /** The version of the installed APK. */
    fun installedVersion(): String =
        shell("dumpsys package $APP").substringAfter("versionName=").substringBefore('\n').trim()

    /** Runs a part of the test. If it fails, the error names it and says what was on the screen. */
    fun step(name: String, block: () -> Unit) {
        val start = SystemClock.elapsedRealtime()
        try {
            block()
            checkRunning()
        } catch (e: Throwable) {
            // With the stack trace of [e] rather than [e] itself: am instrument would print all of it twice more.
            throw AssertionError("$name: ${e.message ?: e}\nOn the screen: ${screen()}").apply { stackTrace = e.stackTrace }
        }
        // `am instrument` prints it as it comes.
        val seconds = (SystemClock.elapsedRealtime() - start) / 1000
        instrumentation.sendStatus(0, Bundle().apply { putString("stream", "\n$name: OK ($seconds s)") })
    }

    /** Calls [find] until it returns something. [what] says in the error what was missing. */
    fun <T : Any> waitFor(what: String, timeoutMs: Long = DEFAULT_TIMEOUT_MS, find: () -> T?): T {
        val deadline = SystemClock.elapsedRealtime() + timeoutMs
        while (true) {
            try {
                find()?.let { return it }
            } catch (_: StaleObjectException) {
                // The screen changed between finding something and using it.
            }
            checkRunning()
            if (SystemClock.elapsedRealtime() > deadline) throw AssertionError("no $what after ${timeoutMs / 1000} s")
            SystemClock.sleep(100)
        }
    }

    /** Waits for a text that matches the whole of [regex], and returns it. */
    fun waitForText(regex: String, timeoutMs: Long = DEFAULT_TIMEOUT_MS): String =
        waitFor("text \"$regex\"", timeoutMs) { find(text(regex))?.text }

    fun waitUntilGone(regex: String) {
        waitFor("end of \"$regex\"") { if (find(text(regex)) == null) Unit else null }
    }

    /** Taps a text once it stands still and its button, if it is on one, is enabled. */
    fun tap(regex: String) {
        waitFor("text \"$regex\" to tap") {
            val target = find(text(regex)) ?: return@waitFor null
            val button = generateSequence(target) { it.parent }.firstOrNull { it.isClickable }
            val place = target.visibleBounds
            SystemClock.sleep(100)
            if (button?.isEnabled != false && target.visibleBounds == place) target.click() else null
        }
    }

    fun tapIcon(description: String) {
        waitFor("icon \"$description\"") { find(By.desc(description))?.click() }
    }

    fun type(value: String) {
        waitFor("text field") { find(By.clazz("android.widget.EditText"))?.setText(value) }
    }

    /** The texts on the screen that match the whole of [regex]. */
    fun texts(regex: String): List<String> = findAll(text(regex)).mapNotNull { it.text }

    /** The content descriptions on the screen that match the whole of [regex]. */
    fun descriptions(regex: String): List<String> =
        findAll(By.desc(Pattern.compile(regex, Pattern.DOTALL))).mapNotNull { it.contentDescription }

    /** Scrolls down the screen until a text matches [regex]. */
    fun scrollTo(regex: String): String = waitFor("text \"$regex\" further down") {
        find(text(regex))?.text ?: run {
            findAll(By.scrollable(true)).maxByOrNull { it.visibleBounds.height() }?.scroll(Direction.DOWN, 0.6f)
            null
        }
    }

    /** Opens a tab. Eight don't fit: the row of tabs is scrolled to it. */
    fun openTab(title: String) {
        waitFor("selected tab \"$title\"") {
            val tab = By.hasDescendant(By.text(title))
            if (find(tab.selected(true)) != null) return@waitFor Unit
            val row = find(By.scrollable(true).hasDescendant(By.text(Pattern.compile(TABS.joinToString("|"))))) ?: return@waitFor null
            val shown = row.findObject(By.text(title))
            if (shown != null) {
                shown.click()
            } else {
                val first = TABS.indexOfFirst { row.hasObject(By.text(it)) }
                row.scroll(if (TABS.indexOf(title) < first) Direction.LEFT else Direction.RIGHT, 0.6f)
            }
            null
        }
    }

    /** What has one of the actions [labels] for screen readers, by its first text. */
    fun withAction(vararg labels: String): List<String> = nodes().filter { it.actionNamed(*labels) != null }.mapNotNull { it.firstText() }

    /** Carries out the action [label] that the app offers to screen readers on what has the text [name]. */
    fun screenReaderAction(name: String, label: String) {
        waitFor("action \"$label\" on \"$name\"") {
            val node = nodes().firstOrNull { it.actionNamed(label) != null && it.firstText() == name }
            if (node?.performAction(node.actionNamed(label)!!.id) == true) Unit else null
        }
    }

    /** The titles that a screen reader can jump to. */
    fun headings(): List<String> = nodes().filter { it.isHeading }.mapNotNull { it.firstText() }

    private fun nodes(): List<AccessibilityNodeInfo> =
        instrumentation.uiAutomation.rootInActiveWindow?.takeIf { it.packageName == APP }?.withChildren().orEmpty()

    private fun AccessibilityNodeInfo.withChildren(): List<AccessibilityNodeInfo> =
        listOf(this) + (0 until childCount).mapNotNull { getChild(it) }.flatMap { it.withChildren() }

    private fun AccessibilityNodeInfo.actionNamed(vararg labels: String) = actionList.firstOrNull { it.label?.toString() in labels }

    private fun AccessibilityNodeInfo.firstText() = withChildren().firstNotNullOfOrNull { it.text?.toString()?.ifEmpty { null } }

    private fun text(regex: String) = By.text(Pattern.compile(regex, Pattern.DOTALL))

    private fun find(selector: BySelector): UiObject2? = device.findObject(selector.pkg(APP))

    private fun findAll(selector: BySelector): List<UiObject2> = device.findObjects(selector.pkg(APP))

    /** Android keeps the process of an app that crashed while it shows a dialog about it, so the crash log counts too. */
    private fun checkRunning() {
        val now = shell("pidof $APP")
        if (now == pid && crash().isEmpty()) return
        SystemClock.sleep(500) // for the rest of the crash to be logged
        val what = if (now.isEmpty() || now == pid) "the app stopped" else "the app stopped and was started again"
        throw AssertionError("$what\n${crash().ifEmpty { "Android's crash log says nothing about it" }}")
    }

    /** The exception that stopped the app, without most of its stack trace: the script saves the whole log. */
    private fun crash() = shell("logcat -d -b crash -v raw -t 200").lines()
        .dropWhile { !it.contains("pid: $pid", ignoreCase = true) }.take(6).joinToString("\n")

    /** Every text on the screen, another app's or Android's too: it may be what is in the way. */
    private fun screen(): String = try {
        device.findObjects(By.text(Pattern.compile(".+", Pattern.DOTALL))).joinToString(" | ") { it.text.orEmpty() }
    } catch (e: StaleObjectException) {
        "unknown, it was changing"
    }

    private fun shell(command: String): String = device.executeShellCommand(command).trim()

    private companion object {
        val TABS = listOf("Connect", "Live", "Codes", "Modules", "Check", "Car data", "Trips", "Console")
    }
}
