package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.obdb.CarDataValue
import io.github.al0new0lf.carscanner.obdb.HttpGet
import io.github.al0new0lf.carscanner.obdb.HttpStatusException
import io.github.al0new0lf.carscanner.obdb.ObdbStore
import io.github.al0new0lf.carscanner.obdb.ObdbVehicle
import io.github.al0new0lf.carscanner.obdb.SignalRef
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.job
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.yield
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.rules.Timeout
import java.io.IOException
import kotlin.coroutines.cancellation.CancellationException

/** Choosing another car while something still runs for the one before, as `CarScanner.chooseVehicle` does it. */
class CarDataTaskTest {

    @get:Rule
    val folder = TemporaryFolder()

    /** A download left without its reply would otherwise block the whole run. */
    @get:Rule
    val timeout: Timeout = Timeout.seconds(10)

    private val ibiza = ObdbVehicle("Seat-Ibiza")
    private val golf = ObdbVehicle("Volkswagen-Golf")

    private val signalSet = """{ "commands": [ { "hdr": "7E0", "cmd": {"22": "1234"}, "freq": 1,
        "signals": [{"id": "X", "name": "X", "fmt": {"len": 8, "max": 255, "unit": "scalar"}}]} ] }"""

    /** Blocks like a real download, which a cancellation doesn't interrupt, until the test gives the reply. */
    private class SlowHttp : HttpGet {
        private val replies = mapOf("Seat-Ibiza" to CompletableDeferred<String>(), "Volkswagen-Golf" to CompletableDeferred())
        private val asked = replies.mapValues { CompletableDeferred<Unit>() }

        override fun get(url: String): String = runBlocking {
            val car = replies.keys.first { it in url }
            asked.getValue(car).complete(Unit)
            replies.getValue(car).await()
        }

        suspend fun awaitRequest(car: ObdbVehicle) = asked.getValue(car.repo).await()

        fun answer(car: ObdbVehicle, json: String) = replies.getValue(car.repo).complete(json)
        /** So that no thread stays blocked, whatever a failed test left waiting. */
        fun release() = replies.values.forEach { it.completeExceptionally(IOException("The test is over")) }
        fun refuse(car: ObdbVehicle) = replies.getValue(car.repo).completeExceptionally(HttpStatusException(404, car.repo))
    }

    private val http = SlowHttp()
    private var state = CarDataState(vehicle = ibiza)
    private val update: UpdateCarData = { change -> state = state.change() }

    /** On one thread, like the app's state. Gives a scope that is empty again at the end. */
    private fun onMainThread(test: suspend CoroutineScope.() -> Unit) = runBlocking {
        val scope = CoroutineScope(coroutineContext + SupervisorJob(coroutineContext.job))
        try {
            scope.test()
            assertTrue(scope.jobs().isEmpty())
        } finally {
            http.release()
            scope.cancel()
        }
    }

    private fun CoroutineScope.jobs(): List<Job> = coroutineContext.job.children.toList()

    private fun choose(vehicle: ObdbVehicle, vararg tasks: CarDataTask) {
        tasks.forEach { it.abandon() }
        update { withVehicle(vehicle) }
    }

    @Test
    fun theDownloadOfTheCarBeforeLeavesTheNewOneAlone() = onMainThread {
        val store = ObdbStore(folder.root, http)
        val task = CarDataTask(this, update)
        task.start { store.downloadDefinitions(ibiza, update = it) }
        val first = jobs().single()
        http.awaitRequest(ibiza)
        assertTrue(state.downloading)

        choose(golf, task)
        assertEquals(CarDataState(vehicle = golf), state)
        task.start { store.downloadDefinitions(golf, update = it) }
        val second = jobs().single { it != first }
        http.awaitRequest(golf)

        http.refuse(ibiza)
        first.join()
        assertEquals(CarDataState(vehicle = golf, downloading = true), state)

        http.answer(golf, signalSet)
        second.join()
        assertEquals(golf, state.vehicle)
        assertNotNull(state.signalSet)
        assertNotNull(state.downloadedAt)
        assertEquals(false, state.downloading)
        assertNull(state.message)
    }

    /** The user may have deleted the downloaded data meanwhile: it must not come back. */
    @Test
    fun anAbandonedDownloadKeepsNothing() = onMainThread {
        val store = ObdbStore(folder.root, http)
        val task = CarDataTask(this, update)
        task.start { store.downloadDefinitions(ibiza, update = it) }
        val first = jobs().single()
        http.awaitRequest(ibiza)
        assertTrue(state.downloading)

        choose(golf, task)
        http.answer(ibiza, signalSet)
        first.join()

        assertEquals(CarDataState(vehicle = golf), state)
        assertNull(store.cachedSignalSet(ibiza))
    }

    @Test
    fun aDownloadThatFailsSaysWhy() = onMainThread {
        val task = CarDataTask(this, update)
        task.start { ObdbStore(folder.root, http).downloadDefinitions(ibiza, update = it) }
        http.refuse(ibiza)
        jobs().single().join()

        assertEquals(CarDataState(vehicle = ibiza, message = uiText(R.string.msg_obdb_no_definitions)), state)
    }

    private val value = CarDataValue(path = "Engine", name = "X", text = "1", unit = "", unverified = false, signal = SignalRef("X", "7E0 220001"))

    /** Like a read of the car's values: a request already sent gets its reply, whatever happens. */
    private suspend fun read(reply: CompletableDeferred<Unit>, update: UpdateCarData) {
        update { copy(reading = true) }
        try {
            withContext(NonCancellable) { reply.await() }
            update { copy(values = values + value) }
            CompletableDeferred<Unit>().await()
        } catch (e: CancellationException) {
            update { copy(message = uiText(R.string.msg_reading_stopped)) }
            throw e
        } finally {
            update { copy(reading = false) }
        }
    }

    @Test
    fun theReadOfTheCarBeforeSaysNothingUnderTheNewOne() = onMainThread {
        val task = CarDataTask(this, update)
        val reply = CompletableDeferred<Unit>()
        task.start { read(reply, it) }
        val first = jobs().single()
        first.awaitStarted { state.reading }

        choose(golf, task)
        reply.complete(Unit)
        first.join()

        assertEquals(CarDataState(vehicle = golf), state)
    }

    @Test
    fun aStoppedReadStillSaysSo() = onMainThread {
        val task = CarDataTask(this, update)
        val reply = CompletableDeferred<Unit>()
        task.start { read(reply, it) }
        task.start { error("Another one while it runs") }
        val first = jobs().single()
        first.awaitStarted { state.reading }

        task.cancel()
        reply.complete(Unit)
        first.join()

        assertEquals(
            CarDataState(vehicle = ibiza, values = listOf(value), message = uiText(R.string.msg_reading_stopped)),
            state,
        )
    }

    /** Lets the work run until it waits for its reply. */
    private suspend fun Job.awaitStarted(started: () -> Boolean) {
        while (!started()) {
            assertTrue(isActive)
            yield()
        }
    }
}
