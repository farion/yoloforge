package dev.yoloforge.mobile;

import java.net.SocketTimeoutException;
import javax.net.ssl.SSLHandshakeException;
import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public final class DesktopParityTest {
    @Test public void onlyTransientSignInFailuresRetry() {
        assertTrue(Api.retrySignIn(new SocketTimeoutException()));
        for(int status:new int[]{408,429,500,502,503,504})assertTrue(Api.retrySignIn(new Api.HttpFailure(status)));
        for(int status:new int[]{400,401,403,404,409})assertFalse(Api.retrySignIn(new Api.HttpFailure(status)));
        assertFalse(Api.retrySignIn(new SSLHandshakeException("invalid certificate")));
        assertFalse(Api.retrySignIn(new IntentFlow.IncompatibleServer()));
    }
    @Test public void releaseIndicatorUsesRunningHistoryNotProjectBusyFlag() throws Exception {
        JSONObject overview=new JSONObject().put("busy",true);
        assertFalse(ProjectRelease.hasRunningRelease(null));
        assertFalse(ProjectRelease.hasRunningRelease(overview));
        JSONObject release=new JSONObject().put("status","running").put("cancel_requested",true);
        overview.put("history",new JSONArray().put(new JSONObject().put("status","succeeded")).put(release));
        assertTrue(ProjectRelease.hasRunningRelease(overview));
        release.put("status","cancelled");
        assertFalse(ProjectRelease.hasRunningRelease(overview));
    }
}
