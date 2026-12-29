package io.github.al0new0lf.carscanner.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import io.github.al0new0lf.carscanner.trip.TripDetails
import io.github.al0new0lf.carscanner.trip.TripReader
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException

sealed interface TripView {
    data object Loading : TripView
    class Ready(val trip: TripDetails) : TripView

    /** The file isn't there (any more). */
    data object Missing : TripView
    data object Unreadable : TripView
}

/** The saved trip on screen, read once and kept when the phone is turned: a long one takes a moment. */
class TripViewModel : ViewModel() {
    private val _view = MutableStateFlow<TripView>(TripView.Loading)
    val view: StateFlow<TripView> = _view.asStateFlow()

    private var openPath: String? = null
    private var reading: Job? = null

    fun open(path: String) {
        if (path == openPath) return
        close()
        openPath = path
        reading = viewModelScope.launch {
            _view.value = withContext(Dispatchers.IO) { readTrip(File(path)) { ensureActive() } }
        }
    }

    fun close() {
        openPath = null
        reading?.cancel()
        _view.value = TripView.Loading
    }
}

internal fun readTrip(file: File, onProgress: () -> Unit = {}): TripView = try {
    TripView.Ready(TripReader.read(file, onProgress))
} catch (_: IOException) {
    if (file.exists()) TripView.Unreadable else TripView.Missing
}
