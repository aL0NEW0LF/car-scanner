package io.github.al0new0lf.carscanner.ui

import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.PrimaryScrollableTabRow
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import io.github.al0new0lf.carscanner.R
import io.github.al0new0lf.carscanner.ui.screens.CarDataScreen
import io.github.al0new0lf.carscanner.ui.screens.CheckScreen
import io.github.al0new0lf.carscanner.ui.screens.ConnectScreen
import io.github.al0new0lf.carscanner.ui.screens.ConsoleScreen
import io.github.al0new0lf.carscanner.ui.screens.DashboardScreen
import io.github.al0new0lf.carscanner.ui.screens.DtcScreen
import io.github.al0new0lf.carscanner.ui.screens.ModulesScreen
import io.github.al0new0lf.carscanner.ui.screens.SafeUriHandler
import io.github.al0new0lf.carscanner.ui.screens.SettingsScreen
import io.github.al0new0lf.carscanner.ui.screens.TripViewScreen
import io.github.al0new0lf.carscanner.ui.screens.TripsScreen
import io.github.al0new0lf.carscanner.ui.screens.sectionTitle

private enum class AppTab(@param:StringRes val title: Int, val needsConnection: Boolean) {
    Connect(R.string.app_tab_connect, false),
    Live(R.string.app_tab_live, true),
    Codes(R.string.app_tab_codes, true),
    Modules(R.string.app_tab_modules, true),
    Check(R.string.app_tab_check, true),
    // Picking the car and downloading its definitions works without an adapter.
    CarData(R.string.app_tab_car_data, false),
    Trips(R.string.app_tab_trips, false),
    Console(R.string.app_tab_console, true),
}

