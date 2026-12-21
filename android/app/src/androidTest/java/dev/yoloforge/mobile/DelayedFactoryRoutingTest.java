package dev.yoloforge.mobile;

import org.json.JSONObject;
import org.junit.Test;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;
import static org.junit.Assert.*;

public class DelayedFactoryRoutingTest {
    @Test public void navigationMetadataCannotConsumeTheForegroundViewGate() throws Exception {
        String route="POST "+Api.VIEW_PATH;
        var executor=Executors.newSingleThreadExecutor();
        try(DelayedFactory factory=new DelayedFactory()){
            factory.reply(route,200,"{\"projects\":[]}");
            Api api=new Api(factory.endpoint(),null);
            try(var gate=factory.hold(route,200,"{\"projects\":[]}")){
                api.request("POST",Api.VIEW_PATH,
                    new JSONObject().put("view","metadata").put("navigation_project","demo"));
                assertEquals(0,factory.count(route));
                assertEquals(1,factory.count(route+"#navigation"));
                var foreground=executor.submit(()->api.request("POST",Api.VIEW_PATH,
                    new JSONObject().put("view","overview").put("project","demo")));
                gate.await();
                gate.assertSingleRequest();
                assertEquals("overview",new JSONObject(gate.body).getString("view"));
                gate.close();
                assertNotNull(foreground.get(5,TimeUnit.SECONDS));
            }
        }finally{executor.shutdownNow();}
    }
}
