package io.github.al0new0lf.carscanner.screentests

import org.junit.Test

/**
 * Uses every tab with the demo car, whose adapter and engine are simulated in the app. Nothing here needs
 * the internet, and a command that would change a car is only typed to see that the app asks first.
 *
 * One long test: each step goes on from the one before, on the same connection.
 */
class ScreensTest {
    private val app = AppDriver()

    @Test
    fun everyTabWorksWithTheDemoCar() = with(app) {
        step("Start the app") {
            start()
            waitForText("Not connected", timeoutMs = 60_000)
        }

        step("Connect: a failure shows, although the adapter was at the end of the page") {
            val demo = "Demo · ignition off"
            scrollTo(demo)
            tap(demo)
            waitForText("Connection failed", timeoutMs = 60_000)
            waitForText("The adapter works, but the car didn't answer.*")
        }

        step("Connect to the demo car") {
            val demo = "Demo · Ibiza 1\\.2 engine running"
            scrollTo(demo)
            tap(demo)
            waitForText("Record trip", timeoutMs = 60_000) // the Live tab opens by itself
        }

        step("Live: the values arrive and change") {
            val rpm = "Engine speed: [\\d.]+ .*"
            val first = waitFor("engine speed") { descriptions(rpm).firstOrNull() }
            waitFor("three values in the tiles") { texts("-?\\d+(\\.\\d+)?").takeIf { it.size >= 3 } }
            waitFor<String>("engine speed other than \"$first\"") { descriptions(rpm).firstOrNull { it != first } }
        }

        step("Live: a screen reader can move a tile") {
            fun tiles() = withAction("Move earlier", "Move later")
            val before = waitFor("two tiles that can move") { tiles().takeIf { it.size >= 2 } }
            check(before[0] !in withAction("Move earlier")) { "The first tile can't move further up" }
            screenReaderAction(before[0], "Move later")
            waitFor<Any>("${before[1]} before ${before[0]}") { tiles().takeIf { it.take(2) == listOf(before[1], before[0]) } }
            screenReaderAction(before[0], "Move earlier")
            waitFor<Any>("the order from before") { tiles().takeIf { it.take(2) == before.take(2) } }
        }

        step("Trips: a trip is recorded") {
            tap("Record trip")
            waitForText("Recording · .* · ([3-9]|\\d\\d+) rows", timeoutMs = 30_000)
            openTab("Trips")
            waitForText("Recording… · .* rows · .*")
            openTab("Live")
            tap("Stop")
            waitForText("Record trip")
            openTab("Trips")
            waitUntilGone("Recording… · .*")
            waitForText(".* · ([3-9]|\\d\\d+) rows · .*")
            waitForText("Save as…")
        }

        step("Trips: the recorded trip opens with a chart") {
            tap("View")
            waitForText("[\\d:]+ · ([3-9]|\\d\\d+) rows")
            waitFor("chart") { descriptions(".* chart over the whole trip, .*").firstOrNull() }
            scrollTo("Show chart")
            tapIcon("Back")
            waitForText("Save as…")
        }

        step("Codes: read, and not cleared without asking") {
            openTab("Codes")
            tap("Read")
            waitForText("Stored \\(confirmed\\) \\([1-9]\\d*\\)", timeoutMs = 30_000)
            waitForText("P[0-9A-F]{4}")
            tap("Clear codes")
            waitForText("Clear fault codes\\?")
            tap("Cancel")
            waitUntilGone("Clear fault codes\\?")
            waitForText("P[0-9A-F]{4}")
            check(headings().any { it.startsWith("Stored") }) { "Headings: ${headings()}" }
            scrollTo("Check-engine light ON.*")
        }

        step("Codes: the detailed test results are read with their own button") {
            scrollTo("Read test results")
            tap("Read test results")
            scrollTo("Show \\d+ other results") // the last line, below the ones that matter
        }

        step("Modules: the scan finds some, with fault codes") {
            openTab("Modules")
            tap("Scan for modules")
            waitForText("([2-9]|\\d\\d+) modules found", timeoutMs = 90_000)
            scrollTo("Fault codes \\([1-9]\\d*\\)")
        }

        step("Check: it ends with a verdict") {
            openTab("Check")
            tap("Check this car")
            waitForText("Check again", timeoutMs = 90_000)
            waitForText("Problems found")
            scrollTo("\\d+ stored fault codes?")
        }

        step("Car data: it opens") {
            openTab("Car data")
            waitForText("Choose your car")
        }

        step("Console: a reply, and no write without asking") {
            openTab("Console")
            type("010C")
            tap("Send")
            waitForText("7E8.*41 ?0C.*")
            type("04") // clears the fault codes
            tap("Send")
            waitForText("Send this command\\?")
            tap("Cancel")
            waitUntilGone("Send this command\\?")
            check(texts("> 04").isEmpty()) { "04 was sent although it was cancelled" }
        }

        step("Settings: they open and show the app's version") {
            tapIcon("Settings")
            waitForText("Appearance")
            scrollTo("App version")
            waitForText(Regex.escape(installedVersion()))
            tapIcon("Back")
        }

        step("Disconnect") {
            openTab("Connect")
            waitForText("Connected to .*Demo · .*") // invisible characters around the name keep its direction
            tap("Disconnect")
            waitForText("Not connected")
        }
    }
}