@Composable
fun CarScannerApp(viewModel: CarScannerViewModel = viewModel(), tripViewModel: TripViewModel = viewModel()) {
    val scanner = viewModel.scanner
    val state by scanner.state.collectAsStateWithLifecycle()
    val reconnecting = state.connection as? ConnectionState.Reconnecting
    // While reconnecting, the user stays where they are: the dashboard comes back by itself.
    val inSession = state.connection is ConnectionState.Connected || reconnecting != null

    var tab by rememberSaveable { mutableStateOf(AppTab.Connect) }
    var wasInSession by rememberSaveable { mutableStateOf(false) }
    // Over the tabs rather than one of them: it is visited rarely, and eight tabs already scroll.
    var showSettings by rememberSaveable { mutableStateOf(false) }
    BackHandler(enabled = showSettings) { showSettings = false }
    // The file of the saved trip shown over the Trips tab, and where that tab was scrolled to meanwhile.
    var openTrip by rememberSaveable { mutableStateOf<String?>(null) }
    val tripsList = rememberLazyListState()
    val closeTrip = {
        openTrip = null
        tripViewModel.close()
        tab = AppTab.Trips // the connection may have ended, or come back, and changed the tab
    }
    BackHandler(enabled = openTrip != null, onBack = closeTrip)

    // Jump to the dashboard when a connection is established, back to Connect when it ends.
    LaunchedEffect(inSession) {
        if (inSession != wasInSession) {
            tab = if (inSession) AppTab.Live else AppTab.Connect
            wasInSession = inSession
        }
    }

    // Here, not on the Trips tab: a trip starts on the Live tab, and can end by itself on any.
    val context = LocalContext.current
    val resources = LocalResources.current
    LaunchedEffect(state.tripMessage) {
        state.tripMessage?.let {
            Toast.makeText(context, it.resolve(resources), Toast.LENGTH_LONG).show()
            scanner.consumeTripMessage()
        }
    }

    // Keep the display on while watching live data or recording a trip (phone in its car mount), but not
    // in a parked car: the adapter stays connected there.
    val view = LocalView.current
    val keepScreenOn = state.settings.keepScreenOn &&
        (state.recording != null || (inSession && tab == AppTab.Live && !showSettings && openTrip == null && !state.carGone))
    DisposableEffect(keepScreenOn) {
        view.keepScreenOn = keepScreenOn
        onDispose { view.keepScreenOn = false }
    }

    // A finished check is there to be read, or shared, after unplugging the adapter too.
    fun canOpen(item: AppTab) =
        inSession || !item.needsConnection || (item == AppTab.Check && state.check.result != null)

    val lowWindow = LandscapeLayout.isLow(LocalWindowInfo.current.containerDpSize.height.value)

    CompositionLocalProvider(
        LocalUnits provides state.settings.units,
        LocalUriHandler provides remember(context) { SafeUriHandler(context) },
    ) {
        Scaffold(
            topBar = {
                if (showSettings || openTrip != null) {
                    TopAppBar(
                        title = { Text(stringResource(if (showSettings) R.string.settings_title else R.string.trip_view_title), Modifier.sectionTitle()) },
                        navigationIcon = {
                            IconButton(onClick = { if (showSettings) showSettings = false else closeTrip() }) {
                                Icon(painterResource(R.drawable.ic_arrow_back), contentDescription = stringResource(R.string.settings_back))
                            }
                        },
                        expandedHeight = if (lowWindow) 48.dp else TopAppBarDefaults.TopAppBarExpandedHeight,
                    )
                    return@Scaffold
                }
                Column {
                    if (lowWindow) {
                        // No title: in landscape, the height is for the values.
                        Row(
                            Modifier
                                .windowInsetsPadding(TopAppBarDefaults.windowInsets)
                                .padding(end = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            AppTabs(tab, ::canOpen, onSelect = { tab = it }, modifier = Modifier.weight(1f), divider = {})
                            SettingsButton(onClick = { showSettings = true })
                        }
                        HorizontalDivider()
                    } else {
                        TopAppBar(
                            title = { Text(stringResource(R.string.app_title), Modifier.sectionTitle()) },
                            actions = { SettingsButton(onClick = { showSettings = true }) },
                        )
                        AppTabs(tab, ::canOpen, onSelect = { tab = it })
                    }
                    // The Connect tab shows this in its status card.
                    if (reconnecting != null && tab != AppTab.Connect) {
                        ReconnectingBanner(reconnecting, onStop = scanner::disconnect)
                    }
                    state.carNotice?.takeIf { inSession }?.let { CarNoticeBanner(it, onDismiss = scanner::dismissCarNotice) }
                }
            },
        ) { innerPadding ->
            val contentModifier = Modifier
                .fillMaxSize()
                .padding(innerPadding)

            if (showSettings) {
                SettingsScreen(
                    settings = state.settings,
                    roundGauges = state.roundGauges,
                    downloadedCarDataBytes = state.downloadedCarDataBytes,
                    carDataBusy = state.carData.let { it.downloading || it.reading || it.loadingVehicles },
                    onChange = scanner::updateSettings,
                    onSetRoundGauges = scanner::setRoundGauges,
                    onRefreshStorage = scanner::refreshStorage,
                    onDeleteCarData = scanner::deleteDownloadedCarData,
                    modifier = contentModifier,
                )
                return@Scaffold
            }
            openTrip?.let { path ->
                TripViewScreen(
                    path = path,
                    summary = state.trips?.firstOrNull { it.file.path == path },
                    viewModel = tripViewModel,
                    modifier = contentModifier,
                )
                return@Scaffold
            }

            when (tab) {
                AppTab.Connect -> ConnectScreen(
                    state = state,
                    onRefresh = scanner::refreshBluetooth,
                    onConnect = scanner::connectBluetooth,
                    onStartBleScan = scanner::startBleScan,
                    onStopBleScan = scanner::stopBleScan,
                    onConnectBle = scanner::connectBle,
                    onConnectWifi = scanner::connectWifi,
                    onConnectDemo = scanner::connectDemo,
                    onDisconnect = scanner::disconnect,
                    onSaveSessionLog = scanner::exportSessionLog,
                    onSessionLogMessageShown = scanner::consumeSessionLogMessage,
                    onPrepareDiagnosticsLog = scanner::prepareDiagnosticsLog,
                    onDiagnosticsLogShared = scanner::consumeDiagnosticsLog,
                    modifier = contentModifier,
                )
                AppTab.Live -> DashboardScreen(
                    state = state,
                    onStartPolling = scanner::startPolling,
                    onStopPolling = scanner::stopPolling,
                    onStartRecording = scanner::startRecording,
                    onStopRecording = scanner::stopRecording,
                    onSetPidVisible = scanner::setPidVisible,
                    onShowAllPids = scanner::showAllPids,
                    onSetRoundGauges = scanner::setRoundGauges,
                    onMovePid = scanner::movePid,
                    onRemoveCarValue = { scanner.setCarValueOnLive(it, onLive = false) },
                    modifier = contentModifier,
                )
                AppTab.Codes -> DtcScreen(
                    dtc = state.dtc,
                    connected = state.connection is ConnectionState.Connected,
                    onRead = scanner::readTroubleCodes,
                    confirmingClear = state.confirming == PendingWrite.ClearCodes,
                    onAskToClear = scanner::askToClearCodes,
                    onClear = { scanner.clearTroubleCodes() },
                    onCancelClear = scanner::cancelWrite,
                    tests = state.monitorTests,
                    onReadTests = scanner::readMonitorTests,
                    onStopTests = scanner::stopMonitorTests,
                    modifier = contentModifier,
                )
                AppTab.Modules -> ModulesScreen(
                    modules = state.modules,
                    connected = state.connection is ConnectionState.Connected,
                    adapter = state.adapter,
                    onScan = scanner::scanModules,
                    onStop = scanner::stopModuleScan,
                    onAddAddress = scanner::addModuleAddress,
                    onRemoveAddress = scanner::removeModuleAddress,
                    modifier = contentModifier,
                )
                AppTab.Check -> CheckScreen(
                    check = state.check,
                    connected = state.connection is ConnectionState.Connected,
                    vin = state.check.vin,
                    onRun = scanner::runUsedCarCheck,
                    onStop = scanner::stopUsedCarCheck,
                    report = scanner::usedCarReport,
                    modifier = contentModifier,
                )
                AppTab.CarData -> CarDataScreen(
                    carData = state.carData,
                    connected = state.connection is ConnectionState.Connected,
                    adapter = state.adapter,
                    onLoadVehicles = scanner::loadVehicles,
                    onChooseVehicle = scanner::chooseVehicle,
                    onUpdate = scanner::updateSignalSet,
                    onSetModelYear = scanner::setModelYear,
                    onSetIncludeUnverified = scanner::setIncludeUnverified,
                    onSetCategoryIncluded = scanner::setCategoryIncluded,
                    onRead = scanner::readCarValues,
                    onStop = scanner::stopCarData,
                    onSetOnLive = scanner::setCarValueOnLive,
                    modifier = contentModifier,
                )
                AppTab.Trips -> TripsScreen(
                    trips = state.trips,
                    recording = state.recording,
                    onRefresh = scanner::refreshTrips,
                    onView = { openTrip = it.file.path },
                    onDelete = scanner::deleteTrip,
                    onExport = scanner::exportTrip,
                    modifier = contentModifier,
                    listState = tripsList,
                )
                AppTab.Console -> ConsoleScreen(
                    lines = state.console,
                    connected = state.connection is ConnectionState.Connected,
                    busy = state.consoleBusy,
                    confirming = state.confirming as? PendingWrite.Typed,
                    onSend = scanner::sendRaw,
                    onCancel = scanner::cancelWrite,
                    modifier = contentModifier,
                )
            }
        }
    }
}

@Composable
private fun AppTabs(
    selected: AppTab,
    canOpen: (AppTab) -> Boolean,
    onSelect: (AppTab) -> Unit,
    modifier: Modifier = Modifier,
    divider: @Composable () -> Unit = { HorizontalDivider() },
) {
    // Scrollable: eight tabs don't fit a phone's width with readable labels.
    PrimaryScrollableTabRow(
        selectedTabIndex = selected.ordinal,
        modifier = modifier,
        edgePadding = 0.dp,
        divider = divider,
    ) {
        AppTab.entries.forEach { item ->
            Tab(
                selected = selected == item,
                onClick = { onSelect(item) },
                enabled = canOpen(item),
                text = { Text(stringResource(item.title)) },
            )
        }
    }
}

@Composable
private fun SettingsButton(onClick: () -> Unit) {
    IconButton(onClick = onClick) {
        Icon(
            painterResource(R.drawable.ic_settings),
            contentDescription = stringResource(R.string.settings_title),
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun ReconnectingBanner(state: ConnectionState.Reconnecting, onStop: () -> Unit) {
    Surface(
        color = MaterialTheme.colorScheme.errorContainer,
        contentColor = MaterialTheme.colorScheme.onErrorContainer,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            Modifier
                // In landscape, the camera or the navigation buttons can be on the side.
                .windowInsetsPadding(TopAppBarDefaults.windowInsets.only(WindowInsetsSides.Horizontal))
                .padding(start = 16.dp, end = 8.dp, top = 8.dp, bottom = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp, color = MaterialTheme.colorScheme.onErrorContainer)
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Text(stringResource(R.string.app_reconnecting_to, state.deviceName.asString()), style = MaterialTheme.typography.titleSmall)
                Text(state.step.asString(), style = MaterialTheme.typography.bodySmall)
            }
            TextButton(onClick = onStop) { Text(stringResource(R.string.app_stop)) }
        }
    }
}
