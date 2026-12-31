package io.github.al0new0lf.carscanner.trip

import io.github.al0new0lf.carscanner.ui.chart.Sample

/**
 * Keeps of one value what a chart of the whole trip can show, however long the trip is. The time is cut
 * into at most [maxBuckets] parts; each keeps its first, last, lowest and highest reading, so that peaks
 * stay. How long the trip is only shows at its end: when it outgrows the parts, they are joined in pairs.
 */
internal class SeriesBuilder(private val maxBuckets: Int = 1024) {

    private class Bucket(var first: Sample, val sinceLastMs: Long, val afterMissing: Boolean) {
        var last = first
        var min = first
        var max = first

        fun add(sample: Sample) {
            last = sample
            if (sample.value < min.value) min = sample
            if (sample.value > max.value) max = sample
        }

        fun add(later: Bucket) {
            last = later.last
            if (later.min.value < min.value) min = later.min
            if (later.max.value > max.value) max = later.max
        }
    }

    private var buckets = arrayOfNulls<Bucket>(maxBuckets)
    private var bucketMs = 100L // the precision of the times in the file
    private var lastTimeMs = 0L
    private var sum = 0.0

    var count = 0
        private set

    /** Times never go back. [afterMissing]: the car didn't give this value in the row before. */
    fun add(timeMs: Long, value: Float, afterMissing: Boolean) {
        while (timeMs / bucketMs >= maxBuckets) joinPairs()
        val sample = Sample(timeMs, value)
        val index = (timeMs / bucketMs).toInt()
        val bucket = buckets[index]
        if (bucket == null) {
            buckets[index] = Bucket(sample, sinceLastMs = if (count == 0) 0 else timeMs - lastTimeMs, afterMissing)
        } else {
            bucket.add(sample)
        }
        lastTimeMs = timeMs
        sum += value
        count++
    }

    private fun joinPairs() {
        val joined = arrayOfNulls<Bucket>(maxBuckets)
        buckets.forEachIndexed { i, bucket ->
            if (bucket == null) return@forEachIndexed
            joined[i / 2]?.add(bucket) ?: run { joined[i / 2] = bucket }
        }
        buckets = joined
        bucketMs *= 2
    }

    /** Null without any reading. */
    fun stats(): TripStats? {
        if (count == 0) return null
        val filled = buckets.filterNotNull()
        return TripStats(
            min = filled.minOf { it.min.value },
            average = (sum / count).toFloat(),
            max = filled.maxOf { it.max.value },
        )
    }

    /**
     * The readings to draw, as lines that end where a value is missing or no row was written for longer
     * than [maxGapMs]. A gap too short to be seen at this scale doesn't end one.
     */
    fun lines(maxGapMs: Long): List<List<Sample>> {
        val lines = mutableListOf<MutableList<Sample>>()
        for (bucket in buckets) {
            if (bucket == null) continue
            val isGap = bucket.sinceLastMs > bucketMs && (bucket.afterMissing || bucket.sinceLastMs > maxGapMs)
            if (lines.isEmpty() || isGap) lines += mutableListOf<Sample>()
            val points = listOf(bucket.first, bucket.min, bucket.max, bucket.last)
            lines.last() += points.sortedBy { it.timeMs }.distinct()
        }
        return lines
    }
}
