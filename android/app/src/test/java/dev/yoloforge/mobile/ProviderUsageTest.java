package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public class ProviderUsageTest {
    @Test public void quotaColorUsesPercentagePointDeficitLikeDesktop(){
        double[][] cases={{50.01,0.5},{50,0.5},{49.99,0.5},{30,0.5},{10,0.5},
            {9.99,0.5},{60,1},{59.99,1},{5,0.04},{0,0.2}};
        int[] colors={FactoryStyle.GREEN,FactoryStyle.GREEN,ProviderUsage.ORANGE,
            ProviderUsage.ORANGE,ProviderUsage.ORANGE,FactoryStyle.RED,ProviderUsage.ORANGE,
            FactoryStyle.RED,FactoryStyle.GREEN,ProviderUsage.ORANGE};
        for(int i=0;i<cases.length;i++){
            assertEquals(colors[i],ProviderUsage.barColor(cases[i][0],cases[i][1]));
        }
        assertEquals(FactoryStyle.MUTED,ProviderUsage.barColor(null,0.5));
        assertEquals(FactoryStyle.RED,ProviderUsage.barColor(0.0,null));
        assertEquals(FactoryStyle.RED,ProviderUsage.barColor(5.0,null));
        assertEquals(FactoryStyle.AMBER,ProviderUsage.barColor(20.0,null));
        assertEquals(FactoryStyle.GREEN,ProviderUsage.barColor(20.01,null));
    }

    private JSONObject usage(String access,String provider,String name)throws Exception{
        return new JSONObject().put("access_id",access).put("provider_id",provider).put("name",name);
    }
    @Test public void providerNamesMatchDesktopIncludingFallbackAndLegacyAliases()throws Exception{
        String uuid="12345678-1234-1234-1234-123456789abc";
        String[][] cases={{"claude-agent","Claude Agent (OpenCode)"},{"opencode","OpenCode (kostenlos)"},
            {"factory-github-copilot-"+uuid,"GitHub Copilot"},{"factory-google-"+uuid,"Google Gemini"},
            {"factory-openrouter-"+uuid,"OpenRouter"},{"factory-anthropic-"+uuid,"Anthropic (Claude)"},
            {"factory-litellm-"+uuid,"LiteLLM"},{"factory-ollama-"+uuid,"Ollama"},
            {"factory-opencode-console-"+uuid,"OpenCode Console"},{"factory-openai-"+uuid,"OpenAI (ChatGPT)"}};
        for(String[] entry:cases){
            JSONObject row=usage(entry[0],entry[0],"Work");
            assertEquals(entry[1],ProviderUsage.providerLabel(row));
            assertEquals("Work  "+entry[1],ProviderUsage.rowLabel(row));
            assertTrue(ProviderUsage.details(row,true,100).startsWith("Work\n"+entry[1]+"\n"));
        }
        assertEquals("Work  OpenAI (ChatGPT)",ProviderUsage.rowLabel(usage("legacy","openai","Work")));
        // The reserved access wins over a misleading integration id.
        assertEquals("Google Gemini",ProviderUsage.providerLabel(usage("factory-google-"+uuid,"openai","Work")));
        assertEquals("Claude  Claude Agent (OpenCode)",ProviderUsage.rowLabel(usage("claude-agent","","Claude")));
        assertEquals("AI  Google Gemini",ProviderUsage.rowLabel(usage("factory-google-"+uuid,"","AI")));
        for(String name:new String[]{"OpenAI (ChatGPT)","OpenAI"," OpenAI ","My OpenAI (ChatGPT)"}){
            assertEquals(name,ProviderUsage.rowLabel(usage("legacy","openai",name)));
        }
        assertEquals("claude agent",ProviderUsage.rowLabel(usage("claude-agent","","claude agent")));
        JSONObject custom=usage("custom","custom","Mine");
        assertEquals("Mine",ProviderUsage.rowLabel(custom));
        assertTrue(ProviderUsage.details(custom,false,100).startsWith("Mine\ncustom\n"));
        assertNull(ProviderUsage.providerLabel(usage("factory-google-invalid","","Mine")));
        assertNull(ProviderUsage.providerLabel(usage("factory-github-copilot-invalid","","Mine")));
    }
    @Test public void remainingTimeDecreasesUsingBindingWindow()throws Exception{
        long duration=604800,reset=duration*1000+100;
        JSONObject binding=window(40.0,reset,null).put("duration_seconds",duration);
        JSONObject row=new JSONObject().put("windows",new JSONArray()
            .put(window(0.0,reset,"model")).put(window(90.0,reset,null)).put(binding));
        assertEquals(1.0,ProviderUsage.remainingTimeFraction(row,0,true),0.000001);
        assertEquals(1.0,ProviderUsage.remainingTimeFraction(row,100,true),0.000001);
        assertEquals(0.75,ProviderUsage.remainingTimeFraction(row,100+duration*250,true),0.000001);
        assertEquals(0.5,ProviderUsage.remainingTimeFraction(row,100+duration*500,true),0.000001);
        assertEquals(0.25,ProviderUsage.remainingTimeFraction(row,100+duration*750,true),0.000001);
        assertTrue(ProviderUsage.remainingTimeFraction(row,reset-1,true)<0.001);
        assertNull(ProviderUsage.remainingTimeFraction(row,reset,true));
        assertNull(ProviderUsage.remainingTimeFraction(row,100,false));
        binding.put("duration_seconds",0);
        assertNull(ProviderUsage.remainingTimeFraction(row,100,true));
        binding.put("duration_seconds",duration).put("resets_unix_ms",JSONObject.NULL);
        assertNull(ProviderUsage.remainingTimeFraction(row,100,true));
        binding.put("resets_unix_ms",reset);
        row.put("issue","request_failed");
        assertNull(ProviderUsage.remainingTimeFraction(row,100,true));
    }
    @Test public void connectedOpenaiSurvivesMissingOrEmptyQuotaEndpoint()throws Exception{
        for(boolean missing:new boolean[]{false,true}){
            ProviderUsage.Read result=ProviderUsage.read(path->{
                if(path.equals("/v1/models/usage")){
                    if(missing)throw new Api.HttpFailure(404);
                    return new JSONArray();
                }
                if(path.equals("/v1/model-settings"))return new JSONObject().put("accesses",new JSONArray()
                    .put(new JSONObject().put("id","factory-openai-legacy").put("name","OpenAI"))
                    .put(new JSONObject().put("id","disconnected").put("name","Disconnected")));
                return new JSONObject().put("state",path.contains("disconnected")?"not_connected":"ready");
            });
            assertNotNull(result.rows());
            assertEquals(1,result.rows().length());
            JSONObject row=result.rows().getJSONObject(0);
            assertEquals("OpenAI",row.getString("name"));
            assertNull(ProviderUsage.remaining(row,100,true));
            if(missing)assertTrue(result.error().contains("noch nicht"));
        }
    }
    @Test public void failedProviderDiscoveryIsNotAnEmptyActiveList()throws Exception{
        ProviderUsage.Read result=ProviderUsage.read(path->{throw new java.io.IOException("offline");});
        assertNull(result.rows());
        assertNotNull(result.error());
        ProviderUsage.Read empty=ProviderUsage.read(path->path.equals("/v1/models/usage")
            ?new JSONArray():new JSONObject().put("accesses",new JSONArray()));
        assertNotNull(empty.rows());
        assertEquals(0,empty.rows().length());
        assertNull(empty.error());
    }
    @Test public void checkingProviderStaysVisibleWithoutInventingAQuotaFailure()throws Exception{
        ProviderUsage.Read result=ProviderUsage.read(path->{
            if(path.equals("/v1/models/usage"))return new JSONArray();
            if(path.equals("/v1/model-settings"))return new JSONObject().put("accesses",new JSONArray()
                .put(new JSONObject().put("id","factory-test").put("name","Work")));
            return new JSONObject().put("state","checking");
        });
        assertNull(result.error());
        assertEquals(1,result.rows().length());
        assertEquals("Work",result.rows().getJSONObject(0).getString("name"));
        assertTrue(result.rows().getJSONObject(0).isNull("issue"));
    }

    @Test public void googleCloudModelQuotaAndSetupStatusMatchDesktop()throws Exception{
        JSONObject row=new JSONObject().put("name","Gemini").put("provider_id","google")
            .put("issue",JSONObject.NULL).put("windows",new JSONArray()
                .put(window(70.0,null,"flash requests").put("duration_seconds",60))
                .put(window(0.0,null,"pro requests").put("duration_seconds",86400)));
        assertEquals(0.0,ProviderUsage.remaining(row,100,true),0.001);
        assertNull(ProviderUsage.remainingTimeFraction(row,100,true));
        assertTrue(ProviderUsage.details(row,true,100).contains("verzögert"));
        assertTrue(ProviderUsage.details(row,true,100).contains("Minuten"));
        row.put("issue","cloud_configuration_required");
        assertNull(ProviderUsage.remaining(row,100,true));
        assertTrue(ProviderUsage.details(row,true,100).contains("Factory-Settings"));
        row.put("issue","cloud_metrics_unavailable");
        assertTrue(ProviderUsage.details(row,true,100).contains("keine passenden"));
        row.put("issue","authentication_required");
        assertTrue(ProviderUsage.details(row,true,100).contains("Monitoring Viewer"));
        for(String[] issue:new String[][]{
            {"cloud_permission_denied","HTTP 403"},{"cloud_resource_not_found","HTTP 404"},
            {"cloud_invalid_request","HTTP 400"},{"cloud_api_disabled","nicht aktiviert"},
            {"cloud_billing_required","kostenpflichtig"}}){
            row.put("issue",issue[0]);
            assertNull(ProviderUsage.remaining(row,100,true));
            assertTrue(ProviderUsage.details(row,true,100).contains(issue[1]));
        }
        row.put("issue",JSONObject.NULL).put("provider_id","openai");
        assertNull(ProviderUsage.remaining(row,100,true));
    }

    private JSONObject window(Double percent,Long reset,String scope)throws Exception{
        return new JSONObject().put("remaining_percent",percent==null?JSONObject.NULL:percent)
            .put("duration_seconds",18000).put("scope",scope==null?JSONObject.NULL:scope)
            .put("resets_unix_ms",reset==null?JSONObject.NULL:reset);
    }
    @Test public void limitsMatchDesktopAndDoNotConfuseMissingWithZero()throws Exception{
        JSONObject row=new JSONObject().put("name","ChatGPT").put("provider_id","openai")
            .put("plan","pro").put("issue",JSONObject.NULL).put("checked_unix_ms",100)
            .put("windows",new JSONArray().put(window(65.0,200L,null))
                .put(window(32.0,300L,null)).put(window(0.0,400L,"Special model")));
        assertEquals(32.0,ProviderUsage.remaining(row,100,true),0.001);
        assertNull(ProviderUsage.remaining(row,100,false));
        assertNull(ProviderUsage.remaining(row,200,true));
        row.put("windows",new JSONArray().put(window(0.0,300L,null)));
        assertEquals(0.0,ProviderUsage.remaining(row,100,true),0.001);
        row.put("issue","request_failed");
        assertNull(ProviderUsage.remaining(row,100,true));
        assertTrue(ProviderUsage.details(row,true,100).contains("automatisch"));
        row.put("issue","not_reported");
        assertTrue(ProviderUsage.details(row,true,100).contains("kein Restkontingent"));
        row.put("issue",JSONObject.NULL).put("windows",new JSONArray().put(window(null,null,null)));
        assertNull(ProviderUsage.remaining(row,100,true));
    }
    @Test public void resetCountdownMatchesDesktopAndBindingPercentage()throws Exception{
        long now=100;
        JSONObject binding=window(32.0,null,null);
        JSONObject row=new JSONObject().put("windows",new JSONArray().put(window(65.0,200L,null))
            .put(binding).put(window(0.0,300L,"model")));
        assertNull(ProviderUsage.resetCountdown(row,now,true));
        long[] minutes={7740,1440,1439,60,59,0};
        String[] labels={"5d 9h","1d 0h","23h 59m","1h 0m","59m","<1m"};
        for(int i=0;i<minutes.length;i++){
            binding.put("resets_unix_ms",now+minutes[i]*60000+1);
            assertEquals(labels[i],ProviderUsage.resetCountdown(row,now,true));
            assertNull(ProviderUsage.resetCountdown(row,now,false));
        }
        binding.put("resets_unix_ms",now);
        assertNull(ProviderUsage.resetCountdown(row,now,true));
        binding.put("resets_unix_ms",1000).put("remaining_percent",0);
        row.put("issue","request_failed");
        assertNull(ProviderUsage.resetCountdown(row,now,true));
    }
}
