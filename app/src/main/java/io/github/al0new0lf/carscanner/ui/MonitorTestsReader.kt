package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.obd.ConnectionLostException
import io.github.al0new0lf.obd.MonitorTests
import io.github.al0new0lf.obd.NoDataException
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdException
import io.github.al0new0lf.obd.readMonitorTests
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** The detailed self-test results (mode 06) on the Codes tab. */
data class MonitorTestsState(
    val reading: Boolean = false,
    /** Monitors read so far in the running read, and how many there are. */
    val done: Int = 0,
    val total: Int = 0,
    /** The last read of this connection; null before one, after the codes were cleared, and if it failed. */
    val results: MonitorTests? = null,
    val message: UiText? = null,
)

/**
 * Reads them on demand, in [scope], so that a read goes on while the user looks at another tab. Not thread-safe:
 * [scope] and the callers share a thread.
 */
internal class MonitorTestsReader(
    private val scope: CoroutineScope,
    private val onConnectionLost: (ObdClient) -> Unit,
    private val update: (MonitorTestsState.() -> MonitorTestsState) -> Unit,
) {
    private var job: Job? = null

    /** Reading only: nothing is started on the car. */
    fun read(session: ObdClient) {
        if (job?.isActive == true) return
        lateinit var started: Job
        // A read that was forgotten may still be waiting for its last reply: it has no say any more.
        fun publish(change: MonitorTestsState.() -> MonitorTestsState) {
            if (job === started) update(change)
        }
        started = scope.launch(start = CoroutineStart.LAZY) {
            publish { MonitorTestsState(reading = true) }
            try {
                val tests = session.readMonitorTests { done, total -> publish { copy(done = done, total = total) } }
                val none = tests == null || (tests.results.isEmpty() && tests.unread.isEmpty())
                publish { if (none) copy(message = uiText(R.string.detailed_tests_none)) else copy(results = tests) }
            } catch (e: CancellationException) {
                publish { copy(message = uiText(R.string.msg_reading_stopped)) }
                throw e
            } catch (_: ConnectionLostException) {
                onConnectionLost(session)
                publish { copy(message = uiText(R.string.msg_connection_lost)) }
            } catch (_: NoDataException) {
                publish { copy(message = uiText(R.string.msg_car_silent)) }
            } catch (e: ObdException) {
                publish { copy(message = requestFailedMessage(e, R.string.msg_car_refused_the_request)) }
            } finally {
                publish { copy(reading = false) }
            }
        }
        job = started
        started.start()
    }

    fun stop() {
        job?.cancel()
    }

    /** Stops, and drops the results: [clear] reset them in the car, or may have. */
    fun forget(clear: TypedClear) {
        abandon()
        update { after(clear) }
    }

    /** Stops without another word from the read: the state is about something else from now on. */
    fun abandon() {
        val running = job
        job = null
        running?.cancel()
    }
}
