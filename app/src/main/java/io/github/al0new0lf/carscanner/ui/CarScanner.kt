package io.github.al0new0lf.carscanner.ui

import android.Manifest
import android.annotation.SuppressLint
import android.app.Application
import android.bluetooth.BluetoothManager
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.content.res.Resources
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import androidx.core.content.ContextCompat
import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.check.KM_SINCE_CLEAR_PID
import io.github.al0new0lf.carscanner.check.KM_WITH_MIL_ON_PID
import io.github.al0new0lf.carscanner.check.MINUTES_SINCE_CLEAR_PID
import io.github.al0new0lf.carscanner.check.UsedCarCheck
import io.github.al0new0lf.carscanner.check.UsedCarReadings
import io.github.al0new0lf.carscanner.check.WARM_UPS_SINCE_CLEAR_PID
import io.github.al0new0lf.carscanner.check.readCounters
import io.github.al0new0lf.carscanner.check.readDetailedTests
import io.github.al0new0lf.carscanner.check.usedCarReportText
import io.github.al0new0lf.carscanner.obd.AdapterLink
import io.github.al0new0lf.carscanner.obd.BATTERY_VOLTAGE
import io.github.al0new0lf.carscanner.obd.DiagnosticsReport
import io.github.al0new0lf.carscanner.obd.KnownCar
import io.github.al0new0lf.carscanner.obd.LinkSession
import io.github.al0new0lf.carscanner.obd.LivePid
import io.github.al0new0lf.carscanner.obd.LocalNetworkBlockedException
import io.github.al0new0lf.carscanner.obd.NoWifiNetworkException
import io.github.al0new0lf.carscanner.obd.RecognisedCar
import io.github.al0new0lf.carscanner.obd.ReconnectFailedException
import io.github.al0new0lf.carscanner.obd.ReconnectPolicy
import io.github.al0new0lf.carscanner.obd.ReconnectProgress
import io.github.al0new0lf.carscanner.obd.SESSION_LOG_LATEST_EVENTS
import io.github.al0new0lf.carscanner.obd.SESSION_LOG_MAX_EVENTS
import io.github.al0new0lf.carscanner.obd.SameCar
import io.github.al0new0lf.carscanner.obd.SessionLogInfo
import io.github.al0new0lf.carscanner.obd.SessionOutcome
import io.github.al0new0lf.carscanner.obd.WifiAdapterUnreachableException
import io.github.al0new0lf.carscanner.obd.adapterNameToShare
import io.github.al0new0lf.carscanner.obd.availableDashboardPids
import io.github.al0new0lf.carscanner.obd.batteryVoltageValue
import io.github.al0new0lf.carscanner.obd.connectWifiAdapter
import io.github.al0new0lf.carscanner.obd.errorDetail
import io.github.al0new0lf.carscanner.obd.isLocalNetworkAllowed
import io.github.al0new0lf.carscanner.obd.readPidsOrNone
import io.github.al0new0lf.carscanner.obd.readVins
import io.github.al0new0lf.carscanner.obd.sessionLogFileName
import io.github.al0new0lf.carscanner.obd.sessionLogText
import io.github.al0new0lf.carscanner.obdb.CarDataMemory
import io.github.al0new0lf.carscanner.obdb.CarDataSummary
import io.github.al0new0lf.carscanner.obdb.CarDataValue
import io.github.al0new0lf.carscanner.obdb.LivePin
import io.github.al0new0lf.carscanner.obdb.LiveSignal
import io.github.al0new0lf.carscanner.obdb.LiveSignalReader
import io.github.al0new0lf.carscanner.obdb.LiveSignalRound
import io.github.al0new0lf.carscanner.obdb.ObdbStore
import io.github.al0new0lf.carscanner.obdb.ObdbVehicle
import io.github.al0new0lf.carscanner.obdb.SignalRef
import io.github.al0new0lf.carscanner.obdb.liveSignals
import io.github.al0new0lf.carscanner.obdb.modelYearFromVin
import io.github.al0new0lf.carscanner.obdb.readCarData
import io.github.al0new0lf.carscanner.obdb.readWith
import io.github.al0new0lf.carscanner.obdb.readableCategories
import io.github.al0new0lf.carscanner.obdb.readableCommands
import io.github.al0new0lf.carscanner.obdb.withPin
import io.github.al0new0lf.carscanner.trip.CAR_SILENCE_LIMIT
import io.github.al0new0lf.carscanner.trip.CarPresence
import io.github.al0new0lf.carscanner.trip.CarSilence
import io.github.al0new0lf.carscanner.trip.TripCsv
import io.github.al0new0lf.carscanner.trip.TripLister
import io.github.al0new0lf.carscanner.trip.TripRecorder
import io.github.al0new0lf.carscanner.trip.TripRecordingService
import io.github.al0new0lf.carscanner.trip.TripStore
import io.github.al0new0lf.carscanner.trip.TripSummary
import io.github.al0new0lf.carscanner.ui.chart.Sample
import io.github.al0new0lf.obd.AdapterIdentity
import io.github.al0new0lf.obd.AdapterInfo
import io.github.al0new0lf.obd.ConnectionLostException
import io.github.al0new0lf.obd.EcuNotRespondingException
import io.github.al0new0lf.obd.FreezeFrame
import io.github.al0new0lf.obd.ModuleAddress
import io.github.al0new0lf.obd.ModuleScanResult
import io.github.al0new0lf.obd.NoDataException
import io.github.al0new0lf.obd.ObdClient
import io.github.al0new0lf.obd.ObdException
import io.github.al0new0lf.obd.ObdOptions
import io.github.al0new0lf.obd.ObdTimeoutException
import io.github.al0new0lf.obd.ObdTransport
import io.github.al0new0lf.obd.PidValue
import io.github.al0new0lf.obd.Readiness
import io.github.al0new0lf.obd.RecordingTransport
import io.github.al0new0lf.obd.TroubleCodes
import io.github.al0new0lf.obd.UnansweredModule
import io.github.al0new0lf.obd.android.BleConnector
import io.github.al0new0lf.obd.android.BleScanner
import io.github.al0new0lf.obd.android.BluetoothConnector
import io.github.al0new0lf.obd.identifyAdapter
import io.github.al0new0lf.obd.scanModulesWithReport
import io.github.al0new0lf.obd.signalsets.SignalSet
import io.github.al0new0lf.obd.signalsets.readSignals
import io.github.al0new0lf.obd.simulator.DemoScenario
import io.github.al0new0lf.obd.simulator.SimulatedElm327
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import java.io.File
import java.io.IOException
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.OffsetDateTime
import java.time.Year
import java.util.Locale
import kotlin.coroutines.cancellation.CancellationException
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

/** How much live history is kept per value (the longest chart window). */
const val HISTORY_WINDOW_MS = 120_000L

/**
 * PIDs read together while polling: one request on CAN (its limit is 6). The dashboard updates after
 * each group, so on K-line, where each PID is its own request, values still appear as they come.
 */
private const val PIDS_PER_READ = 6

/** PID 1F, run time since engine start: shown as hh:mm:ss, recorded in seconds. */
private const val RUN_TIME_PID = 0x1F

/** When to try again after the adapter connection drops. */
private val RECONNECT_POLICY = ReconnectPolicy()

/** How long a Bluetooth LE scan runs before stopping by itself. */
private val BLE_SCAN_DURATION = 15.seconds

private val OBD_NAME_HINTS = listOf("OBD", "ELM", "V-LINK", "VLINK", "VGATE", "ICAR", "VEEPEAK", "KONNWEI")

/** Heuristic so the adapter shows first in device lists. */
private fun looksLikeObdAdapter(name: String): Boolean = OBD_NAME_HINTS.any { name.contains(it, ignoreCase = true) }

/** A Bluetooth Classic device paired in the system settings. */
data class PairedDevice(val name: String, val address: String) {
    val likelyObd: Boolean get() = looksLikeObdAdapter(name)
}

/** A Bluetooth LE device found by a scan (BLE adapters aren't paired in the settings). */
data class BleAdapter(val name: String, val address: String, val rssi: Int) {
    val likelyObd: Boolean get() = looksLikeObdAdapter(name)
}

/** A BLE connection attempt failed; the cause's message says at which step. */
private class BleConnectException(cause: IOException) : IOException(cause.message, cause)

sealed interface ConnectionState {
    data object Disconnected : ConnectionState
    data class Connecting(val deviceName: UiText, val step: UiText) : ConnectionState
    data class Connected(val deviceName: UiText, val info: AdapterInfo) : ConnectionState
    /** The connection dropped and is being restored; a trip being recorded stays open meanwhile. */
    data class Reconnecting(val deviceName: UiText, val step: UiText) : ConnectionState
    data class Failed(val message: UiText) : ConnectionState
}

data class LiveReading(val value: String, val unit: String, val available: Boolean = true)

data class DtcState(
    val loading: Boolean = false,
    val report: TroubleCodes? = null,
    /** Null if the car doesn't support mode 02, as far as can be told. */
    val freezeFrame: FreezeFrame? = null,
    /** Null if the ECU didn't answer PID 01. */
    val readiness: Readiness? = null,
    /** False if the car doesn't say that it has [readiness]: reading it again won't help. */
    val statusReported: Boolean = true,
    val message: UiText? = null,
)

data class ModulesState(
    val scanning: Boolean = false,
    /** Addresses checked so far in the running scan, and how many there are. */
    val checked: Int = 0,
    val total: Int = 0,
    /** The modules that answered the last scan of this connection; null before one completes. */
    val results: List<ModuleScanResult>? = null,
    /** The addresses of that scan where nothing answered, and why. */
    val unanswered: List<UnansweredModule> = emptyList(),
    val message: UiText? = null,
    /** Address pairs the user added (persisted). */
    val userAddresses: List<ModuleAddress> = emptyList(),
    /** The simulated car's modules, when connected to a demo adapter. */
    val demoAddresses: List<ModuleAddress> = emptyList(),
)

