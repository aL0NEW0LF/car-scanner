package io.github.al0new0lf.carscanner.ui

import android.app.Application
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.content.res.Resources
import io.github.al0new0lf.carscanner.ui.DtcActionsTest.FaultyAdapter
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.ObdTransport
import io.github.al0new0lf.obd.simulator.DemoScenario
import io.github.al0new0lf.obd.simulator.SimulatedElm327
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.MainCoroutineDispatcher
import kotlinx.coroutines.Runnable
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import org.junit.rules.ExternalResource
import java.io.File
import java.nio.file.Files
import java.util.Collections
import java.util.concurrent.Callable
import java.util.concurrent.Executors
import kotlin.coroutines.CoroutineContext

/**
 * The real [CarScanner] on the JVM, against simulated adapters: `@get:Rule val car = CarScannerHarness()`.
 *
 * It runs in real time, on a thread that stands in for Android's main one, so call the scanner in [main] and
 * wait for what should happen with [until]. The few Android classes that must return something real are in
 * `src/test/java/android`; the others return defaults (`isReturnDefaultValues`).
 */
@OptIn(ExperimentalCoroutinesApi::class)
internal class CarScannerHarness : ExternalResource() {

    private class FakePrefs : SharedPreferences {
        private val map = HashMap<String, Any?>()
        override fun getAll(): MutableMap<String, *> = map
        override fun getString(k: String, d: String?) = map[k] as String? ?: d
        @Suppress("UNCHECKED_CAST")
        override fun getStringSet(k: String, d: MutableSet<String>?) = map[k] as MutableSet<String>? ?: d
        override fun getInt(k: String, d: Int) = map[k] as Int? ?: d
        override fun getLong(k: String, d: Long) = map[k] as Long? ?: d
        override fun getFloat(k: String, d: Float) = map[k] as Float? ?: d
        override fun getBoolean(k: String, d: Boolean) = map[k] as Boolean? ?: d
        override fun contains(k: String) = k in map
        override fun registerOnSharedPreferenceChangeListener(l: SharedPreferences.OnSharedPreferenceChangeListener?) = Unit
        override fun unregisterOnSharedPreferenceChangeListener(l: SharedPreferences.OnSharedPreferenceChangeListener?) = Unit
        override fun edit() = object : SharedPreferences.Editor {
            override fun putString(k: String, v: String?) = apply { map[k] = v }
            override fun putStringSet(k: String, v: MutableSet<String>?) = apply { map[k] = v }
            override fun putInt(k: String, v: Int) = apply { map[k] = v }
            override fun putLong(k: String, v: Long) = apply { map[k] = v }
            override fun putFloat(k: String, v: Float) = apply { map[k] = v }
            override fun putBoolean(k: String, v: Boolean) = apply { map[k] = v }
            override fun remove(k: String) = apply { map.remove(k) }
            override fun clear() = apply { map.clear() }
            override fun commit() = true
            override fun apply() = Unit
        }
    }

    private class FakeResources : Resources(null, null, null) {
        override fun getString(id: Int): String = English.string(id)
        override fun getQuantityString(id: Int, q: Int): String = English.quantityString(id, q)
        override fun getConfiguration(): Configuration = Configuration()
    }

    private class FakeApp : Application() {
        val dir: File = Files.createTempDirectory("scanner").toFile()
        private val prefs = HashMap<String, FakePrefs>()
        private val res = FakeResources()
        override fun getApplicationContext(): Context = this
        override fun getFilesDir() = File(dir, "files").apply { mkdirs() }
        override fun getCacheDir() = File(dir, "cache").apply { mkdirs() }
        override fun getSharedPreferences(name: String, mode: Int): SharedPreferences = prefs.getOrPut(name) { FakePrefs() }
        override fun getResources(): Resources = res
        override fun createConfigurationContext(c: Configuration): Context = this
        override fun getPackageManager(): PackageManager = PackageManager::class.java.getDeclaredConstructor().newInstance()
        override fun getPackageName() = "test"
        override fun startForegroundService(i: Intent?): ComponentName? = null
        override fun stopService(i: Intent?) = true
        override fun checkPermission(p: String, pid: Int, uid: Int) = -1
        override fun checkSelfPermission(p: String) = -1
        override fun getSystemService(name: String): Any? = null
    }

    private val executor = Executors.newSingleThreadExecutor { Thread(it, "main-fake") }

    private inner class FakeMain(private val now: Boolean) : MainCoroutineDispatcher() {
        override val immediate: MainCoroutineDispatcher get() = if (now) this else FakeMain(true)
        override fun isDispatchNeeded(context: CoroutineContext) = !now || Thread.currentThread().name != "main-fake"
        override fun dispatch(context: CoroutineContext, block: Runnable) { if (!executor.isShutdown) executor.execute(block) }
    }

    lateinit var scanner: CarScanner
        private set

    val state: UiState get() = scanner.state.value

    val isConnected: Boolean get() = state.connection is ConnectionState.Connected

    private lateinit var app: FakeApp

    /** The app's private files. */
    val files: File get() = app.filesDir

    override fun before() {
        Dispatchers.setMain(FakeMain(false))
        app = FakeApp()
        scanner = main { CarScanner(app).also { it.onUiAttached() } }
    }

    override fun after() {
        main { scanner.disconnect() }
        Thread.sleep(200) // what it cancelled still uses the main thread
        executor.shutdownNow()
        Dispatchers.resetMain()
        app.dir.deleteRecursively()
    }

    /** Android ended the app and the user opens it again: another [scanner], with the same files and preferences. */
    fun restart() {
        main { scanner.disconnect() }
        scanner = main { CarScanner(app).also { it.onUiAttached() } }
    }

    /** Runs [block] on the main thread, as a tap does. */
    fun <T> main(block: () -> T): T = executor.submit(Callable { block() }).get()

    /** Waits for [condition]; [what] names it if it never comes. */
    fun until(what: String, seconds: Int = 40, condition: () -> Boolean) {
        val end = System.nanoTime() + seconds * 1_000_000_000L
        while (!condition()) {
            check(System.nanoTime() < end) { "$what never came: ${state.connection}" }
            Thread.sleep(5)
        }
    }

    /** Connects; [open] is called again for each attempt to reconnect. */
    fun connect(name: String = "OBDII", modules: List<ModuleAddress> = emptyList(), open: suspend () -> ObdTransport) {
        main { scanner.connect(rawText(name), "Bluetooth Classic", modules, open) }
        until("connection") { isConnected }
    }

    /** Records what the app sends to [car]. */
    class Spy(private val car: ObdTransport) : ObdTransport by car {
        val sent: MutableList<String> = Collections.synchronizedList(mutableListOf())

        override suspend fun write(bytes: ByteArray) {
            sent += bytes.decodeToString().trim()
            car.write(bytes)
        }
    }

    companion object {
        const val SECOND_VIN = "DEMO0SECONDCAR002"

        /** A simulated car. Close it to lose the connection; [vin] replaces the scenario's. */
        fun car(scenario: DemoScenario, vin: String? = null): FaultyAdapter = FaultyAdapter(SimulatedElm327(scenario)).apply {
            if (vin != null) {
                val hex = "490201" + vin.map { "%02X".format(it.code) }.joinToString("")
                replies["0902"] = "7E81014${hex.take(12)}\r7E821${hex.substring(12, 26)}\r7E822${hex.substring(26, 40)}"
            }
        }
    }
}
