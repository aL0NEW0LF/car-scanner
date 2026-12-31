package io.github.al0new0lf.carscanner.trip

import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Lists the trips of [store] in the background, for [onListed]. Reading them all takes time, so requests
 * overlap: only the latest one counts, as an older one may still list a trip deleted since.
 */
class TripLister(
    private val scope: CoroutineScope,
    private val store: TripStore,
    private val files: CoroutineDispatcher = Dispatchers.IO,
    private val onListed: (List<TripSummary>) -> Unit,
) {
    private var latest: Job? = null

    fun refresh() {
        latest?.cancel()
        latest = scope.launch {
            // Reading files doesn't notice the cancellation, but withContext then throws instead of returning.
            onListed(withContext(files) { store.list() })
        }
    }
}
