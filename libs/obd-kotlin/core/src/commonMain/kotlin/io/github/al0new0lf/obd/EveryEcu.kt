package io.github.al0new0lf.obd

/**
 * An answer that is missing from what the whole car was asked: one of its computers (ECUs) should have given it. What
 * the others said doesn't stand for it, so a result with a missing answer may leave out fault codes, for example.
 */
public data class MissingAnswer(
    /** The ECU's address, as in [EcuResponse.ecu]; empty if it isn't known which ECU it was. */
    val ecu: String,
    /** The OBD-II service asked for, e.g. 0x03 for stored fault codes. */
    val service: Int,
    val reason: Reason,
    /** The code in its refusal (`7F <service> <code>`), if [reason] is [Reason.Refused]. */
    val refusal: Int? = null,
) {
    public enum class Reason {
        /** Nothing came from it. */
        NoAnswer,

        /** Its answer was cut short or garbled, or the adapter reported an error in its place. */
        Damaged,

        /** It refused, for another reason than not having the service. */
        Refused,

        /** It counts more stored fault codes (mode 01 PID 01) than it listed. */
        CodesNotListed,
    }
}

/** Refusals that mean "I don't have that", as opposed to "not now". */
internal val NO_SUCH_SERVICE = setOf(0x11, 0x12, 0x7E, 0x7F)

private const val BUSY = 0x21

/** What came back to a request for every ECU, by ECU. */
internal class Answers(
    val positive: List<EcuResponse>,
    val refused: List<EcuResponse>,
    /** ECUs whose answer was cut short or garbled; empty for one that can't be told. */
    val damaged: Set<String>,
    /** Null if there is a positive answer. */
    val failure: ObdException?,
) {
    val count: Int get() = positive.size + refused.size

    /** The ECUs that gave an answer to go by. */
    val heard: Set<String> get() = (positive + refused).map { it.ecu }.toSet() - damaged

    fun refusal(ecu: String): Int? = refused.firstOrNull { it.ecu == ecu }?.data?.get(2)

    val busy: Boolean get() = refused.any { it.data[2] == BUSY }

    /** With the answers to the same request, [again], in place of those missing here. */
    fun healedBy(again: Answers): Answers {
        if ((positive + refused + again.positive + again.refused).all { it.ecu.isEmpty() }) {
            // Nobody knows whose answers these are: the better of the two.
            val better = if (again.damaged.size != damaged.size) again.damaged.size < damaged.size else again.count > count
            return if (better) again else this
        }
        val good = positive.filter { it.ecu !in damaged }
        val newlyGood = again.positive.filter { it.ecu !in again.damaged && good.none { known -> known.ecu == it.ecu } }
        val whole = good + newlyGood
        val partial = (positive + again.positive).filter { it.ecu !in whole.map(EcuResponse::ecu) }.distinctBy { it.ecu }
        val allPositive = whole + partial
        val allRefused = (again.refused + refused).distinctBy { it.ecu }.filter { it.ecu !in allPositive.map(EcuResponse::ecu) }
        val settled = (whole + allRefused).map { it.ecu }.toSet()
        return Answers(
            positive = allPositive,
            refused = allRefused,
            damaged = (damaged - "" + again.damaged) - settled,
            failure = if (allPositive.isNotEmpty()) null else listOf(again.failure, failure).firstOrNull { it !is NoDataException } ?: failure,
        )
    }
}

/**
 * The ECUs that answer requests for the whole car: those that did in [ObdClient.connect], and any seen since. Never
 * changes: [ObdClient] replaces it, so that concurrent requests can use it.
 */
