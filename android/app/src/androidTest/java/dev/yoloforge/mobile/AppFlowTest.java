package dev.yoloforge.mobile;

import android.app.Activity;
import android.app.NotificationManager;
import android.content.Intent;
import android.graphics.Rect;
import android.os.Build;
import android.os.SystemClock;
import android.view.InputDevice;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.inspector.WindowInspector;
import android.widget.Button;
import android.widget.EditText;
import android.widget.TextView;
import android.widget.Spinner;
import android.widget.Toolbar;
import androidx.test.platform.app.InstrumentationRegistry;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.*;
import static org.junit.Assume.assumeNotNull;
import static org.junit.Assume.assumeTrue;
import org.json.JSONObject;

/** Real Rust-server acceptance supplied by scripts/smoke-android.py; no model calls. */
@RunWith(AndroidJUnit4.class)
public final class AppFlowTest {
    @Test public void conversationStartsWithSkeletonInsteadOfPromptInvitation(){
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var viewport=new ConversationViewport(instrumentation.getTargetContext());
            View loading=viewport.getChildAt(1);
            assertTrue(loading instanceof ContentSkeleton);
            assertEquals(View.VISIBLE,loading.getVisibility());
            assertEquals(View.GONE,viewport.startPanel.getVisibility());
            viewport.showLoading(false);
            viewport.showPromptHint(true);
            assertEquals(View.VISIBLE,viewport.startPanel.getVisibility());
            viewport.showLoading(true);
            assertEquals(View.VISIBLE,loading.getVisibility());
            assertEquals(View.GONE,viewport.startPanel.getVisibility());
        });
    }

    @Test public void pillsKeepWhiteTextAndIconsForEveryStatusColor() {
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        var context=instrumentation.getTargetContext();
        instrumentation.runOnMainSync(()->{
            TextView status=FactoryStyle.statusPill(context,"Status",FactoryStyle.BLUE);
            for(int color:new int[]{FactoryStyle.GREEN,FactoryStyle.BLUE,FactoryStyle.PURPLE,
                    FactoryStyle.AMBER,FactoryStyle.RED,FactoryStyle.MUTED}){
                assertWhitePill(FactoryStyle.pill(context,"Pill",color),color,false);
                assertWhitePill(FactoryStyle.statusPill(context,"Status",color),color,true);
                FactoryStyle.updateStatusPill(status,"Neuer Status",color);
                assertWhitePill(status,color,true);
                assertWhitePill(FactoryStyle.intentCardStatusPill(context,"INT-1","Status",color),
                    color,color!=FactoryStyle.MUTED);
            }
            for(var phase:IntentFlow.PhaseStatus.values()){
                FactoryStyle.updatePhasePill(status,"Phase",phase);
                assertWhitePill(status,phase.color,phase.icon!=0);
            }
            assertWhiteDrawable(FactoryStyle.intentCardAcceptAction(context,
                R.drawable.ic_check_circle,"Accept").getDrawable());
        });
    }

    @Test public void acceptanceActionSitsOutsideCardAtFullHeightOnPhoneAndDesktopWidths() {
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var context=instrumentation.getTargetContext();
            for(int width:new int[]{320,960}){
                var list=new android.widget.LinearLayout(context);
                list.setOrientation(android.widget.LinearLayout.VERTICAL);
                var card=new android.widget.LinearLayout(context);
                card.setMinimumHeight(FactoryStyle.dp(context,120));
                var params=new android.widget.LinearLayout.LayoutParams(-1,-2);
                params.bottomMargin=FactoryStyle.dp(context,10);
                list.addView(card,params);
                var action=FactoryStyle.intentCardAcceptAction(context,R.drawable.ic_check_circle,"Accept");
                var background=android.graphics.Bitmap.createBitmap(48,48,android.graphics.Bitmap.Config.ARGB_8888);
                action.getBackground().setBounds(0,0,48,48);
                action.getBackground().draw(new android.graphics.Canvas(background));
                assertEquals(FactoryStyle.PURPLE,background.getPixel(24,24));
                background.recycle();
                assertWhiteDrawable(action.getDrawable());
                assertEquals(android.widget.ImageView.ScaleType.FIT_CENTER,action.getScaleType());
                assertEquals(action.getPaddingLeft(),action.getPaddingRight());
                assertEquals(action.getPaddingTop(),action.getPaddingBottom());
                var opened=new java.util.concurrent.atomic.AtomicBoolean();
                var accepted=new java.util.concurrent.atomic.AtomicBoolean();
                card.setOnClickListener(v->opened.set(true));
                action.setOnClickListener(v->accepted.set(true));
                var row=FactoryStyle.attachIntentCardAction(list,card,action);
                list.measure(View.MeasureSpec.makeMeasureSpec(FactoryStyle.dp(context,width),View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(0,View.MeasureSpec.UNSPECIFIED));
                list.layout(0,0,list.getMeasuredWidth(),list.getMeasuredHeight());
                assertSame(card.getParent(),action.getParent());
                assertSame(row,card.getParent());
                assertSame(list,row.getParent());
                assertEquals(FactoryStyle.dp(context,10),
                    ((android.widget.LinearLayout.LayoutParams)row.getLayoutParams()).bottomMargin);
                assertEquals(FactoryStyle.dp(context,8),action.getLeft()-card.getRight());
                assertEquals(FactoryStyle.dp(context,48),action.getWidth());
                assertEquals(card.getHeight(),action.getHeight());
                assertEquals(card.getTop(),action.getTop());
                assertFalse(action.getBackground() instanceof android.graphics.drawable.InsetDrawable);
                row.setTranslationX(24);
                row.setAlpha(0.5f);
                assertEquals(24f,((View)action.getParent()).getTranslationX(),0f);
                assertEquals(0.5f,((View)action.getParent()).getAlpha(),0f);
                action.performClick();
                assertTrue(accepted.get());assertFalse(opened.get());
            }
        });
    }

    private static void assertWhitePill(TextView pill,int color,boolean hasIcon) {
        assertEquals(android.graphics.Color.WHITE,pill.getCurrentTextColor());
        int expectedFill=0xff000000|(((color>>16&255)*45+32*55)/100<<16)
            |(((color>>8&255)*45+51*55)/100<<8)|((color&255)*45+75*55)/100;
        assertEquals(expectedFill,((android.graphics.drawable.GradientDrawable)pill.getBackground())
            .getColor().getDefaultColor());
        var icon=pill.getCompoundDrawablesRelative()[0];
        if(hasIcon)assertWhiteDrawable(icon);
        else assertNull(icon);
    }

    private static void assertWhiteDrawable(android.graphics.drawable.Drawable icon) {
        assertNotNull(icon);
        var bounds=new Rect(icon.getBounds());
        var bitmap=android.graphics.Bitmap.createBitmap(48,48,android.graphics.Bitmap.Config.ARGB_8888);
        icon.setBounds(0,0,48,48);
        icon.draw(new android.graphics.Canvas(bitmap));
        icon.setBounds(bounds);
        int opaquePixels=0;
        for(int y=0;y<48;y++)for(int x=0;x<48;x++){
            int pixel=bitmap.getPixel(x,y);
            if(android.graphics.Color.alpha(pixel)==255){
                assertEquals(android.graphics.Color.WHITE,pixel);
                opaquePixels++;
            }
        }
        bitmap.recycle();
        assertTrue("Icon must contain visible white pixels",opaquePixels>0);
    }

    @Test public void overviewShowsRoutingAndWaitsForAcceptance() throws Exception {
        IntentFlow flow=new IntentFlow(null);
        JSONObject ticket=new JSONObject().put("status","backlog");
        assertEquals(IntentFlow.ROUTING,flow.stage(ticket));
        ticket.put("draft",true).put("status","draft");
        assertEquals(-1,flow.stage(ticket));
        ticket.put("draft",false).put("status","waiting_acceptance").put("state_changed_unix_ms",1);
        assertEquals(IntentFlow.RESULT,flow.stage(ticket));
        ticket.put("status","accepted");
        assertEquals(-1,flow.stage(ticket));
        ticket.put("status","cancelled");
        assertEquals(-1,flow.stage(ticket));
    }

    @Test public void intentTitleUsesAStaticPlaceholderUntilGenerated() throws Exception {
        JSONObject task = new JSONObject().put("prompt", "Original prompt");
        assertEquals("Intent wird bearbeitet...",MainActivity.intentTitle(task));
        task.put("intent_title_requested_unix_ms",System.currentTimeMillis());
        assertEquals("Intent wird bearbeitet...",MainActivity.intentTitle(task));
        task.put("intent_title","Originalauftrag zusammenfassen");
        assertEquals("Originalauftrag zusammenfassen",MainActivity.intentTitle(task));
    }

    @Test public void untitledSubmittedIntentShowsAnalysisUntilNamed() throws Exception {
        IntentFlow flow=new IntentFlow(null);
        JSONObject ticket=new JSONObject().put("prompt","Original prompt");
        for(String state:new String[]{"backlog","ready","dispatch_preparing","dispatching"}){
            ticket.put("status",state);
            assertTrue(IntentFlow.analyzing(ticket));
            assertEquals("Analysiere Intent",flow.status(ticket));
        }
        for(String state:new String[]{"draft","waiting_runner","dispatch_blocked"}){
            ticket.put("status",state);
            assertFalse(IntentFlow.analyzing(ticket));
            assertEquals(IntentFlow.state(ticket).label(true),flow.status(ticket));
        }
        ticket.put("status","backlog").put("intent_title","Generierter Name");
        assertFalse(IntentFlow.analyzing(ticket));
        assertEquals(IntentState.Backlog.label(true),flow.status(ticket));
        ticket.remove("intent_title");ticket.remove("prompt");
        assertFalse(IntentFlow.analyzing(ticket));
    }


    private Activity activity;
    private final android.app.Instrumentation instrument = InstrumentationRegistry.getInstrumentation();

    @Test public void projectDeleteStaysCompactAndExplainsItsDisabledConfirmation() throws Exception {
        assumeTrue(Build.VERSION.SDK_INT>=29);
        var context=instrument.getTargetContext();
        Vault vault=new Vault(context);
        JSONObject credentials=vault.get("credentials");
        vault.put("credentials",null);
        var main=(MainActivity)instrument.startActivitySync(new Intent(context,MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        android.app.Dialog[] dialog={null};
        try {
            activity=main;
            waitView("Anmelden",false);
            JSONObject project=new JSONObject().put("name","Testprojekt");
            instrument.runOnMainSync(()->dialog[0]=main.confirmProjectDeletion(project));
            var laidOut=new java.util.concurrent.CountDownLatch(1);
            instrument.runOnMainSync(()->{
                View decor=dialog[0].getWindow().getDecorView();
                if(decor.isLaidOut())laidOut.countDown();
                else decor.addOnLayoutChangeListener((v,l,t,r,b,ol,ot,or,ob)->laidOut.countDown());
            });
            assertTrue("Dialog did not lay out",laidOut.await(3,java.util.concurrent.TimeUnit.SECONDS));
            String reason="Gib zur Bestätigung den vollständigen Projektnamen ein.";
            int[] location=new int[2];
            instrument.runOnMainSync(()->{
                View decor=dialog[0].getWindow().getDecorView();
                View viewport=main.getWindow().getDecorView();
                Button delete=dialog[0].findViewById(android.R.id.button1);
                assertTrue("Dialog width "+decor.getWidth()+" of "+viewport.getWidth(),
                        decor.getWidth()>delete.getWidth()&&decor.getWidth()<viewport.getWidth());
                assertTrue("Dialog height "+decor.getHeight()+" of "+viewport.getHeight(),
                        decor.getHeight()>0&&decor.getHeight()<viewport.getHeight()*0.65f);
                View back=find(decor,"Zurück",false);
                assertNotNull(back);
                assertSame(back,((ViewGroup)back.getParent()).getChildAt(0));
                assertNull(find(decor,"Schließen",false));
                assertFalse(delete.isEnabled());
                assertEquals(reason,delete.getTooltipText());
                delete.getLocationOnScreen(location);
                location[0]+=delete.getWidth()/2;location[1]+=delete.getHeight()/2;
            });
            long now=SystemClock.uptimeMillis();
            sendPointer(now,MotionEvent.ACTION_DOWN,InputDevice.SOURCE_TOUCHSCREEN,location);
            try {
                assertTrue("Dialog tooltip was not displayed",waitForTooltip(reason,true));
            } finally {
                sendPointer(now,MotionEvent.ACTION_UP,InputDevice.SOURCE_TOUCHSCREEN,location);
            }
            instrument.runOnMainSync(()->assertTrue(dialog[0].isShowing()));
        } finally {
            instrument.runOnMainSync(()->{if(dialog[0]!=null)dialog[0].dismiss();main.finish();});
            vault.put("credentials",credentials);
        }
    }

    @Test public void disabledActionShowsItsReasonOnHoverAndTouchWithoutClicking() throws Exception {
        assumeTrue(Build.VERSION.SDK_INT>=29);
        var context=instrument.getTargetContext();
        Vault vault=new Vault(context);
        JSONObject credentials=vault.get("credentials");
        vault.put("credentials",null);
        activity=instrument.startActivitySync(new Intent(context,MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        try {
            View button=waitView("Anmelden",false);
            String reason="Die Anmeldung läuft bereits.";
            var clicks=new java.util.concurrent.atomic.AtomicInteger();
            int[] location=new int[2];
            instrument.runOnMainSync(()->{
                button.setOnClickListener(v->clicks.incrementAndGet());
                FactoryStyle.actionAvailability(button,reason,"Anmelden");
                button.getLocationOnScreen(location);
                location[0]+=button.getWidth()/2;location[1]+=button.getHeight()/2;
            });
            long now=SystemClock.uptimeMillis();
            sendPointer(now,MotionEvent.ACTION_DOWN,InputDevice.SOURCE_TOUCHSCREEN,location);
            sendPointer(now,MotionEvent.ACTION_UP,InputDevice.SOURCE_TOUCHSCREEN,location);
            assertEquals(0,clicks.get());
            assertTrue(waitForTooltip(reason,false));

            now=SystemClock.uptimeMillis();
            sendPointer(now,MotionEvent.ACTION_DOWN,InputDevice.SOURCE_TOUCHSCREEN,location);
            try {
                assertTrue("Long press tooltip was not displayed",waitForTooltip(reason,true));
            } finally {
                sendPointer(now,MotionEvent.ACTION_UP,InputDevice.SOURCE_TOUCHSCREEN,location);
            }
            assertEquals(0,clicks.get());
            assertTrue("Touch tooltip did not close",waitForTooltip(reason,false));
            now=SystemClock.uptimeMillis();
            int[] away={location[0],location[1]-button.getHeight()};
            sendPointer(now,MotionEvent.ACTION_HOVER_MOVE,InputDevice.SOURCE_MOUSE,away);
            sendPointer(now,MotionEvent.ACTION_HOVER_MOVE,InputDevice.SOURCE_MOUSE,location);
            assertTrue("Mouse tooltip was not displayed",waitForTooltip(reason,true));
            sendPointer(now,MotionEvent.ACTION_HOVER_MOVE,InputDevice.SOURCE_MOUSE,away);
            assertTrue("Mouse tooltip did not close",waitForTooltip(reason,false));
            instrument.runOnMainSync(()->{
                FactoryStyle.actionAvailability(button,null,"Anmelden");
                assertTrue(button.isEnabled());
                assertEquals("Anmelden",button.getTooltipText());
            });
        } finally {
            instrument.runOnMainSync(()->activity.finish());
            vault.put("credentials",credentials);
        }
    }

    @Test public void loadingOverlayExplainsWhyItBlocksTheUnderlyingAction() throws Exception {
        assumeTrue(Build.VERSION.SDK_INT>=29);
        var context=instrument.getTargetContext();
        Vault vault=new Vault(context);
        JSONObject credentials=vault.get("credentials");
        vault.put("credentials",null);
        activity=instrument.startActivitySync(new Intent(context,MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        try {
            View underlying=waitView("Anmelden",false);
            String reason="Der Factory-Stand wird gerade geladen.";
            var clicks=new java.util.concurrent.atomic.AtomicInteger();
            int[] location=new int[2];
            instrument.runOnMainSync(()->{
                underlying.getLocationOnScreen(location);
                location[0]+=underlying.getWidth()/2;location[1]+=underlying.getHeight()/2;
                underlying.setOnClickListener(v->clicks.incrementAndGet());
                ((MainActivity)activity).loading(reason);
            });
            instrument.waitForIdleSync();
            long now=SystemClock.uptimeMillis();
            sendPointer(now,MotionEvent.ACTION_DOWN,InputDevice.SOURCE_TOUCHSCREEN,location);
            sendPointer(now,MotionEvent.ACTION_UP,InputDevice.SOURCE_TOUCHSCREEN,location);
            assertEquals(0,clicks.get());
            now=SystemClock.uptimeMillis();
            sendPointer(now,MotionEvent.ACTION_DOWN,InputDevice.SOURCE_TOUCHSCREEN,location);
            try {
                assertTrue("Overlay touch tooltip was not displayed",waitForTooltip(reason,true));
            } finally {
                sendPointer(now,MotionEvent.ACTION_UP,InputDevice.SOURCE_TOUCHSCREEN,location);
            }
            assertEquals(0,clicks.get());
            assertTrue(waitForTooltip(reason,false));
            now=SystemClock.uptimeMillis();
            int[] away={location[0],location[1]-underlying.getHeight()};
            sendPointer(now,MotionEvent.ACTION_HOVER_MOVE,InputDevice.SOURCE_MOUSE,away);
            sendPointer(now,MotionEvent.ACTION_HOVER_MOVE,InputDevice.SOURCE_MOUSE,location);
            assertTrue("Overlay mouse tooltip was not displayed",waitForTooltip(reason,true));
        } finally {
            instrument.runOnMainSync(()->activity.finish());
            vault.put("credentials",credentials);
        }
    }

    private void sendPointer(long down,int action,int source,int[] location){
        var pointer=new MotionEvent.PointerProperties();
        pointer.id=0;pointer.toolType=source==InputDevice.SOURCE_MOUSE?MotionEvent.TOOL_TYPE_MOUSE:MotionEvent.TOOL_TYPE_FINGER;
        var point=new MotionEvent.PointerCoords();
        point.x=location[0];point.y=location[1];point.pressure=source==InputDevice.SOURCE_TOUCHSCREEN?1:0;
        MotionEvent event=MotionEvent.obtain(down,SystemClock.uptimeMillis(),action,1,
                new MotionEvent.PointerProperties[]{pointer},new MotionEvent.PointerCoords[]{point},0,0,1,1,0,0,source,0);
        try { assertTrue(instrument.getUiAutomation().injectInputEvent(event,true)); }
        finally { event.recycle(); }
    }

    private boolean waitForTooltip(String text,boolean visible) throws InterruptedException {
        long deadline=SystemClock.uptimeMillis()+3000;
        boolean[] found={false};
        do {
            instrument.runOnMainSync(()->found[0]=WindowInspector.getGlobalWindowViews().stream()
                    .anyMatch(view->hasVisibleTooltipText(view,text)));
            if(found[0]==visible)return true;
            Thread.sleep(40);
        }while(SystemClock.uptimeMillis()<deadline);
        return false;
    }

    private static final String SNAPSHOT="POST "+Api.VIEW_PATH, PROJECT="/v1/projects/demo",
        NOTICES="GET /v1/notifications", MARK_READ="POST /v1/notifications/read",
        ARCHIVE="GET /v1/commands/run/archive?after=";

    private static JSONObject demo(boolean paused) throws Exception {
        return new JSONObject("{\"id\":\"demo\",\"name\":\"Testprojekt\",\"revision\":1,"
            +"\"repository\":\"factory:managed\",\"base_branch\":\"main\"}").put("paused",paused);
    }

    private static String snapshot(boolean paused) throws Exception {
        return new JSONObject("{\"streams\":[{\"id\":\"stream\",\"project_id\":\"demo\",\"goal\":\"Testsession\"}],"
            +"\"commands\":[{\"id\":\"run\",\"stream_id\":\"stream\",\"kind\":\"run_agent\",\"state\":\"succeeded\"}],"
            +"\"tickets\":[{\"id\":\"intent\",\"project_id\":\"demo\",\"status\":\"backlog\",\"prompt\":\"Testintent\",\"intent_title\":\"Testintent\"}]}")
            .put("server_capabilities",new org.json.JSONArray().put(IntentState.CAPABILITY))
            .put("projects",new org.json.JSONArray().put(demo(paused))).toString();
    }

    @FunctionalInterface private interface FactoryFlow {void run(DelayedFactory factory,Vault vault) throws Exception;}

    private void withDelayedFactory(FactoryFlow flow) throws Exception {
        assumeTrue(Build.VERSION.SDK_INT>=29);
        var context=instrument.getTargetContext();
        Vault vault=new Vault(context);
        var credentials=vault.get("credentials");var pending=vault.get("pending");
        vault.put("credentials",null);vault.put("pending",null);
        try(DelayedFactory factory=new DelayedFactory()){
            factory.reply(SNAPSHOT,200,snapshot(false));
            activity=instrument.startActivitySync(new Intent(context,MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            try {
                fill("Factory-Adresse (HTTPS)",factory.endpoint());fill("Zugangsschlüssel","test-key");
                flow.run(factory,vault);
            }finally{
                instrument.runOnMainSync(()->activity.finish());
                vault.put("project-choice:"+factory.endpoint(),null);
            }
        }finally{vault.put("credentials",credentials);vault.put("pending",pending);}
    }

    @Test public void connectionMovesToMenuAndCanBeDisconnectedWhileRetrying() throws Exception {
        withDelayedFactory((factory,vault)->{
            factory.reply(SNAPSHOT,200,new JSONObject(snapshot(false)).put("server_version","1.2.3-test").toString());
            factory.reply("GET /v1/me",200,"{\"role\":\"operator\"}");
            click("Anmelden");
            waitView("Navigation öffnen",false);
            instrument.runOnMainSync(()->{
                View decor=activity.getWindow().getDecorView();
                assertNull(find(decor,"App-Einstellungen",false));
                assertNull(findLabel(decor,"Verbunden"));
                assertNull(findLabel(decor,"Verbunden · "+android.net.Uri.parse(factory.endpoint()).getAuthority()));
            });
            click("Navigation öffnen");
            View status=(View)waitLabel("Factory").getParent().getParent();
            View settings=waitView("App-Einstellungen",false);
            instrument.runOnMainSync(()->{
                var strip=(ConnectionHeaderView)status.getParent().getParent();
                var rows=(ViewGroup)strip.getParent();
                assertSame(rows.getChildAt(0),strip);
                assertTrue(strip.getY()<settings.getY());
                assertTrue(status.getContentDescription().toString().contains("Verbunden"));
                status.performClick();
            });
            waitLabel("Factory-Verbindung");waitLabel("Dieses Gerät");waitLabel("Factory-Server");
            waitLabel(factory.endpoint());waitLabel("1.2.3-test");waitLabel("operator");
            waitView("Trennen",false);click("Zurück");click("Navigation öffnen");

            String health="GET /v1/health";
            factory.reply(health,503,"{}");
            View retry=(View)waitLabel("Factory").getParent().getParent();
            instrument.runOnMainSync(retry::performClick);
            waitLabel("Verbinde...");
            waitLabel("1.2.3-test");
            String draftKey="draft:"+factory.endpoint()+":demo";
            try{
                vault.put(draftKey,new JSONObject().put("prompt","Lokaler Entwurf"));
                vault.put("pending",new JSONObject().put("base",factory.endpoint()));
                click("Trennen");waitView("Anmelden",false);
                View endpoint=waitView("Factory-Adresse (HTTPS)",true);
                instrument.runOnMainSync(()->assertEquals(factory.endpoint(),((EditText)endpoint).getText().toString()));
                assertNull(vault.get("credentials"));
                assertEquals("Lokaler Entwurf",vault.get(draftKey).getString("prompt"));
                assertEquals(factory.endpoint(),vault.get("pending").getString("base"));
            }finally{vault.put(draftKey,null);}
        });
    }

    private int[] center(View view) {
        int[] point=new int[2];
        instrument.runOnMainSync(()->{
            assertTrue("Control has not been laid out",view.getWidth()>0&&view.getHeight()>0);
            var visible=new android.graphics.Rect();view.getLocationOnScreen(point);
            assertTrue("Control is outside its viewport: "+view.getContentDescription()+" at "+java.util.Arrays.toString(point),view.getLocalVisibleRect(visible));
            point[0]+=visible.centerX();point[1]+=visible.centerY();
        });
        return point;
    }

    private View windowControl(String text,boolean edit) throws Exception {
        return windowControl(text,edit,false);
    }

    private View windowControl(String text,boolean edit,boolean focusedWindow) throws Exception {
        long deadline=SystemClock.uptimeMillis()+5000;
        do {
            View[] found={null};
            instrument.runOnMainSync(()->{
                for(View window:WindowInspector.getGlobalWindowViews()){
                    if(focusedWindow&&!window.hasWindowFocus())continue;
                    View view=find(window,text,edit);
                    if(view!=null&&view.getWidth()>0&&view.getHeight()>0)found[0]=view;
                }
            });
            if(found[0]!=null)return found[0];
            Thread.sleep(30);
        }while(SystemClock.uptimeMillis()<deadline);
        throw new AssertionError("Missing laid-out control: "+text);
    }

    private void tap(int[] point){
        long now=SystemClock.uptimeMillis();
        sendPointer(now,MotionEvent.ACTION_DOWN,InputDevice.SOURCE_TOUCHSCREEN,point);
        sendPointer(now,MotionEvent.ACTION_UP,InputDevice.SOURCE_TOUCHSCREEN,point);
    }

    private void probeBlocked(String state,String reason,int[] point,Runnable stillBlocked) throws Exception {
        tap(point);stillBlocked.run();
        long now=SystemClock.uptimeMillis();
        sendPointer(now,MotionEvent.ACTION_DOWN,InputDevice.SOURCE_TOUCHSCREEN,point);
        try{assertTrue(state+": no visible long-press tooltip: "+reason,waitForTooltip(reason,true));}
        finally{sendPointer(now,MotionEvent.ACTION_UP,InputDevice.SOURCE_TOUCHSCREEN,point);}
        stillBlocked.run();
        assertTrue(state+": touch tooltip did not close",waitForTooltip(reason,false));
        now=SystemClock.uptimeMillis();
        sendPointer(now,MotionEvent.ACTION_HOVER_MOVE,InputDevice.SOURCE_MOUSE,new int[]{point[0],point[1]+28});
        sendPointer(now,MotionEvent.ACTION_HOVER_MOVE,InputDevice.SOURCE_MOUSE,point);
        assertTrue(state+": no visible mouse tooltip: "+reason,waitForTooltip(reason,true));
        sendPointer(now,MotionEvent.ACTION_HOVER_EXIT,InputDevice.SOURCE_MOUSE,point);
        stillBlocked.run();
    }

    private void probeRequest(DelayedFactory.Gate gate,String state,String reason,int[] point) throws Exception {
        gate.await();probeBlocked(state,reason,point,gate::assertSingleRequest);
    }

    @Test public void delayedSignInExplainsItsOverlayAndRejectsRepeatInput() throws Exception {
        withDelayedFactory((factory,vault)->{
            View login=windowControl("Anmelden",false);int[] point=center(login);
            try(var gate=factory.hold(SNAPSHOT,401,"{}")){
                tap(point);probeRequest(gate,"Anmeldung (abgelehnt)","Die Anmeldung läuft bereits.",point);
                instrument.runOnMainSync(()->assertFalse(login.isEnabled()));
            }
            long deadline=SystemClock.uptimeMillis()+5000;
            boolean[] enabled={false};
            do{instrument.runOnMainSync(()->enabled[0]=login.isEnabled());if(!enabled[0])Thread.sleep(25);}
            while(!enabled[0]&&SystemClock.uptimeMillis()<deadline);
            assertTrue("Sign-in must be enabled again after rejection",enabled[0]);
            assertNull(vault.get("credentials"));assertEquals(1,factory.count(SNAPSHOT));
            try(var gate=factory.hold(SNAPSHOT,200,snapshot(false))){
                tap(point);probeRequest(gate,"Anmeldung (erfolgreich)","Die Anmeldung läuft bereits.",point);
            }
            waitView("Navigation öffnen",false);
            assertEquals(factory.endpoint(),vault.get("credentials").getString("base"));
            assertEquals(2,factory.count(SNAPSHOT));
        });
    }

    private void selectDemo() throws Exception {
        click("Anmelden");click("Navigation öffnen");selectProject("Projekt auswählen","Testprojekt");
        waitView("Intent-Verarbeitung pausieren",false);
    }

    @Test public void projectChooserUsesNativeDropdownAndPreservesSelectionOnBack() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject sample=new JSONObject(snapshot(false));
            sample.getJSONArray("projects").put(demo(true).put("id","other").put("name","Anderes Projekt").put("key","AND"));
            factory.reply(SNAPSHOT,200,sample.toString());
            click("Anmelden");click("Navigation öffnen");
            selectProject("Projekt auswählen","Anderes Projekt");
            Spinner chooser=projectSpinner("Anderes Projekt");
            assertEquals("other",vault.get("project-choice:"+factory.endpoint()).getString("id"));

            instrument.runOnMainSync(chooser::performClick);
            var option=projectOption("Anderes Projekt");
            instrument.runOnMainSync(()->{
                assertNotSame(chooser.getRootView(),option.getRootView());
                assertEquals("Anderes Projekt",option.getText().toString());
                assertEquals("Anderes Projekt",chooser.getSelectedItem());
            });
            instrument.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
            waitForDetach(option);
            assertSame(chooser,projectSpinner("Anderes Projekt"));
            assertEquals("other",vault.get("project-choice:"+factory.endpoint()).getString("id"));
            assertNotNull(windowControl("Intent-Verarbeitung fortsetzen",false));
        });
    }

    @Test public void projectIdentityAndDialogBackFollowAndroidNavigation() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject sample=new JSONObject(snapshot(false));
            var projects=sample.getJSONArray("projects");
            projects.getJSONObject(0).put("key","DEMO");
            var image=android.graphics.Bitmap.createBitmap(128,128,android.graphics.Bitmap.Config.ARGB_8888);
            image.eraseColor(0xff42aaff);
            var png=new java.io.ByteArrayOutputStream();
            assertTrue(image.compress(android.graphics.Bitmap.CompressFormat.PNG,100,png));
            projects.put(new JSONObject().put("id","logo").put("name","Logoprojekt").put("key","LOGO")
                .put("logo",new JSONObject().put("png_base64",android.util.Base64.encodeToString(png.toByteArray(),android.util.Base64.NO_WRAP))));
            factory.reply(SNAPSHOT,200,sample.toString());

            click("Anmelden");waitLabel("Overview");assertFalse(controlExists("Zurück"));
            click("Navigation öffnen");
            Spinner trigger=projectSpinner("Projekt auswählen");
            instrument.runOnMainSync(trigger::performClick);
            var logoOption=projectOption("Logoprojekt");
            var plainOption=projectOption("Testprojekt");
            instrument.runOnMainSync(()->{
                assertNull(((android.widget.ImageView)((ViewGroup)plainOption.getParent()).getChildAt(0)).getDrawable());
                var drawable=(android.graphics.drawable.BitmapDrawable)((android.widget.ImageView)
                    ((ViewGroup)logoOption.getParent()).getChildAt(0)).getDrawable();
                assertNotNull(drawable);
                assertEquals(image.getPixel(64,64),drawable.getBitmap().getPixel(64,64));
            });
            tap(center(logoOption));waitForDetach(trigger);
            View overviewLogo=waitLabel("Projektlogo: Logoprojekt");
            instrument.runOnMainSync(()->{
                var drawable=(android.graphics.drawable.BitmapDrawable)((android.widget.ImageView)overviewLogo).getDrawable();
                assertEquals(image.getPixel(64,64),drawable.getBitmap().getPixel(64,64));
            });
            instrument.runOnMainSync(()->assertFalse(hasLabel(activity.getWindow().getDecorView(),"LOGO")));
            Spinner selected=projectSpinner("Logoprojekt");
            View add=waitView("+ Intent",false);
            View addChat=waitView("+ Chat",false);
            instrument.runOnMainSync(()->{
                TextView title=(TextView)selected.getSelectedView();
                assertEquals("Logoprojekt",title.getText().toString());
                assertEquals(0,title.getLayout().getEllipsisCount(0));
                var drawable=(android.graphics.drawable.BitmapDrawable)title.getCompoundDrawablesRelative()[0];
                assertNotNull(drawable);
                assertEquals(image.getPixel(64,64),drawable.getBitmap().getPixel(64,64));
                ViewGroup row=(ViewGroup)add.getParent();
                assertEquals("Intents",row.getContentDescription());
                assertSame(add,row.getChildAt(row.getChildCount()-1));
                assertEquals("+ Intent",((TextView)add).getText().toString());
                assertEquals("+ Chat",((TextView)addChat).getText().toString());
                assertTrue(add.getWidth()>0);
                assertEquals(add.getWidth(),addChat.getWidth());
                for(View action:new View[]{add,addChat}){
                    assertTrue(action.isEnabled());
                    assertNull(action.getBackgroundTintList());
                    var background=action.getBackground();
                    var pixels=android.graphics.Bitmap.createBitmap(action.getWidth(),action.getHeight(),
                        android.graphics.Bitmap.Config.ARGB_8888);
                    background.draw(new android.graphics.Canvas(pixels));
                    assertEquals(FactoryStyle.PRIMARY,pixels.getPixel(action.getWidth()/2,action.getHeight()/2));
                    pixels.recycle();
                    var params=(android.widget.LinearLayout.LayoutParams)action.getLayoutParams();
                    int gap=Math.round(12*action.getResources().getDisplayMetrics().density);
                    assertEquals(gap,params.getMarginStart());
                    ViewGroup actionRow=(ViewGroup)action.getParent();
                    View indicator=actionRow.getChildAt(actionRow.indexOfChild(action)-1);
                    if(indicator.getVisibility()==View.VISIBLE)
                        assertTrue(action.getLeft()-indicator.getRight()>=gap);
                }
            });
            click("+ Intent");
            View heading=waitLabel("neuer Intent");
            View projectLogo=waitLabel("Projektlogo: Logoprojekt");
            instrument.waitForIdleSync();
            instrument.runOnMainSync(()->{
                ViewGroup slot=(ViewGroup)projectLogo.getParent();
                ViewGroup header=(ViewGroup)heading.getParent();
                assertSame(header,slot.getParent());
                assertSame(heading,header.getChildAt(header.indexOfChild(slot)+1));
                assertTrue(projectLogo.getWidth()>0&&slot.getRight()<=heading.getLeft());
            });
            click("Zurück");waitLabel("Overview");click("Navigation öffnen");
            selectProject("LOGO · Logoprojekt","Testprojekt");assertLabel("DEMO");
            click("+ Intent");assertLabel("neuer Intent");assertLabel("DEMO");
            assertFalse(controlExists("Navigation öffnen"));assertFalse(controlExists("Entwurf schließen"));
            View back=windowControl("Zurück",false);
            instrument.runOnMainSync(()->assertSame(back,((ViewGroup)back.getParent()).getChildAt(0)));
            fill("Was soll bearbeitet werden?","Lokaler Testentwurf");
            click("Zurück");waitLabel("Overview");assertFalse(controlExists("Zurück"));
            click("Navigation öffnen");click("+ Intent");
            EditText restored=(EditText)waitView("Was soll bearbeitet werden?",true);
            instrument.runOnMainSync(()->assertEquals("Lokaler Testentwurf",restored.getText().toString()));
            instrument.runOnMainSync(()->((MainActivity)activity).getOnBackPressedDispatcher().onBackPressed());
            waitLabel("Overview");assertFalse(controlExists("Zurück"));
            click("Navigation öffnen");click("App-Einstellungen");click("Android-Benachrichtigungen");
            assertFalse(controlExists("Navigation öffnen"));click("Zurück");waitLabel("App-Einstellungen");
            click("Zurück");waitLabel("Overview");
        });
    }

    @Test public void intentAndSessionListsShowProjectCounts() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject sample=new JSONObject(snapshot(false));
            sample.getJSONArray("tickets")
                .put(new JSONObject("{\"id\":\"draft\",\"project_id\":\"demo\",\"status\":\"draft\",\"draft\":true,\"prompt\":\"Testentwurf\",\"intent_title\":\"Testentwurf\"}"))
                .put(new JSONObject("{\"id\":\"done\",\"project_id\":\"demo\",\"status\":\"cancelled\",\"prompt\":\"Testarchiv\",\"intent_title\":\"Testarchiv\"}"))
                .put(new JSONObject("{\"id\":\"other\",\"project_id\":\"other\",\"prompt\":\"Anderes Projekt\"}"));
            factory.reply(SNAPSHOT,200,sample.toString());
            click("Anmelden");click("Navigation öffnen");selectProject("Projekt auswählen","Testprojekt");
            ViewGroup intentRow=(ViewGroup)waitView("Intents",false);
            instrument.runOnMainSync(()->{
                int numericBadges=0;
                for(int i=0;i<intentRow.getChildCount();i++){
                    if(intentRow.getChildAt(i) instanceof TextView text&&text.isShown()&&text.getText().toString().matches("\\d+")){
                        assertEquals("1",text.getText().toString());
                        numericBadges++;
                    }
                }
                assertEquals(1,numericBadges);
            });
            click("Intents");
            assertFilterTabs(0,"Queue (1)","Entwurf (1)","Archiv (1)");
            assertLabel("Testintent");
            click("Entwurf (1)");
            assertFilterTabs(1,"Queue (1)","Entwurf (1)","Archiv (1)");
            assertLabel("Testentwurf");
            click("Archiv (1)");assertLabel("Testarchiv");
            fill("Intents durchsuchen …","ohne Treffer");
            assertLabel("Keine passenden Intents.");
            assertFilterTabs(2,"Queue (1)","Entwurf (1)","Archiv (1)");
            click("Navigation öffnen");click("Chats");
            assertFilterTabs(0,"Offen (1)","Geschlossen (0)");
            click("Geschlossen (0)");assertFilterTabs(1,"Offen (1)","Geschlossen (0)");
            click("Offen (1)");
            factory.reply("/v1/projects/demo/agents",200,"{\"implementer\":[],\"reviewer\":[],\"sessions\":[],\"cleanup\":{}}");
            click("Navigation öffnen");click("Agenten");
            click("Implementer");assertNotNull(windowControl("Keine aktiven Intents.",false,true));
        });
    }

    @Test public void chatsHeaderShowsDirectCreateAndRefreshActions() throws Exception {
        withDelayedFactory((factory,vault)->{
            selectDemo();click("Navigation öffnen");click("Chats");
            View create=windowControl("Neuer Chat",false);
            View refresh=windowControl("Aktualisieren",false);
            instrument.runOnMainSync(()->{
                assertTrue(create instanceof android.widget.ImageButton);
                assertTrue(refresh instanceof android.widget.ImageButton);
                assertSame(create.getParent(),refresh.getParent());
                ViewGroup header=(ViewGroup)create.getParent();
                assertEquals(header.indexOfChild(create)+1,header.indexOfChild(refresh));
                assertNull(find(header,"Weitere Aktionen",false));
            });
        });
    }

    @Test public void chatsMenuShowsInputIndicatorWithoutWorkingChats() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject sample=new JSONObject(snapshot(false));
            sample.put("directs",new org.json.JSONArray("""
                [{"id":"question","project_id":"demo","state":"open","current_command_id":"waiting"}]
                """));
            sample.getJSONArray("commands").put(new JSONObject("""
                {"id":"waiting","kind":"run_agent","state":"accepted","agent_progress":{"phase":"waiting_input"}}
                """));
            JSONObject navigation=new JSONObject().put("project_id","demo").put("working_agents",0).put("activity_working",0);
            factory.reply(SNAPSHOT,200,new JSONObject().put("snapshot",sample).put("navigation",navigation).toString());
            selectDemo();click("Navigation öffnen");
            ViewGroup row=(ViewGroup)waitView("Chats",false);
            instrument.runOnMainSync(()->{
                android.widget.ImageView indicator=(android.widget.ImageView)row.getChildAt(3);
                assertTrue(indicator.isShown());
                assertEquals("NEEDS_INPUTtrue:0",indicator.getTag());
                assertNotNull(indicator.getDrawable());
                assertNotNull(indicator.getColorFilter());
                assertNull(indicator.getAnimation());
                assertEquals("Eingabe nötig",indicator.getTooltipText());
            });
        });
    }

    @Test public void agentsMenuShowsWhiteCountAndHidesItWhenWorkEnds() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject reply=new JSONObject().put("snapshot",new JSONObject(snapshot(false)));
            JSONObject navigation=new JSONObject().put("project_id","demo").put("working_agents",4)
                .put("activity_working",1).put("activity_open",2);
            factory.reply(SNAPSHOT,200,reply.put("navigation",navigation).toString());
            selectDemo();click("Navigation öffnen");
            View row=waitLabel("Agenten");
            TextView badge=(TextView)waitLabel("4");
            instrument.runOnMainSync(()->{
                assertSame(row,badge.getParent());
                assertEquals(android.graphics.Color.WHITE,badge.getCurrentTextColor());
            });
            factory.reply(SNAPSHOT,200,reply.put("navigation",navigation.put("working_agents",0)).toString());
            long deadline=SystemClock.uptimeMillis()+12000;
            boolean[] hidden={false};
            do{
                instrument.runOnMainSync(()->hidden[0]=row.isShown()&&!badge.isShown());
                if(hidden[0])break;
                Thread.sleep(50);
            }while(SystemClock.uptimeMillis()<deadline);
            assertTrue("The open menu still shows a count after all agents stopped working",hidden[0]);
        });
    }

    @Test public void agentMenuFadesTheActualIconsAcrossRefreshAndReattachment() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject agents=new JSONObject("""
                {"sessions":[
                    {"role":"engineer","state":"accepted"},
                    {"role":"merger","state":"finalizing"},
                    {"role":"orchestrator","state":"waiting_input"},
                    {"role":"memorizer","state":"pending"},
                    {"role":"supervisor","state":"succeeded"}]}
                """);
            factory.reply("/v1/projects/demo/agents",200,agents.toString());
            selectDemo();click("Navigation öffnen");
            String[] roles={"Engineer","Integrator","Orchestrator","Memorizer","Supervisor"};
            android.widget.ImageView[] icons=new android.widget.ImageView[roles.length];
            for(int i=0;i<roles.length;i++){
                ViewGroup button=(ViewGroup)waitView(roles[i],false);
                int index=i;
                instrument.runOnMainSync(()->{
                    assertEquals("No separate activity wheel",1,button.getChildCount());
                    icons[index]=(android.widget.ImageView)button.getChildAt(0);
                });
            }
            long deadline=SystemClock.uptimeMillis()+12000;
            boolean[] loaded={false};
            do{
                instrument.runOnMainSync(()->loaded[0]=Boolean.TRUE.equals(icons[0].getTag())
                    &&Boolean.TRUE.equals(icons[1].getTag()));
                if(loaded[0])break;
                Thread.sleep(50);
            }while(SystemClock.uptimeMillis()<deadline);
            assertTrue("Agent session statuses must reach the navigation icons",loaded[0]);
            instrument.runOnMainSync(()->{
                for(int i=0;i<icons.length;i++){
                    assertEquals(i<2?FactoryStyle.BLUE:FactoryStyle.TEXT,AgentNavigationTest.iconColor(icons[i]));
                    if(i>=2)assertNull(icons[i].getAnimation());
                }
                var engineer=icons[0];
                ViewGroup parent=(ViewGroup)engineer.getParent();
                parent.removeView(engineer);
                assertNull(engineer.getAnimation());
                parent.addView(engineer);
                assertEquals(FactoryStyle.BLUE,AgentNavigationTest.iconColor(engineer));
                if(android.animation.ValueAnimator.areAnimatorsEnabled())
                    assertNotNull(engineer.getAnimation());
            });
            agents.getJSONArray("sessions").getJSONObject(0).put("state","waiting_input");
            agents.getJSONArray("sessions").getJSONObject(1).put("state","succeeded");
            factory.reply("/v1/projects/demo/agents",200,agents.toString());
            deadline=SystemClock.uptimeMillis()+12000;
            boolean[] idle={false};
            do{
                instrument.runOnMainSync(()->idle[0]=Boolean.FALSE.equals(icons[0].getTag())
                    &&Boolean.FALSE.equals(icons[1].getTag()));
                if(idle[0])break;
                Thread.sleep(50);
            }while(SystemClock.uptimeMillis()<deadline);
            assertTrue("The open navigation must stop fading when work ends",idle[0]);
            instrument.runOnMainSync(()->{
                for(var icon:icons){
                    assertEquals(FactoryStyle.TEXT,AgentNavigationTest.iconColor(icon));
                    assertNull(icon.getAnimation());
                }
            });
        });
    }

    @Test public void intentCardsCombineReferenceAndStatusInOnePill() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject sample=new JSONObject(snapshot(false));
            var tickets=sample.getJSONArray("tickets");
            tickets.getJSONObject(0).put("key","DEMO-1");
            tickets.put(new JSONObject("{\"id\":\"draft\",\"project_id\":\"demo\",\"status\":\"draft\",\"draft\":true,\"prompt\":\"Unnummerierter Entwurf\",\"intent_title\":\"Automatischer Draft-Titel\"}"));
            tickets.put(new JSONObject("{\"id\":\"archive\",\"key\":\"DEMO-2\",\"project_id\":\"demo\",\"status\":\"cancelled\",\"intent_title\":\"Testarchiv\"}"));
            factory.reply(SNAPSHOT,200,sample.toString());
            selectDemo();click("Overview");
            assertIntentPill("Testintent","DEMO-1: Eingereiht",FactoryStyle.AMBER);
            click("Navigation öffnen");click("Intents");
            assertIntentPill("Testintent","DEMO-1: Eingereiht",FactoryStyle.AMBER);
            click("Entwurf (1)");
            assertIntentPill("Automatischer Draft-Titel","Entwurf",FactoryStyle.MUTED);
            assertFalse(controlExists("Bearbeiten"));
            assertFalse(controlExists("Einreihen"));
            click("Archiv (1)");
            assertIntentPill("Testarchiv","DEMO-2: Abgebrochen",FactoryStyle.MUTED);
        });
    }

    @Test public void directsKeepTheirListLayoutAndAgentTilesOpenAssignments() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject sample=new JSONObject(snapshot(false));
            sample.put("directs",new org.json.JSONArray("""
                [{"id":"direct","project_id":"demo","reference":"DEMO-D1","state":"open"}]
                """));
            sample.getJSONArray("streams").put(new JSONObject("""
                {"id":"activity-stream","project_id":"demo","goal":"Projekt prüfen"}
                """));
            sample.getJSONArray("commands").put(new JSONObject("""
                {"id":"activity","stream_id":"activity-stream","kind":"run_agent","state":"accepted",
                 "agent_spec":{"role":"supervisor"},"agent_progress":{"phase":"starting","summary":"Projektstand lesen"}}
                """));
            JSONObject reply=new JSONObject().put("snapshot",sample)
                .put("activity_counts",new JSONObject().put("active",32).put("archive",0))
                .put("direct_counts",new JSONObject().put("active",5).put("archive",8));
            factory.reply(SNAPSHOT,200,reply.toString());

            selectDemo();click("Navigation öffnen");
            int chatsY=center(windowControl("Chats",false))[1];
            int intentsY=center(windowControl("Intents",false))[1];
            int overviewY=center(windowControl("Overview",false))[1];
            assertTrue(chatsY<intentsY&&intentsY<overviewY);
            click("Chats");
            assertFilterTabs(0,"Offen (5)","Archiviert (8)");
            assertIntentPill("Chat","DEMO-D1: Bereit für Prompt",FactoryStyle.BLUE);
            sample.getJSONArray("directs").getJSONObject(0).put("state","archived").put("root_command_id","direct-run");
            sample.put("session_titles",new JSONObject().put("ses_factory_directrun","Suche verbessern"));
            factory.reply(SNAPSHOT,200,reply.toString());
            click("Archiviert (8)");
            assertFilterTabs(1,"Offen (5)","Archiviert (8)");
            assertIntentPill("Suche verbessern","DEMO-D1: Archiviert",FactoryStyle.MUTED);
            sample.getJSONArray("directs").getJSONObject(0).put("state","open");
            factory.reply(SNAPSHOT,200,reply.toString());
            click("Offen (5)");
            assertFilterTabs(0,"Offen (5)","Archiviert (8)");
            factory.reply("/v1/projects/demo/agents",200,"""
                {"implementer":[{"id":"intent","title":"Testintent","key":"DEMO-1"},
                  {"id":"legacy","title":"Ohne Nummer"}],"reviewer":[],"sessions":[],"cleanup":{}}
                """);
            click("Navigation öffnen");click("Agenten");
            TextView pill=(TextView)windowControl("2 aktiv · im Rahmen eines Intents",false);
            View title=waitLabel("Implementer");
            instrument.runOnMainSync(()->{
                ViewGroup header=(ViewGroup)title.getParent();
                ViewGroup card=(ViewGroup)header.getParent();
                assertSame(pill,card.getChildAt(1));
                assertTrue(pill.getTop()>header.getBottom());
                assertTrue(pill.getBottom()<card.getChildAt(2).getTop());
                assertEquals(header.getWidth(),title.getRight());
            });
            tap(center(pill));
            assertNotNull(windowControl("Ohne Nummer",false,true));
            View assigned=windowControl("DEMO-1: Testintent",false,true);
            tap(center(assigned));waitLabel("Testintent");
        });
    }

    @Test public void blockedIntentOffersRecoveryDirectly() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject sample=new JSONObject(snapshot(false));
            sample.getJSONArray("commands").put(new JSONObject("{\"id\":\"prep\",\"stream_id\":\"stream\",\"kind\":\"prepare_workspace\",\"state\":\"failed\"}"));
            JSONObject ticket=sample.getJSONArray("tickets").getJSONObject(0);
            ticket.put("status","blocked").put("execution_command","prep").put("revision",1);
            sample.put("intent_problems",new org.json.JSONArray().put(new JSONObject("""
                {"ticket_id":"intent","command_id":"prep","reason":"Worktree fehlgeschlagen","solution":"retry_workspace"}
                """)));
            factory.reply(SNAPSHOT,200,sample.toString());
            click("Anmelden");click("Navigation öffnen");
            assertFalse(controlExists("Inbox"));
            click("Intents");click("Testintent");
            waitLabel("Testintent");
            assertLabel("Worktree fehlgeschlagen");
            View action=windowControl("Lösung annehmen",false);
            try(var recovery=factory.hold("POST /v1/tasks/intent/accept-solution",200,"{}")){
                click("Lösung annehmen");dialogNode("Annehmen");assertCompactConfirmationBounds();
                instrument.runOnMainSync(windowControl("Annehmen",false)::performClick);
                recovery.await();
                JSONObject request=new JSONObject(recovery.body);
                assertEquals("prep",request.getString("previous_command"));
                assertEquals(1,request.getLong("expected_revision"));
                ticket.put("status","backlog").put("execution_command",JSONObject.NULL).put("revision",2);
                factory.reply(SNAPSHOT,200,sample.toString());
            }
            waitForDetach(action);assertFalse(controlExists("Lösung annehmen"));
            assertLabel("Testintent");click("Zurück");waitLabel("Intents");
        });
    }

    @Test public void intentDetailKeepsNavigationAvailableAlongsideBack() throws Exception {
        withDelayedFactory((factory,vault)->{
            click("Anmelden");click("Navigation öffnen");click("Intents");click("Testintent");
            waitLabel("Testintent");
            View back=windowControl("Zurück",false);
            instrument.runOnMainSync(()->assertSame(back,((ViewGroup)back.getParent()).getChildAt(0)));
            click("Navigation öffnen");click("Overview");waitLabel("Overview");
            assertFalse(controlExists("Zurück"));
            click("Navigation öffnen");click("Intents");click("Testintent");waitLabel("Testintent");
            click("Zurück");waitLabel("Intents");
        });
    }

    @Test public void openCodeQuestionChoiceAppearsInReadOnlyPromptAndRequiresSubmit() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject sample=new JSONObject(snapshot(false));
            sample.getJSONArray("server_capabilities").put("question-answer-images-v1");
            JSONObject question=questionToolFixture();
            JSONObject image=new JSONObject().put("name","answer.png").put("mime","image/png").put("data","iVBORw0KGgo=");
            vault.put("opencode-reply:"+factory.endpoint()+":tool-question",new JSONObject().put("version",1)
                .put("fields",new JSONObject()).put("images",new org.json.JSONArray().put(image)));
            JSONObject run=sample.getJSONArray("commands").getJSONObject(0);
            run.put("state","accepted").put("agent_progress",new JSONObject().put("phase","waiting_input"));
            sample.put("questions",new org.json.JSONArray().put(question));
            factory.reply(SNAPSHOT,200,sample.toString());
            String window="GET /v1/commands/run/archive/window?conversation=true";
            factory.reply(window,200,new JSONObject().put("latest_sequence",1).put("entries",new org.json.JSONArray()
                .put(conversationEntry("tool",1,1,"Ich brauche eine Auswahl."))).toString());
            factory.reply(window+"&after=1",200,"{\"next_after\":1,\"entries\":[]}");
            click("Anmelden");click("Navigation öffnen");click("Chats");click("Testsession");
            View option=windowControl("Zeitnah umsetzen",false);
            EditText input=(EditText)windowControl("OpenCode-Prompt",true);
            View submit=windowControl("Antwort abgeben",false);
            View attach=windowControl("Bilder hinzufügen",false);
            instrument.runOnMainSync(()->{
                assertSame(activity.getWindow().getDecorView(),option.getRootView());
                assertFalse(input.isEnabled());assertFalse(submit.isEnabled());
                assertFalse(hasLabel(activity.getWindow().getDecorView(),"OpenCode arbeitet"));
                ViewGroup composer=(ViewGroup)input.getParent();
                View footer=(View)submit.getParent();
                assertSame(footer,attach.getParent());assertTrue(attach.isEnabled());
                assertSame(composer,footer.getParent());
                assertEquals(composer.getPaddingLeft(),input.getLeft());
                assertEquals(composer.getWidth()-composer.getPaddingRight(),input.getRight());
                assertTrue(footer.getTop()>=input.getBottom());
                assertEquals(footer.getWidth(),submit.getRight());
            });
            instrument.runOnMainSync(option::performClick);
            instrument.runOnMainSync(()->{
                assertFalse(input.isEnabled());assertTrue(submit.isEnabled());
                assertEquals("Zeitnah umsetzen",input.getText().toString());
            });
            assertEquals(0,factory.count("POST /v1/questions/tool-question/answer"));
            try(var answer=factory.hold("POST /v1/questions/tool-question/answer",200,"{}")){
                click("Antwort abgeben");answer.await();
                JSONObject request=new JSONObject(answer.body);
                assertEquals("yes",request.getJSONObject("answer").getString("q0"));
                assertEquals("answer.png",request.getJSONArray("images").getJSONObject(0).getString("name"));
                waitLabel("\nZeitnah umsetzen\n");
                waitLabel("OpenCode arbeitet");
                question.put("state","answered").put("revision",2).put("answer",new JSONObject().put("q0","yes"));
                factory.reply(SNAPSHOT,200,sample.toString());
                factory.reply("GET /v1/commands/run/excerpt",200,"""
                    {"messages":[{"id":"tool","kind":"assistant","text":"Ich brauche eine Auswahl."},
                    {"id":"result","kind":"assistant","text":"Ich setze es um."}]}
                    """);
            }
            waitLabel("Ich setze es um.");
            TextView answered=(TextView)waitLabel("Beantwortet");
            instrument.runOnMainSync(()->{
                View decor=activity.getWindow().getDecorView();
                assertEquals(FactoryStyle.MUTED,answered.getCurrentTextColor());
                assertNotNull(answered.getBackground());
                assertEquals(((View)answered.getParent()).getWidth(),answered.getRight());
                assertTrue(labelPosition(decor,"Beantwortet")<labelPosition(decor,"Wie soll es weitergehen?"));
                assertTrue(labelPosition(decor,"Wie soll es weitergehen?")<labelPosition(decor,"\nZeitnah umsetzen\n"));
                assertTrue(labelPosition(decor,"\nZeitnah umsetzen\n")<labelPosition(decor,"Ich setze es um."));
            });
            run.put("state","succeeded");factory.reply(SNAPSHOT,200,sample.toString());
            waitLabel("Fertig");
            factory.reply(window+"&after=1",200,new JSONObject().put("next_after",2)
                .put("status",new JSONObject().put("final_scan_complete",true)).put("entries",new org.json.JSONArray()
                    .put(conversationEntry("result",2,2,"Archivierte Fortsetzung"))).toString());
            waitLabel("Archivierte Fortsetzung");
            instrument.runOnMainSync(()->{
                View decor=activity.getWindow().getDecorView();
                assertFalse(hasLabel(decor,"OpenCode arbeitet"));
                assertFalse(hasLabel(decor,"Ich setze es um."));
                assertTrue(hasLabel(decor,"Wie soll es weitergehen?"));
            });
            assertEquals(1,factory.count(window));
            assertEquals(0,factory.count("POST /v1/commands/run/manual-prompt"));
        });
    }

    @Test public void openCodeShowsArchivedToolQuestionWithoutAFactoryForm() throws Exception {
        withDelayedFactory((factory,vault)->{
            var entry=conversationEntry("archived-question",1,1,"");
            entry.getJSONObject("message").put("content",new org.json.JSONArray("""
                [{"type":"tool","name":"question","state":{"status":"completed",
                  "input":{"questions":[{"question":"Welche Variante soll verwendet werden?"}]}}}]
                """));
            factory.reply("GET /v1/commands/run/archive/window?conversation=true",200,
                new JSONObject().put("next_after",1).put("entries",new org.json.JSONArray().put(entry)).toString());
            openDemoSessions(factory,vault);click("Testsession");
            waitLabel("Welche Variante soll verwendet werden?");
            assertFalse(controlExists("Rückfrage öffnen"));
        });
    }

    @Test public void openCodeShowsWorkingDotsBeforeThePromptReceipt() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject sample=new JSONObject(snapshot(false));
            sample.put("manual_sessions",new org.json.JSONArray().put("run"));
            factory.reply(SNAPSHOT,200,sample.toString());
            openDemoSessions(factory,vault);click("Testsession");
            fill("OpenCode-Prompt","Ein weiterer Prompt");
            instrument.runOnMainSync(()->assertFalse(hasLabel(activity.getWindow().getDecorView(),"OpenCode arbeitet")));
            try(var gate=factory.hold("POST /v1/commands/run/manual-prompt",409,"{}")){
                click("Prompt senden");gate.await();
                waitLabel("OpenCode arbeitet");
            }
        });
    }

    @Test public void imageClipboardPasteUsesTheAttachmentHandlerInsteadOfAnswerText() {
        instrument.runOnMainSync(()->{
            var context=instrument.getTargetContext();
            var input=new ImagePasteEditText(context);
            var received=new java.util.ArrayList<android.net.Uri>();
            input.pasteImage=received::add;
            input.setText("Eigene Antwort");
            var uri=android.net.Uri.parse("content://test/answer.png");
            var clipboard=context.getSystemService(android.content.ClipboardManager.class);
            clipboard.setPrimaryClip(new android.content.ClipData("answer",new String[]{"image/png"},
                new android.content.ClipData.Item(uri)));
            assertTrue(input.onTextContextMenuItem(android.R.id.paste));
            assertEquals(java.util.List.of(uri),received);
            assertEquals("Eigene Antwort",input.getText().toString());
            clipboard.setPrimaryClip(android.content.ClipData.newPlainText("text"," plus Text"));
            input.setSelection(input.length());
            assertTrue(input.onTextContextMenuItem(android.R.id.paste));
            assertEquals("Eigene Antwort plus Text",input.getText().toString());
            assertEquals(1,received.size());
        });
    }

    @Test public void openCodeQuestionReusesThePromptForFreeTextAndRestoresTheChatDraft() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject sample=new JSONObject(snapshot(false)),question=questionToolFixture();
            sample.put("manual_sessions",new org.json.JSONArray().put("run"));
            factory.reply(SNAPSHOT,200,sample.toString());
            openDemoSessions(factory,vault);click("Testsession");
            EditText normalPrompt=(EditText)windowControl("OpenCode-Prompt",true);
            tap(center(normalPrompt));fill("OpenCode-Prompt","Mein bisheriger Entwurf");
            sample.put("questions",new org.json.JSONArray().put(question));
            factory.reply(SNAPSHOT,200,sample.toString());
            View custom=windowControl("Eigene Antwort",false);
            instrument.runOnMainSync(custom::performClick);
            assertSame(normalPrompt,windowControl("OpenCode-Prompt",true));
            fill("OpenCode-Prompt","Bitte später umsetzen.");
            instrument.runOnMainSync(windowControl("Zeitnah umsetzen",false)::performClick);
            instrument.runOnMainSync(()->assertFalse(normalPrompt.isEnabled()));
            instrument.runOnMainSync(custom::performClick);
            EditText replyPrompt=(EditText)windowControl("OpenCode-Prompt",true);
            instrument.runOnMainSync(()->assertEquals("Bitte später umsetzen.",replyPrompt.getText().toString()));
            try(var answer=factory.hold("POST /v1/questions/tool-question/answer",200,"{}")){
                click("Antwort abgeben");answer.await();
                assertEquals("Bitte später umsetzen.",new JSONObject(answer.body).getJSONObject("answer").getString("q0"));
                waitLabel("\nBitte später umsetzen.\n");
                question.put("state","answered").put("revision",2).put("answer",new JSONObject().put("q0","Bitte später umsetzen."));
                factory.reply(SNAPSHOT,200,sample.toString());
            }
            windowControl("Prompt senden",false);
            assertSame(normalPrompt,windowControl("OpenCode-Prompt",true));
            instrument.runOnMainSync(()->assertEquals("Mein bisheriger Entwurf",normalPrompt.getText().toString()));
        });
    }

    @Test public void openCodeQuestionCollectsMultipleFieldsBeforeSending() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject sample=new JSONObject(snapshot(false)),question=questionToolFixture();
            var fields=question.getJSONObject("external").getJSONObject("payload").getJSONArray("fields");
            fields.getJSONObject(0).put("type","multiselect").put("required",true);
            fields.put(new JSONObject("""
                {"key":"q1","title":"Umgebung","type":"string","required":true,"description":"In welcher Umgebung?",
                  "options":[{"value":"staging","label":"In Staging"}]}
                """));
            fields.put(new JSONObject("""
                {"key":"q2","title":"Kommentar","type":"string","required":true}
                """));
            sample.put("questions",new org.json.JSONArray().put(question));
            factory.reply(SNAPSHOT,200,sample.toString());
            click("Anmelden");click("Navigation öffnen");click("Chats");click("Testsession");
            click("Prüfen & absenden");
            View submit=windowControl("Antworten absenden",false);
            instrument.runOnMainSync(()->assertFalse(submit.isEnabled()));
            instrument.runOnMainSync(windowControl("Offen · q0",false)::performClick);
            instrument.runOnMainSync(windowControl("Zeitnah umsetzen",false)::performClick);
            instrument.runOnMainSync(windowControl("Nicht umsetzen",false)::performClick);
            instrument.runOnMainSync(windowControl("Offen · Umgebung",false)::performClick);
            instrument.runOnMainSync(windowControl("In Staging",false)::performClick);
            instrument.runOnMainSync(windowControl("Offen · Kommentar",false)::performClick);
            fill("OpenCode-Prompt","Dritte Antwort");
            click("Prüfen & absenden");
            waitLabel("Kommentar: Dritte Antwort");
            String path="POST /v1/questions/tool-question/answer";
            assertEquals(0,factory.count(path));
            try(var answer=factory.hold(path,200,"{}")){
                click("Antworten absenden");answer.await();
                JSONObject body=new JSONObject(answer.body).getJSONObject("answer");
                assertEquals("[\"yes\",\"no\"]",body.getJSONArray("q0").toString());
                assertEquals("staging",body.getString("q1"));
                assertEquals("Dritte Antwort",body.getString("q2"));
            }
        });
    }

    private static JSONObject questionToolFixture()throws Exception{
        return new JSONObject("""
            {"id":"tool-question","command_id":"run","state":"pending","revision":1,"external":{"kind":"form",
              "payload":{"title":"Questions","metadata":{"kind":"question","tool":{"messageID":"tool","id":"call"}},
                "fields":[{"key":"q0","type":"string","description":"Wie soll es weitergehen?","custom":true,
                  "options":[{"value":"yes","label":"Zeitnah umsetzen"},{"value":"no","label":"Nicht umsetzen"}]}]}}}
            """);
    }

    private void assertIntentPill(String title,String label,int color) throws Exception {
        ViewGroup card=(ViewGroup)windowControl(title,false);
        instrument.runOnMainSync(()->{
            var ripple=(android.graphics.drawable.RippleDrawable)card.getBackground();
            var layers=(android.graphics.drawable.LayerDrawable)ripple.getDrawable(0);
            var surface=(android.graphics.drawable.GradientDrawable)layers.getDrawable(0);
            assertEquals("Intent cards have a slightly translucent fill",
                0xcc20334b,surface.getColor().getDefaultColor());
            assertEquals("The status stripe remains visible",FactoryStyle.dp(activity,3),layers.getLayerWidth(1));
            ViewGroup header=(ViewGroup)card.getChildAt(0);
            assertEquals(1,header.getChildCount());
            TextView badge=(TextView)header.getChildAt(0),body=(TextView)card.getChildAt(1);
            assertEquals(label,badge.getText().toString());
            assertEquals(label,badge.getTooltipText());
            assertEquals(android.graphics.Color.WHITE,badge.getCurrentTextColor());
            assertEquals(color!=FactoryStyle.MUTED,badge.getCompoundDrawablesRelative()[0]!=null);
            assertEquals(card.getPaddingLeft(),header.getLeft()+badge.getLeft());
            assertTrue(header.getTop()+badge.getBottom()<body.getTop());
        });
    }

    private void assertFilterTabs(int active,String... labels) throws Exception {
        Button[] tabs=new Button[labels.length];
        for(int i=0;i<labels.length;i++)tabs[i]=(Button)windowControl(labels[i],false);
        instrument.runOnMainSync(()->{
            int height=FactoryStyle.dp(activity,44),gap=FactoryStyle.dp(activity,6);
            for(int i=0;i<tabs.length;i++){
                Button tab=tabs[i];
                assertEquals(labels[i],tab.getText().toString());
                assertEquals(1,tab.getLineCount());
                assertEquals(height,tab.getHeight());
                assertTrue(Math.abs(tab.getWidth()-tabs[0].getWidth())<=1);
                assertEquals(labels[i]+" selection",i==active,tab.isSelected());
                assertEquals(i==active?FactoryStyle.TEXT:FactoryStyle.MUTED,tab.getCurrentTextColor());
                if(i==active){
                    var stripe=(android.graphics.drawable.LayerDrawable)tab.getForeground();
                    assertNotNull(stripe);
                    assertEquals(FactoryStyle.dp(activity,3),stripe.getLayerHeight(0));
                    assertEquals(FactoryStyle.BLUE,((android.graphics.drawable.GradientDrawable)stripe.getDrawable(0)).getColor().getDefaultColor());
                }else assertNull(tab.getForeground());
                if(i>0)assertEquals(gap,tab.getLeft()-tabs[i-1].getRight());
            }
        });
    }

    @Test public void intentComposerUsesOpenCodeLayoutAndOneConfigurableSubmitAction() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject sample=new JSONObject(snapshot(false));
            sample.getJSONArray("server_capabilities").put("intent-runner-selection-v1");
            sample.getJSONArray("server_capabilities").put("intent-grill-me-v1");
            sample.put("runners",new org.json.JSONArray().put(new JSONObject().put("id","runner-choice").put("name","Test-Runner")));
            sample.getJSONArray("commands").getJSONObject(0).put("agent_spec",new JSONObject().put("role","implementer"));
            factory.reply(SNAPSHOT,200,sample.toString());
            click("Anmelden");click("Navigation öffnen");selectProject("Projekt auswählen","Testprojekt");click("+ Intent");
            EditText first=(EditText)windowControl("Was soll bearbeitet werden?",true);
            View title=waitLabel("neuer Intent");
            Button mode=intentModePicker(),send=(Button)windowControl("Einreihen",false);
            View filter=windowControl("Erweiterte Optionen",false);
            View attach=windowControl("Bilder und Dateien hinzufügen",false);
            instrument.runOnMainSync(()->{
                var modeSlot=(ViewGroup)mode.getParent();
                var row=(ViewGroup)send.getParent();
                assertNotNull(find(activity.getWindow().getDecorView(),"Zurück",false));
                assertNull(find(activity.getWindow().getDecorView(),"Navigation öffnen",false));
                ViewGroup header=(ViewGroup)title.getParent();
                for(int i=0;i<header.getChildCount();i++)assertFalse(header.getChildAt(i) instanceof Toolbar);
                assertSame(filter,row.getChildAt(0));
                assertSame(attach,row.getChildAt(1));
                assertSame(modeSlot,row.getChildAt(2));
                assertSame(send,row.getChildAt(row.getChildCount()-1));
                assertTrue(attach instanceof android.widget.ImageButton);
                assertTrue(attach.hasOnClickListeners());
                assertEquals(filter.getRight(),attach.getLeft());
                assertEquals(FactoryStyle.dp(activity,8),send.getLeft()-modeSlot.getRight());
                assertEquals(modeSlot.getWidth()-modeSlot.getPaddingRight(),mode.getRight());
                assertNull(find(activity.getWindow().getDecorView(),"Grill me",false));
                var body=(android.widget.LinearLayout)first.getParent();
                assertEquals(android.view.Gravity.BOTTOM,body.getGravity()&android.view.Gravity.VERTICAL_GRAVITY_MASK);
                assertTrue(((android.widget.ScrollView)body.getParent()).isFillViewport());
                assertEquals(body.getHeight()-body.getPaddingBottom(),first.getBottom());
                assertEquals(android.view.Gravity.TOP,first.getGravity()&android.view.Gravity.VERTICAL_GRAVITY_MASK);
                assertEquals(first.getPaddingTop(),first.getTotalPaddingTop());
                assertEquals(first.getPaddingTop(),first.getPaddingBottom());
                var background=(android.graphics.drawable.LayerDrawable)first.getBackground();
                var marker=(android.graphics.drawable.ColorDrawable)background.getDrawable(1);
                assertEquals(FactoryStyle.BLUE,marker.getColor());
                assertEquals(0,marker.getBounds().left);
                assertEquals(FactoryStyle.dp(activity,6),marker.getBounds().width());
                assertEquals(background.getBounds().height(),marker.getBounds().height());
                assertNull(spinner(activity.getWindow().getDecorView()));
            });
            click("Erweiterte Optionen");
            dialogNode("Modell");dialogNode("MCPs");
            clickMenuItem("Grill me");
            click("Erweiterte Optionen");
            clickMenuItem("Runner: Auto Runner");
            clickMenuItem("Test-Runner");
            click("Zurück");click("Navigation öffnen");click("+ Intent");
            click("Erweiterte Optionen");dialogNode("Grill me");clickMenuItem("Runner: Test-Runner");
            clickMenuItem("Test-Runner");

            String route="POST /v1/tasks/submit";
            for(String choice:new String[]{"Entwurf & neu","Einreihen & neu","Entwurf","Einreihen"}){
                EditText current=(EditText)windowControl("Was soll bearbeitet werden?",true);
                fill("Was soll bearbeitet werden?",choice+" testen");
                selectIntentMode(choice);
                Button submit=(Button)waitView(choice,false),picker=intentModePicker();
                instrument.runOnMainSync(()->{
                    assertEquals("Modus",picker.getText().toString());
                    assertEquals(choice,submit.getText().toString());
                });
                String admitted=new JSONObject().put("id","admitted").put("project_id","demo")
                    .put("status",choice.startsWith("Entwurf")?"draft":"backlog").toString();
                try(var gate=factory.hold(route,200,admitted)){
                    instrument.runOnMainSync(submit::performClick);gate.await();
                    JSONObject submitted=new JSONObject(gate.body);
                    assertEquals(choice.startsWith("Entwurf"),submitted.getBoolean("draft"));
                    assertFalse(submitted.has("next_intent"));
                    assertEquals(choice+" testen",submitted.getJSONObject("task").getString("prompt"));
                    if(choice.equals("Entwurf & neu")){
                        assertEquals("runner-choice",submitted.getJSONObject("runner_selection").getString("runner_id"));
                        assertTrue(submitted.getBoolean("grill_me"));
                    }else{
                        assertFalse(submitted.has("runner_selection"));
                        assertFalse(submitted.has("grill_me"));
                    }
                    instrument.runOnMainSync(()->assertTrue(current.isAttachedToWindow()));
                }
                if(choice.endsWith("& neu")){
                    waitForDetach(current);
                    EditText next=(EditText)windowControl("Was soll bearbeitet werden?",true);
                     Button nextSubmit=(Button)waitView(choice,false);
                    instrument.runOnMainSync(()->{
                        assertEquals("",next.getText().toString());
                         assertEquals(choice,nextSubmit.getText().toString());
                    });
                }else{
                    waitLabel("Intents");
                    if(choice.equals("Entwurf")){click("Navigation öffnen");click("+ Intent");}
                }
            }
            assertEquals(4,factory.count(route));
        });
    }

    @Test public void syncStatusUpdatesKeepTheScreenAndViewportAttached() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject sample=new JSONObject(snapshot(false)).put("boot_id","sync-boot");
            sample.getJSONArray("server_capabilities").put(ProjectSync.STATUS_CAPABILITY).put(ProjectSync.CAPABILITY);
            sample.getJSONArray("projects").getJSONObject(0).put("_metadata",true);
            JSONObject status=new JSONObject().put("boot_id","sync-boot")
                .put("state",new JSONObject().put("head","a".repeat(40)).put("integration",
                    new JSONObject().put("check",new JSONObject().put("integration",380).put("state","running"))));
            factory.reply(SNAPSHOT,200,sample.toString());
            factory.reply("GET /v1/projects/demo/sync-status?compare=false",200,status.toString());
            factory.reply("GET /v1/projects/demo/sync-status?compare=true",200,status.toString());
            click("Anmelden");click("Navigation öffnen");selectProject("Projekt auswählen","Testprojekt");
            int detailReads=factory.count("GET /v1/projects/demo");
            click("Synchronisierung");waitLabel("Projektstand");
            instrument.runOnMainSync(()->{
                try {
                    var type=MainActivity.class;
                    var generation=type.getDeclaredField("generation");generation.setAccessible(true);
                    var body=type.getDeclaredField("pageBody");body.setAccessible(true);
                    var snapshot=type.getDeclaredField("snapshot");snapshot.setAccessible(true);
                    var render=type.getDeclaredMethod("renderProjectSync");render.setAccessible(true);
                    var section=type.getDeclaredMethod("projectSync");section.setAccessible(true);
                    var header=type.getDeclaredField("screenHeader");header.setAccessible(true);
                    ViewGroup controls=(ViewGroup)header.get(activity);
                    View action=controls.findViewWithTag("sync-header-integrator");
                    assertTrue("Integrator must be a labeled header button",action instanceof android.widget.Button);
                    android.widget.Button integrator=(android.widget.Button)action;
                    assertEquals("Integrator",integrator.getText().toString());
                    assertNotNull("Integrator icon must be visible",integrator.getCompoundDrawablesRelative()[0]);
                    assertEquals("Integrator",integrator.getContentDescription());
                    assertEquals("Integrator",integrator.getTooltipText());
                    assertEquals(ViewGroup.LayoutParams.WRAP_CONTENT,integrator.getLayoutParams().width);
                    assertEquals(FactoryStyle.dp(activity,46),integrator.getLayoutParams().height);
                    assertSame(controls,integrator.getParent());
                    assertSame(integrator,controls.getChildAt(controls.getChildCount()-1));
                    int before=generation.getInt(activity);
                    Object viewport=body.get(activity);
                    View root=((ViewGroup)activity.findViewById(android.R.id.content)).getChildAt(0);
                    // A fresh metadata event and a sync-status reply must both
                    // update this screen, not navigate through "Projekt laden".
                    ((JSONObject)snapshot.get(activity)).getJSONArray("projects").getJSONObject(0).put("_metadata",true);
                    render.invoke(activity);
                    section.invoke(activity);
                    assertSame(integrator,controls.findViewWithTag("sync-header-integrator"));
                    assertEquals(before,generation.getInt(activity));
                    assertSame(viewport,body.get(activity));
                    assertSame(root,((ViewGroup)activity.findViewById(android.R.id.content)).getChildAt(0));
                    assertTrue(((View)viewport).isAttachedToWindow());
                } catch (ReflectiveOperationException|org.json.JSONException failure) {
                    throw new AssertionError(failure);
                }
            });
            assertEquals(detailReads,factory.count("GET /v1/projects/demo"));
            assertFalse(controlExists("Zum Integrator"));
            assertFalse(controlExists("Go to Integrator"));
            click("Integrator");
            instrument.runOnMainSync(()->{
                try {
                    var title=MainActivity.class.getDeclaredField("screenTitle");title.setAccessible(true);
                    assertEquals("Integrator",title.get(activity));
                } catch(ReflectiveOperationException failure){throw new AssertionError(failure);}
            });
        });
    }

    private void waitForDetach(View view)throws Exception{
        long deadline=SystemClock.uptimeMillis()+5000;
        boolean[] detached={false};
        do{instrument.runOnMainSync(()->detached[0]=!view.isAttachedToWindow());if(!detached[0])Thread.sleep(25);}
        while(!detached[0]&&SystemClock.uptimeMillis()<deadline);
        assertTrue("Previous composer stayed attached after confirmation",detached[0]);
    }

    private Button intentModePicker(){
        Button[] picker={null};
        instrument.runOnMainSync(()->picker[0]=activity.findViewById(R.id.intent_submit_mode));
        assertNotNull(picker[0]);
        return picker[0];
    }

    private void selectIntentMode(String label)throws Exception{
        Button picker=intentModePicker();
        instrument.runOnMainSync(picker::performClick);
        clickMenuItem(label);
    }

    private void clickMenuItem(String label)throws Exception{
        dialogNode(label);
        instrument.runOnMainSync(()->assertTrue("Missing popup menu item: "+label,
            WindowInspector.getGlobalWindowViews().stream().anyMatch(window->clickMenuItem(window,label))));
    }

    private boolean clickMenuItem(View view,String label){
        if(view instanceof android.widget.ListView list&&list.hasWindowFocus()&&list.isShown()){
            for(int i=0;i<list.getChildCount();i++){
                int position=list.getFirstVisiblePosition()+i;
                if(list.getItemAtPosition(position) instanceof android.view.MenuItem item&&label.contentEquals(item.getTitle()))
                    return list.performItemClick(list.getChildAt(i),position,list.getItemIdAtPosition(position));
            }
        }
        if(view instanceof ViewGroup group)
            for(int i=0;i<group.getChildCount();i++)if(clickMenuItem(group.getChildAt(i),label))return true;
        return false;
    }

    @Test public void delayedProjectActionsExplainTheirOverlaysWithoutSendingTwice() throws Exception {
        withDelayedFactory((factory,vault)->{
            selectDemo();
            for(boolean pause:new boolean[]{true,false}){
                String button=pause?"Intent-Verarbeitung pausieren":"Intent-Verarbeitung fortsetzen";
                View action=windowControl(button,false);
                factory.reply(SNAPSHOT,200,snapshot(pause));
                try(var gate=factory.hold("POST "+PROJECT+"/pause",200,"{}")){
                    click(button);
                    // The drawer animates in; reacquire the selected icon's actual position.
                    gate.await();Thread.sleep(250);int[] point=center(action);
                    probeRequest(gate,button,pause?"Das Projekt wird gerade pausiert.":"Das Projekt wird gerade fortgesetzt.",point);
                    assertEquals(pause,new JSONObject(gate.body).getBoolean("paused"));
                }
                waitLabel("Overview");
                long deadline=SystemClock.uptimeMillis()+5000;
                boolean[] detached={false};
                do{instrument.runOnMainSync(()->detached[0]=!action.isAttachedToWindow());if(!detached[0])Thread.sleep(25);}
                while(!detached[0]&&SystemClock.uptimeMillis()<deadline);
                assertTrue("Project refresh did not replace drawer",detached[0]);
                click("Navigation öffnen");
            }
            assertEquals(2,factory.count("POST "+PROJECT+"/pause"));

            var main=(MainActivity)activity;
            JSONObject project=demo(false);
            for(boolean create:new boolean[]{true,false}){
                instrument.runOnMainSync(()->main.projectEditor(create?null:project));
                if(create)fill("Name des Projekts","Testprojekt");
                int[] save=center(windowControl("Speichern",false));
                String route=create?"POST /v1/projects":"PATCH "+PROJECT;
                try(var gate=factory.hold(route,200,"{\"id\":\"demo\"}")){
                    click("Speichern");probeRequest(gate,route,create?"Das Projekt wird gerade angelegt.":"Die Projekteinstellungen werden gerade gespeichert.",save);
                }
                waitLabel("Overview");assertEquals(1,factory.count(route));
            }

            int[] navigation=center(windowControl("Navigation öffnen",false));
            instrument.runOnMainSync(()->main.confirmProjectDeletion(project));
            View delete=windowControl("Löschen",false);
            probeBlocked("Löschbestätigung","Gib zur Bestätigung den vollständigen Projektnamen ein.",center(delete),
                ()->assertEquals(0,factory.count("DELETE "+PROJECT)));
            View confirmation=windowControl("Vollständiger Projektname",true);
            instrument.runOnMainSync(()->((EditText)confirmation).setText("Testprojekt"));
            factory.reply(SNAPSHOT,200,"{\"projects\":[]}");
            try(var gate=factory.hold("DELETE "+PROJECT,200,"{}")){
                instrument.runOnMainSync(delete::performClick);
                probeRequest(gate,"Projekt löschen","Das Projekt wird gerade gelöscht.",navigation);
                assertEquals("Testprojekt",new JSONObject(gate.body).getString("confirm_name"));
                assertFalse("Navigation must not open while deletion is pending",controlExists("Intent-Verarbeitung pausieren"));
            }
            waitLabel("Overview");assertEquals(1,factory.count("DELETE "+PROJECT));
        });
    }

    private boolean controlExists(String text){
        boolean[] exists={false};
        instrument.runOnMainSync(()->exists[0]=WindowInspector.getGlobalWindowViews().stream()
            .anyMatch(window->find(window,text,false)!=null));
        return exists[0];
    }

    @Test public void overviewSnapsThroughFourColumnsAndOpensSessionsDirectly() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject sample=new JSONObject(snapshot(false));
            var projects=sample.getJSONArray("projects");
            projects.getJSONObject(0).put("max_sessions",6);
            projects.put(demo(false).put("id","other").put("name","Anderes Projekt").put("max_sessions",2));
            var tickets=sample.getJSONArray("tickets");
            for(int i=0;i<36;i++)tickets.put(new JSONObject().put("id","execute-"+i).put("project_id","demo")
                .put("status","in_progress").put("created_unix_ms",i).put("execution_command","run")
                .put("prompt","Implementierung "+i).put("intent_title","Implementierung "+i));
            tickets.put(new JSONObject().put("id","other-intent").put("project_id","other")
                .put("status","backlog").put("prompt","Anderer Intent"));
            factory.reply(SNAPSHOT,200,sample.toString());
            String conversation="GET /v1/commands/run/archive/window?conversation=true";
            factory.reply(conversation,200,"{\"entries\":[]}");
            factory.reply("GET /v1/tasks/intent/history",200,"{\"entries\":[]}");
            click("Anmelden");click("Navigation öffnen");selectProject("Projekt auswählen","Testprojekt");
            waitView("Intent-Verarbeitung pausieren",false);click("Overview");

            View routed=windowControl("Testintent",false);
            var pager=ancestor(routed,androidx.viewpager.widget.ViewPager.class);
            var routingScroll=ancestor(routed,android.widget.ScrollView.class);
            assertSnapped(pager,0);
            assertFalse(controlExists("Nur aktuelles Projekt"));
            assertFalse(controlExists("Aktuellen Session-Text in den Kacheln anzeigen"));
            tap(center(windowControl("Overview-Optionen",false)));
            assertNotNull(windowControl("Aktuellen Session-Text in den Kacheln anzeigen",false));
            assertFalse(controlExists("Nur aktuelles Projekt"));
            instrument.runOnMainSync(()->assertNull(find(routingScroll,"Anderer Intent",false)));
            instrument.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);

            swipe(pager,.88f,.48f,.12f,.50f);assertSnapped(pager,1);
            waitLabel("Implementer (36/6)");
            View first=windowControl("Implementierung 0",false);
            var executionScroll=ancestor(first,android.widget.ScrollView.class);
            swipe(executionScroll,.52f,.82f,.50f,.24f);assertSnapped(pager,1);
            instrument.runOnMainSync(()->assertTrue(executionScroll.getScrollY()>0));
            swipe(pager,.88f,.48f,.12f,.50f);assertSnapped(pager,2);
            swipe(pager,.88f,.48f,.12f,.50f);assertSnapped(pager,3);
            swipe(pager,.88f,.48f,.12f,.50f);assertSnapped(pager,3);
            swipe(pager,.12f,.48f,.88f,.50f);assertSnapped(pager,2);
            swipe(pager,.12f,.48f,.88f,.50f);assertSnapped(pager,1);
            instrument.runOnMainSync(()->{
                assertTrue(executionScroll.getScrollY()>0);
                assertEquals(0,routingScroll.getScrollY());
                executionScroll.scrollTo(0,0);
            });
            try(var gate=factory.hold(conversation,200,"{\"entries\":[]}")){
                tap(center(first));gate.await();waitLabel("Implementierung 0");
                assertEquals(0,factory.count("GET /v1/tasks/execute-0/history"));
            }
            click("Zurück");
            var reopened=ancestor(windowControl("Implementierung 0",false),androidx.viewpager.widget.ViewPager.class);
            assertSnapped(reopened,1);
            swipe(reopened,.12f,.48f,.88f,.50f);assertSnapped(reopened,0);
            int reads=factory.count(conversation);
            tap(center(windowControl("Testintent",false)));waitLabel("Testintent");
            assertLabel("Testprojekt");assertFalse(controlExists("Navigation öffnen"));
            assertLabel("Für diesen Intent gibt es noch keine OpenCode-Session.");
            assertEquals(reads,factory.count(conversation));
            assertEquals(0,factory.count("GET /v1/tasks/intent/history"));

            View back=windowControl("Zurück",false);
            click("OpenCode-Aktionen");
            assertNotNull(windowControl("Intent-Details",false));
            assertFalse(controlExists("Archiv und Anhänge"));
            View refresh=windowControl("Aktualisieren",false);
            String history=new JSONObject().put("entries",new org.json.JSONArray()
                .put(conversationEntry("overview",1,1,"Antwort aus der neuen Session"))).toString();
            try(var gate=factory.hold(conversation,200,history)){
                tickets.getJSONObject(0).put("status","in_progress").put("execution_command","run");
                factory.reply(conversation,200,history);
                factory.reply(SNAPSHOT,200,sample.toString());
                instrument.runOnMainSync(refresh::performClick);gate.await();
            }
            waitLabel("Testintent");waitLabel("Antwort aus der neuen Session");
            assertSame(back,windowControl("Zurück",false));
            assertFalse(controlExists("Für diesen Intent gibt es noch keine OpenCode-Session."));
            click("Zurück");
            waitLabel("Overview");

            click("Navigation öffnen");
            assertTrue(center(windowControl("Overview",false))[1]<center(windowControl("Intents",false))[1]);
            try(var switched=factory.hold(SNAPSHOT,200,sample.toString())){
                selectProject("Testprojekt","Anderes Projekt");
                switched.await();
                waitLabel("Wird geladen …");
                assertFalse(controlExists("Anderer Intent"));
                JSONObject query=new JSONObject(switched.body);
                assertEquals("overview",query.getString("view"));
                assertEquals("other",query.getString("project"));
                assertEquals("other",query.getString("overview_project"));
            }
            waitView("Intent-Verarbeitung pausieren",false);
            instrument.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
            View other=waitLabel("Anderer Intent");
            assertFalse(controlExists("Testintent"));
            var otherPager=ancestor(other,androidx.viewpager.widget.ViewPager.class);
            swipe(otherPager,.88f,.48f,.12f,.50f);assertSnapped(otherPager,1);
            waitLabel("Implementer (0/2)");
        });
    }

    private static <T extends View> T ancestor(View view,Class<T> type){
        for(View current=view;current!=null;current=current.getParent() instanceof View parent?parent:null)
            if(type.isInstance(current))return type.cast(current);
        throw new AssertionError("Missing parent: "+type.getSimpleName());
    }

    private void assertSnapped(androidx.viewpager.widget.ViewPager pager,int column) throws Exception {
        long deadline=SystemClock.uptimeMillis()+2000;
        int[] actual=new int[3];
        boolean previouslySnapped=false;
        do{
            instrument.runOnMainSync(()->{
                actual[0]=pager.getCurrentItem();actual[1]=pager.getScrollX();actual[2]=Integer.MAX_VALUE;
                for(int i=0;i<pager.getChildCount();i++){
                    View lane=pager.getChildAt(i);
                    if(lane.getWidth()>0&&hasLabel(lane,(column+1)+" / 4"))actual[2]=lane.getLeft();
                }
            });
            boolean snapped=actual[2]!=Integer.MAX_VALUE&&actual[0]==column&&Math.abs(actual[1]-actual[2])<=1;
            if(snapped&&previouslySnapped)return;
            previouslySnapped=snapped;
            Thread.sleep(50);
        }while(SystemClock.uptimeMillis()<deadline);
        fail("Expected column "+(column+1)+" at x="+actual[2]+", got "+(actual[0]+1)+" at x="+actual[1]);
    }

    private void swipe(View view,float fromX,float fromY,float toX,float toY){
        int[][] points=new int[11][2];
        instrument.runOnMainSync(()->{
            int[] p=new int[2];view.getLocationOnScreen(p);
            for(int i=0;i<points.length;i++){
                float step=i/10f;
                points[i][0]=p[0]+Math.round(view.getWidth()*(fromX+step*(toX-fromX)));
                points[i][1]=p[1]+Math.round(view.getHeight()*(fromY+step*(toY-fromY)));
            }
        });
        long now=SystemClock.uptimeMillis();
        sendPointer(now,MotionEvent.ACTION_DOWN,InputDevice.SOURCE_TOUCHSCREEN,points[0]);
        for(int i=1;i<points.length;i++){
            SystemClock.sleep(15);
            sendPointer(now,MotionEvent.ACTION_MOVE,InputDevice.SOURCE_TOUCHSCREEN,points[i]);
        }
        // The vertical test is a drag, not a fling that would still be settling during the next swipe.
        if(Math.abs(toY-fromY)>Math.abs(toX-fromX))SystemClock.sleep(120);
        sendPointer(now,MotionEvent.ACTION_UP,InputDevice.SOURCE_TOUCHSCREEN,points[10]);
    }

    @Test public void offlineProjectActionsExplainTheirLockAfterFailedRefresh() throws Exception {
        withDelayedFactory((factory,vault)->{
            selectDemo();click("Overview");
            for(boolean paused:new boolean[]{false,true}){
                String button=paused?"Intent-Verarbeitung fortsetzen":"Intent-Verarbeitung pausieren";
                View refresh=windowControl("Aktualisieren",false);
                factory.reply(SNAPSHOT,503,"{}");
                factory.reply("GET /v1/health",503,"{}");
                int before=factory.count(SNAPSHOT);
                try(var gate=factory.hold(SNAPSHOT,503,"{}")){
                    tap(center(refresh));
                    probeRequest(gate,"Factory-Stand aktualisieren","Der Factory-Stand wird gerade geladen.",center(refresh));
                }
                waitForReplacement("Aktualisieren",refresh);
                assertEquals("Refresh retries one transient snapshot error",before+2,factory.count(SNAPSHOT));
                click("Navigation öffnen");
                View pause=windowControl(button,false);
                // The drawer slides into place; the project control must be hit at its final position.
                Thread.sleep(250);
                probeBlocked(button+" (offline)","Keine Verbindung zur Factory.",center(pause),()->{
                    instrument.runOnMainSync(()->assertFalse(pause.isEnabled()));
                    assertEquals(0,factory.count("POST "+PROJECT+"/pause"));
                });
                click("Overview");
                View offlineRefresh=windowControl("Aktualisieren",false);
                factory.reply(SNAPSHOT,200,snapshot(true));
                factory.reply("GET /v1/health",200,"{}");
                tap(center(offlineRefresh));waitForReplacement("Aktualisieren",offlineRefresh);
                click("Navigation öffnen");
                View resumed=windowControl("Intent-Verarbeitung fortsetzen",false);
                instrument.runOnMainSync(()->{
                    assertTrue(resumed.isEnabled());
                    assertNotNull(resumed.getTooltipText());
                    assertNotEquals("Keine Verbindung zur Factory.",resumed.getTooltipText());
                });
                click("Overview");
            }
        });
    }

    private void waitForReplacement(String label,View previous) throws Exception {
        long deadline=SystemClock.uptimeMillis()+5000;
        do{
            if(windowControl(label,false)!=previous)return;
            Thread.sleep(25);
        }while(SystemClock.uptimeMillis()<deadline);
        fail("Screen was not rebuilt: "+label);
    }

    private static void assertOverflowRows(TextView first,TextView second){
        assertSame(first.getParent(),second.getParent());
        assertEquals(first.getWidth(),second.getWidth());
        assertEquals(first.getBottom(),second.getTop());
        assertTrue(first.getHeight()>=FactoryStyle.dp(first.getContext(),48));
        assertTrue((first.getGravity()&android.view.Gravity.START)==android.view.Gravity.START);
        assertFalse(first instanceof Button);
        var visible=new android.graphics.Rect();
        assertTrue(second.getLocalVisibleRect(visible));
        assertEquals(second.getWidth(),visible.width());
        assertEquals(second.getHeight(),visible.height());
    }

    private static String archiveReply(long next,boolean hasEntry){
        return "{\"status\":{\"revision\":7,\"final_scan_complete\":true},\"next_after\":"+next+",\"entries\":"+(hasEntry?"[{}]":"[]")+"}";
    }

    private void openDemoSessions(DelayedFactory factory,Vault vault)throws Exception{
        vault.put("project-choice:"+factory.endpoint(),new JSONObject().put("id","demo"));
        click("Anmelden");click("Navigation öffnen");click("Chats");
    }

    private static JSONObject conversationEntry(String id,long sequence,long created,String text)throws Exception{
        return new JSONObject().put("sequence",sequence).put("message",new JSONObject().put("id",id).put("type","assistant")
            .put("text",text).put("time",new JSONObject().put("created",created)));
    }

    @Test public void completedOverviewIntentShowsHistoryForEachRun()throws Exception{
        withDelayedFactory((factory,vault)->{
            var sample=new JSONObject(snapshot(false));
            sample.getJSONArray("server_capabilities").put("intent-implementation-prompt-v1");
            sample.getJSONArray("tickets").getJSONObject(0).put("status","waiting_acceptance").put("execution_command","tail")
                .put("state_changed_unix_ms",System.currentTimeMillis()).put("updated_unix_ms",System.currentTimeMillis());
            sample.getJSONArray("streams").getJSONObject(0).put("ticket_ids",new org.json.JSONArray().put("intent"));
            var commands=sample.getJSONArray("commands");
            var root=commands.getJSONObject(0).put("created_unix_ms",1)
                .put("agent_progress",new JSONObject().put("phase","succeeded"))
                .put("agent_spec",new JSONObject().put("role","implementer"));
            commands.put(new JSONObject(root.toString()).put("id","tail").put("created_unix_ms",2)
                .put("agent_spec",new JSONObject().put("continuation",new JSONObject().put("root_command_id","run"))));
            commands.put(new JSONObject(root.toString()).put("id","review").put("created_unix_ms",3)
                .put("agent_spec",new JSONObject().put("role","reviewer").put("review_of","intent")));
            commands.put(new JSONObject(root.toString()).put("id","merge").put("created_unix_ms",4)
                .put("agent_spec",new JSONObject().put("role","merger")));
            commands.put(new JSONObject(root.toString()).put("id","git").put("created_unix_ms",3)
                .put("agent_spec",new JSONObject().put("role","approved-publication").put("prompt","review")));
            var route=new JSONObject(root.toString()).put("id","route").put("created_unix_ms",0)
                .put("agent_spec",new JSONObject().put("role","orchestrator"));
            factory.reply("GET /v1/desktop/intents/intent/context",200,new JSONObject()
                .put("intent",sample.getJSONArray("tickets").getJSONObject(0)).put("commands",commands)
                .put("streams",sample.getJSONArray("streams")).put("next_before",4)
                .put("integration",new JSONObject("{\"progress\":{\"status\":\"integrated\"},\"steps\":[{\"kind\":\"conflict\",\"at_ms\":2}]}"))
                .toString());
            factory.reply("GET /v1/desktop/intents/intent/context?before=4",200,
                new JSONObject().put("commands",new org.json.JSONArray().put(route)).toString());
            // Overview and subsequent scoped snapshots contain only current turns, not historical phases.
            commands.remove(4);commands.remove(3);commands.remove(2);
            factory.reply(SNAPSHOT,200,sample.toString());
            String empty="{\"status\":{\"final_scan_complete\":true},\"next_after\":0,\"entries\":[]}";
            factory.reply("GET /v1/commands/tail/archive/window?conversation=true",200,empty);
            factory.reply("GET /v1/commands/tail/excerpt",200,"null");
            factory.reply("GET /v1/commands/review/archive/window?conversation=true",200,empty);
             factory.reply("GET /v1/commands/run/archive/window?conversation=true",200,completedHistory("Implementierung abgeschlossen"));
             factory.reply("GET /v1/commands/merge/archive/window?conversation=true",200,completedHistory("Merge abgeschlossen"));
             factory.reply("GET /v1/commands/git/archive/window?conversation=true",200,
                 new JSONObject().put("next_after",1).put("status",new JSONObject().put("final_scan_complete",true))
                     .put("entries",new org.json.JSONArray().put(conversationEntry("git-result",1,3,"Git-Ausgabe"))).toString());
              String mergeLog=String.join("\n",java.util.Collections.nCopies(21,"Git output"))+"\nEnd of recorded output";
              factory.reply("GET /v1/tasks/intent/agent-log/integrator",200,new JSONObject().put("entries",new org.json.JSONArray()
                  .put(new JSONObject().put("sequence",1).put("message","Git Merge eingereiht")
                      .put("created_unix_ms",1).put("log",mergeLog))).toString());
             factory.reply("GET /v1/tasks/intent/agent-log/orchestrator",200,
                 "{\"entries\":[{\"sequence\":2,\"message\":\"Plan erstellt\",\"created_unix_ms\":2,\"log\":\"Runner ausgewählt\"},"
                     +"{\"sequence\":1,\"message\":\"Orchestrator eingereiht\",\"created_unix_ms\":1}]}");

            vault.put("project-choice:"+factory.endpoint(),new JSONObject().put("id","demo"));
            click("Anmelden");
            var pager=ancestor(waitLabel("Orchestrator (0)"),androidx.viewpager.widget.ViewPager.class);
            instrument.runOnMainSync(()->pager.setCurrentItem(IntentFlow.RESULT,false));
            View card=windowControl("Testintent",false);
            // A slow refresh must not block opening a run already present in Overview.
            try(var refresh=factory.hold(SNAPSHOT,503,"{}")){
                tap(center(card));
                waitLabel("Implementierung abgeschlossen");
            }
            factory.reply(SNAPSHOT,200,sample.toString());
            assertFalse(controlExists("Ältere Einträge laden..."));
            TextView phaseSelection=(TextView)windowControl("Ansicht auswählen: Implementer",false);
            instrument.runOnMainSync(()->{
                assertNotNull(phaseSelection.getCompoundDrawablesRelative()[0]);
                assertNotNull(phaseSelection.getCompoundDrawablesRelative()[2]);
                assertTrue(phaseSelection.getParent() instanceof PhaseSelectorView);
            });
            View attach=windowControl("Bilder und Dateien hinzufügen",false);
            assertTrue(attach.isEnabled());
            assertSame(windowControl("Prompt senden",false).getParent(),attach.getParent());
              choosePhase("Implementer","Orchestrator");
             TextView planHeading=waitLogLine(" · Plan erstellt");
             TextView queuedHeading=waitLogLine(" · Orchestrator eingereiht");
             instrument.runOnMainSync(()->{
                 View decor=activity.getWindow().getDecorView();
                 assertEquals(FactoryStyle.PURPLE,planHeading.getCurrentTextColor());
                 assertEquals(FactoryStyle.PURPLE,queuedHeading.getCurrentTextColor());
                 assertFalse(hasLabel(decor,"Runner ausgewählt"));
                 View headingRow=(View)planHeading.getParent();
                 assertTrue(headingRow.performClick());
                 assertTrue(hasLabel(decor,"Runner ausgewählt"));
                 assertFalse(hasLabel(decor,"Orchestrator eingereiht"));
                 assertTrue(headingRow.performClick());
                 assertFalse(hasLabel(decor,"Runner ausgewählt"));
                 assertTrue(((View)queuedHeading.getParent()).performClick());
                 assertTrue(hasLabel(decor,"Orchestrator eingereiht"));
             });
            click("Zurück");waitLabel("Implementierung abgeschlossen");
            try(var excerpt=factory.hold("GET /v1/commands/review/excerpt",200,
                "{\"messages\":[{\"id\":\"review-msg\",\"kind\":\"assistant\",\"text\":\"Review abgeschlossen\"}]}")){
                choosePhase("Implementer","Review");
                excerpt.await();
                instrument.runOnMainSync(()->assertFalse(hasLabel(activity.getWindow().getDecorView(),
                    "Starte mit prompten ...")));
            }
            waitLabel("Review abgeschlossen");
            assertFalse(controlExists("Bilder und Dateien hinzufügen"));
            instrument.runOnMainSync(()->assertFalse(hasLabel(activity.getWindow().getDecorView(),"Implementierung abgeschlossen")));
              choosePhase("Review","Integrator");
             waitLabel("Merge abgeschlossen");
             waitLabel("Git-Ausgabe");
              View mergeHeading=waitLogLine("Git Merge eingereiht");
              assertFalse(controlExists("… Vollständiges Log anzeigen"));
              instrument.runOnMainSync(()->((View)mergeHeading.getParent()).performClick());
              click("… Vollständiges Log anzeigen");
              View closeLog=windowControl("Log schließen",false);
              instrument.runOnMainSync(()->assertNotNull(findLabel(closeLog.getRootView(),mergeLog)));
              instrument.runOnMainSync(closeLog::performClick);
              assertNotNull(windowControl("Ansicht auswählen: Integrator",false));
             assertFalse(controlExists("Git Merge"));
             assertFalse(controlExists("Integrator · Versuche"));
            instrument.runOnMainSync(()->assertFalse(hasLabel(activity.getWindow().getDecorView(),"Review abgeschlossen")));
        });
    }

    private static String completedHistory(String text)throws Exception{
        return new JSONObject().put("next_after",1).put("latest_sequence",1)
            .put("status",new JSONObject().put("final_scan_complete",true))
            .put("entries",new org.json.JSONArray().put(conversationEntry("result",1,1,text))).toString();
    }

    @Test public void archiveImagePreviewOpensOverTheExistingTranscript()throws Exception{
        withDelayedFactory((factory,vault)->{
            var bitmap=android.graphics.Bitmap.createBitmap(4,4,android.graphics.Bitmap.Config.ARGB_8888);
            var bytes=new java.io.ByteArrayOutputStream();
            bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG,100,bytes);bitmap.recycle();
            var attachment=new JSONObject().put("name","Testbild").put("mime","image/png")
                .put("data",android.util.Base64.encodeToString(bytes.toByteArray(),android.util.Base64.NO_WRAP));
            var entry=conversationEntry("image",1,1,"Nachricht mit Bild");
            entry.getJSONObject("message").put("content",new org.json.JSONArray().put(attachment));
            factory.reply("GET /v1/commands/run/archive/window?conversation=true",200,
                new JSONObject().put("latest_sequence",1).put("next_after",1)
                    .put("entries",new org.json.JSONArray().put(entry))
                    .put("status",new JSONObject().put("final_scan_complete",true)).toString());
            openDemoSessions(factory,vault);click("Testsession");
            View original=waitLabel("Nachricht mit Bild");
            View thumbnail=windowControl("Bild vergrößern: Testbild",false);
            instrument.runOnMainSync(()->{
                assertTrue(thumbnail instanceof android.widget.ImageView);
                assertEquals(FactoryStyle.dp(activity,80),thumbnail.getWidth());
                assertEquals(thumbnail.getWidth(),thumbnail.getHeight());
            });
            click("Bild vergrößern: Testbild");
            View close=windowControl("Bildvorschau schließen",false,true);
            long deadline=SystemClock.uptimeMillis()+5000;
            boolean[] shown={false};
            do{
                instrument.runOnMainSync(()->{
                    View root=close.getRootView();
                    View preview=findLabel(root,"Bildvorschau: Testbild");
                    if(!(preview instanceof android.widget.ImageView image)||image.getDrawable()==null)return;
                    assertTrue(image.getHeight()>image.getResources().getDisplayMetrics().heightPixels/2);
                    assertTrue(close.isShown());
                    assertNull(find(root,"Bild entfernen: Testbild",false));
                    shown[0]=true;
                });
                if(!shown[0])Thread.sleep(30);
            }while(!shown[0]&&SystemClock.uptimeMillis()<deadline);
            assertTrue("The dialog shows the decoded attachment",shown[0]);
            instrument.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
            assertSame(original,waitLabel("Nachricht mit Bild"));
        });
    }

    @Test public void composerImageDeletesOnlyFromTheLargePreviewAndPersists()throws Exception{
        withDelayedFactory((factory,vault)->{
            var bitmap=android.graphics.Bitmap.createBitmap(4,4,android.graphics.Bitmap.Config.ARGB_8888);
            var bytes=new java.io.ByteArrayOutputStream();
            bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG,100,bytes);bitmap.recycle();
            JSONObject image=new JSONObject().put("name","Entwurfsbild").put("mime","image/png")
                .put("data",android.util.Base64.encodeToString(bytes.toByteArray(),android.util.Base64.NO_WRAP));
            String key="draft:"+factory.endpoint()+":demo";
            vault.put(key,new JSONObject().put("prompt","Bildentwurf").put("images",new org.json.JSONArray().put(image)));
            click("Anmelden");click("Navigation öffnen");selectProject("Projekt auswählen","Testprojekt");click("+ Intent");
            View thumbnail=windowControl("Bild vergrößern: Entwurfsbild",false);
            instrument.runOnMainSync(()->{
                assertEquals(FactoryStyle.dp(activity,80),thumbnail.getWidth());
                assertEquals(thumbnail.getWidth(),thumbnail.getHeight());
                assertNull(find(activity.getWindow().getDecorView(),"Bild entfernen: Entwurfsbild",false));
            });
            click("Bild vergrößern: Entwurfsbild");
            click("Bildvorschau schließen");
            assertNotNull(windowControl("Bild vergrößern: Entwurfsbild",false));
            click("Bild vergrößern: Entwurfsbild");
            click("Bild entfernen: Entwurfsbild");
            instrument.runOnMainSync(()->assertFalse(thumbnail.isAttachedToWindow()));
            assertEquals(0,vault.get(key).getJSONArray("images").length());
            assertEquals("Bildentwurf",vault.get(key).getString("prompt"));
        });
    }

    @Test public void composerModelAndMcpChoicesAreRestoredAndSubmitted()throws Exception{
        withDelayedFactory((factory,vault)->{
            factory.reply("GET /v1/model-settings/setup",200,"{\"managed\":true}");
            factory.reply("GET /v1/model-settings",200,
                "{\"accesses\":[{\"id\":\"provider\",\"name\":\"Test-Provider\",\"models\":[\"test-model\"]}]}");
            factory.reply("GET /v1/model-settings/accesses/provider/status",200,"{\"state\":\"ready\"}");
            factory.reply("GET /v1/projects/demo/mcp/local",200,"{\"required\":[],\"optional\":[\"test-mcp\"]}");
            factory.reply("GET /v1/mcp/local/choices",200,"[{\"id\":\"test-mcp\",\"name\":\"Test-MCP\"}]");
            click("Anmelden");click("Navigation öffnen");selectProject("Projekt auswählen","Testprojekt");click("+ Intent");
            fill("Was soll bearbeitet werden?","Modellauswahl testen");
            click("Erweiterte Optionen");clickMenuItem("Modell");clickMenuItem("test-model / Test-Provider");
            click("Erweiterte Optionen");clickMenuItem("MCPs");clickMenuItem("Test-MCP");clickMenuItem("Speichern");
            click("Zurück");click("Navigation öffnen");click("+ Intent");
            JSONObject draft=vault.get("draft:"+factory.endpoint()+":demo");
            assertEquals("test-model",draft.getJSONObject("implementer").getString("model_id"));
            assertEquals(0,draft.getJSONArray("local_mcps").length());
            selectIntentMode("Einreihen");
            try(var gate=factory.hold("POST /v1/tasks/submit-with-model",200,
                "{\"id\":\"admitted\",\"project_id\":\"demo\",\"status\":\"backlog\"}")){
                click("Einreihen");gate.await();
                JSONObject body=new JSONObject(gate.body);
                assertFalse(body.has("request_id"));
                assertFalse(body.getJSONObject("submission").has("request_id"));
                assertEquals("Modellauswahl testen",body.getJSONObject("submission").getJSONObject("task").getString("prompt"));
                assertEquals("provider",body.getJSONObject("implementer").getString("access_id"));
                assertEquals("test-model",body.getJSONObject("implementer").getString("model_id"));
                assertEquals(0,body.getJSONArray("local_mcps").length());
            }
            waitLabel("Intents");
        });
    }

    @Test public void openCodeFromIntentFollowsNewEntriesOnlyAtTheEnd() throws Exception {
        withDelayedFactory((factory,vault)->{
            var sample=new JSONObject(snapshot(false));
            sample.put("manual_sessions",new org.json.JSONArray().put("run"));
            sample.getJSONArray("commands").getJSONObject(0).put("state","accepted");
            sample.getJSONArray("tickets").getJSONObject(0).put("status","manual_held").put("execution_command","run");
            factory.reply(SNAPSHOT,200,sample.toString());
            factory.reply("GET /v1/tasks/intent/history",200,"{\"entries\":[]}");
            String window="GET /v1/commands/run/archive/window?conversation=true",jump="Zum aktuellsten Eintrag";
            var entries=new org.json.JSONArray();
            for(int i=1;i<=60;i++)entries.put(conversationEntry("row-"+i,i,i,"Antwort "+i));
            factory.reply(window,200,new JSONObject().put("latest_sequence",60).put("entries",entries).toString());
            factory.reply(window+"&after=60",200,"{\"next_after\":60,\"entries\":[]}");

            vault.put("project-choice:"+factory.endpoint(),new JSONObject().put("id","demo"));
            click("Anmelden");click("Navigation öffnen");click("Intents");click("Testintent");
            click("Weitere Intent-Aktionen");
            Rect item=new Rect();dialogNode("OpenCode anzeigen").getBoundsInScreen(item);
            tap(new int[]{item.centerX(),item.centerY()});
            View newest=waitLabel("Antwort 60");
            var scroll=ancestor(newest,android.widget.ScrollView.class);
            var prompt=waitView("OpenCode-Prompt",true);
            assertNewestEntryVisible(scroll,newest);
            assertFalse(controlExists(jump));

            replyConversationEntry(factory,window,61);
            assertNewestEntryVisible(scroll,waitLabel("Antwort 61"));
            assertFalse(controlExists(jump));

            instrument.runOnMainSync(()->scroll.scrollTo(0,0));
            View overlay=waitView(jump,false);
            instrument.waitForIdleSync();
            instrument.runOnMainSync(()->{
                View viewport=(View)scroll.getParent();
                View composer=(View)prompt.getParent().getParent();
                assertSame(viewport,overlay.getParent());
                assertTrue(Math.abs(viewport.getWidth()-overlay.getLeft()-overlay.getRight())<=1);
                assertTrue(overlay.getBottom()<scroll.getBottom());
                assertEquals(viewport.getBottom(),composer.getTop());
            });
            // A live excerpt must not pull the reader away from older entries.
            factory.reply("GET /v1/commands/run/excerpt",200,"""
                {"messages":[{"id":"row-62","kind":"assistant","text":"Live-Antwort 62"}]}
                """);
            View last=waitLabel("Live-Antwort 62");
            instrument.waitForIdleSync();
            instrument.runOnMainSync(()->{
                assertEquals(0,scroll.getScrollY());
                assertTrue(overlay.isShown());
                assertFalse(last.getGlobalVisibleRect(new Rect()));
            });
            tap(center(overlay));
            assertNewestEntryVisible(scroll,last);
            assertFalse(controlExists(jump));
            replyConversationEntry(factory,window,62);
            assertNewestEntryVisible(scroll,waitLabel("Antwort 62"));
            instrument.runOnMainSync(()->assertFalse(hasLabel(scroll,"Live-Antwort 62")));
            replyConversationEntry(factory,window,63);
            assertNewestEntryVisible(scroll,waitLabel("Antwort 63"));
        });
    }

    private static void replyConversationEntry(DelayedFactory factory,String window,int sequence)throws Exception{
        factory.reply(window+"&after="+sequence,200,new JSONObject().put("next_after",sequence)
            .put("entries",new org.json.JSONArray()).toString());
        factory.reply(window+"&after="+(sequence-1),200,new JSONObject().put("next_after",sequence)
            .put("entries",new org.json.JSONArray().put(conversationEntry("row-"+sequence,sequence,sequence,"Antwort "+sequence))).toString());
    }

    private void assertNewestEntryVisible(android.widget.ScrollView scroll,View newest)throws Exception{
        long deadline=SystemClock.uptimeMillis()+5000;
        boolean[] visible={false};
        do{
            instrument.runOnMainSync(()->visible[0]=scroll.getScrollY()>0&&!scroll.canScrollVertically(1)
                &&newest.getGlobalVisibleRect(new Rect()));
            if(!visible[0])Thread.sleep(30);
        }while(!visible[0]&&SystemClock.uptimeMillis()<deadline);
        assertTrue("The newest entry must be visible at the end of the transcript",visible[0]);
    }

    @Test public void openCodePagesHistoryWithoutMovingTheVisibleEntry() throws Exception {
        withDelayedFactory((factory,vault)->{
            openDemoSessions(factory,vault);
            String window="GET /v1/commands/run/archive/window?conversation=true";
            var recent=new org.json.JSONArray().put(conversationEntry("first",40,9,"Erste sichtbare Antwort"));
            for(int i=10;i<40;i++)recent.put(conversationEntry("entry-"+i,i,i,"Antwort "+i));
            recent.put(conversationEntry("last",41,41,"Neueste Antwort"));
            factory.reply(window,200,new JSONObject().put("latest_sequence",41).put("next_before",9).put("entries",recent).toString());
            factory.reply(window+"&after=41",200,"{\"next_after\":41,\"entries\":[]}");
            click("Testsession");
            var newest=waitLabel("Neueste Antwort");
            var scroll=ancestor(newest,android.widget.ScrollView.class);
            instrument.waitForIdleSync();
            instrument.runOnMainSync(()->{
                assertTrue(scroll.getScrollY()>0);
                assertFalse(scroll.canScrollVertically(1));
                assertFalse(hasLabel(activity.getWindow().getDecorView(),"Älteste Antwort"));
                scroll.scrollTo(0,0);
            });
            assertEquals(0,factory.count(window+"&before=9"));
            var link=waitLabel("Ältere Einträge laden...");
            var first=waitLabel("Erste sichtbare Antwort");
            int[] anchor={0};
            instrument.runOnMainSync(()->{
                int[] linkOrigin=new int[2],firstOrigin=new int[2];
                link.getLocationOnScreen(linkOrigin);first.getLocationOnScreen(firstOrigin);
                assertEquals(firstOrigin[0]+first.getPaddingLeft(),linkOrigin[0]+link.getPaddingLeft());
                anchor[0]=labelPosition(scroll,"Erste sichtbare Antwort");
            });
            try(var gate=factory.hold(window+"&before=9",503,"{}")){
                tap(center(link));gate.await();
                instrument.runOnMainSync(()->{
                    assertFalse(link.isEnabled());
                    assertTrue(java.util.List.of("|","/","-","\\").contains(((TextView)link).getText().toString()));
                    assertEquals(anchor[0],labelPosition(scroll,"Erste sichtbare Antwort"));
                });
                gate.assertSingleRequest();
            }
            waitLabel("Ältere Einträge laden...");
            try(var gate=factory.hold(window+"&before=9",200,new JSONObject().put("latest_sequence",42)
                .put("entries",new org.json.JSONArray().put(conversationEntry("early",42,1,"Älteste Antwort"))
                    .put(conversationEntry("other",2,2,"Ein weiterer älterer Eintrag"))
                    .put(conversationEntry("other-2",3,3,"Noch ein älterer Eintrag"))).toString())){
                tap(center(link));gate.await();gate.assertSingleRequest();
            }
            waitLabel("Älteste Antwort");instrument.waitForIdleSync();
            instrument.runOnMainSync(()->{
                assertEquals(anchor[0],labelPosition(scroll,"Erste sichtbare Antwort"));
                assertTrue(labelPosition(scroll,"Älteste Antwort")<anchor[0]);
                assertEquals(View.GONE,link.getVisibility());
            });
            assertEquals(1,factory.count(window));
            assertEquals(2,factory.count(window+"&before=9"));
            assertEquals(0,factory.count(ARCHIVE+"0"));
            factory.reply(window+"&after=41",200,new JSONObject().put("next_after",43).put("entries",new org.json.JSONArray()
                .put(conversationEntry("early",43,1,"Frühe Antwort korrigiert"))).toString());
            factory.reply(window+"&after=43",200,"{\"next_after\":43,\"entries\":[]}");
            waitLabel("Frühe Antwort korrigiert"); // Older page must not move the live cursor to 42.
            assertEquals(0,factory.count(window+"&after=42"));
        });
    }

    private static int labelPosition(View view,String text){
        if(view instanceof TextView label&&text.contentEquals(label.getText())){
            int[] point=new int[2];view.getLocationOnScreen(point);return point[1];
        }
        if(view instanceof ViewGroup group)for(int i=0;i<group.getChildCount();i++){
            int y=labelPosition(group.getChildAt(i),text);if(y!=Integer.MIN_VALUE)return y;
        }
        return Integer.MIN_VALUE;
    }

    private static void assertSingleLinePromptCentered(EditText prompt){
        android.text.Layout layout=prompt.getLayout();
        assertEquals(1,layout.getLineCount());
        int top=prompt.getBaseline()-layout.getLineBaseline(0);
        int bottom=prompt.getHeight()-top-layout.getHeight();
        assertTrue("Uneven prompt insets: top="+top+", bottom="+bottom,Math.abs(top-bottom)<=1);
    }

    @Test public void openCodeKeepsDraftDuringLiveUpdatesAndDiscussionActionsInMenu() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject active=new JSONObject(snapshot(false));
            active.put("server_capabilities",new org.json.JSONArray(java.util.List.of(IntentState.CAPABILITY,"session-chat-v1","intent-discussion-v1","session-prompt-queue-v1")));
            active.put("manual_sessions",new org.json.JSONArray().put("run"));
            active.put("runners",new org.json.JSONArray().put(new JSONObject("{\"id\":\"runner\",\"name\":\"Test runner\",\"connection\":\"online\",\"capabilities\":[\"session-prompt-queue-v1\"]}")));
            JSONObject run=active.getJSONArray("commands").getJSONObject(0);
            run.put("state","accepted").put("runner_id","runner").put("agent_progress",new JSONObject().put("phase","running"))
                .put("agent_spec",new JSONObject().put("discussion",true).put("profile",new JSONObject().put("model_id","Test model")));
            active.getJSONArray("tickets").getJSONObject(0).put("execution_command","run").put("routing_note","Diskussion offen").put("status","discussion_running");
            factory.reply(SNAPSHOT,200,active.toString());
            String window="GET /v1/commands/run/archive/window?conversation=true";
            factory.reply(window,200,new JSONObject().put("latest_sequence",1).put("entries",new org.json.JSONArray().put(conversationEntry("answer",1,1,"Erste Antwort"))).toString());
            openDemoSessions(factory,vault);click("Testsession");View dots=waitLabel("OpenCode arbeitet");waitLabel("Erste Antwort");
            EditText draft=(EditText)waitView("OpenCode-Prompt",true);
            View send=waitView("Prompt senden",false);
            ViewGroup composer=(ViewGroup)draft.getParent(),surface=(ViewGroup)composer.getParent();
            View footer=(View)send.getParent();
            var scroll=ancestor(waitLabel("Erste Antwort"),android.widget.ScrollView.class);
            View viewport=(View)scroll.getParent();
            int[] heights=new int[2];
            instrument.runOnMainSync(()->{
                assertEquals(0,draft.length());
                assertSingleLinePromptCentered(draft);
            });
            fill("OpenCode-Prompt","Zeile 1");instrument.waitForIdleSync();
            instrument.runOnMainSync(()->{
                assertSingleLinePromptCentered(draft);
                assertTrue(send instanceof android.widget.Button);
                assertEquals("Senden",((android.widget.Button)send).getText().toString());
                assertSame(composer,footer.getParent());
                assertEquals(composer.getWidth()-composer.getPaddingRight(),draft.getRight());
                assertEquals(draft.getBottom(),footer.getTop());
                assertEquals(footer.getWidth(),send.getRight());
                assertEquals("Prompt senden",send.getTooltipText());
                assertEquals(viewport.getBottom(),composer.getTop());
                var statusRow=(android.widget.LinearLayout)dots.getParent();
                var activityRows=(android.widget.LinearLayout)statusRow.getParent();
                assertSame(footer,activityRows.getParent());
                assertEquals(android.widget.LinearLayout.VERTICAL,activityRows.getOrientation());
                assertEquals(2,activityRows.getChildCount());
                var status=(android.widget.TextView)statusRow.getChildAt(1);
                var details=(android.widget.TextView)activityRows.getChildAt(1);
                assertEquals(View.VISIBLE,status.getVisibility());
                assertFalse(status.getText().toString().isEmpty());
                assertTrue(details.getText().toString().contains("Test model"));
                assertTrue(details.getText().toString().contains("Test runner"));
                assertTrue(details.getTextSize()<status.getTextSize());
                assertTrue(details.getTop()>=statusRow.getBottom());
                assertTrue(dots.getWidth()<=FactoryStyle.dp(activity,64));
                assertTrue("Activity must fit inside the existing send-button height",activityRows.getHeight()<=send.getHeight());
                View frame=(View)surface.getParent();
                assertEquals(frame.getWidth()-frame.getPaddingLeft()-frame.getPaddingRight(),scroll.getWidth());
                ViewGroup page=(ViewGroup)scroll.getChildAt(0);
                View transcript=page.getChildAt(1);
                assertEquals(0,transcript.getLeft());assertEquals(scroll.getWidth(),transcript.getRight());
                assertEquals(android.graphics.Color.BLACK,((android.graphics.drawable.ColorDrawable)page.getBackground()).getColor());
                assertEquals(android.graphics.Color.BLACK,((android.graphics.drawable.ColorDrawable)composer.getBackground()).getColor());
                heights[0]=draft.getHeight();
            });
            fill("OpenCode-Prompt","1\n2\n3\n4\n5");instrument.waitForIdleSync();
            instrument.runOnMainSync(()->{
                heights[1]=draft.getHeight();assertTrue(heights[1]>heights[0]);
                assertFalse(draft.canScrollVertically(1)||draft.canScrollVertically(-1));
                assertEquals(draft.getBottom(),footer.getTop());
            });
            fill("OpenCode-Prompt","1\n2\n3\n4\n5\n6");instrument.waitForIdleSync();
            instrument.runOnMainSync(()->{
                assertEquals(heights[1],draft.getHeight());
                assertTrue(draft.canScrollVertically(1)||draft.canScrollVertically(-1));
                assertEquals(draft.getBottom(),footer.getTop());
            });
            fill("OpenCode-Prompt","Mein Entwurf");
            assertTrue(send.isEnabled());
            try(var gate=factory.hold("POST /v1/commands/run/queued-prompt",409,"{}")){
                click("Prompt senden");gate.await();
                assertEquals("Mein Entwurf",new JSONObject(gate.body).getString("prompt"));
                waitLabel("\nMein Entwurf\n");
            }
            assertFalse(controlExists("Ohne Umsetzung abschließen"));assertFalse(controlExists("Umsetzung einreihen"));
            click("OpenCode-Aktionen");
            assertFalse(controlExists("Umsetzung einreihen"));assertFalse(controlExists("Ohne Umsetzung abschließen"));
            instrument.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
            assertSame(draft,waitView("OpenCode-Prompt",true));

            org.json.JSONArray entries=new org.json.JSONArray().put(conversationEntry("answer",2,1,"Überarbeitete Antwort"));
            int rows=100;
            for(int i=0;i<rows;i++)entries.put(conversationEntry("row-"+i,3+i,2+i,"Zeile "+i));
            entries.put(conversationEntry("tail",rows+3,rows+2,"Aktuellster Eintrag"));
            String history=new JSONObject().put("latest_sequence",rows+3).put("next_after",rows+3).put("entries",entries).toString();
            factory.reply(window+"&after=1",200,history);
            String latestDelta=window+"&after="+(rows+3);
            String noChanges=new JSONObject().put("next_after",rows+3).put("entries",new org.json.JSONArray()).toString();
            factory.reply(latestDelta,200,noChanges);
            run.put("state","succeeded");active.getJSONArray("tickets").getJSONObject(0).put("status","discussion_needs_decision");factory.reply(SNAPSHOT,200,active.toString());
            waitLabel("Aktuellster Eintrag");waitLabel("Überarbeitete Antwort");
            View badge=waitLabel(IntentState.DiscussionNeedsDecision.label(true));
            assertSame(draft,waitView("OpenCode-Prompt",true));
            click("OpenCode-Aktionen");windowControl("Anhang auswählen",false,true);
            instrument.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
            instrument.runOnMainSync(()->{
                assertEquals("Mein Entwurf",draft.getText().toString());
                assertEquals(android.graphics.Color.WHITE,((TextView)badge).getCurrentTextColor());
                assertFalse(hasLabel(activity.getWindow().getDecorView(),"Diskussion"));
                assertFalse(hasLabel(activity.getWindow().getDecorView(),"OpenCode arbeitet"));
            });
            click("OpenCode-Aktionen");assertTrue(windowControl("Umsetzung einreihen",false).isEnabled());
            View refresh=windowControl("Aktualisieren",false);
            instrument.runOnMainSync(()->{scroll.scrollTo(0,0);assertTrue(scroll.canScrollVertically(1));});
            try(var gate=factory.hold(latestDelta,200,noChanges)){
                instrument.runOnMainSync(refresh::performClick);gate.await();
            }
            long deadline=SystemClock.uptimeMillis()+5000;
            boolean[] atEnd={false};
            do{
                instrument.runOnMainSync(()->atEnd[0]=!scroll.canScrollVertically(1));
                if(!atEnd[0])Thread.sleep(40);
            }while(!atEnd[0]&&SystemClock.uptimeMillis()<deadline);
            assertTrue("Manually refreshing must scroll to the newest entry",atEnd[0]);
            JSONObject ticket=active.getJSONArray("tickets").getJSONObject(0);
            JSONObject receipt=new JSONObject(ticket.toString()).put("revision",10).put("status","implementation_queued")
                .put("execution_command",JSONObject.NULL).put("routing_note","Umsetzung nach Diskussion");
            try(var handoff=factory.hold("POST /v1/tasks/"+ticket.getString("id")+"/discussion",200,receipt.toString())){
                click("OpenCode-Aktionen");
                View enqueue=windowControl("Umsetzung einreihen",false,true);
                assertTrue(enqueue.isEnabled());
                instrument.runOnMainSync(enqueue::performClick);
                handoff.await();
                waitLabel(IntentState.DiscussionNeedsDecision.label(true)); // Pending HTTP response: stay in discussion.
            }
            waitLabel("Umsetzung eingereiht. Warte auf die Implementer-Session …");
            active.getJSONArray("tickets").put(0,receipt.put("execution_command","work"));
            active.getJSONArray("commands").put(new JSONObject(run.toString()).put("id","work").put("agent_spec",new JSONObject()));
            factory.reply("GET /v1/commands/work/archive/window?conversation=true",200,new JSONObject()
                .put("latest_sequence",1).put("next_after",1)
                .put("entries",new org.json.JSONArray().put(conversationEntry("work",1,1,"Implementer ist gestartet"))).toString());
            factory.reply(SNAPSHOT,200,active.toString());
            waitLabel("Implementer ist gestartet");
        });
    }

    @Test public void oldDiscussionQuestionsDoNotBlockPromptsOrHandoff() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject state=new JSONObject(snapshot(false));
            state.put("manual_sessions",new org.json.JSONArray().put("run"));
            state.put("server_capabilities",new org.json.JSONArray().put(IntentState.CAPABILITY).put("intent-discussion-v1"));
            JSONObject root=state.getJSONArray("commands").getJSONObject(0);
            root.put("created_unix_ms",1).put("agent_spec",new JSONObject().put("discussion",true));
            JSONObject turn=new JSONObject(root.toString()).put("id","turn").put("created_unix_ms",2);
            turn.getJSONObject("agent_spec").put("continuation",new JSONObject().put("root_command_id","run"));
            state.getJSONArray("commands").put(turn);
            JSONObject ticket=state.getJSONArray("tickets").getJSONObject(0);
            ticket.put("execution_command","turn").put("status","discussion_needs_decision").put("routing_note","Diskussion offen");
            state.put("questions",new org.json.JSONArray()
                .put(new JSONObject().put("id","old-question").put("command_id","run").put("state","unknown"))
                .put(new JSONObject().put("id","last-question").put("command_id","turn").put("state","unknown")));
            factory.reply(SNAPSHOT,200,state.toString());
            String turnArchive="GET /v1/commands/turn/archive/window?conversation=true";
            String nextArchive="GET /v1/commands/next/archive/window?conversation=true";
            JSONObject complete=new JSONObject().put("final_scan_complete",true);
            String unchanged=new JSONObject().put("next_after",1).put("status",complete).put("entries",new org.json.JSONArray()).toString();
            factory.reply(turnArchive+"&after=1",200,unchanged);
            factory.reply(nextArchive+"&after=1",200,unchanged);
            factory.reply(turnArchive,200,new JSONObject().put("latest_sequence",1).put("status",complete)
                .put("entries",new org.json.JSONArray().put(conversationEntry("first",1,1,"Diskussion beendet"))).toString());
            openDemoSessions(factory,vault);click("Testsession");waitLabel("Diskussion beendet");
            waitLabel(IntentState.DiscussionNeedsDecision.label(true));

            JSONObject next=new JSONObject(turn.toString()).put("id","next").put("created_unix_ms",3);
            fill("OpenCode-Prompt","Bitte noch ein Detail klären.");
            View send=windowControl("Prompt senden",false);
            assertTrue(send.isEnabled());
            try(var prompt=factory.hold("POST /v1/commands/run/manual-prompt",200,new JSONObject().put("command",next).toString())){
                tap(center(send));prompt.await();
                assertEquals("Bitte noch ein Detail klären.",new JSONObject(prompt.body).getString("prompt"));
            }
            state.getJSONArray("commands").put(next);ticket.put("execution_command","next");
            factory.reply(nextArchive,200,new JSONObject().put("latest_sequence",1).put("status",complete)
                .put("entries",new org.json.JSONArray().put(conversationEntry("next-answer",1,2,"Detail geklärt"))).toString());
            factory.reply(SNAPSHOT,200,state.toString());
            View answer=waitLabel("Detail geklärt");
            View enqueue=windowControl("Umsetzung einreihen",false);
            assertTrue(enqueue.isEnabled());
            var scroll=ancestor(answer,ConversationViewport.TranscriptScroll.class);
            instrument.runOnMainSync(scroll::jumpToEnd);
            JSONObject receipt=new JSONObject(ticket.toString()).put("revision",10).put("status","implementation_queued")
                .put("execution_command",JSONObject.NULL).put("routing_note","Umsetzung nach Diskussion");
            try(var handoff=factory.hold("POST /v1/tasks/intent/discussion",200,receipt.toString())){
                tap(center(enqueue));handoff.await();
                assertEquals("implement",new JSONObject(handoff.body).getString("action"));
                state.getJSONArray("tickets").put(0,receipt);factory.reply(SNAPSHOT,200,state.toString());
            }
            waitLabel("Umsetzung eingereiht. Warte auf die Implementer-Session …");
        });
    }

    @Test public void delayedArchiveAndHistoryPagesKeepTheirTooltipAndBlockDuplicates() throws Exception {
        withDelayedFactory((factory,vault)->{
            openDemoSessions(factory,vault);
            factory.reply(ARCHIVE+"1&through_revision=7",200,archiveReply(1,false));
            try(var gate=factory.hold("GET /v1/commands/run/excerpt",200,"{\"messages\":[]}")){
                click("Testsession");
                gate.await();assertFalse(controlExists("Ältere Einträge laden..."));
                assertFalse(controlExists("Starte mit prompten ..."));
                assertTrue(controlExists(InstrumentationRegistry.getInstrumentation().getTargetContext().getString(R.string.content_loading)));
            }
            assertEquals(0,factory.count(ARCHIVE+"0"));
            waitLabel("Starte mit prompten ...");assertFalse(controlExists("Weitere Nachrichten laden"));
            click("OpenCode-Aktionen");
            var archiveItem=dialogNode("Archiv und Anhänge");
            try(var gate=factory.hold(ARCHIVE+"0",200,archiveReply(1,true))){
                var clickable=archiveItem;
                while(clickable!=null&&!clickable.isClickable())clickable=clickable.getParent();
                assertNotNull("Archive menu item is not clickable",clickable);
                assertTrue(clickable.performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK));
                gate.await();
                assertLabel("Archiv");
                probeRequest(gate,"Archiv öffnen","Das Archiv wird gerade geladen.",center(windowControl("Zurück",false)));
                assertFalse("Archive back action must not open OpenCode",controlExists("OpenCode-Aktionen"));
            }
            try(var gate=factory.hold(ARCHIVE+"1&through_revision=7",200,archiveReply(1,false))){
                click("Naechste Seite");
                probeRequest(gate,"Nächste Archivseite","Die Archivseite wird gerade geladen.",center(windowControl("Zurück",false)));
                assertFalse("Archive back action must not open OpenCode",controlExists("OpenCode-Aktionen"));
            }
            waitLabel("Ende des Archivs");
            assertEquals(1,factory.count(ARCHIVE+"0"));
            click("Zurück");waitLabel("OpenCode");
            click("Zurück");waitLabel("Chats");
            click("Navigation öffnen");click("Intents");
            String history="GET /v1/tasks/intent/history";
            try(var gate=factory.hold(history,200,"{\"entries\":[],\"next_before\":3}")){
                click("Testintent");
                probeRequest(gate,"Intent-Verlauf","Der Intent-Verlauf wird gerade geladen.",center(windowControl("Verlauf laden",false)));
            }
            try(var gate=factory.hold(history+"?before=3",200,"{\"entries\":[]}")){
                int[] more=center(windowControl("Ältere Einträge laden",false));tap(more);
                probeRequest(gate,"Älterer Intent-Verlauf","Der Intent-Verlauf wird gerade geladen.",more);
            }
            assertEquals(1,factory.count(history+"?before=3"));
        });
    }

    private static boolean hasVisibleTooltipText(View view,String text){
        if(!view.isShown())return false;
        if(view instanceof TextView label&&text.contentEquals(label.getText()))return true;
        if(view instanceof ViewGroup group){
            for(int i=0;i<group.getChildCount();i++)if(hasVisibleTooltipText(group.getChildAt(i),text))return true;
        }
        return false;
    }

    @Test public void actionButtonsKeepAHitAreaTallerThanTheirBackground() {
        instrument.runOnMainSync(()->{
            var context=instrument.getTargetContext();
            for(String label:new String[]{"Neuer Prompt","Intents","Projekt pausieren"}){
                Button button=FactoryStyle.button(context,label,label.equals("Neuer Prompt"));
                int unspecified=View.MeasureSpec.makeMeasureSpec(0,View.MeasureSpec.UNSPECIFIED);
                button.measure(unspecified,unspecified);
                int width=button.getMeasuredWidth(), height=button.getMeasuredHeight();
                button.layout(0,0,width,height);
                var background=(android.graphics.drawable.InsetDrawable)button.getBackground();
                background.setBounds(0,0,width,height);
                var visible=background.getDrawable().getBounds();
                assertTrue(height>=FactoryStyle.dp(context,44));
                assertEquals(FactoryStyle.dp(context,6),visible.top);
                assertEquals(visible.top,height-visible.bottom);
                assertTrue((visible.height()-button.getLayout().getHeight())/2<button.getPaddingStart());
            }
        });
    }

    private View find(View view, String text, boolean edit) {
        if(!view.isShown())return null;
        if(edit && view instanceof EditText && text.contentEquals(((EditText)view).getHint()))return view;
        if(!edit && view.isClickable() && (text.equals(view.getContentDescription())
            || "Overview".equals(text) && String.valueOf(view.getContentDescription()).startsWith("Overview · ")
            || view instanceof TextView && !(view instanceof EditText) && text.contentEquals(((TextView)view).getText())
            || view instanceof Button && ((Button)view).getText().toString().startsWith(text)))return view;
        if(view instanceof ViewGroup){ViewGroup group=(ViewGroup)view;for(int i=0;i<group.getChildCount();i++){View found=find(group.getChildAt(i),text,edit);if(found!=null)return found;}}
        return null;
    }
    private View waitView(String text, boolean edit)throws Exception {
        long deadline=System.nanoTime()+20_000_000_000L;
        while(System.nanoTime()<deadline){View[] found={null};instrument.runOnMainSync(()->found[0]=find(activity.getWindow().getDecorView(),text,edit));if(found[0]!=null)return found[0];Thread.sleep(50);}
        throw new AssertionError("Missing UI control: "+text);
    }
    private void choosePhase(String current,String next)throws Exception{
        click("Ansicht auswählen: "+current);click(next);
    }
    private void click(String label)throws Exception {
        if(label.equals("Navigation öffnen")&&!controlExists(label)){
            instrument.runOnMainSync(()->{
                long time=SystemClock.uptimeMillis();
                float start=FactoryStyle.dp(activity,2),end=FactoryStyle.dp(activity,100),y=FactoryStyle.dp(activity,160);
                for(int action:new int[]{android.view.MotionEvent.ACTION_DOWN,android.view.MotionEvent.ACTION_MOVE,android.view.MotionEvent.ACTION_UP}){
                    var event=android.view.MotionEvent.obtain(time,time+50,action,
                        action==android.view.MotionEvent.ACTION_DOWN?start:end,y,0);
                    activity.dispatchTouchEvent(event);event.recycle();
                }
            });
            return;
        }
        View view=waitView(label,false);instrument.runOnMainSync(()->view.performClick());
    }
    private boolean hasLabel(View view,String label){
        return findLabel(view,label)!=null;
    }
    private View findLabel(View view,String label){
        if(!view.isShown())return null;
        if(label.equals(view.getContentDescription())||view instanceof TextView&&label.contentEquals(((TextView)view).getText()))return view;
        if(view instanceof ViewGroup group)for(int i=0;i<group.getChildCount();i++){
            View found=findLabel(group.getChildAt(i),label);
            if(found!=null)return found;
        }
        return null;
    }
    private void assertLabel(String label){
        instrument.runOnMainSync(()->assertTrue("Missing visible label: "+label,hasLabel(activity.getWindow().getDecorView(),label)));
    }
    private View waitLabel(String label)throws Exception{
        long deadline=System.nanoTime()+20_000_000_000L;
        while(System.nanoTime()<deadline){
            View[] found={null};
            instrument.runOnMainSync(()->found[0]=findLabel(activity.getWindow().getDecorView(),label));
            if(found[0]!=null)return found[0];
            Thread.sleep(50);
        }
        throw new AssertionError("Missing visible label: "+label);
    }
    private TextView findLogLine(View view,String fragment){
        if(!view.isShown())return null;
        if(view instanceof TextView line&&line.getTypeface()==android.graphics.Typeface.MONOSPACE
            &&line.getText().toString().contains(fragment))return line;
        if(view instanceof ViewGroup group)for(int i=0;i<group.getChildCount();i++){
            TextView match=findLogLine(group.getChildAt(i),fragment);if(match!=null)return match;
        }
        return null;
    }
    private TextView waitLogLine(String fragment)throws Exception{
        long deadline=SystemClock.uptimeMillis()+16000;
        do{
            TextView[] found={null};
            instrument.runOnMainSync(()->found[0]=findLogLine(activity.getWindow().getDecorView(),fragment));
            if(found[0]!=null)return found[0];
            Thread.sleep(50);
        }while(SystemClock.uptimeMillis()<deadline);
        throw new AssertionError("Missing log line: "+fragment);
    }
    private void fill(String hint,String text)throws Exception {EditText view=(EditText)waitView(hint,true);instrument.runOnMainSync(()->view.setText(text));}
    private Spinner spinner(View view){if(view instanceof Spinner)return (Spinner)view;if(view instanceof ViewGroup){ViewGroup group=(ViewGroup)view;for(int i=0;i<group.getChildCount();i++){Spinner found=spinner(group.getChildAt(i));if(found!=null)return found;}}return null;}
    private TextView projectOption(String name)throws Exception{
        long deadline=SystemClock.uptimeMillis()+5000;
        do{
            TextView[] found={null};
            instrument.runOnMainSync(()->{
                for(View window:WindowInspector.getGlobalWindowViews()){
                    if(window==activity.getWindow().getDecorView())continue;
                    View match=findProjectOption(window,name);
                    if(match instanceof TextView item){
                        var visible=new android.graphics.Rect();
                        if(item.getLocalVisibleRect(visible)&&visible.contains(item.getWidth()/2,item.getHeight()/2))found[0]=item;
                    }
                }
            });
            if(found[0]!=null)return found[0];
            Thread.sleep(30);
        }while(SystemClock.uptimeMillis()<deadline);
        throw new AssertionError("Missing project dropdown option: "+name);
    }
    private View findProjectOption(View view,String name){
        if(!view.isShown())return null;
        if(view instanceof TextView item){
            String label=item.getText().toString();
            if(label.equals(name)||label.endsWith(" · "+name))return item;
        }
        if(view instanceof ViewGroup group)for(int i=0;i<group.getChildCount();i++){
            View found=findProjectOption(group.getChildAt(i),name);
            if(found!=null)return found;
        }
        return null;
    }
    private void selectProject(String chooser,String project)throws Exception{
        View trigger=projectSpinner(chooser);
        instrument.runOnMainSync(trigger::performClick);
        tap(center(projectOption(project)));
        waitForDetach(trigger);
    }
    private Spinner projectSpinner(String label)throws Exception{
        long deadline=SystemClock.uptimeMillis()+5000;
        do{
            Spinner[] found={null};
            instrument.runOnMainSync(()->{
                View view=find(activity.getWindow().getDecorView(),label,false);
                if(view instanceof Spinner chooser&&chooser.getWidth()>0)found[0]=chooser;
            });
            if(found[0]!=null)return found[0];
            Thread.sleep(30);
        }while(SystemClock.uptimeMillis()<deadline);
        throw new AssertionError("Missing project spinner: "+label);
    }
    private android.view.accessibility.AccessibilityNodeInfo dialogNode(String label)throws Exception{
        var automation=instrument.getUiAutomation();
        long deadline=System.nanoTime()+5_000_000_000L;
        while(System.nanoTime()<deadline){
            var root=automation.getRootInActiveWindow();
            if(root!=null)for(var node:root.findAccessibilityNodeInfosByText(label)){
                if(label.equalsIgnoreCase(String.valueOf(node.getText()))||label.contentEquals(node.getContentDescription()==null?"":node.getContentDescription()))return node;
            }
            Thread.sleep(50);
        }
        throw new AssertionError("Missing dialog control: "+label);
    }

    private void openAndDismissCompactIntentDeleteDialog()throws Exception{
        click("Intent löschen");
        dialogNode("Löschen");
        assertCompactConfirmationBounds();
        assertTrue(dialogNode("Zurück").performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK));
    }

    private void assertCompactConfirmationBounds(){
        Rect bounds=new Rect();instrument.getUiAutomation().getRootInActiveWindow().getBoundsInScreen(bounds);
        var display=activity.getResources().getDisplayMetrics();
        assertTrue("Confirmation must remain compact: "+bounds,bounds.height()<display.heightPixels/2);
        assertTrue("Confirmation must have side margins: "+bounds,bounds.width()<display.widthPixels);
    }

    @Test public void draftCardOpensPrefilledEditorWithDirectConfirmedDeletion()throws Exception{
        withDelayedFactory((factory,vault)->{
            String draftNote="Entwurf — noch nicht freigegeben";
            JSONObject fixture=new JSONObject(snapshot(false));
            fixture.put("server_capabilities",new org.json.JSONArray().put(IntentState.CAPABILITY).put("delete-intent-v2"));
            JSONObject ticket=fixture.getJSONArray("tickets").getJSONObject(0);
            ticket.put("draft",true).put("status","draft").put("key","DEMO-1").put("revision",7).put("routing_note",draftNote);
            factory.reply(SNAPSHOT,200,fixture.toString());
            vault.put("project-choice:"+factory.endpoint(),new JSONObject().put("id","demo"));
            click("Anmelden");click("Navigation öffnen");click("Intents");click("Entwurf");
            ViewGroup card=(ViewGroup)waitView("Testintent",false);
            View[] title={null};
            instrument.runOnMainSync(()->{
                title[0]=findLabel(card.getChildAt(1),"Testintent");
                assertFalse(hasLabel(card,"Entwurf verwalten"));
            });
            assertNotNull(title[0]);
            try(var request=factory.hold("POST /v1/tasks/intent/edit",500,"{}")){
                tap(center(title[0]));
                request.await();
                JSONObject body=new JSONObject(request.body);
                assertEquals(ticket.getLong("revision"),body.getLong("expected_revision"));
                assertFalse(body.optBoolean("keep_queued"));
                request.replyWith(200,new JSONObject().put("ticket",ticket).put("edit_token",body.getString("request_id")).toString());
                request.assertSingleRequest();
            }
            EditText editor=(EditText)waitView("Was soll bearbeitet werden?",true);
            instrument.runOnMainSync(()->{
                assertEquals("Testintent",editor.getText().toString());
                assertFalse(hasLabel(activity.getWindow().getDecorView(),"Verlauf"));
                assertFalse(hasLabel(activity.getWindow().getDecorView(),"Weitere Intent-Aktionen"));
                editor.setText("Nicht gespeicherte Änderung");
            });
            assertEquals(0,factory.count("POST /v1/tasks/submit"));
            openAndDismissCompactIntentDeleteDialog();
            instrument.runOnMainSync(()->assertEquals("Nicht gespeicherte Änderung",editor.getText().toString()));
            assertEquals(0,factory.count("DELETE /v1/tasks/intent/intent"));
            JSONObject deleted=new JSONObject(ticket.toString()).put("draft",false).put("status","cancelled");
            try(var request=factory.hold("DELETE /v1/tasks/intent/intent",200,deleted.toString())){
                click("Intent löschen");
                assertTrue(dialogNode("Löschen").performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK));
                request.await();request.assertSingleRequest();
                factory.reply(SNAPSHOT,200,fixture.put("tickets",new org.json.JSONArray()).toString());
            }
            waitForDetach(editor);
            assertNull(vault.get(MainActivity.editDraftKey(factory.endpoint(),"intent")));
        });
    }
    @Test public void projectOverlayAndManagementAgainstRustServer()throws Exception{
        var arguments=InstrumentationRegistry.getArguments();String endpoint=arguments.getString("factoryEndpoint"),key=arguments.getString("factoryKey");assumeNotNull(endpoint,key);
        var context=instrument.getTargetContext();Vault vault=new Vault(context);vault.put("credentials",null);vault.put("pending",null);
        activity=instrument.startActivitySync(new Intent(context,MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        try{
            fill("Factory-Adresse (HTTPS)",endpoint);fill("Zugangsschlüssel",key);click("Anmelden");
            click("Navigation öffnen");
            View shortcut=waitView("+ Intent",false);
            click("Projekt auswählen");View option=projectOption("Android acceptance");
            instrument.runOnMainSync(()->assertNotSame(shortcut.getRootView(),option.getRootView()));
            instrument.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
            waitForDetach(option);

            selectProject("Projekt auswählen","Android acceptance");
            View pause=waitView("Intent-Verarbeitung pausieren",false);
            instrument.runOnMainSync(pause::performClick);
            waitForProjectPause(endpoint,key,true);
            long deadline=System.nanoTime()+5_000_000_000L;
            while(pause.isAttachedToWindow()&&System.nanoTime()<deadline)Thread.sleep(50);
            assertFalse(pause.isAttachedToWindow());
            click("Navigation öffnen");click("Intent-Verarbeitung fortsetzen");
            waitForProjectPause(endpoint,key,false);
        }finally{instrument.runOnMainSync(()->activity.finish());}
    }
    @Test public void draftAndReleaseScreensAgainstRustServer()throws Exception{
        var args=InstrumentationRegistry.getArguments();String endpoint=args.getString("factoryEndpoint"),key=args.getString("factoryKey");assumeNotNull(endpoint,key);
        var context=instrument.getTargetContext();Vault vault=new Vault(context);vault.put("credentials",null);vault.put("pending",null);
        activity=instrument.startActivitySync(new Intent(context,MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        try{
            fill("Factory-Adresse (HTTPS)",endpoint);fill("Zugangsschlüssel",key);click("Anmelden");
            click("Navigation öffnen");selectProject("Projekt auswählen","Android acceptance");
            click("Navigation öffnen");click("Releases");waitLabel("Noch keine Releases.");
            click("Navigation öffnen");click("+ Intent");fill("Was soll bearbeitet werden?","Android draft parity");
            View composer=waitView("Was soll bearbeitet werden?",true);
            selectIntentMode("Entwurf");click("Entwurf");waitForDetach(composer);
            click("Entwurf");click("Android draft parity");
            EditText edited=(EditText)waitView("Was soll bearbeitet werden?",true);
            instrument.runOnMainSync(()->{
                assertEquals("Android draft parity",edited.getText().toString());
                assertFalse(hasLabel(activity.getWindow().getDecorView(),"Verlauf"));
                edited.setText("Unsent Android edit");
            });
            click("Zurück");click("Android draft parity");
            EditText restored=(EditText)waitView("Was soll bearbeitet werden?",true);
            instrument.runOnMainSync(()->assertEquals("Unsent Android edit",restored.getText().toString()));
            openAndDismissCompactIntentDeleteDialog();
            instrument.runOnMainSync(()->assertEquals("Unsent Android edit",restored.getText().toString()));
        }finally{instrument.runOnMainSync(()->activity.finish());}
    }
    @Test public void draftLockAndConfirmedReleaseAgainstRustServer()throws Exception{
        var args=InstrumentationRegistry.getArguments();
        String endpoint=args.getString("factoryEndpoint"),key=args.getString("factoryKey"),id=args.getString("draftFixtureId"),expires=args.getString("draftExpiresMs");
        assumeNotNull(endpoint,key,id,expires);
        var context=instrument.getTargetContext();Vault vault=new Vault(context);vault.put("credentials",null);vault.put("pending",null);
        activity=instrument.startActivitySync(new Intent(context,MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        try{
            fill("Factory-Adresse (HTTPS)",endpoint);fill("Zugangsschlüssel",key);click("Anmelden");
            click("Navigation öffnen");selectProject("Projekt auswählen","Android acceptance");
            Api api=new Api(endpoint,key);
            String project=api.view(new JSONObject().put("view","metadata")).getJSONArray("projects").getJSONObject(0).getString("id");
            String releasePath="/v1/projects/"+project+"/releases",taskPath="/v1/tasks/"+id;
            long initial=api.request("GET",taskPath,null).getLong("revision");
            click("Navigation öffnen");click("Intents");click("Entwurf");click("Draft lock fixture");
            long deadline=System.nanoTime()+10_000_000_000L;
            while(vault.get("pending")!=null&&System.nanoTime()<deadline)Thread.sleep(50);
            assertNull("Definitive lock rejection must clear outbox",vault.get("pending"));
            assertTrue(System.currentTimeMillis()<Long.parseLong(expires));
            assertEquals(initial,api.request("GET",taskPath,null).getLong("revision"));
            instrument.runOnMainSync(()->assertNull(find(activity.getWindow().getDecorView(),"Was soll bearbeitet werden?",true)));

            waitLabel("Intents");
            click("Navigation öffnen");click("Releases");click("Neues Release");
            fill("Anzahl","0");fill("Testnotiz","Android confirmation fixture");click("Release starten");
            var back=dialogNode("Zurück");
            assertEquals(0,api.request("GET",releasePath,null).getJSONArray("history").length());
            assertTrue(back.performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK));
            assertEquals(0,api.request("GET",releasePath,null).getJSONArray("history").length());
            click("Release starten");assertTrue(dialogNode("Starten").performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK));
            dialogNode("Release-Log");
            for(int i=0;i<6;i++){
                var history=api.request("GET",releasePath,null).getJSONArray("history");
                if(history.length()==1&&"succeeded".equals(history.getJSONObject(0).optString("status")))break;
                Thread.sleep(200);
            }
            assertTrue(dialogNode("Release aktualisieren").performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK));
            dialogNode("SIMULATED: no script executed\n");
            assertTrue(dialogNode("Release-Log schließen").performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK));
            waitLabel("Release-Verlauf");
            click("Release ohne Tag");
            dialogNode("SIMULATED: no script executed\n");
            assertTrue(dialogNode("Release-Log schließen").performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK));

            Thread.sleep(Math.max(0,Long.parseLong(expires)-System.currentTimeMillis()+200));
            click("Navigation öffnen");click("Intents");click("Entwurf");click("Draft lock fixture");
            EditText reopened=(EditText)waitView("Was soll bearbeitet werden?",true);
            instrument.runOnMainSync(()->{assertEquals("Draft lock fixture",reopened.getText().toString());reopened.setText("Android after lock expiry");});
            selectIntentMode("Entwurf");click("Entwurf");waitView("Android after lock expiry",false);
        }finally{instrument.runOnMainSync(()->activity.finish());}
    }
    private void waitForProjectPause(String endpoint,String key,boolean paused)throws Exception{
        Api api=new Api(endpoint,key);
        long deadline=System.nanoTime()+5_000_000_000L;
        while(System.nanoTime()<deadline){
            if(api.view(new JSONObject().put("view","metadata")).getJSONArray("projects").getJSONObject(0).optBoolean("paused")==paused)return;
            Thread.sleep(50);
        }
        fail("Project pause state not updated");
    }
    @Test public void validKeySignsInAndInvalidKeyIsNotSaved()throws Exception {
        var arguments=InstrumentationRegistry.getArguments();String endpoint=arguments.getString("factoryEndpoint"),key=arguments.getString("factoryKey");assumeNotNull(endpoint,key);
        var context=instrument.getTargetContext();Vault vault=new Vault(context);vault.put("credentials",null);vault.put("pending",null);
        activity=instrument.startActivitySync(new Intent(context,MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        try {
            fill("Factory-Adresse (HTTPS)",endpoint);fill("Zugangsschlüssel","invalid-test-key");
            View signIn=waitView("Anmelden",false);
            instrument.runOnMainSync(()->{
                signIn.performClick();assertFalse(signIn.isEnabled());
                assertEquals("Die Anmeldung läuft bereits.",signIn.getTooltipText());
            });
            long rejectedBy=System.nanoTime()+20_000_000_000L;
            boolean[] ready={false};
            while(!ready[0]&&System.nanoTime()<rejectedBy){
                instrument.runOnMainSync(()->ready[0]=signIn.isEnabled());
                if(!ready[0])Thread.sleep(50);
            }
            assertTrue("An invalid key must allow another attempt",ready[0]);
            instrument.runOnMainSync(()->assertNull(signIn.getTooltipText()));
            assertNull("An invalid key must not be stored",vault.get("credentials"));
            fill("Zugangsschlüssel",key);click("Anmelden");
            waitView("Navigation öffnen",false);
            click("Navigation öffnen");click("Projekt auswählen");projectOption("Android acceptance");
            assertTrue("The verified key must be stored in the vault",key.equals(vault.get("credentials").getString("token")));
        } finally {instrument.runOnMainSync(()->activity.finish());}
    }
    @Test public void accessKeyQuestionAndPromptAgainstRustServer()throws Exception {
        var arguments=InstrumentationRegistry.getArguments();String endpoint=arguments.getString("factoryEndpoint"),key=arguments.getString("factoryKey");assumeNotNull(endpoint,key);
        var context=instrument.getTargetContext();Vault vault=new Vault(context);vault.put("credentials",null);vault.put("pending",null);
        activity=instrument.startActivitySync(new Intent(context,MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        try {
            fill("Factory-Adresse (HTTPS)",endpoint);fill("Zugangsschlüssel",key);click("Anmelden");
            click("Navigation öffnen");assertLabel("Overview");
            selectProject("Projekt auswählen","Android acceptance");assertLabel("Overview");assertLabel("Projektlogo: Android acceptance");
            click("+ Intent");waitView("Was soll bearbeitet werden?",true);click("Zurück");
            click("Navigation öffnen");click("Chats");waitView("Android UI acceptance",false);
            click("Navigation öffnen");click("Agenten");assertLabel("Agenten");
            click("Navigation öffnen");click("Infrastructure");waitLabel("Android fixture");
            click("Navigation öffnen");click("Log");waitLogLine("[Factory]  question.created");
            click("Navigation öffnen");click("Chats");click("Android UI acceptance");waitLabel("OpenCode");
            fill("name","Android UI proof");click("Antwort senden");
            waitLabel("Antwort gespeichert – wartet auf OpenCode");click("Zurück");
            waitLabel("Chats");
            click("Navigation öffnen");click("+ Intent");fill("Was soll bearbeitet werden?","Prompt from Android UI");
            click("Erweiterte Optionen");
            clickMenuItem("Runner: Auto Runner");clickMenuItem("Android fixture");
            click("Zurück");click("Navigation öffnen");click("+ Intent");
            EditText restored=(EditText)waitView("Was soll bearbeitet werden?",true);
            instrument.runOnMainSync(()->assertEquals("Prompt from Android UI",restored.getText().toString()));
            android.app.Instrumentation.ActivityMonitor monitor=instrument.addMonitor(MainActivity.class.getName(),null,false);
            instrument.runOnMainSync(()->activity.recreate());
            Activity replacement=instrument.waitForMonitorWithTimeout(monitor,10000);instrument.removeMonitor(monitor);
            assertNotNull("Activity must be recreated",replacement);activity=replacement;
            EditText rotated=(EditText)waitView("Was soll bearbeitet werden?",true);
            instrument.runOnMainSync(()->assertEquals("Prompt from Android UI",rotated.getText().toString()));
            selectIntentMode("Einreihen");click("Einreihen");
            waitLabel("Intents");
            JSONObject credential=vault.get("credentials");Api api=new Api(credential.getString("base"),credential.getString("token"));JSONObject snapshot=api.view(new JSONObject().put("view","overview"));
            boolean answered=false,created=false;
            for(int i=0;i<snapshot.getJSONArray("questions").length();i++){JSONObject q=snapshot.getJSONArray("questions").getJSONObject(i);if(q.optJSONObject("answer")!=null && "Android UI proof".equals(q.getJSONObject("answer").optString("name")))answered=true;}
            for(int i=0;i<snapshot.getJSONArray("tickets").length();i++){JSONObject t=snapshot.getJSONArray("tickets").getJSONObject(i);if("Prompt from Android UI".equals(t.optString("prompt"))){created=true;assertFalse("Runner choice must survive saved draft",t.isNull("requested_runner"));}}
            assertTrue("Question answer must reach real Factory API",answered);assertTrue("Prompt must reach real Factory API",created);assertNull(vault.get("pending"));
            click("Navigation öffnen");click("Chats");click("Android UI acceptance");click("OpenCode-Aktionen");
            var archive=dialogNode("Archiv und Anhänge");
            var bounds=new android.graphics.Rect();archive.getBoundsInScreen(bounds);
            long now=android.os.SystemClock.uptimeMillis();
            for(int action:new int[]{android.view.MotionEvent.ACTION_DOWN,android.view.MotionEvent.ACTION_UP}){
                var event=android.view.MotionEvent.obtain(now,now,action,bounds.centerX(),bounds.centerY(),0);
                try{assertTrue(instrument.getUiAutomation().injectInputEvent(event,true));}finally{event.recycle();}
            }
            waitView("Anhang speichern: proof.bin",false);click("Naechste Seite");waitView("Zum Anfang",false);click("Zum Anfang");waitView("Anhang speichern: proof.bin",false);
        } finally {context.stopService(new Intent(context,EventService.class));instrument.runOnMainSync(()->activity.finish());}
    }
    @Test public void componentLogFiltersAndLoadsOlderAndLiveEntries()throws Exception{
        withDelayedFactory((factory,vault)->{
            String runner="870ec41a-9099-4bba-af29-c02753bdc6c2", other="870ec41a-9099-4bba-af29-c02753bdc6c3";
            factory.reply(SNAPSHOT,200,new JSONObject(snapshot(false)).put("runners",new org.json.JSONArray()
                .put(new JSONObject().put("id",runner).put("name","Test-Runner"))
                .put(new JSONObject().put("id",other).put("name","Zweiter Runner"))).toString());
            String history="GET /v1/events/history", live="GET /v1/events?after=12";
            String scheduling=logEvent(10,"command.created","planung",runner,"pending");
            String accepted=logEvent(11,"command.updated","ausführung",runner,"accepted");
            String failed=logEvent(12,"command.updated","zweiter-lauf",other,"failed");
            factory.reply(history,200,"{\"events\":["+scheduling+","+accepted+","+failed+"],\"next_before\":10}");
            factory.reply(history+"?before=10",200,"{\"events\":["+logEvent(9,"question.created","alt",runner,"")+"],\"next_before\":null}");
            factory.reply(live,503,"{}");
            click("Anmelden");click("Navigation öffnen");assertFalse(controlExists("Diagnose"));click("Log");
            TextView first=waitLogLine("[Runner · Zweiter Runner]  Auftrag fehlgeschlagen");
            TextView second=waitLogLine("[Runner · Test-Runner]  Auftrag angenommen · run_agent · starting · ausführung");
            waitLogLine("[Factory]  Auftrag eingeplant");
            instrument.runOnMainSync(()->assertTrue(first.getTop()<second.getTop()));
            click("Aktualisieren");waitLogLine("[GUI]  GET /v1/events · HTTP 503");
            chooseLogSource("GUI","GUI");waitLogLine("[GUI]  GET /v1/events · HTTP 503");
            assertFalse(controlExists("Ältere Einträge laden"));assertNoLogLine("Auftrag eingeplant");
            chooseLogSource("Test-Runner","Runner · Test-Runner");waitLogLine("[Runner · Test-Runner]  Auftrag angenommen");
            assertNoLogLine("Zweiter Runner");assertNoLogLine("Auftrag eingeplant");assertNoLogLine("HTTP 503");
            chooseLogSource("Factory","Factory");waitLogLine("[Factory]  Auftrag eingeplant");
            click("Ältere Einträge laden");waitLogLine("[Factory]  question.created · starting · alt");
            assertFalse(controlExists("Ältere Einträge laden"));assertEquals(1,factory.count(history+"?before=10"));
            factory.reply(live,200,"{\"events\":["+logEvent(13,"command.created","live",runner,"pending")+"],\"next_cursor\":13}");
            factory.reply("GET /v1/events?after=13",200,"{\"events\":[],\"next_cursor\":13}");
            waitLogLine("[Factory]  Auftrag eingeplant · run_agent · starting · live");
            waitLogLine("question.created · starting · alt");
        });
    }
    private static String logEvent(int sequence,String kind,String item,String runner,String state)throws Exception{
        return new JSONObject().put("sequence",sequence).put("created_unix_ms",sequence*60_000L).put("kind",kind)
            .put("aggregate_id",item).put("payload",new JSONObject().put("kind","run_agent").put("state",state)
                .put("runner_id",runner).put("agent_progress",new JSONObject().put("phase","starting"))).toString();
    }
    private void chooseLogSource(String option,String selected)throws Exception{
        click("Log-Komponente");View item=projectOption(option);
        instrument.runOnMainSync(()->{
            assertTrue(item.getParent() instanceof android.widget.ListView);
            android.widget.ListView menu=(android.widget.ListView)item.getParent();
            int position=menu.getPositionForView(item);
            assertTrue(position>=0&&menu.performItemClick(item,position,menu.getItemIdAtPosition(position)));
        });
        waitLabel(selected);
        instrument.waitForIdleSync();
    }
    private void assertNoLogLine(String fragment){
        instrument.runOnMainSync(()->assertNull(fragment,findLogLine(activity.getWindow().getDecorView(),fragment)));
    }
    @Test public void infrastructureUpdatesObservationsWithoutLeavingTheList()throws Exception{
        withDelayedFactory((factory,vault)->{
            JSONObject before=new JSONObject(snapshot(false)).put("server_version","1.2.3").put("protocol_version",1);
            factory.reply(SNAPSHOT,200,before.toString());
            String clients="GET /v1/desktop/clients";
            factory.reply(clients,200,"[]");
            click("Anmelden");click("Navigation öffnen");click("Infrastructure");
            waitLabel("Factory-Server");waitLabel("v1.2.3 · Protokoll 1");waitLabel("Dieses Gerät");
            JSONObject desktop=new JSONObject().put("id","test:desktop").put("name","Desktop-Testclient")
                .put("ip","192.0.2.5").put("observed_unix_ms",System.currentTimeMillis()).put("protocol_version",1);
            factory.reply(clients,200,new org.json.JSONArray().put(desktop).toString());
            factory.reply(SNAPSHOT,200,before.put("server_version","1.2.4").toString());
            waitLabel("v1.2.4 · Protokoll 1");
            View client=waitLabel("Desktop-Testclient");assertLabel("192.0.2.5");
            assertLabel("Infrastructure");
            instrument.runOnMainSync(()->{
                View card=client;
                while(!card.isClickable()&&card.getParent() instanceof View parent)card=parent;
                assertTrue(card.performClick());
            });
            waitLabel("Client");assertFalse(controlExists("Navigation öffnen"));
            click("Zurück");waitLabel("Desktop-Testclient");waitLabel("Infrastructure");
        });
    }
}
