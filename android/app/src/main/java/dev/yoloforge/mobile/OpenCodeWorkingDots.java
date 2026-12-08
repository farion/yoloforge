package dev.yoloforge.mobile;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.os.SystemClock;
import android.view.View;
import java.util.HashSet;
import java.util.Set;
import org.json.JSONObject;
import static dev.yoloforge.mobile.IntentFlow.*;

/** The eight-dot OpenCode wave, matching the timing and colors of the desktop indicator. */
final class OpenCodeWorkingDots extends View {
    private static final int COUNT=8;
    private static final int[] TRAIL={0xff7597f4,0xff5672c1,0xff3e5391,0xff2c3c6a,0xff202c4d,0xff1b243d};
    private final Paint paint=new Paint();
    private final float unit=getResources().getDisplayMetrics().density;
    private boolean active;

    OpenCodeWorkingDots(Context context){
        super(context);
        setContentDescription("OpenCode arbeitet");
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_YES);
        setBackgroundColor(android.graphics.Color.BLACK);
    }

    void update(IntentFlow flow,JSONObject run,boolean follow,JSONObject pending,Set<String> submitted,boolean promptInProgress){
        display(isWorking(flow,run,follow,pending,submitted,promptInProgress),false);
    }

    void display(boolean active,boolean alwaysVisible){
        this.active=active;
        setVisibility(active||alwaysVisible?VISIBLE:GONE);
        setImportantForAccessibility(active?IMPORTANT_FOR_ACCESSIBILITY_YES:IMPORTANT_FOR_ACCESSIBILITY_NO);
        invalidate();
    }

    boolean active(){return active;}

    static boolean isWorking(IntentFlow flow,JSONObject run,boolean follow,JSONObject pending,Set<String> submitted,boolean promptInProgress){
        String phase=phase(run);
        if(!promptInProgress&&(!live(run)||"failed".equals(phase)||"interrupted".equals(phase)))return false;
        if("finalizing".equals(phase))return true;
        String root=root(run), id=field(run,"id");
        Set<String> commands=new HashSet<>();
        if(follow&&!root.isEmpty())for(JSONObject command:flow.sessionRuns(root))commands.add(command.optString("id"));
        if(!id.isEmpty())commands.add(id);
        String session=follow&&!root.isEmpty()?"ses_factory_"+root.replace("-",""):null;
        JSONObject body=child(pending,"body");
        for(JSONObject q:flow.list("questions")){
            if(!(commands.contains(q.optString("command_id"))||q.optString("session_id").equals(session))||!MainActivity.questionOpen(q))continue;
            String question=q.optString("id");long revision=q.optLong("revision");
            if(submitted.contains(question+":"+revision))continue;
            if(body!=null&&field(pending,"path").equals("/v1/questions/"+question+"/answer")&&body.optLong("expected_revision",-1)==revision)continue;
            return false;
        }
        return true;
    }

    @Override protected void onDraw(Canvas canvas){
        super.onDraw(canvas);
        final int pass=(COUNT+TRAIL.length-1)*50, turn=pass+220;
        int phase=active?(int)(SystemClock.uptimeMillis()%(turn+pass+450)):pass;
        boolean right=phase<turn;
        int elapsed=right?phase:phase-turn, head=elapsed/50;
        float fade=1f-0.35f*Math.max(0,elapsed-pass)/(right?220:450);
        for(int i=0;i<COUNT;i++){
            int age=head-(right?i:COUNT-1-i);
            boolean lit=active&&age>=0&&age<TRAIL.length;
            if(lit)paint.setColor(TRAIL[age]);else paint.setARGB(255,(int)(48*fade),(int)(64*fade),(int)(102*fade));
            float x=(14+10*i)*unit, y=getHeight()/2f, radius=(lit?4f:1.5f)*unit;
            canvas.drawRect(x-radius,y-radius,x+radius,y+radius,paint);
        }
        if(active&&isShown()&&getWindowVisibility()==VISIBLE)postInvalidateDelayed(50);
    }
}
