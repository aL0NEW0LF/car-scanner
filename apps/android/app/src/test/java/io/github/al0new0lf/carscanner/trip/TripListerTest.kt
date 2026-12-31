package io.github.al0new0lf.carscanner.trip

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.cancel
import kotlinx.coroutines.job
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.rules.Timeout
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger

class TripListerTest {

    @get:Rule
    val folder = TemporaryFolder()

    @get:Rule
    val timeout: Timeout = Timeout.seconds(30)

    private val threads = Executors.newFixedThreadPool(2)

    @After
    fun stopThreads() {
        threads.shutdownNow()
    }

    /** The first listing has read both trips, and is slow to finish; one is deleted and listed again meanwhile. */
    @Test
    fun anOlderListingFinishingLastDoesNotBringADeletedTripBack() {
        val kept = folder.newFile("trip_2026-12-18_08-00-00.csv")
        val deleted = folder.newFile("trip_2026-12-17_14-03-22.csv")
        val opened = AtomicInteger()
        val bothRead = CountDownLatch(1)
        val finish = CountDownLatch(1)
        val store = TripStore(folder.root) { file: File ->
            val lines = file.readText()
            if (opened.incrementAndGet() == 2) {
                bothRead.countDown()
                finish.await(10, TimeUnit.SECONDS)
            }
            lines.reader()
        }
        val listed = mutableListOf<List<String>>()

        val done = CountDownLatch(1)
        runBlocking {
            // Like the app: one thread for the state, others for the files.
            val scope = CoroutineScope(coroutineContext + SupervisorJob())
            val lister = TripLister(scope, store, threads.asCoroutineDispatcher()) { trips ->
                listed += trips.map { it.file.name }
                done.countDown()
            }
            lister.refresh()
            withContext(Dispatchers.IO) { assertTrue(bothRead.await(10, TimeUnit.SECONDS)) }
            assertTrue(deleted.delete())
            lister.refresh()
            withContext(Dispatchers.IO) { assertTrue(done.await(10, TimeUnit.SECONDS)) }
            finish.countDown()
            scope.coroutineContext.job.children.toList().joinAll()
            scope.cancel()
        }

        assertEquals(listOf(listOf(kept.name)), listed)
    }
}