data class CarDataState(
    /** Every car in the OBDb, once the car picker asked for them. */
    val vehicles: List<ObdbVehicle>? = null,
    val loadingVehicles: Boolean = false,
    /** Why the car list couldn't be loaded. */
    val vehiclesMessage: UiText? = null,
    /** The car the user picked (persisted). */
    val vehicle: ObdbVehicle? = null,
    /** Its model year (persisted); some definitions only apply to some years. */
    val modelYear: Int? = null,
    /** [modelYear] was guessed from the VIN, for the user to check. */
    val modelYearFromVin: Boolean = false,
    /** Also read definitions the OBDb marks as unverified (persisted). */
    val includeUnverified: Boolean = false,
    /** Categories ("Engine", "Battery"…) the user doesn't want to read now. */
    val excludedCategories: Set<String> = emptySet(),
    /** [vehicle]'s definitions, once downloaded. */
    val signalSet: SignalSet? = null,
    /** When they were downloaded (epoch ms). */
    val downloadedAt: Long? = null,
    val downloading: Boolean = false,
    val reading: Boolean = false,
    /** Requests sent so far in the running read, and how many there are. */
    val done: Int = 0,
    val total: Int = 0,
    /** Values of the last read of this connection, in the order they came. */
    val values: List<CarDataValue> = emptyList(),
    /** The values the user put on the Live tab for [vehicle] (persisted). */
    val onLive: Set<SignalRef> = emptySet(),
    val message: UiText? = null,
)

/** What became of putting a car data value on the Live tab, or taking it off. */
enum class LivePinResult {
    Done,

    /** The Live tab has as many as it takes. */
    TooMany,

    /** The trip being recorded has a column for it. */
    Recorded,
}

data class CheckState(
    val running: Boolean = false,
    /** What the running check is doing, for its progress line. */
    val step: UiText? = null,
    /** The last check of this connection; null before one completes. */
    val result: UsedCarCheck? = null,
    /** Of the car it is about, as known when it started; a reconnection may bring one that is not certain to be the same. */
    val vin: String? = null,
    val message: UiText? = null,
)

data class ConsoleLine(val text: UiText, val kind: Kind) {
    enum class Kind { Sent, Reply, Error }
}

/** What became of a command typed on the Console tab. */
enum class SendResult {
    Sent,

    /** It changes the car, or may: the user has to confirm it first (see [UiState.confirming]). */
    NeedsConfirmation,

    /** Settings typed before no longer apply since the connection was lost: the Console says so, once. */
    HeldBack,

    /** The connection has just dropped, or another command is still running. */
    NotSent,
}

data class UiState(
    val bluetoothSupported: Boolean = true,
    val bluetoothEnabled: Boolean = false,
    val permissionGranted: Boolean = false,
    val pairedDevices: List<PairedDevice> = emptyList(),
    /** BLUETOOTH_SCAN, needed only to find Bluetooth LE adapters. */
    val scanPermissionGranted: Boolean = false,
    val bleScanning: Boolean = false,
    /** Named BLE devices from the last scan, likely adapters first, then nearest first. */
    val bleDevices: List<BleAdapter> = emptyList(),
    /** Outcome of the last scan when there is nothing to list (no device found, scan failed). */
    val bleMessage: UiText? = null,
    /** Address of the Wi-Fi adapter, last used or the usual default (persisted). */
    val wifiHost: String = "",
    val wifiPort: Int = 0,
    /** Android lets the app reach a Wi-Fi adapter; from Android 17 on, only once the user allowed it. */
    val localNetworkAllowed: Boolean = false,
    val connection: ConnectionState = ConnectionState.Disconnected,
    /** After a reconnection: the adapter is in another car now, or may be. */
    val carNotice: CarNotice? = null,
    /** What the adapter in use, or last used, is and can do; null until it was asked, just after connecting. */
    val adapter: AdapterIdentity? = null,
    /** Supported dashboard PIDs in the user's order. */
    val dashboardPids: List<LivePid> = emptyList(),
    val live: Map<Int, LiveReading> = emptyMap(),
    /** Last [HISTORY_WINDOW_MS] of numeric readings per PID, oldest first. */
    val history: Map<Int, List<Sample>> = emptyMap(),
    val dtc: DtcState = DtcState(),
    val monitorTests: MonitorTestsState = MonitorTestsState(),
    val modules: ModulesState = ModulesState(),
    val carData: CarDataState = CarDataState(),
    val check: CheckState = CheckState(),
    val console: List<ConsoleLine> = emptyList(),
    val consoleBusy: Boolean = false,
    /** What the user is asked to confirm before it changes the car. */
    val confirming: PendingWrite? = null,
    /** Non-null while a trip is being recorded. */
    val recording: RecordingState? = null,
    /** Null until they have been listed. */
    val trips: List<TripSummary>? = null,
    /** One-shot message about a trip, for whichever tab is open (not started, ended by itself, saved…). */
    val tripMessage: UiText? = null,
    /** Dashboard PIDs the user switched off (persisted). */
    val hiddenPids: Set<Int> = emptySet(),
    /** Show RPM and speed as round gauges instead of tiles (persisted). */
    val roundGauges: Boolean = true,
    /** How long the last polling round took, i.e. how often each value refreshes. */
    val roundMs: Long? = null,
    /** The car hasn't answered the polling for a while (parked?): no reason to keep the screen on. */
    val carGone: Boolean = false,
    /** The adapter traffic of the current or last connection can be saved (see [CarScanner.exportSessionLog]). */
    val sessionLogAvailable: Boolean = false,
    /** One-shot message for the Connect screen (session log saved/failed). */
    val sessionLogMessage: UiText? = null,
    /** What "Send diagnostics" reports about the current or last connection attempt; null before any. */
    val diagnostics: DiagnosticsReport? = null,
    /** One-shot: the session log, VIN masked, ready to attach to the diagnostics share. */
    val diagnosticsLog: File? = null,
    /** The Settings screen's choices (persisted). */
    val settings: AppSettings = AppSettings(),
    /** Space taken by the downloaded OBDb data; null until the Settings screen asks for it. */
    val downloadedCarDataBytes: Long? = null,
) {
    /** Supported dashboard PIDs the user chose to show, in display order. */
    val visiblePids: List<LivePid>
        get() = dashboardPids.filter { it.pid !in hiddenPids }
}

data class RecordingState(
    val fileName: String,
    val startedAtElapsedMs: Long,
    val rows: Int,
    /** The car doesn't answer (engine off?): no rows are written until it does, or the trip ends. */
    val waitingForCar: Boolean = false,
)

/**
 * The adapter connection, live polling, trip recording and diagnostics.
 *
 * Application-scoped (see [io.github.al0new0lf.carscanner.CarScannerApplication]) rather than a ViewModel,
 * so a trip keeps recording when the activity goes away. [CarScannerViewModel] attaches the UI.
 */
class CarScanner(private val app: Application) {

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    private val bluetoothAdapter = app.getSystemService(BluetoothManager::class.java)?.adapter
    private val bluetooth = bluetoothAdapter?.let { BluetoothConnector(it) }
    private val bleScanner = BleScanner(app)
    private val bleConnector = BleConnector(app)
    private var scanJob: Job? = null

    /** Set from the start of a connection until it is closed, also while reconnecting. */
    private var link: AdapterLink? = null
    private var session: ObdClient? = null

    /** The car of this connection; another object once it is another car, see [whileSameCar]. */
    private var car: KnownCar? = null

    /** A text, because a demo adapter's name is in the user's language, which can change meanwhile. */
    private var deviceName: UiText = rawText("")
    private var reconnectJob: Job? = null

    /** The current or last connection attempt; kept after a failure, for adapter reports. */
    private var attempt: ConnectionAttempt? = null

    /** [adapter]: its name in English, without an address, see [adapterNameToShare]. */
    private class ConnectionAttempt(val adapter: String, val link: String, val date: LocalDate) {
        /** The adapter traffic; null while (or if) the link to the adapter can't be opened. */
        var recorder: RecordingTransport? = null
        var outcome: SessionOutcome = SessionOutcome.Unfinished
    }
    private var connectJob: Job? = null
    private var identifyJob: Job? = null
    private var pollJob: Job? = null
    private var moduleScanJob: Job? = null
    private val carDataRead = CarDataTask(scope, ::updateCarData)
    private val definitionsDownload = CarDataTask(scope, ::updateCarData)

    /** What the car showed it doesn't have; reset for each connection, since it may be another car. */
    private var carDataMemory = CarDataMemory()
    private var checkJob: Job? = null

    /** Polling runs while the Live tab is visible OR a trip is being recorded. */
    private var dashboardVisible = false
    /** Number of attached UIs (activities); when 0 and not recording, the adapter is released. */
    private var attachedUis = 0
    private val tripStore = TripStore(File(app.filesDir, "trips"))
    private val tripLister = TripLister(scope, tripStore) { trips -> _state.update { it.copy(trips = trips) } }
    private var recorder: TripRecorder? = null
    /** PIDs written to the trip being recorded; polled even when hidden or off-screen. */
    private var recordedPids: Set<Int> = emptySet()
    /** Ends the trip being recorded once the car has stopped answering. */
    private var carSilence: CarSilence? = null
    private val prefs = DashboardPrefs(app)
    private val wifiPrefs = WifiAdapterPrefs(app)
    private val modulePrefs = ModulePrefs(app)
    private val carDataPrefs = CarDataPrefs(app)
    private val livePinPrefs = LivePinPrefs(app)
    private val settingsPrefs = SettingsPrefs(app)
    private val obdb = ObdbStore(File(app.filesDir, "obdb"))

    /** Adapter reports go to the maintainer in English, whatever the app's language. */
    private val englishStrings: StringSource by lazy { ResourceStrings(englishResources()) }

    // English is the default resources, always in the APK; lint warns about app bundles, which can
    // leave languages out.
    @SuppressLint("AppBundleLocaleChanges")
    private fun englishResources(): Resources {
        val config = Configuration(app.resources.configuration).apply { setLocale(Locale.ENGLISH) }
        return app.createConfigurationContext(config).resources
    }

