package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.obdb.HttpStatusException
import io.github.al0new0lf.carscanner.obdb.ObdbStore
import io.github.al0new0lf.carscanner.obdb.ObdbVehicle
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.IOException

/** Changes the Car data tab's state. */
internal typealias UpdateCarData = (change: CarDataState.() -> CarDataState) -> Unit

/**
 * Work for the chosen car, one at a time: the download of its definitions, or a read of its values.
 *
 * Cancelling doesn't interrupt a request already sent to the server or the adapter, so the work can go on
 * for seconds. Once [abandon]ed for another car, whatever it still reports is dropped.
 */
internal class CarDataTask(private val scope: CoroutineScope, private val update: UpdateCarData) {
    private var current: Job? = null

    /** Does nothing while earlier work is running. [work] must change the state only through what it is given. */
    fun start(work: suspend (UpdateCarData) -> Unit) {
        if (current?.isActive == true) return
        lateinit var job: Job
        // Lazy, so that it is the current one before it runs.
        job = scope.launch(start = CoroutineStart.LAZY) {
            work { change -> if (current === job) update(change) }
        }
        current = job
        job.start()
    }

    /** Stops the work, which can still say so. */
    fun cancel() {
        current?.cancel()
    }

    /** Stops the work without another word from it: the state is about another car from now on. */
    fun abandon() {
        cancel()
        current = null
    }
}

/** Another car: nothing known about the one before is left, nor any work for it; see [CarDataTask.abandon]. */
internal fun CarDataState.withVehicle(vehicle: ObdbVehicle): CarDataState = copy(
    vehicle = vehicle,
    signalSet = null,
    downloadedAt = null,
    downloading = false,
    reading = false,
    values = emptyList(),
    message = null,
)

/** Downloads [vehicle]'s definitions, or says why it couldn't. */
internal suspend fun ObdbStore.downloadDefinitions(
    vehicle: ObdbVehicle,
    io: CoroutineDispatcher = Dispatchers.IO,
    update: UpdateCarData,
) {
    update { copy(downloading = true, message = null) }
    try {
        val (set, downloadedAt) = withContext(io) {
            // Cancelled meanwhile: not kept, as the downloaded data may have been deleted since.
            val (_, set) = downloadSignalSet(vehicle, beforeKeeping = { ensureActive() })
            set to downloadedAt(vehicle)
        }
        update { copy(signalSet = set, downloadedAt = downloadedAt) }
    } catch (e: IOException) {
        update { copy(message = downloadErrorMessage(e, vehicle)) }
    } catch (e: IllegalArgumentException) {
        update { copy(message = uiText(R.string.msg_obdb_file_unreadable, vehicle.label(), e.message.orEmpty())) }
    } finally {
        update { copy(downloading = false) }
    }
}

/** [vehicle] is the car whose definitions failed to download; null for the list of cars. */
internal fun downloadErrorMessage(e: IOException, vehicle: ObdbVehicle?): UiText = when {
    e is HttpStatusException && e.rateLimited -> uiText(R.string.msg_github_rate_limited)
    e is HttpStatusException && e.code == 404 -> uiText(R.string.msg_obdb_no_definitions)
    vehicle == null -> uiText(R.string.msg_vehicles_download_failed)
    else -> uiText(R.string.msg_definitions_download_failed, vehicle.label())
}
