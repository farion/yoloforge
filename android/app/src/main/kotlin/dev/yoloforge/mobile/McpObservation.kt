package dev.yoloforge.mobile

import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import androidx.lifecycle.LifecycleEventObserver
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runInterruptible
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import java.util.function.BooleanSupplier
import java.util.function.Consumer
import java.util.WeakHashMap

/** Optional catalog observation never uses the Activity's delivery/write queue. */
internal object McpObservation {
    private val registries = WeakHashMap<LifecycleOwner, McpObservationRegistry>()

    /** Called once from Activity.onCreate; registering a view never adds a lifecycle observer. */
    @JvmStatic
    fun install(owner: LifecycleOwner) {
        if (registries.containsKey(owner)) return
        registries[owner] = McpObservationRegistry(owner)
        owner.lifecycle.addObserver(LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_DESTROY) registries.remove(owner)
        })
    }

    fun interface Client {
        @Throws(Exception::class)
        fun get(): Api
    }

    @JvmStatic
    fun watch(
        owner: LifecycleOwner,
        project: String,
        active: BooleanSupplier,
        online: BooleanSupplier,
        client: Client,
        receive: Consumer<DirectOptions>,
    ) {
        registries[owner]?.watch(
            active = { active.asBoolean && online.asBoolean },
            read = { DirectOptions.loadMcps(client.get(), project) },
            receive = { receive.accept(it) },
        )
    }
}

/** A single lifecycle loop owns all optional views, including views resumed by onStart. */
internal class McpObservationRegistry(owner: LifecycleOwner, private val io: CoroutineDispatcher = Dispatchers.IO) {
    private class Request(val active: () -> Boolean, val read: () -> DirectOptions, val receive: (DirectOptions) -> Unit)
    private val pending = MutableStateFlow<Set<Request>>(emptySet())

    init {
        owner.lifecycleScope.launch {
            owner.repeatOnLifecycle(Lifecycle.State.STARTED) {
                val jobs = HashMap<Request, Job>()
                pending.collect { requests ->
                    jobs.keys.filter { it !in requests }.forEach { jobs.remove(it)?.cancel() }
                    for (request in requests) if (request !in jobs) {
                        jobs[request] = launch {
                            OptionalMcpPolling(request.active, request.read, request.receive, io).run()
                            // STOP cancellation keeps the request for resume. Normal
                            // completion releases closed/failed/unsupported views permanently.
                            pending.value = pending.value - request
                        }
                    }
                }
            }
        }
    }

    fun watch(active: () -> Boolean, read: () -> DirectOptions, receive: (DirectOptions) -> Unit) {
        pending.value = pending.value + Request(active, read, receive)
    }
}

internal class OptionalMcpPolling(
    private val active: () -> Boolean,
    private val read: () -> DirectOptions,
    private val receive: (DirectOptions) -> Unit,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) {
    suspend fun run() {
        while (active()) {
            val options = try {
                runInterruptible(io) { read() }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                return // Optional failure is skipped, never an approval or a retry loop.
            }
            if (!active()) return
            if (!options.mcpsAvailable) return
            receive(options)
            delay(3_000)
        }
    }
}