    private val _state = MutableStateFlow(
        UiState(
            bluetoothSupported = bluetoothAdapter != null,
            hiddenPids = prefs.hiddenPids,
            roundGauges = prefs.roundGauges,
            settings = settingsPrefs.settings,
            wifiHost = wifiPrefs.host,
            wifiPort = wifiPrefs.port,
            modules = ModulesState(userAddresses = modulePrefs.addresses),
            carData = CarDataState(
                vehicle = carDataPrefs.vehicle,
                modelYear = carDataPrefs.modelYear,
                includeUnverified = carDataPrefs.includeUnverified,
            ),
        ),
    )
    val state: StateFlow<UiState> = _state.asStateFlow()

    init {
        refreshTrips()
        refreshCarTiles()
        carDataPrefs.vehicle?.let(::loadCachedSignalSet)
    }

    // ---- UI attachment ----

    fun onUiAttached() {
        attachedUis++
    }

    /** The activity is finishing (e.g. swiped away). A recording trip keeps the connection alive. */
    fun onUiDetached() {
        attachedUis = (attachedUis - 1).coerceAtLeast(0)
        if (attachedUis == 0) cancelWrite()
        if (attachedUis == 0) stopBleScan()
        if (attachedUis == 0 && recorder == null) disconnect()
    }

    // ---- Connection ----

    private fun hasConnectPermission(): Boolean = hasPermission(Manifest.permission.BLUETOOTH_CONNECT)

    private fun hasScanPermission(): Boolean = hasPermission(Manifest.permission.BLUETOOTH_SCAN)

    private fun hasPermission(permission: String): Boolean =
        ContextCompat.checkSelfPermission(app, permission) == PackageManager.PERMISSION_GRANTED

    /** Re-reads the permissions, Bluetooth's on/off state and the list of paired devices. */
    @SuppressLint("MissingPermission") // checked via hasConnectPermission()
    fun refreshBluetooth() {
        // First, because a device without Bluetooth can still use Wi-Fi adapters.
        _state.update { it.copy(localNetworkAllowed = isLocalNetworkAllowed(app)) }
        val adapter = bluetoothAdapter ?: return
        val granted = hasConnectPermission()
        val enabled = adapter.isEnabled
        if (!enabled) stopBleScan() // Android doesn't end it: it would run on and find nothing
        val devices = if (granted && enabled) {
            adapter.bondedDevices.orEmpty()
                .map { PairedDevice(name = it.name ?: it.address, address = it.address) }
                .sortedWith(compareByDescending<PairedDevice> { it.likelyObd }.thenBy { it.name })
        } else {
            emptyList()
        }
        _state.update {
            it.copy(
                bluetoothEnabled = enabled,
                permissionGranted = granted,
                pairedDevices = devices,
                scanPermissionGranted = hasScanPermission(),
            )
        }
    }

