package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;

/** Project identity, never an AgentSession row, selects the Engineer entry. */
final class ProjectEngineer {
    private ProjectEngineer() {}

    static boolean isEngineer(String role) { return "engineer".equals(role); }

    static boolean openRequest(String method,String path) {
        return "POST".equals(method)&&path.matches("/v1/projects/[^/?]+/(project-engineer|release-agent)");
    }

    static JSONObject direct(JSONArray directs, String project) {
        if (directs == null) return null;
        for (int i = 0; i < directs.length(); i++) {
            JSONObject direct = directs.optJSONObject(i);
            if (direct != null && direct.optBoolean("release_agent")
                    && project.equals(direct.optString("project_id"))) return direct;
        }
        return null;
    }
}
