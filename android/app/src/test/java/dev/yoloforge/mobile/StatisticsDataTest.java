package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public class StatisticsDataTest {
    @Test public void zeroMissingAndLargeDecimalsAreDistinct() throws Exception {
        assertEquals("Nicht erfasst",StatisticsData.value(null));
        assertEquals("Nicht erfasst",StatisticsData.value(new JSONObject("{\"value\":null}")));
        assertEquals("0",StatisticsData.value(new JSONObject("{\"value\":\"0\"}")));
        assertEquals("18446744073709551615",StatisticsData.value(new JSONObject("{\"value\":\"18446744073709551615\"}")));
        assertEquals("0.0000000123",StatisticsData.value(new JSONObject("{\"value\":\"0.0000000123\"}")));
    }
    @Test public void summaryLookupNeverAddsModelGroupsToTheTotal() throws Exception {
        JSONArray rows=new JSONArray("""
            [{"section":"tokens","metric":"total","dimension":"","value":"17"},
             {"section":"tokens","metric":"total","dimension":"[\\"work\\",\\"p\\",\\"m\\"]","value":"17"}]
            """);
        assertEquals("17",StatisticsData.value(StatisticsData.find(rows,"tokens","total")));
        assertNull(StatisticsData.find(rows,"tokens","reasoning"));
        assertEquals("reviewer · model / provider",StatisticsData.dimension("[\"reviewer\",\"provider\",\"model\"]"));
    }
    @Test public void everySectionHasItsSummaryAndMissingDetails() {
        for(String[] section:StatisticsData.SECTIONS)assertTrue(StatisticsData.metrics(section[0]).contains(section[2]));
        assertTrue(StatisticsData.metrics("files").contains("volume_added"));
        assertTrue(StatisticsData.metrics("time").contains("tool_sum_ms"));
        assertTrue(StatisticsData.metrics("time").contains("active_elapsed_ms"));
    }
    @Test public void automationMessagesAreChronologicalWithoutReorderingTheCache() throws Exception {
        var later=new ConversationHistory.Message("a",new JSONObject("{\"time\":{\"created\":20}}"),1,1,1);
        var earlier=new ConversationHistory.Message("b",new JSONObject("{\"time\":{\"created\":10}}"),2,2,2);
        var input=new java.util.ArrayList<>(java.util.List.of(later,earlier));
        assertEquals(java.util.List.of(earlier,later),ProjectAutomation.chronological(input));
        assertEquals(java.util.List.of(later,earlier),input);
    }
}
