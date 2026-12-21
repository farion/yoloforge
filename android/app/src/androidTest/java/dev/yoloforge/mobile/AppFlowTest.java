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
    @org.junit.Rule public final ComposeContentAssertions compose=new ComposeContentAssertions();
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
            compose.openLogin();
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
            compose.waitForAction("Projekt löschen");
            compose.assertActionEnabled("Projekt löschen",false);
            compose.assertActionReason("Projekt löschen",reason);
            int[] deleteBounds=compose.textBounds("Löschen");
            compose.waitForControl("Zurück");
            compose.assertControlAbsent("Schließen");
            instrument.runOnMainSync(()->{
                View decor=dialog[0].getWindow().getDecorView();
                View viewport=main.getWindow().getDecorView();
                assertTrue("Dialog width "+decor.getWidth()+" of "+viewport.getWidth(),
                        decor.getWidth()>deleteBounds[2]-deleteBounds[0]&&decor.getWidth()<viewport.getWidth());
                assertTrue("Dialog height "+decor.getHeight()+" of "+viewport.getHeight(),
                        decor.getHeight()>0&&decor.getHeight()<viewport.getHeight()*0.65f);
            });
            compose.showActionTooltip("Projekt löschen");
            compose.waitForText(reason);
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
            View button=compose.nativeActionFixture((MainActivity)activity);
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
            View underlying=compose.nativeActionFixture((MainActivity)activity);
            String reason="Der Factory-Stand wird gerade geladen.";
            var clicks=new java.util.concurrent.atomic.AtomicInteger();
            int[] location=new int[2];
            instrument.runOnMainSync(()->{
                underlying.getLocationOnScreen(location);
                location[0]+=underlying.getWidth()/2;location[1]+=underlying.getHeight()/2;
                underlying.setOnClickListener(v->clicks.incrementAndGet());
                ActivityLoadingKt.loading((MainActivity)activity,reason);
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
            found[0]=found[0]||compose.hasText(text);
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
            View status=waitLabel("Factory");
            View settings=waitView("App-Einstellungen",false);
            instrument.runOnMainSync(()->{
                var strip=(ConnectionHeaderView)status;
                var rows=(ViewGroup)strip.getParent();
                assertSame(rows.getChildAt(0),strip);
                assertTrue(strip.getY()<settings.getY());
            });
            compose.clickText("Factory");
            waitLabel("Factory-Verbindung");compose.waitForText("Dieses Gerät");compose.waitForText("Factory-Server");
            waitLabel(factory.endpoint());waitLabel("1.2.3-test");waitLabel("operator");
            waitView("Trennen",false);click("Zurück");click("Navigation öffnen");

            String health="GET /v1/health";
            factory.reply(health,503,"{}");
            compose.clickText("Factory");
            waitLabel("Verbinde...");
            waitLabel("1.2.3-test");
            String draftKey="draft:"+factory.endpoint()+":demo";
            try{
                vault.put(draftKey,new JSONObject().put("prompt","Lokaler Entwurf"));
                vault.put("pending",new JSONObject().put("base",factory.endpoint()));
                click("Trennen");compose.openLogin();
                assertEquals(factory.endpoint(),compose.namedInputText("Factory-Adresse (HTTPS)"));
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
        View inputWindow=compose.focusedWindow();
        tap(point);stillBlocked.run();
        compose.awaitComposeIdle();
        assertTrue(state+": tap tooltip did not close",waitForTooltip(reason,false));
        compose.awaitWindowInput(inputWindow);
        long now=SystemClock.uptimeMillis();
        sendPointer(now,MotionEvent.ACTION_DOWN,InputDevice.SOURCE_TOUCHSCREEN,point);
        try{assertTrue(state+": no visible long-press tooltip: "+reason,waitForTooltip(reason,true));}
        finally{sendPointer(now,MotionEvent.ACTION_UP,InputDevice.SOURCE_TOUCHSCREEN,point);}
        stillBlocked.run();
        assertTrue(state+": touch tooltip did not close",waitForTooltip(reason,false));
        compose.awaitWindowInput(inputWindow);
        now=SystemClock.uptimeMillis();
        sendPointer(now,MotionEvent.ACTION_HOVER_MOVE,InputDevice.SOURCE_MOUSE,new int[]{point[0],point[1]+28});
        sendPointer(now,MotionEvent.ACTION_HOVER_MOVE,InputDevice.SOURCE_MOUSE,point);
        assertTrue(state+": no visible mouse tooltip: "+reason,waitForTooltip(reason,true));
        sendPointer(now,MotionEvent.ACTION_HOVER_EXIT,InputDevice.SOURCE_MOUSE,point);
        stillBlocked.run();
        assertTrue(state+": mouse tooltip did not close",waitForTooltip(reason,false));
        compose.awaitWindowInput(inputWindow);
    }

    private void probeRequest(DelayedFactory.Gate gate,String state,String reason,int[] point) throws Exception {
        gate.await();probeBlocked(state,reason,point,gate::assertSingleRequest);
    }

    @Test public void delayedSignInExplainsItsOverlayAndRejectsRepeatInput() throws Exception {
        withDelayedFactory((factory,vault)->{
            int[] bounds=compose.textBounds("Anmelden");
            int[] point={(bounds[0]+bounds[2])/2,(bounds[1]+bounds[3])/2};
            instrument.runOnMainSync(()->{
                int[] offset=new int[2];activity.getWindow().getDecorView().getLocationOnScreen(offset);
                point[0]+=offset[0];point[1]+=offset[1];
            });
            try(var gate=factory.hold(SNAPSHOT,401,"{}")){
                tap(point);gate.await();
                compose.assertActionEnabled("Anmelden",false);
                compose.assertActionReason("Anmelden","Die Anmeldung läuft bereits.");
                compose.showActionTooltip("Anmelden");compose.waitForText("Die Anmeldung läuft bereits.");
                gate.assertSingleRequest();
            }
            compose.waitForActionEnabled("Anmelden",true);
            assertNull(vault.get("credentials"));assertEquals(1,factory.count(SNAPSHOT));
            try(var gate=factory.hold(SNAPSHOT,200,snapshot(false))){
                compose.clickText("Anmelden");gate.await();
                compose.assertActionEnabled("Anmelden",false);gate.assertSingleRequest();
            }
            waitView("Navigation öffnen",false);
            assertEquals(factory.endpoint(),vault.get("credentials").getString("base"));
            assertEquals(2,factory.count(SNAPSHOT));
        });
    }

    private void selectDemo() throws Exception {
        click("Anmelden");click("Navigation öffnen");selectProject("Projekt auswählen","Testprojekt");
        waitView("Factory-Menü",false);
    }

    @Test public void factoryMenuSitsRightOfProjectChooserAndLoadsUsageOnlyOnSelection() throws Exception {
        withDelayedFactory((factory,vault)->{
            factory.reply("GET "+PROJECT+"/usage",200,
                "{\"project_id\":\"demo\",\"first_observed_unix_ms\":null,\"groups\":[]}");
            selectDemo();
            View menu=windowControl("Factory-Menü",false);
            int[] chooser=compose.taggedBounds("project-chooser"),position=new int[2];
            instrument.runOnMainSync(()->menu.getLocationInWindow(position));
            assertTrue("Factory menu must be right of project dropdown",position[0]>=chooser[2]);
            assertTrue(menu.getWidth()>=FactoryStyle.dp(activity,48));
            click("Factory-Menü");
            compose.assertActionEnabled("Projekt pausieren",true);
            compose.assertActionEnabled("Verbrauch",true);
            assertEquals(0,factory.count("GET "+PROJECT+"/usage"));
            assertEquals(0,factory.count("POST "+PROJECT+"/pause"));
            instrument.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
            assertEquals(0,factory.count("GET "+PROJECT+"/usage"));
            click("Factory-Menü");click("Verbrauch");
            waitLabel("Verbrauch - Testprojekt");
            compose.waitForText("Noch kein Tokenverbrauch erfasst.");
            assertEquals(1,factory.count("GET "+PROJECT+"/usage"));
            assertEquals(0,factory.count("POST "+PROJECT+"/pause"));
            click("Zurück");
            waitView("Factory-Menü",false);
            compose.assertProjectChooserLabel("Testprojekt");
        });
    }

    @Test public void projectChooserUsesNativeDropdownAndPreservesSelectionOnBack() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject sample=new JSONObject(snapshot(false));
            sample.getJSONArray("projects").put(demo(true).put("id","other").put("name","Anderes Projekt").put("key","AND"));
            factory.reply(SNAPSHOT,200,sample.toString());
            click("Anmelden");click("Navigation öffnen");
            selectProject("Projekt auswählen","Anderes Projekt");
            compose.assertProjectChooserLabel("Anderes Projekt");
            assertEquals("other",vault.get("project-choice:"+factory.endpoint()).getString("id"));

            compose.openProjectChooser();
            compose.waitForProjectOption("Anderes Projekt");
            instrument.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
            compose.waitForProjectPopupClosed();
            compose.assertProjectChooserLabel("Anderes Projekt");
            assertEquals("other",vault.get("project-choice:"+factory.endpoint()).getString("id"));
            click("Factory-Menü");
            compose.assertActionEnabled("Projekt fortsetzen",true);
            instrument.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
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
            compose.openProjectChooser();
            compose.waitForProjectOption("Logoprojekt");
            assertEquals(image.getPixel(64,64),compose.imageCenterColor("Projektlogo: Logoprojekt"));
            compose.clickText("Logoprojekt");
            compose.waitForProjectPopupClosed();
            View overviewLogo=waitLabel("Projektlogo: Logoprojekt");
            assertEquals(image.getPixel(64,64),compose.imageCenterColor("Projektlogo: Logoprojekt"));
            instrument.runOnMainSync(()->assertFalse(hasLabel(activity.getWindow().getDecorView(),"LOGO")));
            compose.assertProjectChooserLabel("Logoprojekt");
            compose.assertNavigationAddControls();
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
            assertEquals("Lokaler Testentwurf",compose.intentText());
            instrument.runOnMainSync(()->((MainActivity)activity).getOnBackPressedDispatcher().onBackPressed());
            waitLabel("Overview");assertFalse(controlExists("Zurück"));
            click("Navigation öffnen");click("App-Einstellungen");compose.clickText("Android-Benachrichtigungen");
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
            compose.assertNavigationCount("Intents","1");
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
            assertFilterTabs(0,"Offen (1)","Archiviert (0)");
            click("Archiviert (0)");assertFilterTabs(1,"Offen (1)","Archiviert (0)");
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
                assertTrue(create instanceof NavigationActionView);
                assertTrue(refresh instanceof NavigationActionView);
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
            compose.assertActionReason("Chats","Eingabe nötig");
        });
    }

    @Test public void agentsMenuShowsWhiteCountAndHidesItWhenWorkEnds() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject reply=new JSONObject().put("snapshot",new JSONObject(snapshot(false)));
            JSONObject navigation=new JSONObject().put("project_id","demo").put("working_agents",4)
                .put("activity_working",1).put("activity_open",2);
            factory.reply(SNAPSHOT,200,reply.put("navigation",navigation).toString());
            selectDemo();click("Navigation öffnen");
            compose.assertNavigationCount("Agenten","4");
            factory.reply(SNAPSHOT,200,reply.put("navigation",navigation.put("working_agents",0)).toString());
            compose.waitForNavigationCountAbsent("Agenten","4");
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
            for(int i=0;i<roles.length;i++)compose.waitForActionReason(roles[i],i<2?"Arbeitet":"Bereit");
            compose.reattachAgentMenu((MainActivity)activity);
            for(int i=0;i<roles.length;i++)compose.waitForActionReason(roles[i],i<2?"Arbeitet":"Bereit");
            agents.getJSONArray("sessions").getJSONObject(0).put("state","waiting_input");
            agents.getJSONArray("sessions").getJSONObject(1).put("state","succeeded");
            factory.reply("/v1/projects/demo/agents",200,agents.toString());
            for(String role:roles)compose.waitForActionReason(role,"Bereit");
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
            compose.assertTextBelow("Implementer","2 aktiv · im Rahmen eines Intents");
            compose.clickText("2 aktiv · im Rahmen eines Intents");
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
                click("Annehmen");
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
            compose.waitForInput();
            compose.assertInputEnabled(false);
            compose.assertActionEnabled("Antwort abgeben",false);
            compose.assertActionEnabled("Bilder hinzufügen",true);
            instrument.runOnMainSync(()->{
                assertFalse(hasLabel(activity.getWindow().getDecorView(),"OpenCode arbeitet"));
            });
            compose.clickText("Zeitnah umsetzen");
            compose.assertInputEnabled(false);
            compose.assertActionEnabled("Antwort abgeben",true);
            assertEquals("Zeitnah umsetzen",compose.inputText());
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
            View answered=waitLabel("Beantwortet");
            compose.waitForText("Beantwortet");
            int[] badge=compose.textBounds("Beantwortet");
            int[] questionBounds=compose.textBounds("Wie soll es weitergehen?");
            int[] answerBounds=compose.textBounds("\nZeitnah umsetzen\n");
            int[] resultBounds=compose.textBounds("Ich setze es um.");
            assertEquals(android.graphics.Color.WHITE,compose.textColor("Beantwortet"));
            instrument.runOnMainSync(()->{
                int[] position=new int[2];answered.getLocationInWindow(position);
                assertEquals(position[0]+answered.getWidth(),badge[2]);
                assertTrue(badge[0]<badge[2]);
            });
            assertTrue(badge[1]<questionBounds[1]);
            assertTrue(questionBounds[1]<answerBounds[1]);
            assertTrue(answerBounds[1]<resultBounds[1]);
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

    // Clipboard routing now runs against the real Compose field in ComposerClipboardComposeTest.

    @Test public void openCodeQuestionReusesThePromptForFreeTextAndRestoresTheChatDraft() throws Exception {
        withDelayedFactory((factory,vault)->{
            JSONObject sample=new JSONObject(snapshot(false)),question=questionToolFixture();
            sample.put("manual_sessions",new org.json.JSONArray().put("run"));
            factory.reply(SNAPSHOT,200,sample.toString());
            openDemoSessions(factory,vault);click("Testsession");
            int normalPrompt=compose.inputId();
            fill("OpenCode-Prompt","Mein bisheriger Entwurf");
            sample.put("questions",new org.json.JSONArray().put(question));
            factory.reply(SNAPSHOT,200,sample.toString());
            compose.clickText("Eigene Antwort");
            assertEquals(normalPrompt,compose.inputId());
            fill("OpenCode-Prompt","Bitte später umsetzen.");
            compose.clickText("Zeitnah umsetzen");
            compose.assertInputEnabled(false);
            compose.clickText("Eigene Antwort");
            assertEquals("Bitte später umsetzen.",compose.inputText());
            try(var answer=factory.hold("POST /v1/questions/tool-question/answer",200,"{}")){
                click("Antwort abgeben");answer.await();
                assertEquals("Bitte später umsetzen.",new JSONObject(answer.body).getJSONObject("answer").getString("q0"));
                waitLabel("\nBitte später umsetzen.\n");
                question.put("state","answered").put("revision",2).put("answer",new JSONObject().put("q0","Bitte später umsetzen."));
                factory.reply(SNAPSHOT,200,sample.toString());
            }
            compose.waitForAction("Prompt senden");
            assertEquals(normalPrompt,compose.inputId());
            assertEquals("Mein bisheriger Entwurf",compose.inputText());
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
            compose.assertActionEnabled("Antworten absenden",false);
            compose.clickText("Offen · q0");
            compose.clickText("Zeitnah umsetzen");
            compose.clickText("Nicht umsetzen");
            compose.clickText("Offen · Umgebung");
            compose.clickText("In Staging");
            compose.clickText("Offen · Kommentar");
            fill("OpenCode-Prompt","Dritte Antwort");
            click("Prüfen & absenden");
            compose.waitForText("Kommentar: Dritte Antwort");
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
        compose.assertWorkCard(title,label,color);
    }

    private void assertFilterTabs(int active,String... labels) throws Exception {
        compose.assertCollectionTabs(active,labels);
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
            compose.waitForIntentInput();
            View title=waitLabel("neuer Intent");
            compose.waitForText("Modus");compose.waitForText("Einreihen");
            compose.assertActionEnabled("Erweiterte Optionen",true);
            compose.assertActionEnabled("Bilder und Dateien hinzufügen",true);
            instrument.runOnMainSync(()->{
                assertNotNull(find(activity.getWindow().getDecorView(),"Zurück",false));
                assertNull(find(activity.getWindow().getDecorView(),"Navigation öffnen",false));
                ViewGroup header=(ViewGroup)title.getParent();
                for(int i=0;i<header.getChildCount();i++)assertFalse(header.getChildAt(i) instanceof Toolbar);
                assertNull(find(activity.getWindow().getDecorView(),"Grill me",false));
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
                int current=compose.intentInputId();
                fill("Was soll bearbeitet werden?",choice+" testen");
                selectIntentMode(choice);
                compose.waitForText("Modus");compose.waitForText(choice);
                String admitted=new JSONObject().put("id","admitted").put("project_id","demo")
                    .put("status",choice.startsWith("Entwurf")?"draft":"backlog").toString();
                try(var gate=factory.hold(route,200,admitted)){
                    click(choice);gate.await();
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
                    assertEquals(current,compose.intentInputId());
                }
                if(choice.endsWith("& neu")){
                    compose.waitForIntentDetach(current);
                    assertEquals("",compose.intentText());compose.waitForText(choice);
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
                    var header=type.getDeclaredField("screenHeader");header.setAccessible(true);
                    ViewGroup controls=(ViewGroup)header.get(activity);
                    View action=controls.findViewWithTag("sync-header-integrator");
                    assertTrue("Integrator content must be icon-only agent navigation",action instanceof AgentNavigationView);
                    AgentNavigationView integrator=(AgentNavigationView)action;
                    assertEquals(1,integrator.getAgents().size());
                    assertEquals("Integrator",integrator.getAgents().get(0).getLabel());
                    assertSame(controls,integrator.getParent());
                    assertSame(integrator,controls.getChildAt(controls.getChildCount()-1));
                    int before=generation.getInt(activity);
                    Object viewport=body.get(activity);
                    View root=((ViewGroup)activity.findViewById(android.R.id.content)).getChildAt(0);
                    // A fresh metadata event and a sync-status reply must both
                    // update this screen, not navigate through "Projekt laden".
                    ((JSONObject)snapshot.get(activity)).getJSONArray("projects").getJSONObject(0).put("_metadata",true);
                    ActivitySyncKt.renderProjectSync((MainActivity)activity);
                    ActivitySyncKt.projectSync((MainActivity)activity);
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
            assertFalse("Sync Integrator must not have a visible text label",compose.hasText("Integrator"));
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

    private void selectIntentMode(String label)throws Exception{
        compose.clickAction("Einreichmodus wählen");
        clickMenuItem(label);
    }

    private void clickMenuItem(String label)throws Exception{
        var node=dialogNode(label);
        while(node!=null){
            if(node.isClickable()&&!"android.widget.ListView".equals(String.valueOf(node.getClassName()))
                    &&node.performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK))return;
            node=node.getParent();
        }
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
                String button=pause?"Projekt pausieren":"Projekt fortsetzen";
                View action=windowControl("Factory-Menü",false);
                click("Factory-Menü");
                factory.reply(SNAPSHOT,200,snapshot(pause));
                try(var gate=factory.hold("POST "+PROJECT+"/pause",200,"{}")){
                    click(button);
                    gate.await();compose.awaitActivityInput(activity);
                    compose.assertLoadingOverlayReason((MainActivity)activity,
                        pause?"Das Projekt wird gerade pausiert.":"Das Projekt wird gerade fortgesetzt.");
                    int[] point=compose.loadingOverlayPoint((MainActivity)activity);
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
                instrument.runOnMainSync(()->ActivityProjectEditingKt.projectEditor(main,create?null:project));
                if(create){
                    click("Neues Projekt");fill("Name des Projekts","Testprojekt");click("Weiter");
                }
                String saveLabel=create?"Projekt anlegen":"Speichern";
                int[] save=center(windowControl(saveLabel,false));
                String route=create?"POST /v1/projects":"PATCH "+PROJECT;
                try(var gate=factory.hold(route,200,"{\"id\":\"demo\"}")){
                    click(saveLabel);probeRequest(gate,route,create?"Das Projekt wird gerade angelegt.":"Die Projekteinstellungen werden gerade gespeichert.",save);
                }
                waitLabel("Overview");assertEquals(1,factory.count(route));
            }

            instrument.runOnMainSync(()->main.confirmProjectDeletion(project));
            compose.assertActionEnabled("Projekt löschen",false);
            compose.assertActionReason("Projekt löschen","Gib zur Bestätigung den vollständigen Projektnamen ein.");
            compose.clickAction("Projekt löschen");
            compose.showActionTooltip("Projekt löschen");
            compose.waitForText("Gib zur Bestätigung den vollständigen Projektnamen ein.");
            assertEquals(0,factory.count("DELETE "+PROJECT));
            compose.replaceNamedInput("Vollständiger Projektname","Testprojekt");
            factory.reply(SNAPSHOT,200,"{\"projects\":[]}");
            try(var gate=factory.hold("DELETE "+PROJECT,200,"{}")){
                compose.clickAction("Projekt löschen");
                gate.await();compose.awaitActivityInput(activity);
                probeRequest(gate,"Projekt löschen","Das Projekt wird gerade gelöscht.",compose.loadingOverlayPoint(main));
                assertEquals("Testprojekt",new JSONObject(gate.body).getString("confirm_name"));
                assertFalse("Deleting a project must not reopen its menu",controlExists("Factory-Menü"));
            }
            waitLabel("Overview");assertEquals(1,factory.count("DELETE "+PROJECT));
        });
    }

    private boolean controlExists(String text){
        if(compose.hasText(text)||compose.hasAction(text))return true;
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
            waitView("Factory-Menü",false);click("Overview");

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
            waitLabel("Implementer (36 Intents) · Limit 6");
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
                compose.clickAction("Aktualisieren");gate.await();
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
            waitView("Factory-Menü",false);
            instrument.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
            View other=waitLabel("Anderer Intent");
            assertFalse(controlExists("Testintent"));
            var otherPager=ancestor(other,androidx.viewpager.widget.ViewPager.class);
            swipe(otherPager,.88f,.48f,.12f,.50f);assertSnapped(otherPager,1);
            waitLabel("Implementer (0 Intents) · Limit 2");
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
                    if(lane.getWidth()>0&&("overview-lane-"+column).equals(lane.getTag()))actual[2]=lane.getLeft();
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
                compose.awaitActivityInput(activity);
                String button=paused?"Projekt fortsetzen":"Projekt pausieren";
                View refresh=windowControl("Aktualisieren",false);
                factory.reply(SNAPSHOT,503,"{}");
                factory.reply("GET /v1/health",503,"{}");
                int before=factory.count(SNAPSHOT);
                try(var gate=factory.hold(SNAPSHOT,503,"{}")){
                    tap(center(refresh));
                    gate.await();
                    compose.assertLoadingOverlayReason((MainActivity)activity,"Der Factory-Stand wird gerade geladen.");
                    compose.assertActionEnabled("Aktualisieren",false);
                    compose.assertActionReason("Aktualisieren","Der Factory-Stand wird gerade geladen.");
                    probeRequest(gate,"Factory-Stand aktualisieren","Der Factory-Stand wird gerade geladen.",
                        compose.loadingOverlayPoint((MainActivity)activity));
                }
                waitForReplacement("Aktualisieren",refresh);
                assertEquals("Failed refresh sends one foreground view request",before+1,factory.count(SNAPSHOT));
                click("Navigation öffnen");
                click("Factory-Menü");
                compose.assertActionEnabled(button,false);
                compose.assertActionReason(button,"Keine Verbindung zur Factory.");
                compose.assertActionEnabled("Verbrauch",false);
                compose.showActionTooltip(button);
                compose.waitForPopupText("Keine Verbindung zur Factory.");
                assertEquals(0,factory.count("POST "+PROJECT+"/pause"));
                instrument.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
                click("Overview");
                compose.awaitActivityInput(activity);
                View offlineRefresh=windowControl("Aktualisieren",false);
                factory.reply(SNAPSHOT,200,snapshot(true));
                factory.reply("GET /v1/health",200,"{}");
                tap(center(offlineRefresh));waitForReplacement("Aktualisieren",offlineRefresh);
                click("Navigation öffnen");
                click("Factory-Menü");
                compose.assertActionEnabled("Projekt fortsetzen",true);
                compose.assertActionReason("Projekt fortsetzen",
                    "Pausiert die Intent-Verarbeitung und blockiert neue Releases. Laufende Prozesse werden nicht gestoppt.");
                instrument.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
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
            compose.waitForAction("Ansicht auswählen: Implementer");
            compose.assertPhaseGlyphsVisible();
            compose.assertActionEnabled("Bilder und Dateien hinzufügen",true);
            compose.waitForAction("Prompt senden");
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
            int[] thumbnail=compose.controlSize("Bild vergrößern: Testbild");
            assertEquals(FactoryStyle.dp(activity,80),thumbnail[0]);assertEquals(thumbnail[0],thumbnail[1]);
            click("Bild vergrößern: Testbild");
            compose.waitForControl("Bildvorschau schließen");
            int[] preview=compose.controlSize("Bildvorschau: Testbild");
            assertTrue(preview[1]>activity.getResources().getDisplayMetrics().heightPixels/2);
            compose.assertControlAbsent("Bild entfernen: Testbild");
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
            int[] size=compose.controlSize("Bild vergrößern: Entwurfsbild");
            assertEquals(FactoryStyle.dp(activity,80),size[0]);assertEquals(size[0],size[1]);
            compose.assertControlAbsent("Bild entfernen: Entwurfsbild");
            click("Bild vergrößern: Entwurfsbild");
            click("Bildvorschau schließen");
            compose.waitForControl("Bild vergrößern: Entwurfsbild");
            click("Bild vergrößern: Entwurfsbild");
            click("Bild entfernen: Entwurfsbild");
            compose.assertControlAbsent("Bild vergrößern: Entwurfsbild");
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
            compose.waitForInput();
            assertNewestEntryVisible(scroll,newest);
            assertFalse(controlExists(jump));

            replyConversationEntry(factory,window,61);
            assertNewestEntryVisible(scroll,waitLabel("Antwort 61"));
            assertFalse(controlExists(jump));

            instrument.runOnMainSync(()->scroll.scrollTo(0,0));
            compose.waitForText(jump);
            View overlay=((android.view.ViewGroup)scroll.getParent()).getChildAt(3);
            instrument.waitForIdleSync();
            instrument.runOnMainSync(()->{
                View viewport=(View)scroll.getParent();
                assertSame(viewport,overlay.getParent());
                assertTrue(Math.abs(viewport.getWidth()-overlay.getLeft()-overlay.getRight())<=1);
                assertTrue(overlay.getBottom()<scroll.getBottom());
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
                compose.assertActionReason("Ältere Einträge laden...","Ältere Einträge werden gerade geladen.");
                instrument.runOnMainSync(()->{
                    assertTrue(link instanceof ConversationActionView);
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
            int draft=compose.inputId();
            compose.waitForAction("Prompt senden");
            var scroll=ancestor(waitLabel("Erste Antwort"),android.widget.ScrollView.class);
            View viewport=(View)scroll.getParent();
            int[] heights=new int[2];
            assertEquals("",compose.inputText());
            fill("OpenCode-Prompt","Zeile 1");instrument.waitForIdleSync();
            compose.waitForText("Test model · Test runner");
            instrument.runOnMainSync(()->{
                var footer=(android.widget.LinearLayout)dots.getParent();
                var composer=(ViewGroup)footer.getParent();
                var surface=(ViewGroup)composer.getParent();
                assertEquals(viewport.getBottom(),composer.getTop());
                assertTrue(dots instanceof ConversationActivityView);
                assertTrue("Activity must fit inside the action row",dots.getHeight()<=footer.getHeight());
                View frame=(View)surface.getParent();
                assertEquals(frame.getWidth()-frame.getPaddingLeft()-frame.getPaddingRight(),scroll.getWidth());
                ViewGroup page=(ViewGroup)scroll.getChildAt(0);
                View transcript=page.getChildAt(1);
                assertEquals(0,transcript.getLeft());assertEquals(scroll.getWidth(),transcript.getRight());
                assertEquals(android.graphics.Color.BLACK,((android.graphics.drawable.ColorDrawable)page.getBackground()).getColor());
                assertEquals(android.graphics.Color.BLACK,((android.graphics.drawable.ColorDrawable)composer.getBackground()).getColor());
            });
            heights[0]=compose.inputHeight();
            fill("OpenCode-Prompt","1\n2\n3\n4\n5");instrument.waitForIdleSync();
            heights[1]=compose.inputHeight();assertTrue(heights[1]>heights[0]);
            fill("OpenCode-Prompt","1\n2\n3\n4\n5\n6");instrument.waitForIdleSync();
            assertEquals(heights[1],compose.inputHeight());
            fill("OpenCode-Prompt","Mein Entwurf");
            compose.assertActionEnabled("Prompt senden",true);
            try(var gate=factory.hold("POST /v1/commands/run/queued-prompt",409,"{}")){
                click("Prompt senden");gate.await();
                assertEquals("Mein Entwurf",new JSONObject(gate.body).getString("prompt"));
                waitLabel("\nMein Entwurf\n");
            }
            assertFalse(controlExists("Ohne Umsetzung abschließen"));assertFalse(controlExists("Umsetzung einreihen"));
            click("OpenCode-Aktionen");
            assertFalse(controlExists("Umsetzung einreihen"));assertFalse(controlExists("Ohne Umsetzung abschließen"));
            instrument.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
            assertEquals(draft,compose.inputId());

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
            assertEquals(draft,compose.inputId());
            click("OpenCode-Aktionen");windowControl("Anhang auswählen",false,true);
            instrument.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
            assertEquals("Mein Entwurf",compose.inputText());
            assertEquals(android.graphics.Color.WHITE,compose.textColor(IntentState.DiscussionNeedsDecision.label(true)));
            instrument.runOnMainSync(()->{
                assertFalse(hasLabel(activity.getWindow().getDecorView(),"Diskussion"));
                assertFalse(hasLabel(activity.getWindow().getDecorView(),"OpenCode arbeitet"));
            });
            click("OpenCode-Aktionen");assertTrue(windowControl("Umsetzung einreihen",false).isEnabled());
            View refresh=windowControl("Aktualisieren",false);
            instrument.runOnMainSync(()->{scroll.scrollTo(0,0);assertTrue(scroll.canScrollVertically(1));});
            try(var gate=factory.hold(latestDelta,200,noChanges)){
                compose.clickAction("Aktualisieren");gate.await();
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
            compose.assertActionEnabled("Prompt senden",true);
            try(var prompt=factory.hold("POST /v1/commands/run/manual-prompt",200,new JSONObject().put("command",next).toString())){
                click("Prompt senden");prompt.await();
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
                probeRequest(gate,"Intent-Verlauf","Der Intent-Verlauf wird gerade geladen.",compose.textCenterOnScreen("Verlauf laden",activity));
            }
            try(var gate=factory.hold(history+"?before=3",200,"{\"entries\":[]}")){
                int[] more=compose.textCenterOnScreen("Ältere Einträge laden",activity);tap(more);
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
        if(!edit&&view instanceof NavigationRowView row&&row.textBlocks().contains(text))return view;
        if(!edit&&view instanceof WorkCardView card&&card.textBlocks().contains(text))return view;
        if(!edit&&view instanceof CollectionContent collection&&collection.textBlocks().contains(text))return view;
        if(!edit&&view instanceof ProjectFactoryMenuView&&text.equals("Factory-Menü"))return view;
        if(!edit&&view instanceof NavigationActionView action&&action.getLabel().equals(text))return view;
        if(!edit&&view instanceof PhaseSelectorView phase&&phase.textBlocks().contains(text))return view;
        if(!edit&&view instanceof ConversationActionView action&&action.textBlocks().contains(text))return view;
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
        if(compose.clickMigrated(label))return;
        if(label.equals("Anmelden")){compose.clickText(label);return;}
        if(label.startsWith("Bild vergrößern: ")){compose.clickAction(label);return;}
        if(label.equals("Bildvorschau schließen")||label.startsWith("Bild entfernen: ")){
            compose.clickAction(label);return;
        }
        if(compose.intentInputExists()){
            if(java.util.Set.of("Erweiterte Optionen","Bilder und Dateien hinzufügen","Intent löschen").contains(label)){
                compose.clickAction(label);return;
            }
            if(java.util.Set.of("Einreihen","Einreihen & neu","Entwurf","Entwurf & neu","Speichern").contains(label)){
                compose.clickText(label);return;
            }
        }
        if(java.util.Set.of("Prompt senden","Antwort abgeben","Antworten absenden","Prüfen & absenden").contains(label)){
            compose.clickAction(label);return;
        }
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
        View view=windowControl(label,false,true);instrument.runOnMainSync(()->view.performClick());
    }
    private boolean hasLabel(View view,String label){
        return findLabel(view,label)!=null;
    }
    private View findLabel(View view,String label){
        if(!view.isShown())return null;
        if(label.equals(view.getContentDescription())||view instanceof TextView&&label.contentEquals(((TextView)view).getText()))return view;
        // Scroll assertions need the native host's coordinates, not Compose's
        // private implementation Views. Rich rendering itself is checked through
        // Compose semantics in TranscriptIntegrationComposeTest.
        if(view instanceof TranscriptRichTextView rich&&rich.textBlocks().contains(label))return view;
        if(view instanceof TranscriptPanelView panel&&panel.textBlocks().contains(label))return view;
        if(view instanceof TranscriptActionView action&&action.text().equals(label))return view;
        if(view instanceof TranscriptPromptView prompt&&prompt.textBlocks().contains(label))return view;
        if(view instanceof TranscriptHandoffView handoff&&handoff.textBlocks().contains(label))return view;
        if(view instanceof ToolCardView tool&&tool.textBlocks().contains(label))return view;
        if(view instanceof ConversationActivityView status&&status.textBlocks().contains(label))return view;
        if(view instanceof ConnectionHeaderView header&&header.textBlocks().contains(label))return view;
        if(view instanceof InfrastructureView topology&&topology.textBlocks().contains(label))return view;
        if(view instanceof HeaderProjectIdentityView identity&&identity.textBlocks().contains(label))return view;
        if(view instanceof HeaderTitleView title&&title.textBlocks().contains(label))return view;
        if(view instanceof PhaseSelectorView phase&&phase.textBlocks().contains(label))return view;
        if(view instanceof ConversationActionView action&&action.textBlocks().contains(label))return view;
        if(view instanceof WorkCardView card&&card.textBlocks().contains(label))return view;
        if(view instanceof NavigationRowView row&&row.textBlocks().contains(label))return view;
        if(view instanceof CollectionContent collection&&collection.textBlocks().contains(label))return view;
        if(view instanceof NavigationActionView action&&action.getLabel().equals(label))return view;
        if(view instanceof TranscriptNoticeView notice&&notice.textBlocks().contains(label))return view;
        if(view instanceof ViewGroup group)for(int i=0;i<group.getChildCount();i++){
            View found=findLabel(group.getChildAt(i),label);
            if(found!=null)return found;
        }
        return null;
    }
    private void assertLabel(String label){
        if(compose.hasText(label))return;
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
    private void fill(String hint,String text)throws Exception {
        if(hint.equals("Intents durchsuchen …")){
            compose.replaceNamedInput(hint,text);compose.submitNamedInput(hint);return;
        }
        if(hint.equals("Factory-Adresse (HTTPS)")||hint.equals("Zugangsschlüssel")){
            compose.openLogin();compose.replaceNamedInput(hint,text);return;
        }
        if("OpenCode-Prompt".equals(hint)){compose.replaceInput(text);return;}
        if("Was soll bearbeitet werden?".equals(hint)){compose.replaceIntentInput(text);return;}
        long deadline=SystemClock.uptimeMillis()+20000;
        do{
            View[] found={null};
            instrument.runOnMainSync(()->found[0]=find(activity.getWindow().getDecorView(),hint,true));
            if(found[0] instanceof EditText edit){instrument.runOnMainSync(()->edit.setText(text));return;}
            if(compose.hasEditable(hint)){compose.replaceNamedInput(hint,text);return;}
            Thread.sleep(50);
        }while(SystemClock.uptimeMillis()<deadline);
        fail("Missing editable field: "+hint);
    }
    private Spinner spinner(View view){if(view instanceof Spinner)return (Spinner)view;if(view instanceof ViewGroup){ViewGroup group=(ViewGroup)view;for(int i=0;i<group.getChildCount();i++){Spinner found=spinner(group.getChildAt(i));if(found!=null)return found;}}return null;}
    private void selectProject(String chooser,String project)throws Exception{
        compose.assertProjectChooserLabel(chooser.contains(" · ")?chooser.substring(chooser.indexOf(" · ")+3):chooser);
        compose.selectProject(project);
        compose.waitForProjectPopupClosed();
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
            assertEquals("Testintent",compose.intentText());
            int editor=compose.intentInputId();
            instrument.runOnMainSync(()->{
                assertFalse(hasLabel(activity.getWindow().getDecorView(),"Verlauf"));
                assertFalse(hasLabel(activity.getWindow().getDecorView(),"Weitere Intent-Aktionen"));
            });
            fill("Was soll bearbeitet werden?","Nicht gespeicherte Änderung");
            assertEquals(0,factory.count("POST /v1/tasks/submit"));
            openAndDismissCompactIntentDeleteDialog();
            assertEquals("Nicht gespeicherte Änderung",compose.intentText());
            assertEquals(0,factory.count("DELETE /v1/tasks/intent/intent"));
            JSONObject deleted=new JSONObject(ticket.toString()).put("draft",false).put("status","cancelled");
            try(var request=factory.hold("DELETE /v1/tasks/intent/intent",200,deleted.toString())){
                click("Intent löschen");
                assertTrue(dialogNode("Löschen").performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK));
                request.await();request.assertSingleRequest();
                factory.reply(SNAPSHOT,200,fixture.put("tickets",new org.json.JSONArray()).toString());
            }
            compose.waitForIntentDetach(editor);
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
            compose.openProjectChooser();compose.waitForProjectOption("Android acceptance");
            instrument.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
            compose.waitForProjectPopupClosed();

            selectProject("Projekt auswählen","Android acceptance");
            View pause=waitView("Factory-Menü",false);
            click("Factory-Menü");click("Projekt pausieren");
            waitForProjectPause(endpoint,key,true);
            long deadline=System.nanoTime()+5_000_000_000L;
            while(pause.isAttachedToWindow()&&System.nanoTime()<deadline)Thread.sleep(50);
            assertFalse(pause.isAttachedToWindow());
            click("Navigation öffnen");click("Factory-Menü");click("Projekt fortsetzen");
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
            int composer=compose.intentInputId();
            selectIntentMode("Entwurf");click("Entwurf");compose.waitForIntentDetach(composer);
            click("Entwurf");click("Android draft parity");
            assertEquals("Android draft parity",compose.intentText());
            instrument.runOnMainSync(()->{
                assertFalse(hasLabel(activity.getWindow().getDecorView(),"Verlauf"));
            });
            fill("Was soll bearbeitet werden?","Unsent Android edit");
            click("Zurück");click("Android draft parity");
            assertEquals("Unsent Android edit",compose.intentText());
            openAndDismissCompactIntentDeleteDialog();
            assertEquals("Unsent Android edit",compose.intentText());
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
            assertFalse(compose.intentInputExists());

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
            click("Kein Tag gesetzt");
            dialogNode("SIMULATED: no script executed\n");
            assertTrue(dialogNode("Release-Log schließen").performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK));

            Thread.sleep(Math.max(0,Long.parseLong(expires)-System.currentTimeMillis()+200));
            click("Navigation öffnen");click("Intents");click("Entwurf");click("Draft lock fixture");
            assertEquals("Draft lock fixture",compose.intentText());
            fill("Was soll bearbeitet werden?","Android after lock expiry");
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
            compose.clickText("Anmelden");
            compose.waitForText("Zugang abgelehnt. Prüfe den Zugangsschlüssel.");
            compose.waitForActionEnabled("Anmelden",true);
            assertNull("An invalid key must not be stored",vault.get("credentials"));
            fill("Zugangsschlüssel",key);click("Anmelden");
            waitView("Navigation öffnen",false);
            click("Navigation öffnen");compose.openProjectChooser();compose.waitForProjectOption("Android acceptance");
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
            click("+ Intent");compose.waitForIntentInput();click("Zurück");
            click("Navigation öffnen");click("Chats");waitView("Android UI acceptance",false);
            click("Navigation öffnen");click("Agenten");assertLabel("Agenten");
            click("Navigation öffnen");click("Infrastructure");waitLabel("Android fixture");
            click("Navigation öffnen");click("Log");compose.waitForTextContaining("[Factory]  question.created");
            click("Navigation öffnen");click("Chats");click("Android UI acceptance");waitLabel("OpenCode");
            fill("name","Android UI proof");click("Antwort senden");
            waitLabel("Antwort gespeichert – wartet auf OpenCode");click("Zurück");
            waitLabel("Chats");
            click("Navigation öffnen");click("+ Intent");fill("Was soll bearbeitet werden?","Prompt from Android UI");
            click("Erweiterte Optionen");
            clickMenuItem("Runner: Auto Runner");clickMenuItem("Android fixture");
            click("Zurück");click("Navigation öffnen");click("+ Intent");
            assertEquals("Prompt from Android UI",compose.intentText());
            android.app.Instrumentation.ActivityMonitor monitor=instrument.addMonitor(MainActivity.class.getName(),null,false);
            instrument.runOnMainSync(()->activity.recreate());
            Activity replacement=instrument.waitForMonitorWithTimeout(monitor,10000);instrument.removeMonitor(monitor);
            assertNotNull("Activity must be recreated",replacement);activity=replacement;
            assertEquals("Prompt from Android UI",compose.intentText());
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
            int[] first=compose.waitForTextContaining("[Runner · Zweiter Runner]  Auftrag fehlgeschlagen");
            int[] second=compose.waitForTextContaining("[Runner · Test-Runner]  Auftrag angenommen · run_agent · starting · ausführung");
            compose.waitForTextContaining("[Factory]  Auftrag eingeplant");
            assertTrue(first[1]<second[1]);
            click("Aktualisieren");compose.waitForTextContaining("[GUI]  GET /v1/events · HTTP 503");
            chooseLogSource("GUI","GUI");compose.waitForTextContaining("[GUI]  GET /v1/events · HTTP 503");
            assertFalse(compose.hasText("Ältere Einträge laden"));assertNoLogLine("Auftrag eingeplant");
            chooseLogSource("Test-Runner","Runner · Test-Runner");compose.waitForTextContaining("[Runner · Test-Runner]  Auftrag angenommen");
            assertNoLogLine("Zweiter Runner");assertNoLogLine("Auftrag eingeplant");assertNoLogLine("HTTP 503");
            chooseLogSource("Factory","Factory");compose.waitForTextContaining("[Factory]  Auftrag eingeplant");
            compose.clickText("Ältere Einträge laden");compose.waitForTextContaining("[Factory]  question.created · starting · alt");
            assertFalse(compose.hasText("Ältere Einträge laden"));assertEquals(1,factory.count(history+"?before=10"));
            factory.reply(live,200,"{\"events\":["+logEvent(13,"command.created","live",runner,"pending")+"],\"next_cursor\":13}");
            factory.reply("GET /v1/events?after=13",200,"{\"events\":[],\"next_cursor\":13}");
            compose.waitForTextContaining("[Factory]  Auftrag eingeplant · run_agent · starting · live");
            compose.waitForTextContaining("question.created · starting · alt");
        });
    }
    private static String logEvent(int sequence,String kind,String item,String runner,String state)throws Exception{
        return new JSONObject().put("sequence",sequence).put("created_unix_ms",sequence*60_000L).put("kind",kind)
            .put("aggregate_id",item).put("payload",new JSONObject().put("kind","run_agent").put("state",state)
                .put("runner_id",runner).put("agent_progress",new JSONObject().put("phase","starting"))).toString();
    }
    private void chooseLogSource(String option,String selected)throws Exception{
        compose.clickAction("Log-Komponente");
        compose.clickText(selected);
        compose.waitForText(selected);
        instrument.waitForIdleSync();
    }
    private void assertNoLogLine(String fragment){
        compose.assertNoTextContaining(fragment);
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
            compose.clickAction("Desktop-Testclient");
            waitLabel("Client");assertFalse(controlExists("Navigation öffnen"));
            click("Zurück");waitLabel("Desktop-Testclient");waitLabel("Infrastructure");
        });
    }
}
