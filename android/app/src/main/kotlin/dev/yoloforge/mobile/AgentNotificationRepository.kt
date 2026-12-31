package dev.yoloforge.mobile

import java.io.IOException
import java.net.SocketTimeoutException
import kotlinx.coroutines.CancellationException

internal sealed class AgentNotificationState(val caption: String) {
    class Active(val count: Long) :
        AgentNotificationState(if (count == 1L) "1 Agent läuft" else "$count Agenten laufen")

    data object Unreachable :
        AgentNotificationState("Factory nicht erreichbar · Agentenzahl unbekannt")

    class Failed(failure: Exception) :
        AgentNotificationState(factoryFailureMessage(failure) + " · Agentenzahl nicht verfügbar")

    data object Stop : AgentNotificationState("")
}

/** Network and credentials are independent of Service/notification rendering. */
internal class AgentNotificationRepository(
    private val store: RecordStore,
    private val readCount: (String, String) -> Long = { base, token ->
        Api(base, token).request("GET", "/v1/desktop/activity-count", null).getLong("running")
    },
) {
    fun read(): AgentNotificationState {
        return try {
            val credentials = store.get("credentials") ?: return AgentNotificationState.Stop
            AgentNotificationState.Active(
                readCount(credentials.getString("base"), credentials.getString("token"))
            )
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (interrupted: InterruptedException) {
            Thread.currentThread().interrupt()
            throw interrupted
        } catch (failure: Api.HttpFailure) {
            if (failure.status in listOf(401, 403)) AgentNotificationState.Stop
            else AgentNotificationState.Failed(failure)
        } catch (failure: SocketTimeoutException) {
            AgentNotificationState.Failed(failure)
        } catch (_: IOException) {
            AgentNotificationState.Unreachable
        } catch (failure: Exception) {
            AgentNotificationState.Failed(failure)
        }
    }
}