    /** Looks for Bluetooth LE adapters for [BLE_SCAN_DURATION]; results go to [UiState.bleDevices]. */
    @SuppressLint("MissingPermission") // checked via hasScanPermission()
    fun startBleScan() {
        if (!hasScanPermission() || scanJob?.isActive == true) return
        if (bluetoothAdapter?.isEnabled == false) return refreshBluetooth() // the screen offers to turn it on
        _state.update { it.copy(bleScanning = true, bleDevices = emptyList(), bleMessage = null) }
        scanJob = scope.launch {
            val found = LinkedHashMap<String, BleAdapter>()
            try {
                withTimeoutOrNull(BLE_SCAN_DURATION) {
                    bleScanner.scan().collect { device ->
                        // Nameless advertisers are beacons, headphones' second radio, etc.
                        val name = device.name ?: return@collect
                        found[device.address] = BleAdapter(name, device.address, device.rssi)
                        val sorted = found.values.sortedWith(
                            compareByDescending<BleAdapter> { it.likelyObd }.thenByDescending { it.rssi },
                        )
                        _state.update { it.copy(bleDevices = sorted) }
                    }
                }
                if (found.isEmpty()) {
                    _state.update {
                        it.copy(bleMessage = uiText(R.string.msg_ble_none_found))
                    }
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                _state.update { it.copy(bleMessage = uiText(R.string.msg_ble_scan_failed, bleScanFailureReason(e))) }
            } finally {
                _state.update { it.copy(bleScanning = false) }
            }
        }
    }

    fun stopBleScan() {
        scanJob?.cancel()
    }

    @SuppressLint("MissingPermission") // checked via hasConnectPermission()
    fun connectBluetooth(device: PairedDevice) {
        val bluetooth = bluetooth ?: return
        if (!hasConnectPermission()) return
        connect(rawText(device.name), link = "Bluetooth Classic") { bluetooth.connect(device.address) }
    }

    @SuppressLint("MissingPermission") // checked via hasConnectPermission()
    fun connectBle(device: BleAdapter) {
        if (!hasConnectPermission()) return
        // A running scan slows the connection down on many phones.
        stopBleScan()
        connect(rawText(device.name), link = "Bluetooth LE") {
            try {
                bleConnector.connect(device.address)
            } catch (e: IOException) {
                throw BleConnectException(e)
            }
        }
    }

    /** Connects to a Wi-Fi adapter; the phone must already be on the adapter's Wi-Fi network. */
    fun connectWifi(host: String, port: Int) {
        val address = host.trim()
        if (address.isEmpty() || port !in 1..65535) return
        wifiPrefs.host = address
        wifiPrefs.port = port
        _state.update { it.copy(wifiHost = address, wifiPort = port) }
        connect(rawText("Wi-Fi $address:$port"), link = "Wi-Fi") { connectWifiAdapter(app, address, port) }
    }

    /** Connects to the built-in ELM327 simulator: no car, adapter or Bluetooth needed. */
    fun connectDemo(scenario: DemoScenario) {
        connect(demoName(scenario), link = "Demo", modules = scenario.moduleAddresses) { SimulatedElm327(scenario) }
    }

    /** Internal for the tests, which connect simulated adapters that fail. */
    internal fun connect(
        name: UiText,
        link: String,
        modules: List<ModuleAddress> = emptyList(),
        open: suspend () -> ObdTransport,
    ) {
        if (connectJob?.isActive == true || this.link != null) return

        val nameToShare = adapterNameToShare(name.resolve(englishStrings))
        val attempt = ConnectionAttempt(adapter = nameToShare, link = link, date = LocalDate.now())
        this.attempt = attempt
        publishAttempt()
        // Changing the car is allowed: the Codes tab and the Console ask for confirmation first.
        val newLink = AdapterLink(
            ObdOptions(allowWrites = true),
            maxLogEvents = SESSION_LOG_MAX_EVENTS,
            latestLogEvents = SESSION_LOG_LATEST_EVENTS,
            open = open,
        )
        this.link = newLink
        deviceName = name
        connectJob = scope.launch {
            try {
                val connected = newLink.connect { step -> setConnection(ConnectionState.Connecting(name, connectStepText(step))) }
                keepSessionLog(attempt, newLink)
                consoleSettings = ConsoleSettings()
                attempt.outcome = SessionOutcome.Connected(connected.info.adapterVersion, connected.info.protocol)
                publishAttempt()
                _state.update { it.copy(adapter = null) }
                startNewCar(connected, modules)
                identifyAdapter(connected.client)
            } catch (e: CancellationException) {
                closeLink(newLink)
                // The log may show why the user didn't want to wait. This can come seconds after the
                // cancellation: by then, a newer attempt may be the one to report.
                if (this@CarScanner.attempt === attempt) {
                    keepSessionLog(attempt, newLink)
                    publishAttempt()
                }
                throw e
            } catch (e: Exception) {
                keepSessionLog(attempt, newLink)
                closeLink(newLink)
                val message = connectErrorMessage(name, e)
                val problem = connectErrorMessage(rawText(nameToShare), e).resolve(englishStrings)
                attempt.outcome = SessionOutcome.Failed(problem, error = errorDetail(e))
                publishAttempt()
                setConnection(ConnectionState.Failed(message))
            }
        }
    }

    /**
     * [connected] is to a car that isn't the one before, or may not be: nothing of that one stays, and what still
     * runs for it has no say any more. The user connected, or a reconnection found another car ([notice]).
     * [demoAddresses]: a simulated car's modules, for the module scan.
     */
    private fun startNewCar(connected: LinkSession, demoAddresses: List<ModuleAddress>, notice: CarNotice? = null) {
        car = KnownCar(connected.info)
        carDataMemory = CarDataMemory()
        lastTypedClear = null
        moduleScanJob?.cancel()
        checkJob?.cancel()
        monitorTests.abandon()
        carDataRead.abandon()
        session = connected.client
        _state.update {
            it.forNewCar(connected.info, demoAddresses, notice).copy(
                connection = ConnectionState.Connected(deviceName, connected.info),
                dashboardPids = supportedDashboardPids(connected),
            )
        }
        refreshCarTiles() // for the year from the VIN
    }

    /**
     * [update] for work on the car connected now. A request already sent can't be interrupted, so the work can
     * end after another car was connected: it changes nothing then.
     */
    private fun <T> whileSameCar(update: (T) -> Unit): (T) -> Unit {
        val started = car
        return { if (car === started) update(it) }
    }

    fun dismissCarNotice() {
        _state.update { it.copy(carNotice = null) }
    }

    /**
     * The adapter's traffic is worth saving once the link was opened, also if the handshake failed or was
     * cancelled. The recorder spans reconnections, so the log also shows a drop and what followed. Callers publish.
     */
    private fun keepSessionLog(attempt: ConnectionAttempt, link: AdapterLink) {
        if (link.wasOpened) attempt.recorder = link.recorder
    }

    /**
     * Finds out what the adapter can do, while the Live tab already reads values. Asked once per connection: a
     * reconnection finds the same adapter, and one that drops the link over these questions must not get them
     * again.
     */
    private fun identifyAdapter(client: ObdClient) {
        identifyJob = scope.launch {
            val identity = try {
                client.identifyAdapter()
            } catch (_: ConnectionLostException) {
                onConnectionLost(client)
                return@launch
            }
            if (client !== session) return@launch
            attempt?.let { a -> (a.outcome as? SessionOutcome.Connected)?.let { a.outcome = it.copy(identity = identity) } }
            publishAttempt()
            _state.update { it.copy(adapter = identity) }
        }
    }

    private fun supportedDashboardPids(connected: LinkSession): List<LivePid> =
        inUserOrder(availableDashboardPids(connected.info) + carTiles())

    /** Also cancels a connection attempt; the next one can start right away. */
    fun disconnect() {
        connectJob?.cancel()
        reconnectJob?.cancel()
        identifyJob?.cancel()
        moduleScanJob?.cancel()
        monitorTests.stop()
        carDataRead.cancel()
        checkJob?.cancel()
        finishRecording()
        cancelPolling()
        cancelWrite()
        session = null
        closeLink()
        setConnection(ConnectionState.Disconnected)
    }

    // ---- Settings ----

    fun updateSettings(settings: AppSettings) {
        settingsPrefs.settings = settings
        _state.update { state ->
            // The check's findings are sentences with the distances in them: write them again.
            val check = state.check.result
                ?.takeIf { it.distanceUnit != settings.units.distance }
                ?.let { state.check.copy(result = it.copy(distanceUnit = settings.units.distance)) }
            state.copy(settings = settings, check = check ?: state.check)
        }
    }

    /** Measures the downloaded OBDb data, for the Settings screen. */
    fun refreshStorage() {
        scope.launch {
            val bytes = withContext(Dispatchers.IO) { obdb.sizeBytes() }
            _state.update { it.copy(downloadedCarDataBytes = bytes) }
        }
    }

    /**
     * Deletes the downloaded OBDb data (the list of cars and the definitions). The chosen car stays
     * chosen: its definitions are downloaded again with Update on the Car data tab.
     */
    fun deleteDownloadedCarData() {
        val carData = _state.value.carData
        if (carData.downloading || carData.reading || carData.loadingVehicles) return
        scope.launch {
            try {
                withContext(Dispatchers.IO) { obdb.deleteAll() }
            } catch (_: IOException) {
                // Whatever is left is measured below and stays usable.
            }
            updateCarData { copy(vehicles = null, signalSet = null, downloadedAt = null, values = emptyList(), message = null) }
            refreshStorage()
        }
    }

    // ---- Live data ----

    /** Called by the Live screen when it is visible and the app is in the foreground. */
    fun startPolling() {
        dashboardVisible = true
        ensurePolling()
    }

    /** Called when the Live screen leaves or the app goes to the background; a recording keeps polling. */
    fun stopPolling() {
        dashboardVisible = false
        if (recorder == null) cancelPolling()
    }

    // ---- Dashboard layout ----

    fun setPidVisible(pid: Int, visible: Boolean) {
        val hidden = if (visible) _state.value.hiddenPids - pid else _state.value.hiddenPids + pid
        prefs.hiddenPids = hidden
        _state.update {
            it.copy(
                hiddenPids = hidden,
                // Drop the last reading so a value shown again doesn't display a stale number.
                live = if (visible || pid in recordedPids) it.live else it.live - pid,
            )
        }
    }

    fun showAllPids() {
        prefs.hiddenPids = emptySet()
        _state.update { it.copy(hiddenPids = emptySet()) }
    }

    fun setRoundGauges(enabled: Boolean) {
        prefs.roundGauges = enabled
        _state.update { it.copy(roundGauges = enabled) }
    }

    /** Drag-to-reorder: puts [fromPid] where [toPid] is. Persisted, also used as poll/CSV order. */
    fun movePid(fromPid: Int, toPid: Int) {
        val pids = _state.value.dashboardPids
        val from = pids.indexOfFirst { it.pid == fromPid }
        val to = pids.indexOfFirst { it.pid == toPid }
        if (from < 0 || to < 0 || from == to) return
        val reordered = pids.toMutableList().apply { add(to, removeAt(from)) }
        // Keep the position of PIDs this car doesn't support (another car may), after the known ones.
        val others = prefs.pidOrder.filter { saved -> reordered.none { it.pid == saved } }
        prefs.pidOrder = reordered.map { it.pid } + others
        _state.update { it.copy(dashboardPids = reordered) }
    }

    /** Sorts by the saved order; PIDs never arranged keep their default position, at the end. */
    private fun inUserOrder(pids: List<LivePid>): List<LivePid> {
        val order = prefs.pidOrder
        return pids.sortedBy { pid -> order.indexOf(pid.pid).takeIf { it >= 0 } ?: order.size }
    }

    /** Visible values while the Live tab is open, plus whatever the current trip records. */
    private fun pidsToPoll(): List<LivePid> = _state.value.dashboardPids.filter { shouldPoll(it.pid) }

    private fun shouldPoll(pid: Int): Boolean =
        (dashboardVisible && pid !in _state.value.hiddenPids) || pid in recordedPids

    private fun ensurePolling() {
        val session = session ?: return
        if (pollJob?.isActive == true) return
        if (_state.value.dashboardPids.isEmpty()) return

        _state.update { it.copy(carGone = false) }
        pollJob = scope.launch {
            // Not the trip's: the Live tab also polls without one, and maybe other values.
            val silence = CarSilence()
            val carTileReader = LiveSignalReader(SystemClock::elapsedRealtime) { session.readSignals(it) }
            // Read by an earlier run of this loop, maybe long ago: not what the car says now.
            _state.update { it.copy(live = emptyMap()) }
            try {
                while (isActive) {
                    // Re-read every round so showing/hiding a value takes effect immediately.
                    val pids = pidsToPoll()
                    if (pids.isEmpty()) {
                        // A trip whose values all went with another car's definitions must end too.
                        recordRound(emptyMap(), modulesAnswered = false, row = null)
                        delay(250.milliseconds)
                        continue
                    }
                    val roundStart = SystemClock.elapsedRealtime()
                    val round = HashMap<Int, String?>(pids.size)
                    // The battery voltage is an AT command answered by the adapter: it doesn't take a
                    // place in a CAN request, so it is read on its own.
                    val (carTiles, standard) = pids.partition { it.signal != null }
                    val (fromAdapter, fromEcu) = standard.partition { it.fromAdapter }
                    for (group in fromEcu.chunked(PIDS_PER_READ) + listOf(fromAdapter).filter { it.isNotEmpty() }) {
                        // The user may hide a value while a round is running.
                        val wanted = group.filter { shouldPoll(it.pid) }
                        if (wanted.isEmpty()) continue
                        // A value missing from the result got NO DATA or a garbled reply: show a placeholder.
                        val values: Map<Int, PidValue> = if (wanted.first().fromAdapter) {
                            readBatteryVoltage(session)
                        } else {
                            session.readPidsOrNone(wanted.map { it.pid })
                        }
                        ensureActive() // or this is from before a reconnection, maybe from another car
                        val now = SystemClock.elapsedRealtime()
                        // …or during the read itself (both run on the main thread, so this check is reliable).
                        val shown = wanted.filter { shouldPoll(it.pid) }
                        _state.update { state ->
                            var live = state.live
                            var history = state.history
                            for (pid in shown) {
                                val value = values[pid.pid]
                                val afterGap = state.live[pid.pid]?.available != true
                                live = live + (pid.pid to (value?.let(::liveReading) ?: LiveReading("—", "", available = false)))
                                value?.value?.let { history = history.withSample(pid.pid, Sample(now, asShown(value.text, it), afterGap)) }
                            }
                            state.copy(live = live, history = history)
                        }
                        // The CSV gets the plain number (seconds for the run time, not hh:mm:ss).
                        for (pid in shown) round[pid.pid] = values[pid.pid]?.text
                    }
                    val carTileRound = carTileReader.next(
                        carTiles.mapNotNull { it.signal },
                        withStandard = fromEcu.isNotEmpty(),
                        carSilent = fromEcu.isNotEmpty() && fromEcu.none { round[it.pid] != null },
                    )
                    ensureActive()
                    val row = round + showCarTiles(carTiles, carTileRound)
                    var modulesAnswered = carTileRound.carAnswered
                    if (modulesAnswered == false && fromEcu.isEmpty()) {
                        // Only the car's own modules are asked: ask the engine too before taking the car for parked.
                        modulesAnswered = carAnswersStandardPid(session)
                    }
                    val presence = silence.onRound(round, SystemClock.elapsedRealtime(), pids.map { it.pid }.toSet(), modulesAnswered)
                    if (standard.isEmpty() && carTileRound.justRead.isEmpty()) {
                        // Nothing new to show or to write down.
                        recordRound(round, modulesAnswered, row = null)
                        _state.update { it.copy(roundMs = null, carGone = presence == CarPresence.Gone) }
                        delay(250.milliseconds)
                        continue
                    }
                    recordRound(round, modulesAnswered, row)
                    val roundEnd = SystemClock.elapsedRealtime()
                    val carGone = presence == CarPresence.Gone
                    // How often the standard values refresh; the car's own ones each have their time.
                    val roundMs = (roundEnd - roundStart).takeIf { standard.isNotEmpty() }
                    _state.update { it.copy(roundMs = roundMs, carGone = carGone) }
                }
            } catch (_: ConnectionLostException) {
                onConnectionLost(session)
            }
        }
    }

    /** Empty if the adapter didn't give a voltage this time; only a lost connection is thrown. */
    private suspend fun readBatteryVoltage(session: ObdClient): Map<Int, PidValue> {
        val volts = try {
            session.readBatteryVoltage()
        } catch (e: ConnectionLostException) {
            throw e
        } catch (_: ObdException) {
            null
        }
        return volts?.let { mapOf(BATTERY_VOLTAGE to batteryVoltageValue(it)) }.orEmpty()
    }

    /**
     * Shows what [round] has for [polled], and returns it for the trip. Not for a value taken off, or whose
     * definition changed, while it was read.
     */
    private fun showCarTiles(polled: List<LivePid>, round: LiveSignalRound): Map<Int, String?> {
        val now = SystemClock.elapsedRealtime()
        val current = _state.value.dashboardPids.associateBy { it.pid }
        val shown = polled.filter { shouldPoll(it.pid) && current[it.pid]?.signal == it.signal }
        _state.update { state ->
            var live = state.live
            var history = state.history
            for (tile in shown) {
                val reading = round.readings[tile.pid] ?: continue // not asked yet
                val afterGap = state.live[tile.pid]?.available != true
                live = live + (tile.pid to (reading.text?.let { LiveReading(it, tile.unit) } ?: LiveReading("—", "", available = false)))
                val number = reading.number?.takeIf { tile.pid in round.justRead } ?: continue
                history = history.withSample(tile.pid, Sample(now, asShown(reading.text, number), afterGap))
            }
            state.copy(live = live, history = history)
        }
        return shown.associate { it.pid to round.readings[it.pid]?.text }
    }

    /** Whether the engine ECU answers a standard request; only a lost connection is thrown. */
    private suspend fun carAnswersStandardPid(session: ObdClient): Boolean {
        val pid = _state.value.dashboardPids.firstOrNull { it.signal == null && !it.fromAdapter } ?: return false
        return session.readPidsOrNone(listOf(pid.pid)).isNotEmpty()
    }

    private fun cancelPolling() {
        pollJob?.cancel()
        pollJob = null
    }

    // ---- Trip recording ----

    private var recordingStartedAt = 0L
    private var startingRecording = false

    /** Call from a user action (the foreground service can only be started from the foreground). */
    fun startRecording() {
        if (recorder != null || startingRecording) return
        val started = session
        if (started == null) {
            // The connection dropped as the user tapped.
            _state.update { it.copy(tripMessage = tripNotStarted(uiText(R.string.msg_reason_connection_lost))) }
            return
        }
        // The trip records what is on screen when it starts.
        val pids = _state.value.visiblePids
        if (pids.isEmpty()) return
        startingRecording = true

        scope.launch {
            var file: File? = null
            try {
                file = withContext(Dispatchers.IO) { tripStore.newTripFile() }
                val newRecorder = withContext(Dispatchers.IO) { TripRecorder(file, TripCsv.columnsFor(pids)) }
                if (session !== started) { // the connection dropped meanwhile; the next one may be to another car
                    newRecorder.close()
                    throw IOException()
                }
                recorder = newRecorder
                recordedPids = pids.map { it.pid }.toSet()
                carSilence = CarSilence()
                recordingStartedAt = SystemClock.elapsedRealtime()
                _state.update {
                    it.copy(recording = RecordingState(file.name, recordingStartedAt, rows = 0))
                }
                // Keeps recording with the screen off or another app in front.
                TripRecordingService.start(app)
                ensurePolling()
            } catch (e: IOException) {
                // Or a trip without a row would be listed.
                file?.let { empty -> withContext(Dispatchers.IO) { tripStore.delete(empty) } }
                val reason = if (session !== started) uiText(R.string.msg_reason_connection_lost) else saveFailureReason(e)
                _state.update { it.copy(tripMessage = tripNotStarted(reason)) }
            } finally {
                startingRecording = false
            }
        }
    }

    private fun tripNotStarted(reason: UiText) = uiText(R.string.msg_trip_start_failed, reason)

    fun stopRecording() {
        finishRecording()
    }

    /** [values] and [modulesAnswered] say whether the car answers; [row] is written if it does, unless it has nothing new. */
    private suspend fun recordRound(values: Map<Int, String?>, modulesAnswered: Boolean?, row: Map<Int, String?>?) {
        val active = recorder ?: return
        val silence = carSilence ?: return
        val now = SystemClock.elapsedRealtime()
        when (silence.onRound(values, now, recordedPids, modulesAnswered)) {
            CarPresence.Answering -> Unit
            CarPresence.Silent -> {
                _state.update { state -> state.copy(recording = state.recording?.copy(waitingForCar = true)) }
                return
            }
            CarPresence.Gone -> {
                finishRecording(problem = uiPlural(R.plurals.msg_trip_car_silent, CAR_SILENCE_LIMIT.inWholeMinutes.toInt()))
                return
            }
        }
        val elapsed = now - recordingStartedAt
        try {
            if (row != null) withContext(Dispatchers.IO) { active.writeRow(OffsetDateTime.now(), elapsed, row) }
        } catch (e: IOException) {
            finishRecording(problem = uiText(R.string.msg_trip_write_failed, saveFailureReason(e)))
            return
        }
        _state.update { state -> state.copy(recording = state.recording?.copy(rows = active.rows, waitingForCar = false)) }
    }

    /** [problem] is set when the recording ended on its own; the driver gets a notification. */
    private fun finishRecording(problem: UiText? = null) {
        val active = recorder ?: return
        recorder = null
        recordedPids = emptySet()
        carSilence = null
        // Maybe from the polling coroutine itself, which then ends after the current round.
        if (!dashboardVisible) cancelPolling()
        active.close()
        TripRecordingService.stop(app)
        if (problem != null) {
            val text = UiText.Joined(listOf(problem, uiPlural(R.plurals.msg_trip_rows_saved, active.rows)))
            TripRecordingService.notifyStopped(app, text.resolve(app.resources))
        }
        _state.update { it.copy(recording = null, tripMessage = problem ?: it.tripMessage) }
        refreshCarTiles() // some may only have stayed for the trip
        refreshTrips()
        // Recording was the only reason to stay connected (the app was closed meanwhile).
        if (attachedUis == 0) disconnect()
    }

    // ---- Saved trips ----

    fun refreshTrips() {
        tripLister.refresh()
    }

    fun deleteTrip(trip: TripSummary) {
        scope.launch {
            withContext(Dispatchers.IO) { tripStore.delete(trip.file) }
            refreshTrips()
        }
    }

    /**
     * Copies a trip to a document the user picked with the system "Save as" dialog. Takes its file, not its
     * [TripSummary]: Android may have ended the app behind the dialog, and the trips aren't listed yet then.
     */
    fun exportTrip(trip: File, destination: Uri) {
        scope.launch {
            val message = try {
                withContext(Dispatchers.IO) {
                    writeDocument({ mode -> app.contentResolver.openOutputStream(destination, mode) }) { out ->
                        trip.inputStream().use { it.copyTo(out) }
                    }
                }
                uiText(R.string.msg_trip_saved)
            } catch (e: IOException) {
                uiText(R.string.msg_trip_save_failed, saveFailureReason(e))
            }
            _state.update { it.copy(tripMessage = message) }
        }
    }

    fun consumeTripMessage() {
        _state.update { it.copy(tripMessage = null) }
    }

    // ---- Session log (adapter traffic) and diagnostics ----

    /** Saves the current or last connection's adapter traffic, VIN masked, to a document the user picked. */
    fun exportSessionLog(destination: Uri) {
        val attempt = attempt
        val recorder = attempt?.recorder
        if (recorder == null) {
            // Only kept in memory: gone if Android ended the app behind the "Save as" dialog.
            _state.update { it.copy(sessionLogMessage = uiText(R.string.msg_session_log_gone)) }
            return
        }
        scope.launch {
            val message = try {
                val text = maskedSessionLog(attempt, recorder)
                withContext(Dispatchers.IO) {
                    writeDocument({ mode -> app.contentResolver.openOutputStream(destination, mode) }) { it.write(text.toByteArray()) }
                }
                uiText(R.string.msg_session_log_saved)
            } catch (e: IOException) {
                uiText(R.string.msg_session_log_save_failed, saveFailureReason(e))
            }
            _state.update { it.copy(sessionLogMessage = message) }
        }
    }

    /** Writes the session log, VIN masked, where the share sheet can read it; see [UiState.diagnosticsLog]. */
    fun prepareDiagnosticsLog() {
        val attempt = attempt ?: return
        val recorder = attempt.recorder ?: return
        scope.launch {
            try {
                val text = maskedSessionLog(attempt, recorder)
                val file = withContext(Dispatchers.IO) {
                    // Only the latest one: it is only needed until the receiving app has read it.
                    val dir = File(app.cacheDir, "diagnostics")
                    dir.deleteRecursively()
                    if (!dir.mkdirs()) throw IOException("Can't create $dir")
                    File(dir, sessionLogFileName(LocalDateTime.now())).apply { writeText(text) }
                }
                _state.update { it.copy(diagnosticsLog = file) }
            } catch (e: IOException) {
                _state.update { it.copy(sessionLogMessage = uiText(R.string.msg_session_log_prepare_failed, e.message.orEmpty())) }
            }
        }
    }

    fun consumeDiagnosticsLog() {
        _state.update { it.copy(diagnosticsLog = null) }
    }

    fun consumeSessionLogMessage() {
        _state.update { it.copy(sessionLogMessage = null) }
    }

    private suspend fun maskedSessionLog(attempt: ConnectionAttempt, recorder: RecordingTransport): String {
        val transcript = recorder.transcript()
        // Masking the VIN scans every reply: up to a few MB of text.
        return withContext(Dispatchers.Default) { sessionLogText(transcript, sessionLogInfo(attempt), recorder.isTruncated) }
    }

    private fun sessionLogInfo(attempt: ConnectionAttempt) = SessionLogInfo(
        appVersion = appVersion(),
        phone = "${Build.MANUFACTURER} ${Build.MODEL}",
        android = Build.VERSION.RELEASE,
        adapter = attempt.adapter,
        link = attempt.link,
        date = attempt.date,
    )

    /** Refreshes what the Connect screen offers to save and report after [attempt] changed. */
    private fun publishAttempt() {
        val attempt = attempt
        _state.update {
            it.copy(
                sessionLogAvailable = attempt?.recorder != null,
                diagnostics = attempt?.let { a -> DiagnosticsReport(sessionLogInfo(a), a.outcome, hasLog = a.recorder != null) },
            )
        }
    }

    private fun appVersion(): String = app.packageManager.getPackageInfo(app.packageName, 0).versionName ?: "unknown"

    // ---- Diagnostics: fault codes, freeze frame, readiness ----

    fun readTroubleCodes() {
        launchDtcAction { session ->
            try {
                session.readDiagnostics(message = null)
            } catch (e: ObdException) {
                // Without the codes read before: under this message, they could pass for the car's answer.
                DtcState(message = session.awakeMessage(e) ?: throw e)
            }
        }
    }

    /** Asks the user to confirm [clearTroubleCodes]. */
    fun askToClearCodes() {
        if (session != null) _state.update { it.copy(confirming = PendingWrite.ClearCodes) }
    }

    /** The user doesn't want what [UiState.confirming] asks about. */
    fun cancelWrite() {
        _state.update { it.copy(confirming = null) }
    }

    /**
     * Only after [askToClearCodes] on the same connection. Returns false if nothing was started, e.g. because the
     * connection has just dropped.
     */
    fun clearTroubleCodes(): Boolean {
        if (_state.value.confirming != PendingWrite.ClearCodes) return false
        val started = launchDtcAction { session ->
            session.clearDiagnostics(onClear = whileSameCar(::onCleared), onConnectionLost = { onConnectionLost(session) })
        }
        if (started) cancelWrite()
        return started
    }

    private fun launchDtcAction(action: suspend (ObdClient) -> DtcState): Boolean {
        val session = session ?: return false
        if (_state.value.dtc.loading) return false
        val clearBefore = lastTypedClear
        val showDtc = whileSameCar<DtcState> { dtc -> _state.update { it.copy(dtc = dtc) } }
        scope.launch {
            _state.update { it.copy(dtc = it.dtc.copy(loading = true, message = null)) }
            val result = try {
                action(session)
            } catch (e: CancellationException) {
                throw e
            } catch (_: ConnectionLostException) {
                onConnectionLost(session)
                DtcState(message = uiText(R.string.msg_connection_lost))
            } catch (_: NoDataException) {
                // Without the codes read before: under this message, they could pass for the car's answer.
                DtcState(message = uiText(R.string.msg_car_silent))
            } catch (e: ObdException) {
                _state.value.dtc.copy(loading = false, message = requestFailedMessage(e, R.string.msg_car_refused_the_request))
            }
            // Codes cleared from the Console during the read may be in it. The Codes tab's own clear comes before its read.
            showDtc(result.after(lastTypedClear?.takeIf { clear -> clear !== clearBefore && clear.typed }))
        }
        return true
    }

    // ---- Detailed self-test results (mode 06) ----

    private val monitorTests = MonitorTestsReader(
        scope,
        onConnectionLost = ::onConnectionLost,
        update = { change -> _state.update { it.copy(monitorTests = it.monitorTests.change()) } },
    )

    fun readMonitorTests() {
        // Not while the codes are being cleared: the results would be from before.
        if (_state.value.dtc.loading) return
        monitorTests.read(session ?: return)
    }

    fun stopMonitorTests() {
        monitorTests.stop()
    }

    // ---- Modules ----

    /** Looks for the car's modules at the [moduleCandidates] and reads each one. Reading only. */
    fun scanModules() {
        val session = session ?: return
        if (moduleScanJob?.isActive == true) return
        val (candidates, forAnotherBus) = moduleCandidates(session.obdModules, _state.value.modules, session::canReach)
        if (candidates.isEmpty()) {
            updateModules { copy(results = null, unanswered = emptyList(), message = nothingToScanMessage(session::canReach)) }
            return
        }
        val clearBefore = lastTypedClear
        val updateModules = whileSameCar<ModulesState.() -> ModulesState>(this::updateModules)
        moduleScanJob = scope.launch {
            updateModules {
                copy(
                    scanning = true,
                    checked = 0,
                    total = candidates.size,
                    results = null,
                    unanswered = emptyList(),
                    message = null,
                )
            }
            try {
                val report = session.scanModulesWithReport(candidates) { checked, total ->
                    updateModules { copy(checked = checked, total = total) }
                }
                updateModules {
                    copy(results = report.found, unanswered = report.unanswered, message = moduleScanMessage(report, forAnotherBus))
                        .after(lastTypedClear.takeIf { it !== clearBefore })
                }
            } catch (e: CancellationException) {
                updateModules { copy(message = uiText(R.string.msg_scan_stopped)) }
                throw e
            } catch (_: ConnectionLostException) {
                onConnectionLost(session)
                updateModules { copy(message = uiText(R.string.msg_connection_lost)) }
            } catch (_: IllegalStateException) {
                // ObdClient.module needs CAN.
                updateModules {
                    copy(message = uiText(R.string.msg_module_scan_needs_can))
                }
            } catch (e: ObdException) {
                updateModules {
                    copy(message = moduleRequestFailedMessage(e, R.string.msg_adapter_refused_module_command))
                }
            } finally {
                updateModules { copy(scanning = false) }
            }
        }
    }

    fun stopModuleScan() {
        moduleScanJob?.cancel()
    }

    fun addModuleAddress(address: ModuleAddress) {
        val addresses = _state.value.modules.userAddresses
        if (address in addresses) return
        modulePrefs.addresses = addresses + address
        updateModules { copy(userAddresses = addresses + address) }
    }

    fun removeModuleAddress(address: ModuleAddress) {
        val addresses = _state.value.modules.userAddresses - address
        modulePrefs.addresses = addresses
        updateModules { copy(userAddresses = addresses) }
    }

    private fun updateModules(change: ModulesState.() -> ModulesState) {
        _state.update { it.copy(modules = it.modules.change()) }
    }

    // ---- Car data (OBDb signal sets, downloaded on demand) ----

    /** Loads the list of OBDb cars for the car picker: from storage when recent, else from GitHub. */
    fun loadVehicles(refresh: Boolean = false) {
        val current = _state.value.carData
        if (current.loadingVehicles || (current.vehicles != null && !refresh)) return
        updateCarData { copy(loadingVehicles = true, vehiclesMessage = null) }
        scope.launch {
            try {
                val vehicles = withContext(Dispatchers.IO) { obdb.vehicles(refresh) }
                updateCarData { copy(vehicles = vehicles) }
            } catch (e: IOException) {
                updateCarData { copy(vehiclesMessage = downloadErrorMessage(e, vehicle = null)) }
            } finally {
                updateCarData { copy(loadingVehicles = false) }
            }
        }
    }

    /** The user picked their car: its definitions are downloaded now, unless they already were. */
    fun chooseVehicle(vehicle: ObdbVehicle) {
        if (vehicle == _state.value.carData.vehicle) return
        carDataRead.abandon()
        definitionsDownload.abandon()
        carDataPrefs.vehicle = vehicle
        updateCarData { withVehicle(vehicle) }
        loadCachedSignalSet(vehicle, downloadIfMissing = true)
    }

    /** Downloads the chosen car's definitions again, for corrections and new values in the OBDb. */
    fun updateSignalSet() {
        val vehicle = _state.value.carData.vehicle ?: return
        downloadSignalSet(vehicle)
    }

    fun setModelYear(year: Int?) {
        carDataPrefs.modelYear = year
        updateCarData { copy(modelYear = year, modelYearFromVin = false) }
    }

    fun setIncludeUnverified(include: Boolean) {
        carDataPrefs.includeUnverified = include
        updateCarData { copy(includeUnverified = include) }
    }

    private fun loadCachedSignalSet(vehicle: ObdbVehicle, downloadIfMissing: Boolean = false) {
        scope.launch {
            val cached = try {
                withContext(Dispatchers.IO) {
                    obdb.cachedSignalSet(vehicle)?.let { SignalSet.parse(it) to obdb.downloadedAt(vehicle) }
                }
            } catch (_: IllegalArgumentException) {
                null // written by an older version that read it differently: download it again
            } catch (_: IOException) {
                null
            }
            if (_state.value.carData.vehicle != vehicle) return@launch
            when {
                cached != null -> updateCarData { copy(signalSet = cached.first, downloadedAt = cached.second) }
                downloadIfMissing -> downloadSignalSet(vehicle)
            }
        }
    }

    private fun downloadSignalSet(vehicle: ObdbVehicle) {
        definitionsDownload.start { update -> obdb.downloadDefinitions(vehicle, update = update) }
    }

    fun setCategoryIncluded(category: String, included: Boolean) {
        updateCarData {
            copy(excludedCategories = if (included) excludedCategories - category else excludedCategories + category)
        }
    }

    /** Reads every value the chosen car's definitions describe, in the categories not excluded. Reading only. */
    fun readCarValues() {
        val session = session ?: return
        val current = _state.value.carData
        val set = current.signalSet ?: return
        val categories = readableCategories(set, current.modelYear, current.includeUnverified).keys - current.excludedCategories
        val (commands, forAnotherBus) = readableCommands(set, current.modelYear, current.includeUnverified, categories)
            .partition { command -> command.address?.let(session::canReach) == true }
        if (commands.isEmpty()) {
            if (forAnotherBus.isNotEmpty()) {
                updateCarData { copy(values = emptyList(), message = uiText(R.string.msg_definitions_need_can)) }
            }
            return
        }
        val memory = carDataMemory
        // Not the function of that name: this one stops working once another car is chosen.
        carDataRead.start { updateCarData ->
            updateCarData { copy(reading = true, done = 0, total = commands.size, values = emptyList(), message = null) }
            try {
                val summary = readCarData(
                    session,
                    commands,
                    memory,
                    onProgress = { done, total -> updateCarData { copy(done = done, total = total) } },
                    onValues = { read -> updateCarData { copy(values = values + read) } },
                )
                updateCarData { copy(message = carDataSummaryText(summary.copy(forAnotherBus = forAnotherBus.size), values.size)) }
            } catch (e: CancellationException) {
                updateCarData { copy(message = uiText(R.string.msg_reading_stopped)) }
                throw e
            } catch (_: ConnectionLostException) {
                onConnectionLost(session)
                updateCarData { copy(message = uiText(R.string.msg_connection_lost)) }
            } catch (_: IllegalStateException) {
                updateCarData {
                    copy(message = uiText(R.string.msg_definitions_need_can))
                }
            } catch (e: ObdException) {
                updateCarData {
                    copy(message = moduleRequestFailedMessage(e, R.string.msg_adapter_refused_module_command))
                }
            } finally {
                updateCarData { copy(reading = false) }
            }
        }
    }

    fun stopCarData() {
        carDataRead.cancel()
    }

    private fun updateCarData(change: CarDataState.() -> CarDataState) {
        val before = _state.value.carData
        _state.update { it.copy(carData = it.carData.change()) }
        val after = _state.value.carData
        val sameTiles = after.vehicle == before.vehicle && after.signalSet === before.signalSet &&
            after.modelYear == before.modelYear && after.includeUnverified == before.includeUnverified
        if (!sameTiles) refreshCarTiles()
    }

    // ---- Car data on the Live tab ----

    /**
     * The values the user put on the Live tab for the chosen car, as its definitions and model year allow. Those that
     * a trip records stay as they are until it ends, whatever becomes of the choice: its column would stay empty.
     */
    private fun carTiles(): List<LivePid> {
        val chosen = readablePins(livePins()).map(::LivePid)
        val recorded = _state.value.dashboardPids.filter { it.signal != null && it.pid in recordedPids }
        if (recorded.isEmpty()) return chosen
        // Keys are given in the order of the pins.
        return (recorded + chosen.filter { tile -> recorded.none { it.pid == tile.pid } }).sortedBy { it.pid }
    }

    /** The chosen car's pins, each with the request it is read with now. */
    private fun livePins(): List<LivePin> {
        val pins = _state.value.carData.vehicle?.let(livePinPrefs::pins).orEmpty()
        return pins.readWith(readablePins(pins))
    }

    private fun readablePins(pins: List<LivePin>): List<LiveSignal> {
        val carData = _state.value.carData
        return liveSignals(pins, carData.signalSet, carData.modelYear, carData.includeUnverified)
    }

    /** Puts [carTiles] on the dashboard in place of those there, without what was read for others. */
    private fun refreshCarTiles() {
        val tiles = carTiles()
        val onLive = livePins().map { it.signal }.toSet()
        _state.update { state ->
            val (old, standard) = state.dashboardPids.partition { it.signal != null }
            val gone = old.filter { tile -> tiles.none { it.signal == tile.signal } }.map { it.pid }.toSet()
            state.copy(
                dashboardPids = inUserOrder(standard + tiles),
                live = state.live - gone,
                history = state.history - gone,
                carData = state.carData.copy(onLive = onLive),
            )
        }
        if (dashboardVisible || recorder != null) ensurePolling()
    }

    /** Puts the chosen car's value [signal] on the Live tab, or takes it off. */
    fun setCarValueOnLive(signal: SignalRef, onLive: Boolean): LivePinResult {
        val vehicle = _state.value.carData.vehicle ?: return LivePinResult.Done
        val pins = livePins()
        val pin = pins.firstOrNull { it.signal.standsFor(signal) }
        if (pin == null && !onLive) {
            // Not this car's any more, but its tile may have stayed for the trip.
            val recorded = _state.value.dashboardPids.any { it.signal?.ref == signal && it.pid in recordedPids }
            return if (recorded) LivePinResult.Recorded else LivePinResult.Done
        }
        if (pin != null && onLive) return LivePinResult.Done
        if (pin == null) {
            val shown = carTiles().map { it.pid }.toSet()
            val added = withPin(pins, LivePin(livePinPrefs.newKey(), signal), shown) ?: return LivePinResult.TooMany
            livePinPrefs.setPins(vehicle, added)
        } else {
            if (pin.key in recordedPids) return LivePinResult.Recorded
            livePinPrefs.setPins(vehicle, pins - pin)
            prefs.pidOrder -= pin.key
            prefs.hiddenPids -= pin.key
            _state.update { it.copy(hiddenPids = it.hiddenPids - pin.key) }
        }
        refreshCarTiles()
        return LivePinResult.Done
    }

    // ---- Used-car check ----

    /**
     * Reads what a buyer should know (fault codes, self-tests, when the codes were cleared, the other
     * modules) and assesses it. Reading only: nothing is cleared.
     */
    fun runUsedCarCheck() {
        val session = session ?: return
        if (checkJob?.isActive == true) return
        val (candidates, forAnotherBus, added) = moduleCandidates(session.obdModules, _state.value.modules, session::canReach)
        val clearBefore = lastTypedClear
        val updateCheck = whileSameCar<CheckState.() -> CheckState>(this::updateCheck)
        val vin = (_state.value.connection as? ConnectionState.Connected)?.info?.vin
        checkJob = scope.launch {
            updateCheck { CheckState(running = true, step = uiText(R.string.msg_check_step_codes), vin = vin) }
            try {
                val codes = try {
                    session.readTroubleCodes()
                } catch (e: ObdException) {
                    val message = session.awakeMessage(e) ?: throw e
                    updateCheck { copy(message = message) }
                    return@launch
                }
                updateCheck { copy(step = uiText(R.string.msg_check_step_self_tests)) }
                val readiness = session.readReadiness()
                val counters = session.readCounters(readiness)
                val detailedTests = session.readDetailedTests { done, total ->
                    updateCheck { copy(step = uiText(R.string.detailed_tests_check_step, done, total)) }
                }
                var moduleScanProblem = if (candidates.isEmpty()) nothingToScanMessage(session::canReach) else null
                val moduleScan = try {
                    session.scanModulesWithReport(candidates) { checked, total ->
                        updateCheck { copy(step = uiText(R.string.msg_check_step_modules, checked.coerceAtLeast(1), total)) }
                    }
                } catch (e: CancellationException) {
                    throw e // It is an IllegalStateException too.
                } catch (_: IllegalStateException) {
                    moduleScanProblem = uiText(R.string.msg_check_module_scan_needs_can)
                    null
                } catch (e: ObdException) {
                    if (e is ConnectionLostException) throw e
                    moduleScanProblem = moduleRequestFailedMessage(e, R.string.msg_check_adapter_refused_module_command)
                    null
                }
                val readings = UsedCarReadings(
                    codes = codes,
                    readiness = readiness,
                    kmWithMilOn = counters[KM_WITH_MIL_ON_PID],
                    minutesSinceClear = counters[MINUTES_SINCE_CLEAR_PID],
                    kmReadAlone = counters[KM_SINCE_CLEAR_PID],
                    warmUpsReadAlone = counters[WARM_UPS_SINCE_CLEAR_PID],
                    supportedPids = session.supportedPids,
                    modules = moduleScan?.found?.takeIf { candidates.isNotEmpty() },
                    uncheckedModules = moduleScan?.unanswered.orEmpty().filter { it.notChecked },
                    addedAddresses = added,
                    otherBusAddresses = forAnotherBus,
                    moduleScanProblem = moduleScanProblem,
                    detailedTests = detailedTests,
                    engine = engineAddress(session.obdModules),
                )
                val distanceUnit = _state.value.settings.units.distance
                updateCheck {
                    copy(result = UsedCarCheck(readings, LocalDateTime.now(), distanceUnit))
                        .after(lastTypedClear.takeIf { it !== clearBefore })
                }
            } catch (e: CancellationException) {
                updateCheck { copy(message = uiText(R.string.msg_check_stopped)) }
                throw e
            } catch (_: ConnectionLostException) {
                onConnectionLost(session)
                updateCheck { copy(message = uiText(R.string.msg_connection_lost)) }
            } catch (_: NoDataException) {
                updateCheck { copy(message = uiText(R.string.msg_car_silent)) }
            } catch (e: ObdException) {
                updateCheck { copy(message = requestFailedMessage(e, R.string.msg_car_refused_a_request)) }
            } finally {
                updateCheck { copy(running = false, step = null) }
            }
        }
    }

    fun stopUsedCarCheck() {
        checkJob?.cancel()
    }

    /** The finished check as text for the share sheet, in the app's language; null if there is none. */
    fun usedCarReport(): String? =
        _state.value.check.result?.let { usedCarReportText(it, appVersion(), ResourceStrings(app.resources), _state.value.settings.units) }

    private fun updateCheck(change: CheckState.() -> CheckState) {
        _state.update { it.copy(check = it.check.change()) }
    }

    // ---- Console ----

    /** The latest clear of fault codes, from here or the Codes tab, that may have worked: for the reads running meanwhile. */
    private var lastTypedClear: TypedClear? = null

    /** Results read before [clear] no longer describe the car. */
    private fun onCleared(clear: TypedClear) {
        lastTypedClear = clear
        _state.update { it.after(clear) }
        monitorTests.forget(clear)
    }

    /** The settings typed on the Console, on which it depends where its requests go. */
    private var consoleSettings = ConsoleSettings()

    /**
     * Sends a command typed on the Console tab. One that changes the car (`04` clears the fault codes)
     * is only sent once the user [confirmed] it, on the connection where [UiState.confirming] asked about it.
     */
    fun sendRaw(text: String, confirmed: Boolean): SendResult {
        val session = session ?: return SendResult.NotSent
        val command = text.trim().uppercase()
        if (command.isEmpty() || _state.value.consoleBusy) return SendResult.NotSent
        val settings = consoleSettings
        if (settings.holdsBack(command)) {
            val notice = uiText(R.string.msg_console_held_back, ltr(command), settings.lost.list())
            consoleSettings = settings.copy(lost = emptyMap()) // the user knows now
            val text = settings.destination(command)?.let { UiText.Joined(listOf(notice, it)) } ?: notice
            appendConsole(ConsoleLine(text, ConsoleLine.Kind.Error))
            return SendResult.HeldBack
        }
        val asked = _state.value.confirming as? PendingWrite.Typed
        if (session.mayChangeCar(command) && !(confirmed && asked?.command == command)) {
            val question = PendingWrite.Typed(command, settings.destination(command), known = !session.isUnknown(command))
            _state.update { it.copy(confirming = question) }
            return SendResult.NeedsConfirmation
        }
        cancelWrite()

        val askedCar = car
        scope.launch {
            appendConsole(ConsoleLine(rawText("> $command"), ConsoleLine.Kind.Sent), busy = true)
            val result = session.sendTyped(command, onConnectionLost = { onConnectionLost(session) })
            consoleSettings = if (session === this@CarScanner.session) {
                consoleSettings.after(command, result.reply)
            } else {
                consoleSettings.connectionLost(sending = command)
            }
            if (car !== askedCar) return@launch // see whileSameCar
            result.clear?.let(::onCleared)
            appendConsole(result.line, busy = false)
        }
        return SendResult.Sent
    }

    private fun appendConsole(line: ConsoleLine, busy: Boolean = _state.value.consoleBusy) {
        _state.update { it.copy(console = (it.console + line).takeLast(500), consoleBusy = busy) }
    }

    /**
     * The adapter's settings are gone with the connection, and so is what the user was asked to confirm: the
     * next connection may be to another car. Says so, as neither may end unnoticed.
     */
    private fun endWhatWasTyped() {
        when (val asked = _state.value.confirming) {
            null -> Unit
            PendingWrite.ClearCodes ->
                _state.update { it.copy(dtc = it.dtc.copy(message = uiText(R.string.msg_codes_clear_not_confirmed))) }
            is PendingWrite.Typed ->
                appendConsole(ConsoleLine(uiText(R.string.msg_console_not_confirmed, ltr(asked.command)), ConsoleLine.Kind.Error))
        }
        cancelWrite()
        if (consoleSettings.applied.isNotEmpty()) {
            val text = uiText(R.string.msg_console_settings_lost, consoleSettings.applied.list())
            appendConsole(ConsoleLine(text, ConsoleLine.Kind.Error))
        }
        consoleSettings = consoleSettings.connectionLost()
    }

    // ---- Helpers ----

    /**
     * [lost] failed with [ConnectionLostException]: tries to get the connection back. Polling resumes
     * afterwards and a trip being recorded continues in the same file; rows are missing for the gap. Unless the
     * adapter is in another car by then: the trip ends, and it is as if the user had connected to that car.
     */
    private fun onConnectionLost(lost: ObdClient) {
        // Several requests may fail at once, and one from before a reconnection may fail late.
        if (lost !== session) return
        val link = link ?: return
        val car = car ?: return
        val name = deviceName
        attempt?.let { a ->
            (a.outcome as? SessionOutcome.Connected)?.let { a.outcome = it.copy(lost = true) }
        }
        publishAttempt()
        session = null
        endWhatWasTyped()
        cancelPolling()
        _state.update { state ->
            state.copy(
                connection = ConnectionState.Reconnecting(name, uiText(R.string.msg_connection_lost)),
                // Values from before the drop would look current.
                live = state.live.mapValues { LiveReading("—", "", available = false) },
                roundMs = null,
            )
        }
        reconnectJob = scope.launch {
            try {
                lateinit var found: RecognisedCar
                // Before anything else is asked: no value of another car may get into the trip.
                val reconnected = link.reconnect(
                    RECONNECT_POLICY,
                    check = { found = car.recognise(it.info) { it.client.readVins() } },
                ) { progress -> setConnection(ConnectionState.Reconnecting(name, reconnectStep(progress))) }
                val restored = LinkSession(reconnected.client, found.info)
                val otherCar = found.same == SameCar.No
                val tripEnded = otherCar && recorder != null
                if (tripEnded) {
                    finishRecording(problem = uiText(R.string.msg_trip_other_car))
                    ensureActive() // it disconnects if only the trip kept the connection
                }
                // A report describes the connection in use; the drop stays visible in the session log.
                attempt?.outcome = SessionOutcome.Connected(
                    restored.info.adapterVersion,
                    restored.info.protocol,
                    identity = _state.value.adapter,
                )
                publishAttempt()
                if (otherCar) {
                    startNewCar(restored, demoAddresses = emptyList(), otherCarNotice(tripEnded, _state.value.carData.vehicle != null))
                } else {
                    session = restored.client
                    carSilence?.onReconnected()
                    _state.update {
                        it.copy(
                            connection = ConnectionState.Connected(name, restored.info),
                            carNotice = if (found.same == SameCar.Unsure) maybeOtherCarNotice() else it.carNotice,
                            dashboardPids = supportedDashboardPids(restored),
                        )
                    }
                }
                if (dashboardVisible || recorder != null) ensurePolling()
            } catch (e: ReconnectFailedException) {
                closeLink(link)
                setConnection(ConnectionState.Failed(reconnectFailedMessage(name, e)))
                finishRecording(problem = uiText(R.string.msg_trip_connection_not_restored))
            }
        }
    }

    private fun reconnectStep(progress: ReconnectProgress): UiText = when (progress) {
        is ReconnectProgress.Waiting -> {
            val seconds = progress.delay.inWholeSeconds.coerceAtLeast(1)
            val previous = progress.lastError?.let {
                uiText(R.string.msg_reconnect_attempt_failed, progress.attempt - 1, shortReason(it))
            }
            UiText.Joined(listOf(previous ?: uiText(R.string.msg_connection_lost), uiText(R.string.msg_reconnect_waiting, seconds)))
        }
        is ReconnectProgress.Trying -> uiText(R.string.msg_reconnect_trying, progress.attempt, connectStepText(progress.step))
    }

    private fun reconnectFailedMessage(deviceName: UiText, e: ReconnectFailedException): UiText = UiText.Joined(
        listOfNotNull(
            uiPlural(R.plurals.msg_reconnect_failed, e.attempts, deviceName, e.attempts),
            (e.cause as? Exception)?.let { uiText(R.string.msg_reconnect_last_error, shortReason(it)) },
            uiText(R.string.msg_reconnect_failed_hint),
        ),
    )

    private fun shortReason(e: Exception): UiText = when (e) {
        is EcuNotRespondingException -> carNotReachedReason(e)
        is ConnectionLostException -> uiText(R.string.msg_reason_dropped_again)
        is LocalNetworkBlockedException -> uiText(R.string.msg_reason_local_network_blocked)
        is NoWifiNetworkException -> uiText(R.string.msg_reason_no_wifi)
        is BleConnectException -> bleFailureReason(e.message.orEmpty())
        // Android's words for it are in English, and seldom help: "read failed, socket might closed or timeout".
        is IOException -> uiText(R.string.msg_reason_adapter_unreachable)
        is ObdTimeoutException -> uiText(R.string.msg_reason_adapter_silent)
        is ObdException -> failureReason(e)
        else -> rawText(e.message ?: e.javaClass.simpleName)
    }

    /** The chart has the numbers of the tile, not more precise ones: "951" rpm, not 950.75. */
    private fun asShown(text: String?, number: Double): Float = text?.toFloatOrNull() ?: number.toFloat()

    private fun Map<Int, List<Sample>>.withSample(pid: Int, sample: Sample): Map<Int, List<Sample>> {
        val cutoff = sample.timeMs - HISTORY_WINDOW_MS
        val samples = (this[pid].orEmpty() + sample).dropWhile { it.timeMs < cutoff }
        return this + (pid to samples)
    }

    /** Closes [which]; a cancelled attempt passes its own, so it can't close a newer connection. */
    private fun closeLink(which: AdapterLink? = link) {
        which?.close()
        if (link === which) link = null
    }

    private fun setConnection(connection: ConnectionState) {
        _state.update { it.copy(connection = connection) }
    }

    private fun connectErrorMessage(deviceName: UiText, e: Exception): UiText = when (e) {
        is EcuNotRespondingException -> carNotReachedMessage(e)
        is BleConnectException -> uiText(R.string.msg_connect_ble_failed, deviceName, bleFailureReason(e.message.orEmpty()))
        is NoWifiNetworkException -> uiText(R.string.msg_connect_no_wifi)
        is LocalNetworkBlockedException -> uiText(R.string.msg_connect_local_network_blocked)
        is WifiAdapterUnreachableException -> uiText(R.string.msg_connect_wifi_unreachable, "${e.host}:${e.port}")
        is IOException, is ConnectionLostException -> uiText(R.string.msg_connect_failed_device, deviceName)
        is ObdTimeoutException -> uiText(R.string.msg_connect_adapter_silent, deviceName)
        is ObdException -> uiText(R.string.msg_connect_failed, failureReason(e))
        else -> uiText(R.string.msg_connect_failed, e.message ?: e.javaClass.simpleName)
    }
}

/**
 * The model year guessed from [vin] when the user hasn't given one, instead of any guess for the car
 * connected before; the VIN itself is not kept.
 */
internal fun CarDataState.withYearFromVin(vin: String?): CarDataState {
    if (modelYear != null && !modelYearFromVin) return this
    val year = modelYearFromVin(vin, latest = Year.now().value + 1)
    return copy(modelYear = year, modelYearFromVin = year != null)
}

/** "24 values from 9 requests. 3 requests refused by the car…" after a read. */
internal fun carDataSummaryText(summary: CarDataSummary, values: Int): UiText = UiText.Joined(
    buildList {
        if (summary.answered == 0) {
            add(uiText(R.string.msg_car_data_no_values))
        } else {
            add(
                uiText(
                    R.string.msg_car_data_values_from,
                    uiPlural(R.plurals.msg_car_data_values, values),
                    uiPlural(R.plurals.msg_car_data_requests, summary.answered),
                ),
            )
        }
        if (summary.refused > 0) add(uiPlural(R.plurals.msg_car_data_refused, summary.refused))
        if (summary.notNow > 0) add(uiPlural(R.plurals.msg_car_data_not_now, summary.notNow))
        if (summary.noAnswer > 0) add(uiPlural(R.plurals.msg_car_data_no_answer, summary.noAnswer))
        if (summary.failed > 0) add(uiPlural(R.plurals.msg_car_data_failed, summary.failed))
        if (summary.skipped > 0) add(uiPlural(R.plurals.msg_car_data_skipped, summary.skipped))
        if (summary.unsupported > 0) add(uiPlural(R.plurals.addressing_car_data_unsupported, summary.unsupported))
        if (summary.tooLong > 0) add(uiPlural(R.plurals.addressing_car_data_too_long, summary.tooLong))
        if (summary.forAnotherBus > 0) add(uiPlural(R.plurals.addressing_car_data_other_bus, summary.forAnotherBus))
    },
)

/** Display text: the library's value, except the run time shown as hh:mm:ss. */
internal fun liveReading(value: PidValue): LiveReading {
    if (value.pid != RUN_TIME_PID) return LiveReading(value.text, value.unit)
    val seconds = value.value?.toLong() ?: 0L
    val text = String.format(Locale.ROOT, "%02d:%02d:%02d", seconds / 3600, seconds % 3600 / 60, seconds % 60)
    return LiveReading(text, "")
}