internal class KnownEcus private constructor(
    /** By address, the mode 01 PIDs that each says it has. */
    private val pids: Map<String, Set<Int>>,
    /** The same without addresses, for adapters that can't show them. */
    private val unnamed: List<Set<Int>>,
    /** Who gave a positive answer, by request (see [key]). */
    private val answered: Map<List<Int>, Set<String>>,
    /** The most positive answers there were to a request. */
    private val mostAnswers: Map<List<Int>, Int>,
    /** Those that count no stored codes and don't answer when asked to list them. */
    private val withoutLists: Set<String>,
) {
    constructor() : this(emptyMap(), emptyList(), emptyMap(), emptyMap(), emptySet())

    val isEmpty: Boolean get() = pids.isEmpty() && unnamed.isEmpty()

    /** The engine's, which has the lowest address; null if addresses aren't known. */
    val main: String? get() = pids.keys.minOrNull()

    /** The ECUs that have to confirm a clear, as far as is known. */
    val toClear: List<String> get() = pids.keys.filter { mustClear(it) }.sorted()

    /** With the ECUs that answered the first "PIDs supported" request, 01 00. */
    fun connected(first: List<EcuResponse>): KnownEcus {
        val lists = first.map { it.ecu to SupportedPids.decode(it.data.drop(2), 0x00).toSet() }
        return if (lists.all { it.first.isEmpty() }) {
            KnownEcus(emptyMap(), lists.map { it.second }, emptyMap(), emptyMap(), emptySet())
        } else {
            KnownEcus(lists.filter { it.first.isNotEmpty() }.toMap(), emptyList(), emptyMap(), emptyMap(), emptySet())
        }
    }

    /** With what a positive [answers] to [request] shows: who is there, and what they answer. */
    fun seen(request: List<Int>, answers: List<EcuResponse>): KnownEcus {
        val key = key(request)
        val ecus = answers.map { it.ecu }.filter { it.isNotEmpty() }.toSet()
        val isPidList = key.size == 2 && key[0] == 0x01 && key[1] % 0x20 == 0
        val before = answered[key].orEmpty()
        if (!isPidList && before.containsAll(ecus) && pids.keys.containsAll(ecus) && answers.size <= (mostAnswers[key] ?: 0)) return this
        val lists = pids.toMutableMap()
        for (answer in answers) {
            if (answer.ecu.isEmpty()) continue
            val listed = if (isPidList) SupportedPids.decode(answer.data.drop(2), key[1]).toSet() else emptySet()
            lists[answer.ecu] = lists[answer.ecu].orEmpty() + listed
        }
        return KnownEcus(
            lists,
            unnamed,
            answered + (key to before + ecus),
            mostAnswers + (key to maxOf(answers.size, mostAnswers[key] ?: 0)),
            withoutLists,
        )
    }

    /** With [ecus] that count no stored codes and didn't answer when asked to list them. */
    fun withoutLists(ecus: Collection<String>): KnownEcus =
        if (withoutLists.containsAll(ecus)) this else KnownEcus(pids, unnamed, answered, mostAnswers, withoutLists + ecus)

    /** The first ECU that says it has this mode 01 PID; null if that isn't known. */
    fun ownerOf(pid: Int): String? = pids.filterValues { pid in it }.keys.minOrNull()

    /** The ECUs from which nothing came, one empty address if it can't be told which; not those that needn't answer a PID. */
    fun silent(request: List<Int>, answers: Answers): List<String> {
        val pid = request.getOrNull(1).takeIf { request[0] == 0x01 }
        if (unnamed.isNotEmpty()) {
            val expected = if (pid == null) unnamed.size else unnamed.count { pid in it }
            return if (answers.count < expected) listOf("") else emptyList()
        }
        val heard = answers.heard + answers.damaged
        return pids.keys.filter { it !in heard && (pid == null || pid in pids.getValue(it) || answeredBefore(it, request)) }
    }

    /** Whether [ecu] once answered [request]. Without its address, whether more ECUs did than now, [count]. */
    fun answeredBefore(ecu: String, request: List<Int>, count: Int = 0): Boolean =
        if (ecu.isEmpty()) (mostAnswers[key(request)] ?: 0) > count else ecu in answered[key(request)].orEmpty()

    /** Whether [ecu] keeps fault codes: it says it has the number of them (PID 01), or listed some. */
    fun hasFaultCodes(ecu: String, count: Int = 0): Boolean =
        answeredBefore(ecu, STORED_CODES, count) || if (ecu.isEmpty()) unnamed.count { STATUS_PID in it } > count else STATUS_PID in pids[ecu].orEmpty()

    /** Whether [ecu] has to confirm a clear: it keeps fault codes, and isn't one that never says a word about them. */
    fun mustClear(ecu: String, count: Int = 0): Boolean =
        hasFaultCodes(ecu, count) && (ecu !in withoutLists || ecu == main || answeredBefore(ecu, STORED_CODES))

    /** Whether an answer may be missing that is worth asking for again. */
    fun mayLack(request: List<Int>, answers: Answers): Boolean =
        !isEmpty && (answers.damaged.isNotEmpty() || answers.busy || silent(request, answers).isNotEmpty())

    /**
     * What is missing from [answers]. Silence is also how an ECU says that it doesn't have the service: it only counts
     * from one that [mustAnswer]. The same goes for a refusal that says so, and [mustHave].
     */
    fun missing(
        request: List<Int>,
        answers: Answers,
        mustAnswer: (ecu: String) -> Boolean,
        mustHave: (ecu: String) -> Boolean = mustAnswer,
    ): List<MissingAnswer> {
        fun missing(ecu: String, reason: MissingAnswer.Reason, refusal: Int? = null) = MissingAnswer(ecu, request[0], reason, refusal)
        val damaged = answers.damaged.map { missing(it, MissingAnswer.Reason.Damaged) }
        val refused = answers.refused.filter { it.data[2] !in NO_SUCH_SERVICE || mustHave(it.ecu) }
            .map { missing(it.ecu, MissingAnswer.Reason.Refused, it.data[2]) }
        val silent = silent(request, answers).filter(mustAnswer).map { missing(it, MissingAnswer.Reason.NoAnswer) }
        return (silent + refused + damaged).tidy()
    }

    /** Requests are told apart by service and, if there is one, PID. */
    private fun key(request: List<Int>) = request.take(2)

    companion object {
        const val STATUS_PID = 0x01
        val STORED_CODES = listOf(0x03)
    }
}

/** By address, each ECU once. One that can't be told is probably among the others, if there are any. */
internal fun List<MissingAnswer>.tidy(): List<MissingAnswer> =
    distinctBy { it.ecu }.sortedBy { it.ecu }.let { all -> all.filter { it.ecu.isNotEmpty() }.ifEmpty { all } }
