package io.github.al0new0lf.carscanner.ui

import io.github.al0new0lf.carscanner.ui.screens.TilePlace
import org.junit.Assert.assertEquals
import org.junit.Test

class LiveTileAccessTest {

    @Test
    fun aTileMovesToThePlaceOfTheOneBesideIt() {
        val tiles = listOf(5, 12, 13)
        assertEquals(TilePlace(before = null, after = 12), TilePlace.of(5, tiles))
        assertEquals(TilePlace(before = 5, after = 13), TilePlace.of(12, tiles))
        assertEquals(TilePlace(before = 12, after = null), TilePlace.of(13, tiles))
        assertEquals(TilePlace(null, null), TilePlace.of(5, listOf(5)))
        assertEquals(TilePlace(null, null), TilePlace.of(99, tiles))
    }
}
