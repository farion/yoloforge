package dev.yoloforge.mobile;

import android.Manifest;
import android.app.AlertDialog;
import android.app.Dialog;
import android.content.Intent;
import android.os.Bundle;
import android.text.InputType;
import android.util.Base64;
import android.view.View;
import android.view.ViewGroup;
import android.view.Gravity;
import android.view.GestureDetector;
import android.view.MenuItem;
import android.view.MotionEvent;
import android.widget.*;
import androidx.viewpager.widget.PagerAdapter;
import androidx.viewpager.widget.ViewPager;
import java.util.*;
import java.util.concurrent.Executors;
import org.json.*;
import static dev.yoloforge.mobile.FactoryStyle.*;

public final class MainActivity extends androidx.activity.ComponentActivity {
    private final java.util.concurrent.ExecutorService worker = Executors.newSingleThreadExecutor();
    private Vault vault;
    private LinearLayout page;
    private PageLoadingOverlay loading;
    private JSONObject snapshot;
    private SnapshotEvents snapshotEvents;
    private StatisticsDialog statisticsDialog;
    private boolean snapshotDirty;
    private boolean eventRefreshScheduled;
    private boolean eventRefreshRunning;
    private Api activeApi;
    private String activeApiBase, activeApiToken;
    private int eventWatch;
    private final Runnable eventRefresh=this::refreshFromEvents;
    private LinearLayout releasesMenuRow;
    private LinearLayout agentsMenuActions;
    private TextView draftIntentsMenuBadge;
    private ImageView directsMenuIndicator;
    private TextView directsMenuBadge;
    private boolean releaseMenuRunning;
    private SignInAttempt signInAttempt;
    private MergerTimeline mergerTimeline;
    private LinearLayout syncMenuRow;
    private ImageView syncIndicator;
    private ProjectSync.Status syncIndicatorStatus;
    private final ProjectSyncCache syncStatus=new ProjectSyncCache();
    private Dialog archiveImageDialog;
    private String projectId;
    private final ArrayList<JSONObject> images = new ArrayList<>();
    private EditText prompt;
    private LinearLayout intentAttachments;
    private JSONObject composeModel;
    private JSONArray composeMcps;
    private boolean mcpSubmitChecking;
    private boolean composeOptionsChanged;
    private int generation;
    private boolean composing;
    private boolean composeProjectKnowledge;
    private Boolean composeGrillMe;
    private static final String INTENT_RUNNER_CAPABILITY="intent-runner-selection-v1";
    private static final String INTENT_GRILL_ME_CAPABILITY="intent-grill-me-v1";
    private String composeRunner="";
    private JSONObject editTicket;
    private String editToken;
    private String convertingDirect, convertingSource;
    private String composeDirectAction;
    private JSONArray editFiles;
    private String restoreEdit;
    private boolean restoreCompose;
    private String restoreBase;
    private String archiveCommand;
    private long archiveAfter;
    private Long archiveRevision;
    private android.net.Uri pickedImage;
    private final List<JSONObject> promptFiles=new ArrayList<>();
    private FrameLayout frame;
    private GestureDetector disabledTooltips;
    private LinearLayout surface;
    private View pageBody;
    private LinearLayout syncPage;
    private String syncPageProject;
    private FrameLayout flyout;
    private boolean flyoutClosing;
    private final Map<String,List<String>> projectDrafts=new HashMap<>();
    private JSONObject projectCreateDraft;
    private String projectCreateServer;
    private java.util.function.Consumer<android.net.Uri> projectLogoPicker;
    private Runnable saveProjectDraft;
    private String screenTitle;
    private TextView screenHeading;
    private LinearLayout screenHeader;
    private View headerBack;
    private NavigationLoad navigationLoad;
    private final java.util.concurrent.ExecutorService navigationWorker=Executors.newCachedThreadPool();
    private Section displayedSection=Section.OVERVIEW;
    enum Section {
        OVERVIEW("overview.png"), INTENTS("intents.png"), SESSIONS("directs.png"),
        ACTIVITY("activity.png"), RELEASES("releases.png"), SYNC("synchronization.png"),
        INFRASTRUCTURE("infrastructure.png"), LOG(null);

        final String artwork;
        Section(String artwork){this.artwork=artwork;}
    }
    private Section section=Section.OVERVIEW;
    private final SectionBackground sectionBackground=new SectionBackground();
    private boolean sessionArchive;
    private boolean overviewPreview=true;
    private boolean overviewSession;
    private static final String[] OVERVIEW_STAGES={"Orchestrator","Implementer","Validierung","Warten auf Abnahme"};
    private static final int[] OVERVIEW_ICONS={R.drawable.ic_robot,R.drawable.ic_robot,R.drawable.ic_shield_check,R.drawable.ic_check_circle};
    private int overviewStage;
    private int[] overviewScrollY=new int[OVERVIEW_STAGES.length];
    private boolean[] overviewExpanded=new boolean[OVERVIEW_STAGES.length];
    private ScrollView[] overviewScrolls;
    private OverviewMotion overviewMotion;
    private final OverviewDismissals overviewDismissals=new OverviewDismissals();
    private String overviewCloseKey(String id){return (activeApi==null?activeApiBase:activeApi.base)+":"+id;}
    private void animateOverviewUpdate(){
        if(section!=Section.OVERVIEW||!"Overview".equals(screenTitle)||overviewMotion==null)return;
        rememberOverviewScroll();
        overview(false,overviewMotion.capture());
    }
    private final java.util.concurrent.ExecutorService previewWorker=Executors.newFixedThreadPool(2);
    private final OverviewPreviewCache<List<OpenCodeTranscript.PreviewLine>> overviewText=new OverviewPreviewCache<>();
    private final Set<String> overviewReading=new HashSet<>();
    private final Map<String,List<OverviewTarget>> overviewTargets=new HashMap<>();
    private Runnable detailBack;
    private LinearLayout headerProject;
    private String openTicket,openRun;
    private String openDirect;
    private LiveConversation liveConversation;
    private boolean foreground;
    private final java.util.concurrent.ExecutorService conversationWorker=Executors.newSingleThreadExecutor();
    private final Map<String,JSONObject> releaseCache=new HashMap<>();
    private String releaseDetail;
    private ReleaseOutput releaseOutput;
    private LinearLayout releaseList;
    private ImageButton newReleaseButton;
    private boolean releaseOverviewFailed;
    private final List<Runnable> inlineDrafts=new ArrayList<>();
    private record SentSessionPrompt(String command,String draftKey,JSONObject body){}
    private final Map<String,SentSessionPrompt> sentSessionPrompts=new LinkedHashMap<>(); // keyed by OpenCode message ID
    // UI thread only; keep across Activity recreation as well as transcript rebuilds.
    private static final Set<String> LOGGED_BLUE_PROMPT_COMMANDS=new HashSet<>();
    private final Map<String,JSONObject> preparingDirectPrompts=new HashMap<>(); // keyed by Direct ID
    private SessionEditor attachmentPickerEditor;
    private java.util.function.Consumer<android.net.Uri> questionImagePicker;
    private static final String MANUAL_PROMPT="/manual-prompt";
    private static final String DISCUSSION_PROMPT="/discussion-prompt";
    private static final String IMPLEMENTATION_PROMPT="/implementation-prompt";
    private static final String QUEUED_PROMPT="/queued-prompt";
    private boolean online, connecting, internetRoute;
    private final ReleaseFailureNotices releaseNotices=new ReleaseFailureNotices();
    private ConnectionHeaderView connectionHeader;
    private JSONObject connectionHeaderSnapshot;
    private LinearLayout providerUsageMenuRows;
    private JSONArray providerUsageRows=new JSONArray();
    private boolean providerUsageLoading;
    private String providerUsageError;
    private long providerUsagePolled,providerUsageRequest;
    private ConnectionDetailsView connectionView;
    private InfrastructureView infrastructureView;
    private final Infrastructure.Observations infrastructureObservations=new Infrastructure.Observations();
    private String runnerDetailsId;
    private LinearLayout runnerWorkView;
    private TextView runnerDetailsStatus;
    private Infrastructure.RunnerWork displayedRunnerWork;
    private volatile ComponentLog componentLog=new ComponentLog();
    private static final int CREATE_LOG_DOCUMENT=17;
    private final Map<Integer,androidx.activity.result.ActivityResultLauncher<Intent>> documentPickers=new HashMap<>();
    public static final class LogExportState extends androidx.lifecycle.ViewModel {
        ComponentLog.Export pending;
    }
    private LogExportState logExportState;
    private androidx.activity.result.ActivityResultLauncher<String> notificationPermission;
    private ComponentLogView logView;
    private boolean logLoading;
    private final android.os.Handler connectionHandler=new android.os.Handler(android.os.Looper.getMainLooper());
    private boolean deliveryInFlight;
    private String deliveryAuthNotice;
    private long nextDeliveryAttempt;
    private int connectionWatch;
    private final Runnable connectionProbe=this::probeConnection;
    private final androidx.activity.OnBackPressedCallback drawerBack = new androidx.activity.OnBackPressedCallback(false) {
        @Override public void handleOnBackPressed() {
            dismissFlyout();
        }
    };
    private final androidx.activity.OnBackPressedCallback detailNavigation=new androidx.activity.OnBackPressedCallback(false){
        @Override public void handleOnBackPressed(){if(detailBack!=null)detailBack.run();}
    };

    private final EdgeNavigation edgeNavigation=new EdgeNavigation();
    private boolean edgeNavigationOpened;
    @Override public boolean dispatchTouchEvent(MotionEvent event){
        if(disabledTooltips==null)disabledTooltips=FactoryStyle.disabledTooltips(this,()->frame);
        disabledTooltips.onTouchEvent(event);
        int action=event.getActionMasked();
        if(action==MotionEvent.ACTION_DOWN){
            edgeNavigationOpened=false;
            if(frame!=null&&loading==null&&flyout==null&&!"Anmeldung".equals(screenTitle)&&(snapshot!=null||"Verbinden".equals(screenTitle)))
                edgeNavigation.start(event.getX(),event.getY(),dp(24));
            else edgeNavigation.cancel();
        }
        if(action==MotionEvent.ACTION_POINTER_DOWN)edgeNavigation.cancel();
        if(action==MotionEvent.ACTION_MOVE&&edgeNavigation.move(event.getX(),event.getY(),dp(48))){
            MotionEvent cancel=MotionEvent.obtain(event);cancel.setAction(MotionEvent.ACTION_CANCEL);
            super.dispatchTouchEvent(cancel);cancel.recycle();
            openFlyout();edgeNavigationOpened=true;
        }
        if(action==MotionEvent.ACTION_UP||action==MotionEvent.ACTION_CANCEL)edgeNavigation.cancel();
        if(edgeNavigationOpened)return true;
        return super.dispatchTouchEvent(event);
    }
    private boolean opensOverview(Intent intent) {
        android.net.Uri uri=intent.getData();
        return uri!=null && "yoloforge".equals(uri.getScheme()) && "overview".equals(uri.getHost());
    }
    private String answerDraftKey(JSONObject q)throws Exception{return "answer-draft:"+api().base+":"+q.getString("id")+":"+q.getLong("revision");}

    private String draftKey()throws Exception{return convertingDirect!=null?"direct-intent-draft:"+api().base+":"+convertingDirect:
        editTicket==null?"draft:"+api().base+":"+projectId:
        editDraftKey(api().base,editTicket.optString("id"));}
    static String editDraftKey(String base,String id){return "intent-edit:"+base+":"+id;}
    private void saveDraft()throws Exception {
        if(!composing || prompt==null)return;
        JSONObject draft=new JSONObject().put("prompt",prompt.getText().toString()).put("images",new JSONArray(images)).put("files",new JSONArray(promptFiles)).put("include_project_knowledge",composeProjectKnowledge);
        if(composeGrillMe!=null)draft.put("grill_me",composeGrillMe.booleanValue());
        draft.put("requested_runner",composeRunner.isEmpty()?JSONObject.NULL:composeRunner);
        if(composeOptionsChanged)draft.put("implementer",composeModel==null?JSONObject.NULL:composeModel)
            .put("local_mcps",composeMcps==null?JSONObject.NULL:composeMcps);
        if(editTicket!=null)draft.put("ticket",editTicket).put("edit_token",editToken);
        vault.put(draftKey(),draft);
    }
    @Override public void onPause(){try{saveDraft();inlineDrafts.forEach(Runnable::run);if(liveConversation!=null)liveConversation.saveReplyDraft();}catch(Exception e){message("Entwurf konnte nicht gespeichert werden");}super.onPause();}
    @Override public void onSaveInstanceState(Bundle state) {
        try {
            saveDraft();
            inlineDrafts.forEach(Runnable::run);
            state.putString("openTicket",openTicket);state.putString("openRun",openRun);
            state.putString("openDirect",openDirect);state.putString("releaseDetail",releaseDetail);
            state.putBoolean("overviewPreview",overviewPreview);
            state.putBoolean("overviewSession",overviewSession);
            state.putInt("overviewStage",overviewStage);
            rememberOverviewScroll();state.putIntArray("overviewScrollY",overviewScrollY);
            state.putBooleanArray("overviewExpanded",overviewExpanded);
            state.putBoolean("compose",composing || restoreCompose);
            state.putString("editIntent",editTicket==null?restoreEdit:editTicket.optString("id"));
            state.putString("archive",archiveCommand);
            state.putLong("archiveAfter",archiveAfter);
            if(archiveRevision!=null)state.putLong("archiveRevision",archiveRevision);
        }catch(Exception e){message("Ansicht konnte nicht gespeichert werden");}
        super.onSaveInstanceState(state);
    }

    @Override public void onCreate(Bundle saved) {
        super.onCreate(saved); vault = new Vault(this);
        logExportState=new androidx.lifecycle.ViewModelProvider(this).get(LogExportState.class);
        notificationPermission=registerForActivityResult(
            new androidx.activity.result.contract.ActivityResultContracts.RequestPermission(),
            granted->{if(granted)startNotifications();});
        for(int request:new int[]{11,12,14,15,16,CREATE_LOG_DOCUMENT}){
            documentPickers.put(request,registerForActivityResult(
                new androidx.activity.result.contract.ActivityResultContracts.StartActivityForResult(),
                result->documentResult(request,result.getResultCode(),result.getData())));
        }
        // The ViewModel retains exports across rotation without persisting raw logs.
        getOnBackPressedDispatcher().addCallback(this,detailNavigation);
        getOnBackPressedDispatcher().addCallback(this,drawerBack);
        if(saved!=null){restoreBase=saved.getString("factory");selectProject(saved.getString("project"));restoreCompose=saved.getBoolean("compose");archiveCommand=saved.getString("archive");archiveAfter=saved.getLong("archiveAfter");if(saved.containsKey("archiveRevision"))archiveRevision=saved.getLong("archiveRevision");}
        if(saved!=null){String previous=saved.getString("section",Section.OVERVIEW.name());section=switch(previous){case "INBOX","NOTIFICATIONS" -> Section.OVERVIEW; case "DIAGNOSE" -> Section.LOG; default -> Section.valueOf(previous);};sessionArchive=saved.getBoolean("sessionArchive");}
        if(saved!=null){openTicket=saved.getString("openTicket");openRun=saved.getString("openRun");overviewPreview=saved.getBoolean("overviewPreview",true);restoreEdit=saved.getString("editIntent");}
        if(saved!=null){
            overviewSession=saved.getBoolean("overviewSession");overviewStage=saved.getInt("overviewStage");
            int[] scrollY=saved.getIntArray("overviewScrollY");
            if(scrollY!=null&&scrollY.length==OVERVIEW_STAGES.length)overviewScrollY=scrollY;
            boolean[] expanded=saved.getBooleanArray("overviewExpanded");
            if(expanded!=null&&expanded.length==OVERVIEW_STAGES.length)overviewExpanded=expanded;
        }
        if(saved!=null){openDirect=saved.getString("openDirect");releaseDetail=saved.getString("releaseDetail");}
        if(saved==null&&opensOverview(getIntent()))resetToOverview();
        try {
            if(vault.get("credentials")==null)onboarding("");
            else {
                if(saved!=null&&saved.getBoolean("connectionDetails"))connectionDetails();
                refresh();
            }
        } catch(Exception error){onboarding("");message(error.getMessage());}
    }
    @Override public void onNewIntent(Intent intent) {
        super.onNewIntent(intent);setIntent(intent);
        if(opensOverview(intent)){
            resetToOverview();
            if(snapshot!=null){overview();return;}
        }
        try{
            if(vault.get("credentials")==null){onboarding("");return;}
        }catch(Exception failure){onboarding("");return;}
        refresh();
    }
    private void resetToOverview(){
        section=Section.OVERVIEW;
        openTicket=null;openRun=null;openDirect=null;releaseDetail=null;
        archiveCommand=null;restoreCompose=false;restoreEdit=null;
    }
    @Override protected void onStart(){super.onStart();foreground=true;startSnapshotEvents(true);connectionHandler.post(connectionProbe);if(liveConversation!=null)liveConversation.request(false);
        if(signInAttempt!=null)signInAttempt.schedule(0);if(mergerTimeline!=null)mergerTimeline.schedule(0);}
    @Override protected void onStop(){foreground=false;stopSnapshotEvents();connectionWatch++;connectionHandler.removeCallbacks(connectionProbe);if(liveConversation!=null)liveConversation.stop();
        if(signInAttempt!=null)connectionHandler.removeCallbacks(signInAttempt);if(mergerTimeline!=null)connectionHandler.removeCallbacks(mergerTimeline);super.onStop();}
    @Override public void onDestroy() { cancelNavigationLoad();if(statisticsDialog!=null)statisticsDialog.close();navigationWorker.shutdown();if(releaseOutput!=null)releaseOutput.dialog.dismiss();if(validationOutput!=null)validationOutput.dialog.dismiss();if(nativeScriptOutput!=null)nativeScriptOutput.dialog.dismiss();if(toolOutput!=null)toolOutput.dialog.dismiss();if(archiveImageDialog!=null)archiveImageDialog.dismiss();if(liveConversation!=null)liveConversation.close();worker.shutdown();previewWorker.shutdownNow();conversationWorker.shutdownNow();super.onDestroy(); }
    private void stopSnapshotEvents(){
        eventWatch++;connectionHandler.removeCallbacks(eventRefresh);
        eventRefreshScheduled=false;
        if(snapshotEvents!=null){snapshotEvents.close();snapshotEvents=null;}
        snapshotDirty=false;
    }
    private void startSnapshotEvents(boolean reconcile){
        if(!foreground||snapshotEvents!=null||snapshot==null||!snapshot.has("event_cursor"))return;
        try{
            int watch=++eventWatch;
            snapshotEvents=new SnapshotEvents(api(),snapshot.optLong("event_cursor"),()->ui(()->{
                if(watch==eventWatch)markSnapshotDirty();
            }),id->ui(()->{if(watch==eventWatch&&statisticsDialog!=null)statisticsDialog.changed(id);}));
            if(reconcile)markSnapshotDirty();
        }catch(Exception ignored){}
    }
    private void updateSnapshotEvents(JSONObject fresh,JSONObject previous){
        if(snapshotEvents!=null&&previous!=null&&
            (!IntentFlow.field(fresh,"boot_id").equals(IntentFlow.field(previous,"boot_id"))||
                fresh.optLong("event_cursor")<previous.optLong("event_cursor")))stopSnapshotEvents();
        startSnapshotEvents(false);
    }
    private void markSnapshotDirty(){
        snapshotDirty=true;
        scheduleEventRefresh(liveConversation==null?250:0);
    }
    private void scheduleEventRefresh(long delay){
        if(eventRefreshScheduled)return;
        eventRefreshScheduled=true;
        connectionHandler.postDelayed(eventRefresh,delay);
    }
    private void refreshFromEvents(){
        eventRefreshScheduled=false;
        if(!snapshotDirty||!foreground||!online)return;
        // Let the short board transition finish before replacing its views again.
        if(overviewMotion!=null&&overviewMotion.isRunning()){
            scheduleEventRefresh(250);return;
        }
        if(eventRefreshRunning||loading!=null||flyout!=null||composing||deliveryInFlight||archiveImageDialog!=null||(!inlineDrafts.isEmpty()&&liveConversation==null)||
            !Arrays.asList("Overview","Chats","Intents","Intent","Agenten","Infrastructure","Releases","Synchronisierung","Log","OpenCode").contains(screenTitle)){
            scheduleEventRefresh(1000);return;
        }
        snapshotDirty=false;
        if(liveConversation!=null)liveConversation.requestSnapshot();
        else refresh(null,true);
    }
    private void probeConnection(){
        int watch=connectionWatch, started=generation;
        if("Anmeldung".equals(screenTitle)||"Willkommen bei YoloForge".equals(screenTitle)){
            connectionHandler.postDelayed(connectionProbe,10000);return;
        }
        JSONObject cached=snapshot;
        boolean topologyOpen=infrastructureView!=null||runnerWorkView!=null||logView!=null||flyout!=null;
        String observedRunner=runnerDetailsId;
        ReleaseOutput output=releaseOutput;
        String releasePath=output!=null&&!output.loading&&(output.data==null||output.running())?output.path:null;
        JSONObject previousRelease=output==null?null:output.data;
        String releaseProject=projectId;
        String overviewPath=releaseProject!=null&&new IntentFlow(cached).supports("project-releases-v1")?releasesPath(releaseProject):null;
        beginConnectionAttempt();
        worker.execute(()->{
            boolean reachable, internet=false;JSONObject notices=null, release=null, releases=null;String base="";
            List<JSONObject> clients=null;String failure=null;
            try{
                Api client=api();base=client.base;
                int status=client.healthStatus();
                reachable=status==200;internet=reachable&&FactoryRoute.internet(client.base);
                if(!reachable)failure="HTTP "+status;
                if(reachable&&topologyOpen)try{
                    if(new IntentFlow(cached).supports("desktop-presence-v1")){
                        JSONObject presence=client.request("GET","/v1/desktop/presence",null);
                         notices=Infrastructure.observePresence(client,cached,presence,observedRunner);
                        clients=records(presence.optJSONArray("clients"));
                     }else{
                         notices=Infrastructure.observePresence(client,cached,null,observedRunner);
                         clients=Infrastructure.readClients(client);
                     }
                }
                catch(Exception e){android.util.Log.d("YoloForge","Infrastructure clients unavailable",e);}
                if(reachable&&releasePath!=null)try{release=client.request("GET",releasePath,null);}
                catch(Exception e){android.util.Log.d("YoloForge","Release status unavailable",e);}
                if(reachable&&overviewPath!=null)try{releases=client.request("GET",overviewPath,null);}
                catch(Exception e){android.util.Log.d("YoloForge","Release history unavailable",e);}
            }
            catch(Exception e){reachable=false;failure=connectionFailureReason(e);}
            boolean result=reachable, viaInternet=internet;JSONObject notificationSnapshot=notices, observedRelease=release, observedReleases=releases;String endpoint=base;
            List<JSONObject> observedClients=clients;String reason=failure;
            ui(()->{
                if(watch!=connectionWatch)return;
                boolean reconciling=result&&reconcileDelivery(endpoint,!online);
                if(started==generation&&topologyOpen)
                    infrastructureObservations.update(endpoint,notificationSnapshot,observedClients);
                if(started==generation&&connectionHeader!=null&&notificationSnapshot!=null)
                    connectionHeaderSnapshot=notificationSnapshot;
                boolean changed=result!=online;
                internetRoute=viaInternet;setOnline(result,!result,reason);
                if(result){refreshProjectSync();refreshProviderUsage();}
                if(changed){
                    if(liveConversation!=null)liveConversation.connectionChanged();
                    if(result&&snapshot!=null&&connectionView!=null)loadConnectionAccess();
                }
                if(started==generation){
                    if(result&&logView!=null){
                        if(componentLog.observeRunners(notificationSnapshot))logView.show(componentLog,online,logLoading);
                        loadLog(0,false);
                    }
                    if(result&&snapshot==null){refresh();}
                    else if(result&&!reconciling&&(changed||snapshotDirty))markSnapshotDirty();
                    if(observedReleases!=null&&Objects.equals(releaseProject,projectId)){
                        JSONObject old=releaseCache.put(endpoint+overviewPath,observedReleases);
                        renderReleaseMenu(observedReleases);
                         if(releaseHistoryBefore==null&&(changed||releaseOverviewFailed||old==null||!old.toString().equals(observedReleases.toString())))renderReleases(observedReleases,false);
                     }else if(result&&overviewPath!=null&&releaseList!=null&&Objects.equals(releaseProject,projectId)&&!releaseOverviewFailed){
                         renderReleases(releaseCache.get(endpoint+overviewPath),true);
                    }
                    if(observedRelease!=null&&releaseOutput==output&&!output.loading&&output.data==previousRelease){
                        releaseCache.put(endpoint+releasePath,observedRelease);
                        if(changed||output.failed||output.data==null||!output.data.toString().equals(observedRelease.toString())){
                            output.failed=false;output.render(observedRelease);
                        }
                    }else if(changed&&releaseOutput!=null){
                        if(result)releaseOutput.load();else releaseOutput.render(releaseOutput.data);
                    }
                }
                connectionHandler.postDelayed(connectionProbe,10000);
            });
        });
    }
    private void showReleaseFailures(String endpoint,JSONObject fresh){
        for(JSONObject failure:releaseNotices.observe(endpoint,fresh)){
            String project=IntentFlow.field(failure,"project"),name="";
            for(JSONObject item:records(fresh.optJSONArray("projects")))
                if(project.equals(item.optString("id"))){name=IntentFlow.field(item,"name");break;}
            toast((name.isEmpty()?"":name+": ")+"Release fehlgeschlagen. Details stehen im Release-Log.");
        }
    }
    private boolean wasConnected;
    private String lastConnectionFailure;
    private void beginConnectionAttempt(){
        if(online||connecting)return;
        connecting=true;
        recordGuiLog(componentLog,"Verbindung zur Factory wird aufgebaut …");
        renderConnectionState();
    }
    private static String connectionFailureReason(Exception failure){
        if(failure instanceof Api.HttpFailure http)return "HTTP "+http.status;
        if(failure instanceof IntentFlow.IncompatibleServer)return failure.getMessage();
        return failure.getClass().getSimpleName();
    }
    private void setOnline(boolean connected){setOnline(connected,false,null);}
    private void setOnline(boolean connected,boolean retrying,String reason){
        String entry=null;
        if(connected&&!online){
            entry=wasConnected?"Factory-Verbindung wiederhergestellt.":"Verbindung zur Factory hergestellt.";
            wasConnected=true;
        }else if(!connected&&(online||!Objects.equals(lastConnectionFailure,reason))){
            entry=(online?"Factory-Verbindung unterbrochen":"Factory-Verbindungsaufbau fehlgeschlagen")
                    +(reason==null?".":": "+reason);
        }
        lastConnectionFailure=connected?null:reason;
        // A scheduled retry is still part of the same connection attempt.
        online=connected;connecting=retrying;renderConnectionState();
        renderSyncIndicator();
        if(entry!=null)recordGuiLog(componentLog,entry);
    }
    private boolean viaInternet(){return online&&internetRoute;}
    private String connectionStatus(){return online?"Verbunden":connecting?"Verbinde...":"Nicht verbunden";}
    private String nodeStatus(){return viaInternet()?"Online über Internet":online?"Online":connecting?"Verbindung wird aufgebaut …":"Nicht verbunden";}
    private int connectionColor(){return online?GREEN:connecting?BLUE:MUTED;}
    private void renderConnectionState(){
        renderProviderUsage();
        renderConnectionHeader();
        if(connectionView!=null)connectionView.render(connectionStatus(),connectionColor(),online||connecting,viaInternet(),snapshot,vault);
        if(releasesMenuRow!=null){
            JSONObject data=null;
            if(online&&projectId!=null)try{data=releaseCache.get(api().base+releasesPath(projectId));}catch(Exception ignored){}
            renderReleaseMenu(data);
        }
        if(!online&&agentsMenuActions!=null)renderAgentsMenu(agentsMenuActions,projectId,null);
        if(!online){renderDirectsMenu(null);renderIntentsMenu(null);}
        renderInfrastructure();
        if(logView!=null)logView.availability(componentLog,online,logLoading);
        if(flyout!=null){
            View pause=flyout.findViewWithTag("project-pause");
            if(pause!=null)updatePauseAvailability(pause);
        }
    }
    private void updatePauseAvailability(View pause){
        actionAvailability(pause,online?null:"Keine Verbindung zur Factory.",pause.getContentDescription());
        if(online)pause.setTooltipText("Pausiert die Intent-Verarbeitung und blockiert neue Releases. Laufende Prozesse werden nicht gestoppt.");
        pause.setAlpha(online?1f:.5f);
    }
    private void applyWindowInsets(View view){
        int left=view.getPaddingLeft(),top=view.getPaddingTop(),right=view.getPaddingRight(),bottom=view.getPaddingBottom();
        androidx.core.view.ViewCompat.setOnApplyWindowInsetsListener(view,(v,insets)->{
            var edges=insets.getInsets(androidx.core.view.WindowInsetsCompat.Type.systemBars()
                |androidx.core.view.WindowInsetsCompat.Type.displayCutout()
                |androidx.core.view.WindowInsetsCompat.Type.ime());
            v.setPadding(left+edges.left,top+edges.top,right+edges.right,bottom+edges.bottom);
            return insets;
        });
        androidx.core.view.ViewCompat.requestApplyInsets(view);
    }

    private void screen(String title){screen(title,true);}
    private void screen(String title,boolean scrollContent){screen(title,scrollContent,null,find("projects",projectId));}
    private void sectionScreen(String title){sectionScreen(title,true);}
    private void sectionScreen(String title,boolean scrollContent){
        sectionScreen(title,scrollContent,find("projects",projectId));
    }
    private LinearLayout sectionScreen(String title,boolean scrollContent,JSONObject project){
        LinearLayout header=screen(title,scrollContent,null,project);
        pageBody.setBackground(sectionBackground.drawable(getAssets(),section.artwork));
        return header;
    }
    private void screen(String title,Runnable back){screen(title,back,find("projects",projectId));}
    private LinearLayout screen(String title,Runnable back,JSONObject project){return screen(title,true,back,project);}
    private LinearLayout screen(String title,boolean scrollContent,Runnable back,JSONObject project) {
        return screen(title,scrollContent,back,project,false);
    }
    private LinearLayout intentScreen(String title,Runnable back,JSONObject project){return screen(title,true,back,project,false);}
    private LinearLayout conversationScreen(String title,Runnable back,JSONObject project){return screen(title,true,back,project,true);}
    private LinearLayout screen(String title,boolean scrollContent,Runnable back,JSONObject project,boolean conversation) {
        cancelNavigationLoad();
        loading(false);
        if(signInAttempt!=null){connectionHandler.removeCallbacks(signInAttempt);signInAttempt=null;}
        if(mergerTimeline!=null){connectionHandler.removeCallbacks(mergerTimeline);mergerTimeline=null;}
        if(validationOutput!=null)validationOutput.dialog.dismiss();
        if(nativeScriptOutput!=null)nativeScriptOutput.dialog.dismiss();
        if(toolOutput!=null)toolOutput.dialog.dismiss();
        if(releaseOutput!=null){releaseOutput.dialog.dismiss();releaseOutput=null;}
        releaseList=null;
        newReleaseButton=null;
        syncPage=null;syncPageProject=null;
        releaseOverviewFailed=false;

        if(liveConversation!=null){liveConversation.close();liveConversation=null;}
        rememberOverviewScroll();overviewScrolls=null;overviewMotion=null;
        if(!Arrays.asList("OpenCode","Archiv","Verbinden").contains(title))overviewSession=false;
        detailBack=back;detailNavigation.setEnabled(back!=null);
        if(!"Verbinden".equals(title)){openTicket=null;openRun=null;openDirect=null;releaseDetail=null;}
        overviewTargets.clear();
        infrastructureView=null;
        runnerWorkView=null;runnerDetailsId=null;displayedRunnerWork=null;runnerDetailsStatus=null;
        connectionView=null;
        logView=null;logLoading=false;
        inlineDrafts.forEach(Runnable::run);inlineDrafts.clear();
        attachmentPickerEditor=null;
        questionImagePicker=null;
        if(saveProjectDraft!=null){saveProjectDraft.run();saveProjectDraft=null;}
        try{saveDraft();}catch(Exception e){toast("Entwurf konnte nicht gespeichert werden");}
        composing=false;
        intentAttachments=null;
        editTicket=null;editToken=null;editFiles=null;
        if(!title.equals("Archiv") && !title.equals("Verbinden"))archiveCommand=null;
        generation++;
        screenTitle=title;displayedSection=section;closeFlyout();
        frame=new FrameLayout(this);frame.setBackgroundColor(PANEL);
        applyWindowInsets(frame);
        surface=new LinearLayout(this);surface.setOrientation(LinearLayout.VERTICAL);
        int available=getResources().getConfiguration().screenWidthDp;
        frame.addView(surface,new FrameLayout.LayoutParams(available>960?dp(960):-1,-1,android.view.Gravity.CENTER_HORIZONTAL));
        setContentView(frame);
        LinearLayout header=new LinearLayout(this);header.setGravity(Gravity.CENTER_VERTICAL);
        screenHeader=header;
        headerBack=null;
        header.setBackgroundColor(SHELL); header.setPadding(dp(4),0,dp(12),0);
        surface.addView(header,new LinearLayout.LayoutParams(-1,dp(54)));
        if(back!=null){
            headerBack=iconButton(header,R.drawable.ic_arrow_left,"Zurück",back);
            if(android.os.Build.VERSION.SDK_INT>=28)surface.setAccessibilityPaneTitle(title);
        }else if(!title.equals("Anmeldung")&&(snapshot!=null||title.equals("Verbinden"))){
            iconButton(header,R.drawable.ic_menu,"Navigation öffnen",this::openFlyout);
        } else {
            ImageView logo=icon(R.drawable.ic_factory,TEXT);
            LinearLayout.LayoutParams logoParams=new LinearLayout.LayoutParams(dp(22),dp(22));
            logoParams.setMargins(dp(12),0,dp(10),0);header.addView(logo,logoParams);
        }
        headerProject=new LinearLayout(this);headerProject.setGravity(Gravity.CENTER_VERTICAL);
        header.addView(headerProject,new LinearLayout.LayoutParams(-2,-2));
        updateHeaderProject("Anmeldung".equals(title)?null:project);
        if(conversation||"OpenCode".equals(title)||"Archiv".equals(title))headerProject.setVisibility(View.GONE);
        TextView heading=label(this,"Anmeldung".equals(title)?getString(R.string.page_title,title):title,19,TEXT);
        screenHeading=heading;
        truncate(heading);
        if(android.os.Build.VERSION.SDK_INT>=28)heading.setAccessibilityHeading(true);
        header.addView(heading,new LinearLayout.LayoutParams(0,-2,1));
        if("Chats".equals(title)&&project!=null)
            iconButton(header,R.drawable.ic_plus,"Neuer Chat",this::createDirect);
        if(Arrays.asList("Overview","Intents","Chats","Agenten","Releases","Infrastructure").contains(title)
            ||("Synchronisierung".equals(title)&&!separateSyncStatus()))
            iconButton(header,R.drawable.ic_arrow_clockwise,"Aktualisieren",this::refresh);
        divider(surface);
        loading=null;
        page=new LinearLayout(this);page.setOrientation(LinearLayout.VERTICAL);
        LinearLayout.LayoutParams body=new LinearLayout.LayoutParams(-1,0,1);
        if(scrollContent){
            ScrollView scroll;
            if(conversation){
                ConversationViewport viewport=new ConversationViewport(this);
                scroll=viewport.scroll;pageBody=viewport;
            }else{
                scroll=new ScrollView(this);scroll.setFillViewport(true);pageBody=scroll;
            }
            page.setPadding(dp(14),dp(14),dp(14),dp(14));scroll.addView(page);
        }else pageBody=page;
        surface.addView(pageBody,body);
        return header;
    }
    private void updateHeaderProject(JSONObject project){
        FactoryStyle.projectIdentity(headerProject,projectLogo(project),IntentFlow.field(project,"name"),
            IntentFlow.field(project,"key"),project==null?null:projectLabel(project));
    }
    private int dp(int n){return FactoryStyle.dp(this,n);}
    private void divider(LinearLayout container){
        View line=new View(this);line.setBackgroundColor(LINE);container.addView(line,new LinearLayout.LayoutParams(-1,dp(1)));
    }
    private static void truncate(TextView label){label.setSingleLine(true);label.setEllipsize(android.text.TextUtils.TruncateAt.END);}
    private ImageView icon(int resource,int color){ImageView icon=new ImageView(this);icon.setImageResource(resource);icon.setColorFilter(color);return icon;}
    private ImageButton iconButton(LinearLayout target,int resource,String label,Runnable action){
        ImageButton button=iconButton(resource,label,action);
        HeaderNavigation.addAction(target,button,resource==R.drawable.ic_dots_three);
        return button;
    }
    private ImageButton iconButton(int resource,String label,Runnable action){
        ImageButton button=new ImageButton(this);button.setImageResource(resource);button.setColorFilter(TEXT);
        button.setContentDescription(label);button.setTooltipText(label);button.setBackground(interactive(this,0x00000000,4));
        if(action!=null)button.setOnClickListener(v->action.run());
        return button;
    }

    private void openFlyout(){
        if(flyout!=null)return;
        drawerBack.setEnabled(true);
        flyout=new FrameLayout(this);flyout.setBackgroundColor(0x99000000);flyout.setOnClickListener(v->dismissFlyout());
        frame.addView(flyout,new FrameLayout.LayoutParams(-1,-1));
        surface.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        ScrollView scroll=new ScrollView(this);scroll.setBackgroundColor(SHELL);scroll.setFillViewport(true);scroll.setClickable(true);
        int width=frame.getWidth()-frame.getPaddingLeft()-frame.getPaddingRight();
        if(width<=0)width=dp(getResources().getConfiguration().screenWidthDp);
        int drawerWidth=Math.min(dp(304),Math.max(dp(160),width-dp(52)));
        flyout.addView(scroll,new FrameLayout.LayoutParams(drawerWidth,-1,Gravity.START));
        boolean rtl=frame.getLayoutDirection()==View.LAYOUT_DIRECTION_RTL;
        scroll.setTranslationX(rtl?drawerWidth:-drawerWidth);
        flyout.setAlpha(0);
        scroll.animate().translationX(0).setDuration(220).start();
        flyout.animate().alpha(1).setDuration(220).start();
        LinearLayout rows=new LinearLayout(this);rows.setOrientation(LinearLayout.VERTICAL);rows.setPadding(dp(16),dp(14),dp(16),dp(14));scroll.addView(rows);
        connectionHeader=new ConnectionHeaderView(this);
        rows.addView(connectionHeader,new LinearLayout.LayoutParams(-1,-2));
        renderConnectionHeader();
        refreshProjectSync();
        if(online&&snapshot!=null)try{
            Api client=api();infrastructureObservations.open(client.base,snapshot);loadInfrastructureClients(client);
        }catch(Exception ignored){}
        if(snapshot==null)return;
        divider(rows);
        sectionLabel(rows,"PROJEKT");
        JSONObject project=find("projects",projectId);
        if(array("projects").length()==0){
            Button create=FactoryStyle.button(this,"Projekt anlegen",true);
            addControl(rows,create,true);
            actionAvailability(create,online?null:"Keine Verbindung zur Factory.","Projekt anlegen");
            create.setOnClickListener(v->projectEditor(null));
        }else{
        Spinner chooser=projectChooser(project,scroll);
        LinearLayout controls=new LinearLayout(this);controls.setGravity(Gravity.CENTER_VERTICAL);
        controls.addView(chooser,new LinearLayout.LayoutParams(0,-2,1));
        if(project!=null){
            boolean paused=project.optBoolean("paused");
            ImageButton pause=iconButton(controls,paused?R.drawable.ic_play:R.drawable.ic_pause,
                paused?"Intent-Verarbeitung fortsetzen":"Intent-Verarbeitung pausieren",()->toggleProjectPause(project));
            pause.setTag("project-pause");
            updatePauseAvailability(pause);
        }
        addControl(rows,controls,true);
        }
        IntentFlow flow=new IntentFlow(snapshot);
        Section selectedSection=detailBack==null?section:null;
        LinearLayout directsRow=navigationRow(rows,R.drawable.ic_terminal_window,"Chats",selectedSection==Section.SESSIONS,0,BLUE,this::sessionList);
        directsMenuIndicator=new ImageView(this);
        directsMenuIndicator.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        directsRow.addView(directsMenuIndicator,new LinearLayout.LayoutParams(dp(18),dp(18)));
        directsMenuBadge=pill(this,"",MUTED);
        directsMenuBadge.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        directsRow.addView(directsMenuBadge,new LinearLayout.LayoutParams(-2,-2));
        renderDirectsMenu(snapshot.optJSONObject("_navigation"));
        navigationAddButton(directsRow,"+ Chat",!online?"Keine Verbindung zur Factory.":project==null?"Kein Projekt ausgewählt":null,this::createDirect);
        actionAvailability(directsRow,project==null?"Wähle zuerst ein Projekt aus.":null,"Chats");
        LinearLayout intentsRow=navigationRow(rows,R.drawable.ic_list_checks,"Intents",selectedSection==Section.INTENTS,0,BLUE,this::project);
        draftIntentsMenuBadge=pill(this,"",MUTED);
        draftIntentsMenuBadge.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        LinearLayout.LayoutParams badgeParams=new LinearLayout.LayoutParams(-2,-2);
        intentsRow.addView(draftIntentsMenuBadge,badgeParams);
        renderIntentsMenu(snapshot.optJSONObject("_navigation"));
        navigationAddButton(intentsRow,"+ Intent",project==null?"Wähle zuerst ein Projekt aus.":null,this::compose);
        actionAvailability(intentsRow,project==null?"Wähle zuerst ein Projekt aus.":null,"Intents");
        LinearLayout overviewRow=navigationRow(rows,R.drawable.ic_squares_four,"Overview",selectedSection==Section.OVERVIEW,0,AMBER,this::overview);
        actionAvailability(overviewRow,project==null?"Wähle zuerst ein Projekt aus.":null,"Overview");
        overviewIndicator(flow,overviewRow);
        LinearLayout usageRow=navigationRow(rows,R.drawable.ic_chart_line,"Verbrauch",false,0,BLUE,()->projectUsage(project));
        actionAvailability(usageRow,project==null?"Wähle zuerst ein Projekt aus.":null,"Verbrauch");
        if(flow.supports("project-releases-v1")){
            releasesMenuRow=navigationRow(rows,R.drawable.ic_play,"Releases",selectedSection==Section.RELEASES,0,AMBER,this::releases);
            actionAvailability(releasesMenuRow,project==null?"Wähle zuerst ein Projekt aus.":null,"Releases");
            releaseMenuRunning=false;
        }
            syncMenuRow=navigationRow(rows,R.drawable.ic_arrow_clockwise,"Synchronisierung",selectedSection==Section.SYNC,0,AMBER,this::projectSync);
            actionAvailability(syncMenuRow,project==null?"Wähle zuerst ein Projekt aus.":null,"Synchronisierung");
            syncIndicator=new ImageView(this);
            syncIndicatorStatus=null;
            syncMenuRow.addView(syncIndicator,new LinearLayout.LayoutParams(dp(18),dp(18)));
            if(project!=null){renderSyncIndicator();refreshProjectSync();}
        LinearLayout agentsRow=navigationRow(rows,R.drawable.ic_robot,"Agenten",selectedSection==Section.ACTIVITY,0,BLUE,this::projectAgents);
        actionAvailability(agentsRow,project==null?"Wähle zuerst ein Projekt aus.":null,"Agenten");
        if(project!=null){
            agentsMenuActions=new LinearLayout(this);
            rows.addView(agentsMenuActions,new LinearLayout.LayoutParams(-1,dp(40)));
            String agentProject=projectId;
            agentNavigationButton(agentsMenuActions,R.drawable.ic_hard_hat,"Engineer",()->openProjectEngineer(agentProject));
            agentNavigationButton(agentsMenuActions,R.drawable.ic_plugs_connected,"Integrator",()->projectMerger(agentProject));
            for(String key:new String[]{"orchestrator","memorizer","supervisor"})
                for(ProjectAgent role:PROJECT_AGENTS)if(key.equals(role.key()))
                    agentNavigationButton(agentsMenuActions,role.icon(),role.name(),()->openNavigationAgent(agentProject,role));
            renderAgentsMenu(agentsMenuActions,projectId,null);
            refreshProjectMenu(agentsMenuActions,projectId);
        }
        View space=new View(this);rows.addView(space,new LinearLayout.LayoutParams(-1,dp(12)));divider(rows);
        sectionLabel(rows,"FACTORY");
        navigationRow(rows,R.drawable.ic_hard_drives,"Infrastructure",selectedSection==Section.INFRASTRUCTURE,0,this::infrastructure);
        navigationRow(rows,R.drawable.ic_chart_line,"Log",selectedSection==Section.LOG,0,this::showLog);
        View providerSpace=new View(this);rows.addView(providerSpace,new LinearLayout.LayoutParams(-1,dp(12)));divider(rows);
        sectionLabel(rows,"AI PROVIDER");
        providerUsageMenuRows=new LinearLayout(this);providerUsageMenuRows.setOrientation(LinearLayout.VERTICAL);
        // No icon: align with the navigation icon's leading edge (marker + margin).
        providerUsageMenuRows.setPaddingRelative(dp(13),0,dp(10),0);
        rows.addView(providerUsageMenuRows,new LinearLayout.LayoutParams(-1,-2));
        renderProviderUsage();refreshProviderUsage();
        View appSpace=new View(this);rows.addView(appSpace,new LinearLayout.LayoutParams(-1,dp(12)));divider(rows);
        sectionLabel(rows,"APP");
        navigationRow(rows,R.drawable.ic_gear,"App-Einstellungen",false,0,this::appSettings);
    }
    private void navigationAddButton(LinearLayout row,String label,String blocked,Runnable action){
        Button button=FactoryStyle.button(this,label,true);
        button.setBackground(FactoryStyle.navigationActionBackground(this));
        button.setPaddingRelative(dp(4),0,dp(4),0);
        truncate(button);
        button.setOnClickListener(v->{closeFlyout();action.run();});
        LinearLayout.LayoutParams params=new LinearLayout.LayoutParams(dp(88),dp(44));
        params.setMarginStart(dp(12));
        row.addView(button,params);
        actionAvailability(button,blocked,label);
    }

    private void refreshProviderUsage(){
        long interval=30000;
        for(JSONObject row:records(providerUsageRows))if(row.isNull("issue")&&row.isNull("checked_unix_ms")
            ||"request_failed".equals(row.optString("issue"))||"authentication_required".equals(row.optString("issue"))){interval=2000;break;}
        if(providerUsageError!=null)interval=2000;
        if(!online||providerUsageLoading||android.os.SystemClock.elapsedRealtime()-providerUsagePolled<interval&&providerUsagePolled!=0)return;
        providerUsageLoading=true;
        renderProviderUsage();
        long request=++providerUsageRequest;
        int watch=connectionWatch;
        worker.execute(()->{
            ProviderUsage.Read observed=ProviderUsage.read(path->api().requestJson("GET",path,null));
            ui(()->{
                if(request!=providerUsageRequest)return;
                providerUsageLoading=false;
                if(watch!=connectionWatch)return;
                providerUsagePolled=android.os.SystemClock.elapsedRealtime();
                providerUsageError=observed.error();
                if(observed.rows()!=null)providerUsageRows=observed.rows();
                else for(JSONObject row:records(providerUsageRows))try{
                    row.put("windows",new JSONArray()).put("issue","request_failed");
                }catch(Exception ignored){}
                renderProviderUsage();
            });
        });
    }
    private void renderProviderUsage(){
        if(providerUsageMenuRows==null)return;
        providerUsageMenuRows.removeAllViews();
        for(JSONObject row:records(providerUsageRows))providerUsageMenuRows.addView(
            ProviderUsageView.row(this,row,online,providerUsageError),new LinearLayout.LayoutParams(-1,-2));
        if(providerUsageRows.length()==0){
            TextView empty=new TextView(this);empty.setTextColor(MUTED);empty.setTextSize(12);
            empty.setText(!online?"Keine Verbindung zur Factory.":providerUsageLoading||providerUsagePolled==0
                ?"Provider werden geladen …":providerUsageError!=null
                ?"Provider konnten nicht geladen werden. Wird automatisch erneut versucht.":"Keine aktiven Provider");
            if(providerUsageError!=null)empty.setTooltipText(providerUsageError);
            providerUsageMenuRows.addView(empty);
        }
    }
    private void renderIntentsMenu(JSONObject navigation){
        if(draftIntentsMenuBadge==null)return;
        int drafts=new IntentFlow(snapshot).intentMenuDraftCount(projectId,online,navigation);
        draftIntentsMenuBadge.setVisibility(drafts>0?View.VISIBLE:View.GONE);
        if(drafts>0)draftIntentsMenuBadge.setText(getString(R.string.count_value,drafts));
        if(android.os.Build.VERSION.SDK_INT>=30)
            ((View)draftIntentsMenuBadge.getParent()).setStateDescription(drafts==0?null:drafts==1?"1 Entwurf":drafts+" Entwürfe");
    }
    private void agentNavigationButton(LinearLayout parent,int resource,String label,Runnable open){
        LinearLayout button=new LinearLayout(this);
        button.setGravity(Gravity.CENTER);
        button.setBackground(FactoryStyle.agentNavigationBackground(this));
        button.setContentDescription(label);button.setTooltipText(label);
        button.setOnClickListener(v->open.run());
        LinearLayout.LayoutParams size=new LinearLayout.LayoutParams(0,dp(40),1);
        size.setMarginStart(dp(4));parent.addView(button,size);
        ImageView agent=icon(resource,TEXT);
        button.addView(agent,new LinearLayout.LayoutParams(dp(18),dp(18)));
        actionAvailability(button,online?null:"Keine Verbindung zur Factory.",label);
    }
    private void renderAgentsMenu(LinearLayout buttons,String project,JSONObject agents){
        String[] roles={"engineer","merger","orchestrator","memorizer","supervisor"};
        for(int i=0;i<roles.length;i++){
            boolean working=false;
            if(online&&Objects.equals(project,projectId)&&agents!=null)
                for(JSONObject session:records(agents.optJSONArray("sessions")))
                    if(roles[i].equals(session.optString("role"))
                        &&Arrays.asList("accepted","finalizing").contains(session.optString("state")))working=true;
            LinearLayout button=(LinearLayout)buttons.getChildAt(i);
            ImageView agent=(ImageView)button.getChildAt(0);
            FactoryStyle.updateAgentNavigationIcon(agent,working);
            actionAvailability(button,online?null:"Keine Verbindung zur Factory.",button.getContentDescription().toString());
        }
    }
    private void renderDirectsMenu(JSONObject navigation){
        if(directsMenuIndicator==null)return;
        var attention=new IntentFlow(snapshot).directsAttention(projectId,online,navigation);
        boolean visible=online&&projectId!=null&&attention.icon!=0;
        int count=new IntentFlow(snapshot).directsMenuCount(projectId,online,navigation);
        directsMenuBadge.setVisibility(count>0?View.VISIBLE:View.GONE);
        if(count>0)directsMenuBadge.setText(getString(R.string.count_value,count));
        String state=attention.name()+visible+":"+count;
        if(state.equals(directsMenuIndicator.getTag()))return;
        directsMenuIndicator.setTag(state);
        directsMenuIndicator.setVisibility(visible?View.VISIBLE:View.GONE);
        if(visible){
            directsMenuIndicator.setImageResource(attention.icon);
            directsMenuIndicator.setColorFilter(attention.color);
        }
        directsMenuIndicator.setTooltipText(visible?attention.hint:null);
        View row=(View)directsMenuIndicator.getParent();
        String description=visible?attention.hint:count>0?getString(R.string.count_value,count):null;
        if(android.os.Build.VERSION.SDK_INT>=30)row.setStateDescription(description);
        else row.setContentDescription(description!=null?"Chats · "+description:"Chats");
        animateNavigationGear(directsMenuIndicator,visible&&(attention==IntentFlow.DirectsAttention.WORKING
            ||attention==IntentFlow.DirectsAttention.WORKING_NEEDS_INPUT));
    }
    private void refreshProjectMenu(LinearLayout badge,String project){
        if(agentsMenuActions!=badge||!Objects.equals(project,projectId)||isDestroyed())return;
        if(!foreground||!online){
            connectionHandler.postDelayed(()->refreshProjectMenu(badge,project),5000);
            return;
        }
        background(()->{
            JSONObject navigation=null,agents=null;
            try{
                JSONObject query=new JSONObject().put("view","metadata").put("navigation_project",project);
                navigation=api().request("POST",Api.VIEW_PATH,query).optJSONObject("navigation");
            }catch(Exception failure){android.util.Log.d("YoloForge","Project navigation unavailable",failure);}
            try{agents=api().request("GET","/v1/projects/"+project+"/agents",null);}
            catch(Exception failure){android.util.Log.d("YoloForge","Project agents unavailable",failure);}
            JSONObject result=navigation;
            JSONObject agentResult=agents;
            ui(()->{
                if(agentsMenuActions!=badge||!Objects.equals(project,projectId))return;
                renderAgentsMenu(badge,project,agentResult);
                if(result!=null){renderDirectsMenu(result);renderIntentsMenu(result);}
                connectionHandler.postDelayed(()->refreshProjectMenu(badge,project),5000);
            });
        });
    }
    private void renderSyncIndicator(){
        renderConnectionHeader();
        if(syncIndicator==null)return;
        ProjectSync.Status status=projectSyncStatus(projectId).summary;
        if(status==syncIndicatorStatus)return;
        syncIndicatorStatus=status;
        syncIndicator.setImageResource(status.icon());
        syncIndicator.setColorFilter(status.color());
        syncIndicator.setTooltipText(status.label);
        syncMenuRow.setContentDescription("Synchronisierung · "+status.label);
        animateNavigationGear(syncIndicator,status==ProjectSync.Status.RUNNING);
    }
    private static String releasesPath(String project){return "/v1/projects/"+project+"/releases";}
    private void renderReleaseMenu(JSONObject data){
        if(releasesMenuRow==null)return;
        boolean running=online&&ProjectRelease.hasRunningRelease(data);
        ImageView icon=(ImageView)releasesMenuRow.getChildAt(1);
        if(running!=releaseMenuRunning){
            releaseMenuRunning=running;
            icon.setImageResource(running?R.drawable.ic_gear_six:R.drawable.ic_play);
            icon.setColorFilter(running?BLUE:releasesMenuRow.isSelected()?TEXT:MUTED);
            animateNavigationGear(icon,running);
        }
        actionAvailability(releasesMenuRow,online?null:"Keine Verbindung zur Factory.",running?"Release läuft":"Releases");
        if(running&&android.os.Build.VERSION.SDK_INT>=30)releasesMenuRow.setStateDescription("Release läuft");
    }
    private void renderConnectionHeader(){
        if(connectionHeader==null)return;
        ProjectSync sync=projectSyncStatus(projectId);
        JSONObject presence=connectionHeaderSnapshot==null?snapshot:connectionHeaderSnapshot;
        var items=ConnectionHeader.items(snapshot,presence,sync,projectId,online,connectionStatus(),connectionColor(),System.currentTimeMillis());
        connectionHeader.render(items,key->{
            if(key.equals("factory"))connectionDetails();
            else if(key.startsWith("runner:")){
                Infrastructure.nodes(presence,List.of(),"",nodeStatus(),connectionColor(),online,viaInternet(),System.currentTimeMillis()).stream()
                    .filter(n->n.kind()==Infrastructure.Kind.RUNNER&&key.equals("runner:"+n.runnerId())).findFirst()
                    .ifPresent(n->openInfrastructureNode(n,this::showSection));
            }else projectSync();
        });
    }
    private String projectLabel(JSONObject project){
        String key=project.optString("key");
        return key.isEmpty()?project.optString("name"):key+" · "+project.optString("name");
    }
    private Spinner projectChooser(JSONObject current,ScrollView navigation){
        String prompt="Projekt auswählen";
        Spinner chooser=new Spinner(this,Spinner.MODE_DROPDOWN){
            @Override public boolean performClick(){
                if(!isEnabled()||flyoutClosing)return false;
                // The platform popup anchors to the spinner's current screen position.
                navigation.animate().cancel();navigation.setTranslationX(0);
                return super.performClick();
            }
        };
        chooser.setMinimumHeight(dp(48));
        chooser.setDropDownWidth(ViewGroup.LayoutParams.MATCH_PARENT);
        chooser.setContentDescription(current==null?prompt:current.optString("name"));

        List<JSONObject> options=new ArrayList<>();
        List<String> labels=new ArrayList<>();
        boolean hasPlaceholder=current==null;
        if(hasPlaceholder){options.add(null);labels.add(prompt);}
        JSONArray projects=array("projects");
        int selected=0;
        for(int i=0;i<projects.length();i++){
            JSONObject project=projects.optJSONObject(i);if(project==null)continue;
            if(project.optString("id").equals(projectId))selected=options.size();
            options.add(project);labels.add(project.optString("name"));
        }
        ArrayAdapter<String> adapter=new ArrayAdapter<>(this,android.R.layout.simple_spinner_item,labels){
            private final android.util.SparseArray<android.graphics.Bitmap> logos=new android.util.SparseArray<>();
            private android.graphics.Bitmap artwork(int position){
                if(logos.indexOfKey(position)<0)logos.put(position,projectLogo(options.get(position)));
                return logos.get(position);
            }
            @Override public boolean areAllItemsEnabled(){return !hasPlaceholder;}
            @Override public boolean isEnabled(int position){return options.get(position)!=null;}
            @Override public View getView(int position,View convertView,ViewGroup parent){
                TextView title=(TextView)super.getView(position,convertView,parent);
                truncate(title);
                var bitmap=artwork(position);
                var logo=bitmap==null?null:new android.graphics.drawable.BitmapDrawable(getResources(),bitmap);
                if(logo!=null)logo.setBounds(0,0,dp(24),dp(24));
                title.setCompoundDrawablePadding(dp(8));
                title.setCompoundDrawablesRelative(logo,null,null,null);
                return title;
            }
            @Override public View getDropDownView(int position,View convertView,ViewGroup parent){
                LinearLayout row=convertView instanceof LinearLayout?(LinearLayout)convertView:new LinearLayout(MainActivity.this);
                row.setGravity(Gravity.CENTER_VERTICAL);
                row.setMinimumHeight(dp(48));
                row.setPaddingRelative(dp(12),0,dp(12),0);
                row.removeAllViews();
                TextView title=label(MainActivity.this,labels.get(position),16,TEXT);
                ImageView logo=new ImageView(MainActivity.this);
                logo.setImageBitmap(artwork(position));
                LinearLayout.LayoutParams artwork=new LinearLayout.LayoutParams(dp(24),dp(24));
                artwork.setMarginEnd(dp(8));
                row.addView(logo,artwork);
                truncate(title);
                row.addView(title,new LinearLayout.LayoutParams(0,-2,1));
                IntentFlow.OverviewAttention attention=online?new IntentFlow(snapshot)
                    .overviewAttention(IntentFlow.field(options.get(position),"id")):null;
                row.setContentDescription(labels.get(position));
                addOverviewIndicator(row,attention,labels.get(position));
                return row;
            }
        };
        chooser.setAdapter(adapter);
        chooser.setSelection(selected);
        actionAvailability(chooser,options.size()>(hasPlaceholder?1:0)?null:"Es sind keine Projekte vorhanden.",prompt);
        chooser.setOnItemSelectedListener(new AdapterView.OnItemSelectedListener(){
            @Override public void onItemSelected(AdapterView<?> parent,View view,int position,long id){
                JSONObject project=options.get(position);
                 if(chooser.isAttachedToWindow()&&!flyoutClosing&&project!=null)chooseProject(project);
            }
            @Override public void onNothingSelected(AdapterView<?> parent){}
        });
        return chooser;
    }
    private void chooseProject(JSONObject project){
        String id=project.optString("id");
        if(id.equals(projectId))return;
        selectProject(id);
        try{vault.put("project-choice:"+api().base,new JSONObject().put("id",id));}
        catch(Exception ignored){toast("Projektauswahl konnte nicht gespeichert werden.");}
        if(section==Section.OVERVIEW){
            closeFlyout();overview(true);
        }else if(Arrays.asList(Section.INTENTS,Section.SESSIONS,Section.ACTIVITY,Section.RELEASES).contains(section)){
            Section current=section;
            closeFlyout();showSection();
            frame.post(()->{if(section==current)openFlyout();});
        }else{
            // Global pages stay visible; update their project identity and the flyout.
            updateHeaderProject(project);
            closeFlyout();openFlyout();
        }
    }
    private void projectPage(String before){
        screen("Projekte",this::showSection,null);contentLoading("Die Projekte werden gerade geladen.");int started=generation;
        navigationRead(()->{try{
            JSONObject result=api().request("GET","/v1/projects"+(before==null?"":"?before="+before),null);
            ui(()->{if(generation!=started)return;loading(false);
                for(JSONObject row:records(result.optJSONArray("entries"))){
                    navigationRow(page,R.drawable.ic_list_checks,row.optString("label"),false,0,()->{
                        selectProject(row.optString("id"));
                        try{vault.put("project-choice:"+api().base,new JSONObject().put("id",projectId));}
                        catch(Exception failure){toast("Projektauswahl konnte nicht gespeichert werden.");}
                        project();
                    });
                }
                if(before!=null)button("Erste Seite",()->projectPage(null));
                String next=result.optString("next","");
                if(!result.isNull("next")&&!next.isEmpty())button("Nächste Seite",()->projectPage(next));
            });
        }catch(Exception failure){ui(()->{if(generation==started){
            loading(false);toast("Projekte konnten nicht geladen werden.");button("Erneut versuchen",()->projectPage(before));}});}});
    }
    private static String projectPath(JSONObject project){return "/v1/projects/"+project.optString("id");}
    private void projectUsage(JSONObject project){
        if(project==null)return;
        closeFlyout();
        screen("Verbrauch - "+project.optString("name"),this::returnToProjectMenu,project);
        int started=generation;
        TextView status=label(this,"Verbrauch wird geladen …",14,MUTED);
        page.addView(status);
        contentLoading("Der Verbrauch wird gerade geladen.");
        navigationRead(()->{
            ProjectUsage.Read result=ProjectUsage.read(path->api().request("GET",path,null),
                project.optString("id"),project.optLong("created_unix_ms"),java.time.LocalDate.now());
            ui(()->{
                if(generation!=started)return;loading(false);
                status.setText(result.error()==null?result.summary().text():result.error());
                status.setTextColor(result.error()==null?TEXT:RED);
                button("Neu laden",()->projectUsage(project));
            });
        });
    }
    private void loadProjectDetail(JSONObject project,java.util.function.Consumer<JSONObject> render){
        screen("Projekteinstellungen",this::returnToProjectMenu,project);contentLoading("Das Projekt wird gerade geladen.");int started=generation;
        navigationRead(()->{try{
            JSONObject detail=api().request("GET",projectPath(project),null);
            ui(()->{if(generation==started)render.accept(detail);});
        }catch(Exception failure){ui(()->{if(generation==started){
            loading(false);toast("Projekt konnte nicht geladen werden.");
            button("Erneut versuchen",()->loadProjectDetail(project,render));
        }});}});
    }
    private void returnToProjectMenu(){
        showSection();frame.post(this::openFlyout);
    }
    private EditText projectField(String caption,String hint,String value){
        return projectField(page,caption,hint,value);
    }
    private EditText projectField(LinearLayout content,String caption,String hint,String value){
        TextView title=label(this,caption,14,TEXT);content.addView(title);
        EditText edit=input(content,hint,value,InputType.TYPE_CLASS_TEXT);edit.setSingleLine(true);
        edit.setId(View.generateViewId());title.setLabelFor(edit.getId());
        ((LinearLayout.LayoutParams)edit.getLayoutParams()).bottomMargin=dp(14);
        return edit;
    }
    void projectEditor(JSONObject project){
        if(project==null){projectAddChoice();return;}
        if(project!=null&&project.optBoolean("_metadata")){
            loadProjectDetail(project,this::projectEditor);return;
        }
        boolean create=project==null;
        String path=create?"/v1/projects":projectPath(project), draftKey;
        try{draftKey=api().base+path;}catch(Exception e){toast("Bitte zuerst anmelden.");return;}
        screen(create?"Neues Projekt":"Projekteinstellungen",this::returnToProjectMenu,project);
        List<String> draft=projectDrafts.getOrDefault(draftKey,create?Arrays.asList("","","factory:managed","main"):
            Arrays.asList(project.optString("name"),project.optString("key"),project.optString("repository"),project.optString("base_branch")));
        EditText name=projectField("Projektname","Name des Projekts",draft.get(0));
        EditText key=projectField(create?"Kürzel (optional)":"Kürzel","z. B. PROJ",draft.get(1));
        EditText repository=projectField("Repository","factory:managed",draft.get(2));
        EditText branch=projectField("Basisbranch","main",draft.get(3));
        saveProjectDraft=()->projectDrafts.put(draftKey,Arrays.asList(name.getText().toString(),key.getText().toString(),
            repository.getText().toString(),branch.getText().toString()));
        LinearLayout footer=new LinearLayout(this);footer.setGravity(Gravity.END);
        footer.setPadding(dp(14),dp(6),dp(14),dp(6));footer.setBackgroundColor(SHELL);
        int footerIndex=surface.indexOfChild(pageBody)+1;
        surface.addView(footer,footerIndex);
        View line=new View(this);line.setBackgroundColor(LINE);
        surface.addView(line,footerIndex,new LinearLayout.LayoutParams(-1,dp(1)));
        Button save=FactoryStyle.button(this,"Speichern",true);footer.addView(save);
        save.setOnClickListener(v->{
            String title=name.getText().toString().trim(), prefix=key.getText().toString().trim().toUpperCase(Locale.ROOT);
            String repo=repository.getText().toString().trim(), base=branch.getText().toString().trim();
            if(title.isEmpty()){name.setError("Projektname fehlt.");return;}
            if(!prefix.isEmpty() && !prefix.matches("[A-Z][A-Z0-9]{0,9}")){key.setError("1–10 Buchstaben oder Ziffern, beginnend mit einem Buchstaben.");return;}
            if(repo.isEmpty()){repository.setError("Repository fehlt.");return;}
            if(base.isEmpty()){branch.setError("Basisbranch fehlt.");return;}
            try{
                JSONObject body=new JSONObject().put("request_id",UUID.randomUUID().toString()).put("name",title)
                    .put("repository",repo).put("base_branch",base);
                if(!prefix.isEmpty())body.put("key",prefix);
                if(!create)body.put("expected_revision",project.getLong("revision"));
                write(create?"POST":"PATCH",path,body);
            }catch(Exception e){toast("Projekt konnte nicht gespeichert werden.");}
        });
        if(!create)button("Werte und Secrets",()->projectValues(project));
    }

    private void projectAddChoice(){
        screen("Projekt hinzufügen",this::returnToProjectMenu,null);
        LinearLayout choices=new LinearLayout(this);choices.setOrientation(LinearLayout.HORIZONTAL);
        page.addView(choices,new LinearLayout.LayoutParams(-1,-2));
        Button create=FactoryStyle.button(this,"Neues Projekt",false);
        projectChoiceIcon(create,R.drawable.ic_plus);
        LinearLayout.LayoutParams createLayout=new LinearLayout.LayoutParams(0,0,1);createLayout.rightMargin=dp(16);
        choices.addView(create,createLayout);
        create.setOnClickListener(v->projectCreateWizard(false));
        Button importFolder=FactoryStyle.button(this,"Lokalen Ordner importieren",false);
        Button[] tiles={create,importFolder};
        int[] icons={R.drawable.ic_plus,R.drawable.ic_folder_simple};
        for(int i=0;i<tiles.length;i++){
            tiles[i].setGravity(Gravity.CENTER);
            android.graphics.drawable.Drawable icon=getDrawable(icons[i]).mutate();
            icon.setTint(BLUE);icon.setBounds(0,0,dp(32),dp(32));
            tiles[i].setCompoundDrawables(null,icon,null,null);
            tiles[i].setCompoundDrawablePadding(dp(16));
        }
        projectChoiceIcon(importFolder,R.drawable.ic_folder_simple);
        choices.addView(importFolder,new LinearLayout.LayoutParams(0,0,1));
        choices.addOnLayoutChangeListener((view,left,top,right,bottom,oldLeft,oldTop,oldRight,oldBottom)->{
            int side=Math.max(0,(right-left-dp(16))/2);
            for(Button tile:new Button[]{create,importFolder}){
                if(tile.getLayoutParams().height!=side){tile.getLayoutParams().height=side;tile.requestLayout();}
            }
        });
        actionAvailability(importFolder,"Ein lokaler Ordnerimport benötigt Git und den lokalen Sync der Desktop-GUI.","Lokalen Ordner importieren");
    }

    private void projectChoiceIcon(Button button,int resource){
        android.graphics.drawable.Drawable icon=getDrawable(resource).mutate();
        icon.setTint(TEXT);
        icon.setBounds(0,0,dp(36),dp(36));
        button.setCompoundDrawables(null,icon,null,null);
        button.setCompoundDrawablePadding(dp(16));
        button.setGravity(Gravity.CENTER);
    }

    private void projectCreateWizard(boolean second){
        final String server;
        try{server=api().base;}catch(Exception failure){toast("Bitte zuerst anmelden.");return;}
        if(projectCreateDraft==null||!server.equals(projectCreateServer)){
            projectCreateDraft=new JSONObject();projectCreateServer=server;
        }
        final JSONObject draft=projectCreateDraft;
        screen("Neues Projekt",second?()->projectCreateWizard(false):this::projectAddChoice,null);
        if(!second){
            EditText name=projectField("Name","Name des Projekts",draft.optString("name"));
            EditText key=projectField("Projektkürzel","Leer lassen für ein automatisches Kürzel",draft.optString("key"));
            saveProjectDraft=()->{try{
                draft.put("name",name.getText().toString()).put("key",key.getText().toString());
            }catch(JSONException failure){toast("Projektentwurf konnte nicht gespeichert werden.");}};
            text("Projektlogo (optional)");
            android.graphics.Bitmap logo=projectLogo(draft);
            if(logo!=null){
                ImageView preview=new ImageView(this);preview.setImageBitmap(logo);
                preview.setContentDescription("Projektlogo");
                page.addView(preview,new LinearLayout.LayoutParams(dp(64),dp(64)));
            }
            button(logo==null?"Bild auswählen …":"Bild ersetzen …",()->{
                saveProjectDraft.run();
                projectLogoPicker=uri->{
                    loading("Projektlogo wird geladen …");
                    worker.execute(()->{
                        try{
                            JSONObject image=readProjectLogo(uri);
                            ui(()->{
                                loading(false);
                                if(projectCreateDraft!=draft||!server.equals(projectCreateServer))return;
                                try{draft.put("logo",image);projectCreateWizard(false);}
                                catch(JSONException failure){toast("Projektlogo konnte nicht gespeichert werden.");}
                            });
                        }catch(Exception failure){ui(()->{loading(false);toast("Projektbild konnte nicht geladen werden. Bitte ein PNG, JPEG, WebP oder GIF bis 16 MiB wählen.");});}
                    });
                };
                launchDocument(new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("image/*")
                    .addCategory(Intent.CATEGORY_OPENABLE),16);
            });
            if(logo!=null)button("Projektlogo entfernen",()->{draft.remove("logo");projectCreateWizard(false);});
            text("PNG, JPEG, WebP oder GIF · wird mittig quadratisch zugeschnitten.");
            projectCreateFooter("Weiter",()->{
                String title=name.getText().toString().trim(), prefix=key.getText().toString().trim().toUpperCase(Locale.ROOT);
                if(title.isEmpty()){name.setError("Projektname fehlt.");return;}
                if(!prefix.isEmpty()&&!prefix.matches("[A-Z][A-Z0-9]{0,9}")){
                    key.setError("1–10 Buchstaben oder Ziffern, beginnend mit einem Buchstaben.");return;
                }
                saveProjectDraft.run();projectCreateWizard(true);
            },null);
        }else{
            text("Möchtest du eine lokale Kopie anlegen?");
            text("Runner arbeiten für die Factory in eigenen Arbeitsverzeichnissen. Diese sind nicht für den direkten Zugriff durch Nutzer gedacht.");
            text("Wenn du selbst direkt am Projekt arbeiten möchtest, brauchst du eine lokale Kopie. Sie wird automatisch synchronisiert; deine lokalen Commits werden automatisch in die Factory übernommen.");
            text("Lokale Git-Kopien werden in der Desktop-GUI angelegt und synchronisiert. Die Android-App hat keinen lokalen Git-Sync. Du kannst das Projekt jetzt ohne lokale Kopie anlegen und sie später am Desktop hinzufügen.");
            projectCreateFooter("Projekt anlegen",()->{
                try{
                    JSONObject body=new JSONObject().put("request_id",UUID.randomUUID().toString())
                        .put("name",draft.optString("name").trim()).put("repository","factory:managed")
                        .put("base_branch","main");
                    String key=draft.optString("key").trim().toUpperCase(Locale.ROOT);
                    if(!key.isEmpty())body.put("key",key);
                    if(draft.has("logo"))body.put("logo",draft.getJSONObject("logo"));
                    draft.put("_request_id",body.getString("request_id"));
                    write("POST","/v1/projects",body);
                }catch(Exception failure){toast("Projekt konnte nicht gespeichert werden.");}
            },()->projectCreateWizard(false));
        }
    }

    private void projectCreateFooter(String caption,Runnable next,Runnable back){
        LinearLayout footer=new LinearLayout(this);footer.setGravity(Gravity.END);
        footer.setPadding(dp(14),dp(12),dp(14),dp(12));footer.setBackgroundColor(SHELL);
        int index=surface.indexOfChild(pageBody)+1;
        View line=new View(this);line.setBackgroundColor(LINE);
        surface.addView(line,index,new LinearLayout.LayoutParams(-1,dp(1)));
        surface.addView(footer,index+1);
        if(back!=null){Button previous=FactoryStyle.button(this,"Zurück",false);footer.addView(previous);previous.setOnClickListener(v->back.run());}
        Button action=FactoryStyle.button(this,caption,true);footer.addView(action);action.setOnClickListener(v->next.run());
    }

    private JSONObject readProjectLogo(android.net.Uri uri)throws Exception{
        java.io.ByteArrayOutputStream source=new java.io.ByteArrayOutputStream();
        try(java.io.InputStream input=getContentResolver().openInputStream(uri)){
            if(input==null)throw new java.io.IOException("No image stream");
            byte[] buffer=new byte[8192];int count;
            while((count=input.read(buffer))!=-1){
                if(source.size()+count>16*1024*1024)throw new java.io.IOException("Image exceeds 16 MiB");
                source.write(buffer,0,count);
            }
        }
        byte[] bytes=source.toByteArray();
        android.graphics.BitmapFactory.Options options=new android.graphics.BitmapFactory.Options();
        options.inJustDecodeBounds=true;android.graphics.BitmapFactory.decodeByteArray(bytes,0,bytes.length,options);
        if(options.outWidth<=0||options.outHeight<=0||!Arrays.asList("image/png","image/jpeg","image/webp","image/gif").contains(options.outMimeType))
            throw new java.io.IOException("Unsupported image");
        options.inSampleSize=1;
        while(Math.max(options.outWidth,options.outHeight)/options.inSampleSize>512)options.inSampleSize*=2;
        options.inJustDecodeBounds=false;
        android.graphics.Bitmap decoded=android.graphics.BitmapFactory.decodeByteArray(bytes,0,bytes.length,options);
        if(decoded==null)throw new java.io.IOException("Invalid image");
        android.graphics.Bitmap normalized=android.graphics.Bitmap.createBitmap(128,128,android.graphics.Bitmap.Config.ARGB_8888);
        android.graphics.Canvas canvas=new android.graphics.Canvas(normalized);
        int side=Math.min(decoded.getWidth(),decoded.getHeight());
        int left=(decoded.getWidth()-side)/2,top=(decoded.getHeight()-side)/2;
        canvas.drawBitmap(decoded,new android.graphics.Rect(left,top,left+side,top+side),
            new android.graphics.Rect(0,0,128,128),new android.graphics.Paint(android.graphics.Paint.FILTER_BITMAP_FLAG));
        java.io.ByteArrayOutputStream png=new java.io.ByteArrayOutputStream();
        normalized.compress(android.graphics.Bitmap.CompressFormat.PNG,100,png);
        decoded.recycle();normalized.recycle();
        return new JSONObject().put("png_base64",Base64.encodeToString(png.toByteArray(),Base64.NO_WRAP));
    }

    private void projectValues(JSONObject project){
        screen("Werte und Secrets",()->projectEditor(project),project);
        final int opened=generation;
        final String path=projectPath(project)+"/values";
        TextView loading=label(this,"Werte und Secrets werden geladen …",14,MUTED);
        page.addView(loading);
        contentLoading("Werte und Secrets werden gerade geladen.");
        navigationRead(()->{try{
            JSONObject data=api().request("GET",path,null);
            ui(()->{if(generation!=opened)return;
                loading(false);page.removeView(loading);
                for(String kind:new String[]{"value","secret"}){
                    LinearLayout heading=new LinearLayout(this);heading.setGravity(Gravity.CENTER_VERTICAL);page.addView(heading);
                    TextView title=label(this,"secret".equals(kind)?"Secrets":"Werte",16,TEXT);
                    title.setTypeface(null,android.graphics.Typeface.BOLD);
                    heading.addView(title,new LinearLayout.LayoutParams(0,-2,1));
                    iconButton(heading,R.drawable.ic_plus,"Hinzufügen",()->valueEditor(project,data,null,kind));
                    valueTableHeader();
                    for(JSONObject entry:records(data.optJSONArray("entries"))){
                        if(!kind.equals(entry.optString("kind")))continue;
                        String key=entry.optString("key");
                        LinearLayout row=valueTableRow(key,"secret".equals(kind)?"Gespeichert (verdeckt)":entry.optString("value"),entry.optString("description"),false);
                        if(entry.optBoolean("shadows_factory"))FactoryStyle.infoTooltip(row.getChildAt(0),
                            new InfoTooltip(key,"").section("Gültigkeit","Überschreibt Factory-Eintrag"));
                        LinearLayout actions=(LinearLayout)row.getChildAt(3);
                        iconButton(actions,R.drawable.ic_pencil_simple,"Bearbeiten",()->valueEditor(project,data,entry,kind));
                        iconButton(actions,R.drawable.ic_trash,"Löschen",()->valueDelete(project,path,key));
                        divider(page);
                    }
                }
            });
        }catch(Exception failure){ui(()->{if(generation==opened){
            loading(false);loading.setText(R.string.values_load_failed);
            button("Neu laden",()->projectValues(project));
        }});}});
    }

    private void valueTableHeader(){valueTableRow("Key","Wert","Beschreibung",true);}

    private LinearLayout valueTableRow(String key,String value,String description,boolean heading){
        LinearLayout row=new LinearLayout(this);row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(dp(8),dp(4),dp(8),dp(4));page.addView(row,new LinearLayout.LayoutParams(-1,-2));
        if(heading)row.setBackgroundColor(INPUT);
        for(String word:new String[]{key,value,description}){
            TextView cell=label(this,word.replace('\n',' ').replace('\r',' '),heading?13:14,TEXT);
            cell.setSingleLine(true);cell.setEllipsize(android.text.TextUtils.TruncateAt.END);
            cell.setGravity(Gravity.CENTER_VERTICAL);cell.setTooltipText(word);
            if(heading)cell.setTypeface(null,android.graphics.Typeface.BOLD);
            cell.setPadding(0,0,dp(8),0);
            row.addView(cell,new LinearLayout.LayoutParams(0,-2,1));
        }
        LinearLayout actions=new LinearLayout(this);actions.setGravity(Gravity.CENTER_VERTICAL|Gravity.END);
        row.addView(actions,new LinearLayout.LayoutParams(dp(96),heading?dp(32):-2));
        return row;
    }

    private void valueEditor(JSONObject project,JSONObject data,JSONObject entry,String kind){
        boolean secret="secret".equals(kind), create=entry==null;
        final int opened=generation;
        LinearLayout content=valueDialogContent();
        String old=create?"":entry.optString("key");
        EditText key=projectField(content,"Key","DEPLOY_URL",old);
        EditText description=projectField(content,"Beschreibung","Verwendungszweck",create?"":entry.optString("description"));
        CheckBox replace=new CheckBox(this);
        if(secret&&!create){replace.setText(R.string.secret_replace);content.addView(replace);}
        TextView caption=label(this,secret?"Secret":"Wert",14,TEXT);content.addView(caption);
        // Keep this field out of saved instance state and the Android autofill system.
        EditText value=input(content,"",secret||create?"":entry.optString("value"),InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_FLAG_MULTI_LINE
            |(secret?InputType.TYPE_TEXT_VARIATION_PASSWORD|InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS:0));
        value.setId(View.generateViewId());caption.setLabelFor(value.getId());value.setSaveEnabled(false);
        value.setMinLines(2);
        if(secret){
            value.setTransformationMethod(android.text.method.PasswordTransformationMethod.getInstance());
            value.setImeOptions(value.getImeOptions()|android.view.inputmethod.EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING);
            value.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
        }
        if(secret&&!create){
            value.setVisibility(View.GONE);caption.setVisibility(View.GONE);
            replace.setOnCheckedChangeListener((box,checked)->{
                value.setVisibility(checked?View.VISIBLE:View.GONE);caption.setVisibility(checked?View.VISIBLE:View.GONE);
                if(!checked)value.setText("");
            });
        }
        JSONObject grants=entry==null?null:entry.optJSONObject("grants");
        List<CheckBox> agents=valueGrants(content,"Agenten",data.optJSONArray("agents"),grants==null?null:grants.optJSONArray("agents"),true);
        List<CheckBox> workflows=valueGrants(content,"Workflows",data.optJSONArray("workflows"),grants==null?null:grants.optJSONArray("workflows"),false);
        AlertDialog dialog=showValueDialog((secret?"Secret":"Wert")+(create?" hinzufügen":" bearbeiten"),"Speichern",content);
        Button save=dialog.getButton(AlertDialog.BUTTON_POSITIVE);
        save.setOnClickListener(v->{
            String name=key.getText().toString();
            if(!name.matches("[A-Z][A-Z0-9_]{0,63}")){key.setError("Mit A–Z beginnen; nur Großbuchstaben, Ziffern und _ (max. 64 Zeichen).");return;}
            if(description.getText().toString().trim().isEmpty()){description.setError("Beschreibung fehlt.");return;}
            boolean send=!secret||create||replace.isChecked();
            if(secret&&send&&value.length()==0){value.setError("Secret fehlt.");return;}
            try{
                JSONObject body=new JSONObject().put("key",name).put("kind",kind).put("description",description.getText().toString())
                    .put("grants",new JSONObject().put("agents",checkedValueGrants(agents)).put("workflows",checkedValueGrants(workflows)));
                if(send)body.put("value",value.getText().toString());
                 valueMutation(project,create?"POST":"PUT",projectPath(project)+"/values"+(create?"":"/"+old),body,opened,dialog,content);
            }catch(JSONException failure){toast("Eintrag konnte nicht gespeichert werden.");}
        });
    }

    private LinearLayout valueDialogContent(){
        LinearLayout content=new LinearLayout(this);content.setOrientation(LinearLayout.VERTICAL);
        content.setPadding(dp(24),dp(8),dp(24),dp(8));
        return content;
    }

    private AlertDialog showValueDialog(String title,String action,LinearLayout content){
        ScrollView scroll=new ScrollView(this);scroll.addView(content);
        AlertDialog dialog=new AlertDialog.Builder(this).setTitle(title).setView(scroll)
            .setNegativeButton("Abbrechen",null).setPositiveButton(action,null).setCancelable(false).create();
        dialog.show();
        if(dialog.getWindow()!=null){
            dialog.getWindow().setLayout(Math.min(dp(560),getResources().getDisplayMetrics().widthPixels-dp(32)),-2);
            androidx.core.view.WindowCompat.setDecorFitsSystemWindows(dialog.getWindow(),false);
            dialog.getWindow().setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_NOTHING);
            applyWindowInsets(dialog.getWindow().getDecorView());
        }
        return dialog;
    }

    private void valueDelete(JSONObject project,String path,String key){
        final int opened=generation;
        LinearLayout content=valueDialogContent();content.addView(label(this,key,15,TEXT));
        AlertDialog dialog=showValueDialog("Eintrag wirklich löschen?","Löschen",content);
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(v->
            valueMutation(project,"DELETE",path+"/"+key,null,opened,dialog,content));
    }

    private List<CheckBox> valueGrants(LinearLayout content,String title,JSONArray options,JSONArray active,boolean agents){
        sectionLabel(content,title);
        Set<String> selected=new HashSet<>();
        if(active!=null)for(int i=0;i<active.length();i++)selected.add(active.optString(i));
        List<CheckBox> boxes=new ArrayList<>();
        Map<String,List<String>> choices=new java.util.LinkedHashMap<>();
        if(options!=null)for(int i=0;i<options.length();i++){
            String option=options.optString(i);
            String name=agents?IntentFlow.valueAgentName(option):option;
            choices.computeIfAbsent(name,key->new ArrayList<>()).add(option);
        }
        for(var choice:choices.entrySet()){
            CheckBox box=new CheckBox(this);
            box.setText(choice.getKey());box.setTag(choice.getValue());
            box.setChecked(choice.getValue().stream().anyMatch(selected::contains));
            if(box.isChecked())box.setTag(choice.getValue().stream().filter(selected::contains)
                .collect(java.util.stream.Collectors.toList()));
            box.setOnCheckedChangeListener((button,checked)->box.setTag(choice.getValue()));
             content.addView(box);boxes.add(box);
        }
        return boxes;
    }

    private static JSONArray checkedValueGrants(List<CheckBox> boxes){
        JSONArray out=new JSONArray();
        for(CheckBox box:boxes)if(box.isChecked())
            for(Object role:(List<?>)box.getTag())out.put(role.toString());
        return out;
    }

    private void valueMutation(JSONObject project,String method,String path,JSONObject body,int opened,AlertDialog dialog,LinearLayout content){
        final Api client;
        try{client=api();}catch(Exception failure){if(body!=null)body.remove("value");toast("Keine Verbindung zur Factory.");return;}
        Button action=dialog.getButton(AlertDialog.BUTTON_POSITIVE), cancel=dialog.getButton(AlertDialog.BUTTON_NEGATIVE);
        action.setEnabled(false);cancel.setEnabled(false);
        for(int i=0;i<content.getChildCount();i++)content.getChildAt(i).setEnabled(false);
        // Direct request: do not send secret-bearing bodies through write()/Vault.
        background(()->{try{
            client.request(method,path,body);
             ui(()->{dialog.dismiss();if(generation==opened)projectValues(project);});
         }catch(Api.HttpFailure failure){ui(()->{
             action.setEnabled(true);cancel.setEnabled(true);
             for(int i=0;i<content.getChildCount();i++)content.getChildAt(i).setEnabled(true);
             if(generation==opened)toast(failure.getMessage());
         });}catch(Exception failure){ui(()->{
             cancel.setText(R.string.reload_list);cancel.setEnabled(true);
             cancel.setOnClickListener(v->{dialog.dismiss();if(generation==opened)projectValues(project);});
             content.addView(label(this,"Verbindung beim Speichern unterbrochen. Liste neu laden und Eintrag prüfen.",14,TEXT),0);
         });}finally{if(body!=null)body.remove("value");}});
    }
    android.app.Dialog confirmProjectDeletion(JSONObject project){
        String name=project.optString("name");
        LinearLayout content=new LinearLayout(this);content.setOrientation(LinearLayout.VERTICAL);
        content.setPadding(0,dp(8),0,dp(8));
        content.addView(label(this,"„"+name+"“ aus der Factory entfernen? Repository-Dateien und Historie bleiben erhalten. Laufende oder eingereihte Aufträge verhindern das Löschen.",14,TEXT));
        EditText confirmation=new EditText(this);FactoryStyle.input(confirmation,"Vollständiger Projektname");
        confirmation.setContentDescription("Vollständiger Projektname");confirmation.setSingleLine(true);
        LinearLayout.LayoutParams field=new LinearLayout.LayoutParams(-1,-2);field.topMargin=dp(12);content.addView(confirmation,field);
        ScrollView scroll=new ScrollView(this);scroll.addView(content);
        android.app.Dialog dialog=new android.app.Dialog(this){
            private final GestureDetector help=FactoryStyle.disabledTooltips(getContext(),()->getWindow().getDecorView());
            @Override public boolean dispatchTouchEvent(MotionEvent event){
                help.onTouchEvent(event);
                return super.dispatchTouchEvent(event);
            }
        };
        dialog.requestWindowFeature(android.view.Window.FEATURE_NO_TITLE);
        LinearLayout panel=new LinearLayout(this);panel.setOrientation(LinearLayout.VERTICAL);
        panel.setPadding(dp(16),dp(12),dp(16),dp(12));panel.setBackground(fill(this,SHELL,8));
        panel.setFocusableInTouchMode(true);
        LinearLayout heading=new LinearLayout(this);heading.setGravity(Gravity.CENTER_VERTICAL);
        panel.addView(heading,new LinearLayout.LayoutParams(-1,-2));
        iconButton(heading,R.drawable.ic_arrow_left,"Zurück",dialog::dismiss);
        heading.addView(label(this,"Projekt löschen",20,TEXT),new LinearLayout.LayoutParams(0,-2,1));
        panel.addView(scroll,new LinearLayout.LayoutParams(-1,-2,1));
        LinearLayout actions=new LinearLayout(this);actions.setGravity(Gravity.END);
        panel.addView(actions,new LinearLayout.LayoutParams(-1,-2));
        Button cancel=FactoryStyle.button(this,"Abbrechen",false);
        Button delete=FactoryStyle.button(this,"Löschen",true);delete.setId(android.R.id.button1);
        actions.addView(cancel);actions.addView(delete);
        cancel.setOnClickListener(v->dialog.dismiss());
        dialog.setContentView(panel);
        dialog.getWindow().setBackgroundDrawableResource(android.R.color.transparent);
        panel.requestFocus();
        dialog.show();
        int viewport=getWindow().getDecorView().getWidth();
        if(viewport==0)viewport=getResources().getDisplayMetrics().widthPixels;
        dialog.getWindow().setLayout(Math.min(dp(488),Math.max(dp(1),viewport-dp(32))),
            ViewGroup.LayoutParams.WRAP_CONTENT);
        String confirmationRequired="Gib zur Bestätigung den vollständigen Projektnamen ein.";
        actionAvailability(delete,confirmationRequired,null);
        confirmation.addTextChangedListener(new android.text.TextWatcher(){
            @Override public void beforeTextChanged(CharSequence s,int start,int count,int after){}
            @Override public void onTextChanged(CharSequence s,int start,int before,int count){actionAvailability(delete,name.contentEquals(s)?null:confirmationRequired,null);}
            @Override public void afterTextChanged(android.text.Editable s){}
        });
        delete.setOnClickListener(v->{
            try{
                write("DELETE",projectPath(project),new JSONObject().put("request_id",UUID.randomUUID().toString())
                    .put("expected_revision",project.getLong("revision")).put("confirm_name",confirmation.getText().toString()));
                dialog.dismiss();
            }catch(Exception e){toast("Projekt konnte nicht gelöscht werden.");}
        });
        return dialog;
    }
    private void toggleProjectPause(JSONObject project){
        try{
            write(projectPath(project)+"/pause",new JSONObject().put("request_id",UUID.randomUUID().toString())
                .put("expected_revision",project.getLong("revision")).put("paused",!project.optBoolean("paused")));
        }catch(Exception e){toast("Projektstatus konnte nicht geändert werden.");}
    }
    static android.graphics.Bitmap projectLogo(JSONObject project){
        JSONObject logo=project==null?null:project.optJSONObject("logo");
        if(logo==null)return null;
        String encoded=logo.optString("png_base64");
        if(encoded.isEmpty()||encoded.length()>131072)return null;
        try{
            byte[] data=Base64.decode(encoded,Base64.DEFAULT);
            android.graphics.BitmapFactory.Options size=new android.graphics.BitmapFactory.Options();
            size.inJustDecodeBounds=true;android.graphics.BitmapFactory.decodeByteArray(data,0,data.length,size);
            if(size.outWidth!=128||size.outHeight!=128||!"image/png".equals(size.outMimeType))return null;
            return android.graphics.BitmapFactory.decodeByteArray(data,0,data.length);
        }catch(IllegalArgumentException ignored){return null;}
    }
    private void dismissFlyout(){
        FrameLayout drawer=flyout;
        if(drawer==null || flyoutClosing)return;
        flyoutClosing=true;
        View panel=drawer.getChildAt(0);
        int direction=frame.getLayoutDirection()==View.LAYOUT_DIRECTION_RTL?1:-1;
        panel.animate().translationX(direction*panel.getWidth()).setDuration(180).start();
        drawer.animate().alpha(0).setDuration(180).withEndAction(()->{
            if(flyout==drawer)closeFlyout();
        }).start();
    }
    private void closeFlyout(){
        if(flyout==null)return;
        flyout.animate().cancel();
        flyout.getChildAt(0).animate().cancel();
        frame.removeView(flyout);flyout=null;connectionHeader=null;connectionHeaderSnapshot=null;releasesMenuRow=null;agentsMenuActions=null;draftIntentsMenuBadge=null;directsMenuIndicator=null;directsMenuBadge=null;syncMenuRow=null;syncIndicator=null;flyoutClosing=false;drawerBack.setEnabled(false);surface.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_AUTO);
    }
    private void sectionLabel(LinearLayout rows,String title){
        TextView label=label(this,title,12,MUTED);label.setPaddingRelative(0,dp(9),0,dp(6));rows.addView(label);
    }
    private void navigationRow(LinearLayout rows,int resource,String title,boolean selected,int count,Runnable action){
        navigationRow(rows,resource,title,selected,count,AMBER,action);
    }
    private LinearLayout navigationRow(LinearLayout rows,int resource,String title,boolean selected,int count,int countColor,Runnable action){
        LinearLayout view=new LinearLayout(this);view.setGravity(Gravity.CENTER_VERTICAL);
        view.setBackground(interactive(this,selected?SELECTED:0x00000000,4));
        view.setMinimumHeight(dp(44));view.setPaddingRelative(0,0,dp(10),0);
        View marker=new View(this);marker.setBackground(fill(this,selected?BLUE:0,2));
        view.addView(marker,new LinearLayout.LayoutParams(dp(3),dp(24)));
        ImageView symbol=icon(resource,selected?TEXT:MUTED);
        LinearLayout.LayoutParams iconParams=new LinearLayout.LayoutParams(dp(19),dp(19));iconParams.setMargins(dp(10),0,dp(10),0);view.addView(symbol,iconParams);
        TextView name=label(this,title,15,selected?TEXT:MUTED);truncate(name);
        view.addView(name,new LinearLayout.LayoutParams(0,-2,1));
        if(count>0)view.addView(pill(this,Integer.toString(count),countColor));
        view.setContentDescription(title);view.setFocusable(true);view.setSelected(selected);
        view.setOnClickListener(v->{closeFlyout();action.run();});
        addControl(rows,view,true);
        return view;
    }
    private TextView row(LinearLayout rows,String label,boolean selected,Runnable action){
        TextView view=new TextView(this);view.setText(label);view.setTextSize(16);view.setMinHeight(dp(48));
        view.setGravity(android.view.Gravity.CENTER_VERTICAL);view.setPadding(dp(12),dp(8),dp(12),dp(8));
        view.setMaxLines(2);view.setEllipsize(android.text.TextUtils.TruncateAt.END);
        android.util.TypedValue value=new android.util.TypedValue();getTheme().resolveAttribute(android.R.attr.selectableItemBackground,value,true);
        view.setForeground(getDrawable(value.resourceId));view.setFocusable(true);
        view.setTextColor(TEXT);view.setBackground(fill(this,selected?SELECTED:CELL,2));
        LinearLayout.LayoutParams params=new LinearLayout.LayoutParams(-1,-2);params.bottomMargin=dp(4);rows.addView(view,params);
        view.setOnClickListener(v->action.run());
        return view;
    }
    private void text(String value) { if(value==null||value.isEmpty())return;TextView view=label(this,value,15,TEXT);view.setTextIsSelectable(true);view.setPadding(0,dp(5),0,dp(5));page.addView(view); }
    private void addControl(LinearLayout target,View view,boolean full){
        LinearLayout.LayoutParams params=new LinearLayout.LayoutParams(full?-1:-2,-2);params.bottomMargin=dp(6);target.addView(view,params);
    }
    private void button(String label,Runnable action){button(page,label,action);}
    private void button(LinearLayout target,String label,Runnable action){
        button(target,label,action,false);
    }
    private void button(LinearLayout target,String label,Runnable action,boolean running){
        boolean primary=Arrays.asList("Neuer Prompt","Senden","Antwort senden","Einmal erlauben").contains(label);
        Button button=FactoryStyle.button(this,label,primary);button.setOnClickListener(v->action.run());addControl(target,button,false);
        if(running)OpenCodeRowActivity.set(button,true);
    }
    private EditText input(String hint,String value,int type){
        return input(page,hint,value,type);
    }
    private EditText input(LinearLayout target,String hint,String value,int type){
        EditText edit=new EditText(this);edit.setContentDescription(hint);edit.setInputType(type);edit.setText(value);
        FactoryStyle.input(edit,hint);addControl(target,edit,true);return edit;
    }
    private void loading(boolean active){
        if(loading!=null){loading.dismiss();loading=null;}
        if(!active)return;
        loading=new PageLoadingOverlay(frame,surface,screenHeader,headerBack);
    }
    private void cancelNavigationLoad(){
        if(navigationLoad!=null){navigationLoad.cancel(navigationWorker);navigationLoad=null;}
    }
    private void navigationRead(Work read){
        cancelNavigationLoad();
        NavigationLoad load=new NavigationLoad();navigationLoad=load;
        int started=generation;
        load.start(navigationWorker,()->{
            try{read.run();}
            catch(Exception failure){if(!load.cancelled())ui(()->{if(generation==started)message(failure.getMessage());});}
            finally{ui(()->{if(navigationLoad==load)navigationLoad=null;});}
        });
    }
    void loading(String reason){
        loading(true);
        actionAvailability(loading,reason,null);
    }
    private void contentLoading(String reason){
        if(loading!=null)loading.dismiss();
        ContentSkeleton.Kind kind=switch(screenTitle){
            case "Intents"->ContentSkeleton.Kind.INTENTS;
            case "Chats"->ContentSkeleton.Kind.CHATS;
            case "Overview","Projektaktivität"->ContentSkeleton.Kind.OVERVIEW;
            case "Infrastructure"->ContentSkeleton.Kind.INFRASTRUCTURE;
            case "Projekteinstellungen"->ContentSkeleton.Kind.FORM;
            case "OpenCode","Intent"->ContentSkeleton.Kind.HISTORY;
            default->ContentSkeleton.Kind.ROWS;
        };
        loading=new PageLoadingOverlay(frame,surface,screenHeader,headerBack,kind);
        actionAvailability(loading,reason,null);
    }
    private void message(String value) { loading(false);if(value==null||!value.isEmpty())toast(value==null?"Verbindung fehlgeschlagen.":value); }
    private void toast(String value) {
        if(value==null||value.isEmpty())return;
        ui(()->{
            recordGuiLog(componentLog,value);
            Toast.makeText(this,value,Toast.LENGTH_LONG).show();
        });
    }
    private interface Work { void run() throws Exception; }
    private void background(Work work) { int started=generation;worker.execute(()->{try {work.run();} catch(Exception e) {ui(()->{if(generation==started)message(e.getMessage());});}}); }
    private void ui(Runnable action) {
        Runnable delivery=NavigationLoad.delivery(action);
        runOnUiThread(()->{if(!isDestroyed())delivery.run();});
    }
    private synchronized Api api() throws Exception {
        JSONObject c=vault.get("credentials");if(c==null)throw new Exception("Bitte anmelden");
        String base=c.getString("base"),token=c.getString("token");
        if(activeApi==null||!base.equals(activeApiBase)||!token.equals(activeApiToken)){
            activeApiBase=base;activeApiToken=token;
            ComponentLog log=componentLog;
            activeApi=new Api(base,token,line->ui(()->recordGuiLog(log,line)));
        }
        return activeApi;
    }
    private void recordGuiLog(ComponentLog log,String line){
        if(componentLog!=log)return;
        log.gui(line);
        if(logView!=null)logView.show(log,online,logLoading);
    }
    private JSONArray array(String key) { return snapshot == null ? new JSONArray() : snapshot.optJSONArray(key) == null ? new JSONArray() : snapshot.optJSONArray(key); }
    private JSONObject find(String key,String id) { JSONArray values=array(key); for(int i=0;i<values.length();i++){JSONObject v=values.optJSONObject(i);if(v!=null && v.optString("id").equals(id))return v;} return null; }
    private void onboarding(String previousEndpoint){
        // Android cannot host the native Factory services. Keep that limitation
        // explicit rather than offering a start action that cannot succeed.
        resetSignInState();
        screen("Willkommen bei YoloForge");
        text("Wie möchtest du deine Factory nutzen?");
        LinearLayout choices=new LinearLayout(this);
        choices.setOrientation(getResources().getConfiguration().screenWidthDp>=600?LinearLayout.HORIZONTAL:LinearLayout.VERTICAL);
        addControl(page,choices,true);
        onboardingTile(choices,"local-factory.png","Lokale Factory starten",
            "Lokale Factories laufen auf einem Desktop-Rechner. Starte dort YoloForge und verbinde dich anschließend hier.",null);
        onboardingTile(choices,"connect-factory.png","Mit laufender Factory verbinden",
            "Adresse und Zugangsschlüssel einer bestehenden Factory eingeben.",()->login(previousEndpoint));
    }
    private void onboardingTile(LinearLayout parent,String artwork,String title,String description,Runnable action){
        LinearLayout tile=column();
        tile.setPadding(dp(16),dp(16),dp(16),dp(16));
        tile.setBackgroundColor(INPUT);
        boolean horizontal=parent.getOrientation()==LinearLayout.HORIZONTAL;
        LinearLayout.LayoutParams params=new LinearLayout.LayoutParams(horizontal?0:-1,-2,horizontal?1:0);
        params.setMargins(dp(4),dp(6),dp(4),dp(6));
        parent.addView(tile,params);
        ImageView image=factoryArtwork(artwork);
        tile.addView(image,new LinearLayout.LayoutParams(-1,dp(150)));
        TextView heading=label(this,title,18,TEXT);
        heading.setTypeface(android.graphics.Typeface.DEFAULT_BOLD);
        tile.addView(heading);
        tile.addView(label(this,description,14,MUTED));
        if(action!=null){
            tile.setFocusable(true);tile.setClickable(true);
            tile.setContentDescription(title+". "+description);
            tile.setOnClickListener(v->action.run());
        }
    }
    private ImageView factoryArtwork(String artwork){
        ImageView image=new ImageView(this);
        image.setScaleType(ImageView.ScaleType.FIT_CENTER);
        image.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        try(var stream=getAssets().open("onboarding/"+artwork)){
            image.setImageDrawable(android.graphics.drawable.Drawable.createFromStream(stream,artwork));
        }catch(java.io.IOException failure){android.util.Log.w("YoloForge","Factory artwork could not be loaded",failure);}
        return image;
    }
    private void login(){login("");}
    private void resetSignInState() {
        providerUsageRows=new JSONArray();providerUsageLoading=false;providerUsageError=null;providerUsagePolled=0;providerUsageRequest++;
        stopSnapshotEvents();
        synchronized(this){activeApi=null;activeApiBase=null;activeApiToken=null;}
        connectionWatch++;
        connectionHandler.removeCallbacks(connectionProbe);
        if(foreground)connectionHandler.postDelayed(connectionProbe,10000);
        infrastructureObservations.clear();
        componentLog=new ComponentLog(componentLog);
        online=false;connecting=false;wasConnected=false;lastConnectionFailure=null;
        logExportState.pending=null;
    }
    private void login(String previousEndpoint) {
        resetSignInState();
        screen("Anmeldung",()->onboarding(previousEndpoint),null);
        page.addView(factoryArtwork("connect-factory.png"),new LinearLayout.LayoutParams(-1,dp(96)));
        EditText endpoint=input("Factory-Adresse (HTTPS)",previousEndpoint,InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_VARIATION_URI);
        EditText key=input("Zugangsschlüssel","",InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_VARIATION_PASSWORD);
        key.setSaveEnabled(false);
        Button signIn=FactoryStyle.button(this,"Anmelden",true);addControl(page,signIn,false);
        TextView status=label(this,"",14,MUTED);addControl(page,status,true);status.setVisibility(View.GONE);
        Button cancel=FactoryStyle.button(this,"Abbrechen",false);addControl(page,cancel,false);cancel.setVisibility(View.GONE);
        signIn.setOnClickListener(v->{
            String base=endpoint.getText().toString(), secret=key.getText().toString().trim();
            if(base.trim().isEmpty()){endpoint.setError("Factory-Adresse eingeben");return;}
            if(secret.isEmpty()){key.setError("Zugangsschlüssel eingeben");return;}
            if(signInAttempt!=null)return;
            try{signInAttempt=new SignInAttempt(new Api(base,secret),secret,endpoint,key,signIn,cancel,status);}
            catch(Exception failure){endpoint.setError("Gültige Factory-Adresse eingeben.");return;}
            signInAttempt.active(true);
            signInAttempt.run();
        });
        cancel.setOnClickListener(v->{if(signInAttempt!=null){
            recordGuiLog(componentLog,"Factory-Verbindungsaufbau abgebrochen.");
            signInAttempt.finish("");
        }});
    }
    private final class SignInAttempt implements Runnable {
        final Api candidate;
        final String secret;
        final EditText endpoint,key;
        final Button signIn,cancel;
        final TextView status;
        boolean reading;
        SignInAttempt(Api candidate,String secret,EditText endpoint,EditText key,Button signIn,Button cancel,TextView status){
            this.candidate=candidate;this.secret=secret;this.endpoint=endpoint;this.key=key;this.signIn=signIn;this.cancel=cancel;this.status=status;
        }
        void active(boolean active){
            endpoint.setEnabled(!active);key.setEnabled(!active);
            actionAvailability(signIn,active?"Die Anmeldung läuft bereits.":null,null);
            cancel.setVisibility(active?View.VISIBLE:View.GONE);
        }
        void show(String text){status.setText(text);status.setVisibility(text.isEmpty()?View.GONE:View.VISIBLE);}
        void finish(String reason){
            if(signInAttempt!=this)return;
            connectionHandler.removeCallbacks(this);signInAttempt=null;active(false);show(reason);toast(reason);
        }
        void schedule(long delay){if(foreground&&!reading&&signInAttempt==this){connectionHandler.removeCallbacks(this);connectionHandler.postDelayed(this,delay);}}
        @Override public void run(){
            if(!foreground||reading||signInAttempt!=this)return;
            reading=true;show("Die Verbindung zur Factory wird aufgebaut …");
            recordGuiLog(componentLog,"Verbindung zur Factory wird aufgebaut …");
            worker.execute(()->{
                try{
                    JSONObject pending=vault.get("pending");
                    if(pending!=null&&!candidate.base.equals(pending.getString("base"))){
                        ui(()->finish("Ein ausstehender Auftrag gehört zu einer anderen Factory."));return;
                    }
                    JSONObject fresh=candidate.view(new JSONObject().put("view","metadata"));
                    ui(()->{
                        if(signInAttempt!=this)return;
                        try{
                            JSONObject previous=vault.get("credentials");
                            boolean newFactory=previous==null||!candidate.base.equals(previous.optString("base"));
                            vault.put("credentials",new JSONObject().put("base",candidate.base).put("token",secret));
                            stopService(new Intent(MainActivity.this,EventService.class));
                            finish("");
                            if(newFactory){selectProject(null);section=Section.OVERVIEW;}
                            refresh(fresh);
                        }catch(Exception failure){finish("Die Factory-Anmeldung konnte nicht gespeichert werden.");}
                    });
                }catch(Exception failure){ui(()->{
                    if(signInAttempt!=this)return;
                    reading=false;
                    recordGuiLog(componentLog,"Factory-Verbindungsaufbau fehlgeschlagen: "+connectionFailureReason(failure));
                    if(Api.retrySignIn(failure)){
                        show("Die Factory antwortet gerade nicht. Die Anmeldung wird automatisch wiederholt.");schedule(10000);
                    }else if(failure instanceof Api.HttpFailure http&&(http.status==401||http.status==403)){
                        finish("Zugang abgelehnt. Prüfe den Zugangsschlüssel.");
                    }else if(failure instanceof IntentFlow.IncompatibleServer){finish(failure.getMessage());}
                    else finish("Anmeldung fehlgeschlagen. Prüfe die Factory-Adresse und Verbindung.");
                });}
            });
        }
    }
    private void refresh() {
        if(liveConversation!=null){loading(false);liveConversation.request(true);}
        else refresh(null);
    }
    private void refresh(JSONObject verified) {
        refresh(verified,false);
    }
    private void refresh(JSONObject verified,boolean fromEvent) {
        if(frame==null)screen("Verbinden");
        if(verified==null)beginConnectionAttempt();
        if(fromEvent)eventRefreshRunning=true;
        else contentLoading("Der Factory-Stand wird gerade geladen.");
        int started=generation;
        String requestedView=viewQuery.toString();
        Work read=()->{JSONObject fresh;boolean viaInternet;String endpoint;
            try{
                Api client=api();endpoint=client.base;
                fresh=verified!=null?verified:loadSnapshot(client,new JSONObject(requestedView));
                IntentFlow.validate(fresh);
                viaInternet=FactoryRoute.internet(endpoint);
            }
            catch(Exception failure){
                android.util.Log.w("YoloForge","Factory refresh failed: "+failure.getClass().getSimpleName());
                ui(()->{
                    if(fromEvent)eventRefreshRunning=false;
                    if(generation!=started)return;
                    if(failure instanceof IntentFlow.IncompatibleServer){
                        if(connecting)setOnline(false,true,connectionFailureReason(failure));
                        loading(false);intentStateIncompatible=true;toast(failure.getMessage());return;
                    }
                    if(fromEvent){snapshotDirty=true;return;} // The health check owns connection transitions.
                    boolean rejected=failure instanceof Api.HttpFailure e&&(e.status==401||e.status==403);
                    setOnline(false,!rejected,connectionFailureReason(failure));
                    if(rejected){
                        login(activeApiBase==null?"":activeApiBase);toast("Zugang abgelehnt. Prüfe den Zugangsschlüssel.");return;
                    }
                    if(connectionView!=null){loading(false);return;}
                    if(restoreCompose&&restoreEdit==null&&projectId!=null&&snapshot!=null){restoreCompose=false;compose();}
                    else if(snapshot==null){message("");toast("Factory nicht erreichbar. Bitte Verbindung prüfen.");}
                    else showSection();
                });return;
            }
            ui(()->{
            if(fromEvent)eventRefreshRunning=false;
            if(generation!=started||!requestedView.equals(viewQuery.toString())||fromEvent&&(!foreground||loading!=null||flyout!=null||archiveImageDialog!=null)){
                if(fromEvent&&foreground&&!"Anmeldung".equals(screenTitle))markSnapshotDirty();
                return;
            }
            JSONObject previousSnapshot=snapshot;
            boolean sameOverview=overviewMotion!=null&&online&&previousSnapshot!=null
                &&Objects.equals(previousSnapshot.opt("boot_id"),fresh.opt("boot_id"))
                &&fresh.optLong("event_cursor")>=previousSnapshot.optLong("event_cursor")
                &&Objects.equals(IntentFlow.field(previousSnapshot.optJSONObject("_query"),"project"),projectId);
            IntentFlow previousFlow=new IntentFlow(previousSnapshot);
            JSONObject previousRun=openRun==null?null:previousFlow.find("commands",openRun);
            boolean following=previousRun!=null&&openRun.equals(IntentFlow.field(previousFlow.latestRun(IntentFlow.root(previousRun)),"id"));
            if(previousSnapshot==null||!Objects.equals(previousSnapshot.opt("boot_id"),fresh.opt("boot_id")))overviewText.clear();
            Set<String> previewCommands=new HashSet<>();
            for(JSONObject command:records(fresh.optJSONArray("commands")))previewCommands.add(command.optString("id"));
            overviewText.invalidate(previewCommands);
            intentStateIncompatible=false;setSnapshot(fresh);internetRoute=viaInternet;setOnline(true);
            updateSnapshotEvents(fresh,previousSnapshot);
            componentLog.observeRunners(fresh);
            showReleaseFailures(endpoint,fresh);
            if(projectId!=null && find("projects",projectId)==null)selectProject(null);
            if(projectId==null)try{
                JSONObject choice=vault.get("project-choice:"+api().base);
                if(choice!=null&&find("projects",choice.optString("id"))!=null)selectProject(choice.optString("id"));
            }catch(Exception ignored){}
            reconcileDelivery(endpoint, verified!=null);
            try{if(restoreBase!=null && !restoreBase.equals(api().base)){selectProject(null);restoreCompose=false;restoreEdit=null;archiveCommand=null;openTicket=null;openRun=null;openDirect=null;releaseDetail=null;}}catch(Exception e){return;}restoreBase=null;
            if(connectionView!=null){loading(false);loadConnectionAccess();return;}
            if(restoreEdit!=null){
                String edit=restoreEdit;restoreEdit=null;restoreCompose=false;
                JSONObject current=find("tickets",edit);
                if(current!=null&&IntentFlow.state(current)==IntentState.Draft){if(online)beginDraftEdit(current);else intentDetails(current);return;}
            }
            if(restoreCompose && projectId!=null && find("projects",projectId)!=null){restoreCompose=false;compose();return;}
            restoreCompose=false;
            if(archiveCommand!=null){archive(archiveCommand,archiveAfter,archiveRevision);return;}
            JSONObject direct=openDirect==null?null:find("directs",openDirect);
            if(direct!=null){directSession(direct);return;}
            if(releaseOutput!=null&&releaseList!=null){loading(false);return;}
            if(releaseDetail!=null&&projectId!=null){openRelease(releaseDetail,null);return;}
            JSONObject ticket=openTicket==null?null:find("tickets",openTicket);
            JSONObject run=openRun==null?null:find("commands",openRun);
            if(run!=null&&following){
                JSONObject newest=new IntentFlow(fresh).latestRun(IntentFlow.root(run));
                JSONObject spec=IntentFlow.spec(newest);
                if(spec!=null&&spec.optBoolean("manual_turn"))run=newest;
            }
            if(overviewSession&&ticket!=null){session(run==null?new IntentFlow(fresh).currentRun(ticket):run,ticket,this::overview);return;}
            if(finishedIntent(ticket)){session(run==null?new IntentFlow(fresh).currentRun(ticket):run,ticket,this::showSection);return;}
            if(run!=null){session(run,ticket,ticket==null?this::showSection:section==Section.INTENTS?this::project:()->intentDetails(ticket));return;}
            if(ticket!=null){intentDetails(ticket);return;}
            if(section==Section.OVERVIEW&&sameOverview&&overviewMotion!=null)overview(false,overviewMotion.capture());
            else showSection();
        });};
        if(fromEvent)background(read);else navigationRead(read);
    }
    private JSONObject viewQuery=new JSONObject();
    private String viewKey="";
    private String intentQuery="";
    private boolean intentStateIncompatible;
    private void reportReadFailure(Exception failure,String fallback){
        if(failure instanceof IntentFlow.IncompatibleServer)intentStateIncompatible=true;
        toast(failure instanceof IntentFlow.IncompatibleServer?failure.getMessage():fallback);
    }
    private boolean compatibleIntentSnapshot(boolean notice){
        try{IntentFlow.validate(snapshot);return !intentStateIncompatible;}
        catch(IntentFlow.IncompatibleServer failure){
            boolean first=!intentStateIncompatible;intentStateIncompatible=true;
            if(notice&&first)toast(failure.getMessage());
            return false;
        }
    }
    private JSONObject loadSnapshot(Api client)throws Exception{
        return loadSnapshot(client,new JSONObject(viewQuery.toString()),false);
    }
    private JSONObject loadSnapshot(Api client,JSONObject query)throws Exception{
        return loadSnapshot(client,query,true);
    }
    private JSONObject loadSnapshot(Api client,JSONObject query,boolean fullIntent)throws Exception{
        if(!query.has("view"))query.put("view","metadata");
        JSONObject fresh=client.view(query);
        String intent=query.optString("intent","");
        if(!intent.isEmpty()){
            JSONObject ticket=new IntentFlow(fresh).find("tickets",intent);
            JSONObject context=snapshot==null?null:snapshot.optJSONObject("_intent_context");
            JSONObject described=IntentFlow.child(context,"intent");
            boolean cached=described!=null&&ticket!=null&&intent.equals(described.optString("id"))
                &&described.optLong("revision")==ticket.optLong("revision");
            JSONObject selected=new IntentFlow(fresh).latestRun(query.optString("session"));
            if(selected==null&&snapshot!=null)selected=new IntentFlow(snapshot).latestRun(query.optString("session"));
            boolean integrator=selected!=null&&IntentFlow.RunPhase.of(selected)==IntentFlow.RunPhase.MERGER;
            JSONObject integration=IntentFlow.child(IntentFlow.child(context,"integration"),"progress");
            try{
                if(!cached)context=IntentSessionContext.read(client,intent);
                else if(integrator||integration!=null&&integration.optBoolean("working"))
                    context=IntentSessionContext.refreshIntegration(client,intent,context);
            }
            catch(InterruptedException cancelled){throw cancelled;}
            catch(Exception failure){
                android.util.Log.w("YoloForge","Intent phase history could not be refreshed",failure);
                if(!intent.equals(IntentFlow.field(described,"id")))context=null;
                else cached=true;
            }
            IntentSessionContext.apply(fresh,context,cached);
            if(fullIntent&&query.isNull("session"))fresh.put("tickets",new JSONArray().put(client.request("GET","/v1/tasks/"+intent,null)));
        }
        return fresh;
    }
    private void addNavigationScope(JSONObject query)throws org.json.JSONException{
        if(projectId!=null){
            query.put("navigation_project",projectId);
            query.put("overview_project",projectId);
        }
    }
    /** A navigation/filter change reads one page. Never accumulate a history in memory. */
    private boolean scopedView(String view,String query,String role,boolean closed,String bucket,Runnable render){
        try{
            Section previousSection=displayedSection;
            JSONObject previousQuery=snapshot==null?new JSONObject():snapshot.optJSONObject("_query");
            Runnable back=()->{
                section=previousSection;viewKey="";viewQuery=previousQuery==null?new JSONObject():previousQuery;
                intentQuery=viewQuery.optString("q");
                intentBucket=switch(viewQuery.optString("bucket")){case "draft"->1;case "archive"->2;default->0;};
                sessionArchive=viewQuery.optBoolean("closed");
                showSection();
            };
            JSONObject wanted=new JSONObject().put("view",view).put("q",query).put("role",role)
                .put("closed",closed).put("bucket",bucket).put("page_size",25);
            if(projectId!=null)wanted.put("project",projectId);
            addNavigationScope(wanted);
            String key=wanted.toString();
            if(!key.equals(viewKey)){viewKey=key;viewQuery=wanted;}
            JSONObject loaded=snapshot==null?null:snapshot.optJSONObject("_query");
            if(loaded!=null&&loaded.toString().equals(viewQuery.toString())&&compatibleIntentSnapshot(true))return true;
            boolean overview="overview".equals(view);
            String title=switch(view){
                case "tasks"->"Intents";case "sessions"->"Chats";case "metadata"->"Synchronisierung";
                case "infrastructure"->"Infrastructure";default->"Overview";
            };
            screen(title,!overview,back,find("projects",projectId));
            displayedSection=previousSection;
            pageBody.setBackground(sectionBackground.drawable(getAssets(),section.artwork));
            contentLoading("Die Ansicht wird gerade geladen.");
            int started=generation;
            JSONObject request=new JSONObject(viewQuery.toString());
            navigationRead(()->{
                try{
                    JSONObject fresh=api().view(request);
                    ui(()->{if(generation!=started||!request.toString().equals(viewQuery.toString()))return;
                        intentStateIncompatible=false;JSONObject previous=snapshot;setSnapshot(fresh);updateSnapshotEvents(fresh,previous);render.run();});
                }catch(Exception failure){ui(()->{if(generation!=started||!request.toString().equals(viewQuery.toString()))return;loading(false);
                    String fallback="Ansicht konnte nicht geladen werden. Server und App müssen aktuell sein.";
                    if(overview){
                        page.removeAllViews();
                        text(failure instanceof IntentFlow.IncompatibleServer?failure.getMessage():"Overview konnte nicht geladen werden.");
                    }
                    reportReadFailure(failure,overview?"":fallback);
                    button("Erneut versuchen",render);});}
            });
        }catch(Exception failure){toast("Ansicht konnte nicht geladen werden.");}
        return false;
    }
    private void pageNavigation(Runnable render){
        if(snapshot==null)return;
        JSONObject next=snapshot.optJSONObject("_page");
        boolean sequence=!snapshot.isNull("_sequence");
        if(viewQuery.has("before_id")||viewQuery.has("before_sequence"))button("Erste Seite",()->{
            viewQuery.remove("before_key");viewQuery.remove("before_id");viewQuery.remove("before_sequence");render.run();
        });
        if(next!=null||sequence)button("Nächste Seite",()->{
            try{
                if(next!=null){viewQuery.put("before_key",next.getLong("sort_key"));viewQuery.put("before_id",next.getString("id"));}
                else viewQuery.put("before_sequence",snapshot.getLong("_sequence"));
                render.run();
            }catch(Exception failure){toast("Seite konnte nicht geladen werden.");}
        });
    }
    private boolean selectedContext(String intent,String session,Runnable render){
        return selectedContext(intent,session,intent==null?"OpenCode":"Intent",this::showSection,render);
    }
    private boolean selectedContext(String intent,String session,String title,Runnable back,Runnable render){
        try{
            JSONObject query=intentSessionQuery(intent,session);
            JSONObject loaded=snapshot==null?null:snapshot.optJSONObject("_query");
            if(loaded!=null&&loaded.toString().equals(query.toString())&&compatibleIntentSnapshot(true))return true;
            viewQuery=query;viewKey="";
            JSONObject ticket=intent==null?null:find("tickets",intent);
            JSONObject project=ticket==null?find("projects",projectId):find("projects",ticket.optString("project_id"));
            screen(title,back,project);
            if(ticket!=null&&"Intent".equals(title))bindIntentTitle(screenHeading,ticket,true);
            contentLoading("Die Details werden gerade geladen.");
            int started=generation;
            navigationRead(()->{
                try{
                    JSONObject fresh=loadSnapshot(api(),query);
                    ui(()->{if(generation!=started)return;intentStateIncompatible=false;JSONObject previous=snapshot;setSnapshot(fresh);
                        updateSnapshotEvents(fresh,previous);render.run();});
                }catch(Exception failure){ui(()->{if(generation!=started)return;
                    loading(false);
                    reportReadFailure(failure,"Details konnten nicht geladen werden.");button("Erneut versuchen",render);});}
            });
        }catch(Exception failure){toast("Details konnten nicht geladen werden.");}
        return false;
    }
    private JSONObject intentSessionQuery(String intent,String session)throws JSONException{
        JSONObject query=new JSONObject().put("view","intent").put("page_size",25);
        addNavigationScope(query);
        return query.putOpt("intent",intent).putOpt("session",session);
    }
    private void showSection(){
        switch(section){
            case INTENTS -> project();
            case SESSIONS -> sessionList();
            case ACTIVITY -> projectAgents();
            case RELEASES -> releases();
            case SYNC -> projectSync();
            case INFRASTRUCTURE -> infrastructure();
            case LOG -> showLog();
            case OVERVIEW -> overview();
        }
    }
    private boolean showEmptyProjectPage(){
        if(snapshot==null||array("projects").length()!=0)return false;
        screen("Factory",false);
        pageBody.setBackground(sectionBackground.drawable(getAssets(),Section.OVERVIEW.artwork));
        page.setGravity(Gravity.CENTER);
        TextView empty=label(this,"Noch kein Projekt angelegt",24,MUTED);empty.setGravity(Gravity.CENTER);
        page.addView(empty,new LinearLayout.LayoutParams(-1,-2));
        return true;
    }
    private static String syncPath(String project){return "/v1/projects/"+project+"/sync-repair";}
    private boolean separateSyncStatus(){return new IntentFlow(snapshot).supports(ProjectSync.STATUS_CAPABILITY);}
    private void selectProject(String project){
        if(!Objects.equals(projectId,project)){
            overviewScrolls=null;
            overviewMotion=null;
            Arrays.fill(overviewScrollY,0);
            Arrays.fill(overviewExpanded,false);
            overviewStage=0;
        }
        projectId=project;
        syncStatus.select(projectId,IntentFlow.field(snapshot,"boot_id"));
    }
    private void setSnapshot(JSONObject fresh){
        for(JSONObject state:records(fresh.optJSONArray("prompt_deliveries"))){
            JSONObject previous=promptDelivery(state.optString("prompt_request_id"));
            if(!state.isNull("error")&&!state.optString("error").isEmpty()&&(previous==null
                ||!state.optString("operation_id").equals(previous.optString("operation_id"))
                ||!state.optString("error").equals(previous.optString("error"))))toast(state.optString("error"));
        }
        snapshot=fresh;
        syncStatus.select(projectId,IntentFlow.field(snapshot,"boot_id"));
    }
    private ProjectSync projectSyncStatus(String project){
        if(!separateSyncStatus())return new ProjectSync(snapshot,project,online);
        return ProjectSync.fromStatus(syncStatus.status(project),project,online);
    }
    private void refreshProjectSync(){
        if(!online||!separateSyncStatus())return;
        ProjectSyncCache.Read read=syncStatus.begin();
        if(read==null)return;
        boolean compare=section==Section.SYNC;
        boolean headerCopies=connectionHeader!=null;
        boolean loadCopies=(compare||headerCopies)&&new IntentFlow(snapshot).supports(ProjectSync.TARGETS_CAPABILITY);
        String cursor=headerCopies?"":syncStatus.targetCursor();
        JSONObject previousCopies=IntentFlow.child(syncStatus.status(read.scope().project()),"copies");
        background(()->{
            JSONObject response=null;
            String path="/v1/projects/"+read.scope().project();
            try{response=api().request("GET",path+"/sync-status?compare="+compare,null);}
            catch(Exception failure){android.util.Log.d("YoloForge","Project sync status unavailable",failure);}
            if(loadCopies&&response!=null){
                try{
                    JSONObject copies=api().request("GET",path+"/local-targets"+(cursor.isEmpty()?"":"?after="+cursor),null);
                    if(headerCopies){
                        JSONArray entries=copies.getJSONArray("entries");
                        String next=IntentFlow.field(copies,"next");
                        var visited=new HashSet<String>();
                        while(!next.isEmpty()&&visited.add(next)){
                            JSONObject more=api().request("GET",path+"/local-targets?after="+next,null);
                            for(JSONObject copy:records(more.optJSONArray("entries")))entries.put(copy);
                            next=IntentFlow.field(more,"next");
                        }
                        copies.put("next",next);
                    }
                    long now=System.currentTimeMillis();
                    for(JSONObject copy:records(copies.optJSONArray("entries"))){
                        copy.put("fresh",Math.max(0,now-copy.optLong("seen_ms"))<=30_000);
                        copy.remove("seen_ms");
                    }
                    response.put("copies",copies);
                }catch(Exception failure){
                    android.util.Log.d("YoloForge","Project local copies unavailable",failure);
                    try{response.putOpt("copies",previousCopies).put("copies_read_failed",true);}
                    catch(org.json.JSONException ignored){}
                }
            }
            JSONObject fresh=response;
            ui(()->{
                if(!syncStatus.complete(read,fresh))return;
                renderSyncIndicator();
                if(connectionHeader!=null&&!headerCopies)refreshProjectSync();
                if(flyout==null&&"Synchronisierung".equals(screenTitle))renderProjectSync();
            });
        });
    }
    private String syncBlocker(ProjectSync sync){
        if(!online)return "Keine Verbindung zur Factory.";
        if(!new IntentFlow(snapshot).supports(ProjectSync.CAPABILITY))return "Factory für sichere Sync-Reparaturen aktualisieren.";
        if(sync.revision()<0||sync.head.isEmpty()&&!sync.conflict)return "Noch kein gespeicherter Projektstand vorhanden.";
        try{if(vault.get("pending")!=null)return "Der vorherige Auftrag wird noch abgeglichen.";}
        catch(Exception failure){return "Der lokale Auftragsstatus ist nicht verfügbar.";}
        return sync.repairInProgress()?"Eine Sync-Reparatur läuft bereits.":null;
    }
    private void projectSync(){
        if(showEmptyProjectPage())return;
        section=Section.SYNC;
        if(!separateSyncStatus()&&!scopedView("metadata","","",false,"active",this::projectSync))return;
        if(syncPage!=page||!Objects.equals(syncPageProject,projectId)){
            sectionScreen("Synchronisierung",true,find("projects",projectId));
            Button integrator=FactoryStyle.button(this,"Integrator",false);
            integrator.setContentDescription("Integrator");
            integrator.setTooltipText("Integrator");
            android.graphics.drawable.Drawable glyph=getDrawable(R.drawable.ic_plugs_connected).mutate();
            glyph.setTint(TEXT);glyph.setBounds(0,0,dp(20),dp(20));
            integrator.setCompoundDrawablesRelative(glyph,null,null,null);
            integrator.setCompoundDrawablePadding(dp(8));
            integrator.setOnClickListener(view->{
                JSONObject check=IntentFlow.child(IntentFlow.child(projectSyncStatus(projectId).state,"integration"),"check");
                if(check!=null)projectMerger(projectId,check.optLong("integration",-1));
                else projectMerger(projectId);
            });
            screenHeader.addView(integrator,new LinearLayout.LayoutParams(-2,dp(46)));
            integrator.setTag("sync-header-integrator");
            syncPage=page;syncPageProject=projectId;
        }
        loading(false);
        renderProjectSync();
        refreshProjectSync();
    }
    private void renderProjectSync(){
        if(syncPage==null||syncPage!=page||section!=Section.SYNC||!Objects.equals(syncPageProject,projectId))return;
        // Project metadata already contains the header identity. Sync data is
        // read independently; loading project detail would navigate to a
        // "Projekt laden" screen again after every metadata snapshot event.
        updateHeaderProject(find("projects",projectId));
        View integrator=screenHeader.findViewWithTag("sync-header-integrator");
        if(integrator!=null)actionAvailability(integrator,!online?"Keine Verbindung zur Factory.":null,"Integrator");
        // Keep the Activity content, header and ScrollView attached during live
        // updates. Replacing the whole screen resets scrolling and invalidates
        // pending reads through generation++, even for a routine status change.
        page.removeAllViews();
        String project=projectId;
        if(project==null){text("Wähle im Menü ein Projekt aus.");return;}
        if(online&&separateSyncStatus()&&syncStatus.status(project)==null){
            if(syncStatus.failed(project))text("Sync-Status konnte nicht geladen werden. Der Abruf wird wiederholt.");
            else page.addView(new ContentSkeleton(this,ContentSkeleton.Kind.CARDS),new LinearLayout.LayoutParams(-1,dp(330)));
            return;
        }
        ProjectSync sync=projectSyncStatus(project);
        if(sync.conflict)text("Widersprüchliche Projektstände. Eine Reparatur übernimmt den Factory-Stand.");
        if(sync.repairInProgress())text("Sync-Reparatur läuft oder wartet auf einen Runner.");
        String common=syncBlocker(sync);
        List<ProjectSync.Row> targets=sync.targets();
        String allBlocker=common!=null?common:sync.rows.stream().anyMatch(row->row.status()!=ProjectSync.Status.CURRENT&&!row.supported())
            ?"Nicht alle betroffenen Runner unterstützen sichere Sync-Reparaturen. Bitte aktualisiere die betroffenen Runner."
            :targets.isEmpty()&&!sync.conflict?"Keine weiteren Syncprobleme behebbar.":null;
        syncActionLink(page,"Alle Syncprobleme beheben",allBlocker,()->confirmSyncRepair(project,sync,targets,true));
        syncHeading("Factory",false);
        syncCard("Projektstand","",sync.factoryStatus(online),sync.head,"Referenzstand",null);
        if(new IntentFlow(snapshot).supports(ProjectSync.TARGETS_CAPABILITY)){
            syncHeading("Lokale Kopien",true);
            if(sync.copiesReadFailed)syncMessage("Lokale Kopien konnten nicht geladen werden. Der Abruf wird wiederholt.");
            else if(sync.copies==null){
                if(online)page.addView(new ContentSkeleton(this,ContentSkeleton.Kind.ROWS),new LinearLayout.LayoutParams(-1,dp(144)));
                else syncMessage("Keine Verbindung zur Factory.");
            }
            else if(records(sync.copies.optJSONArray("entries")).isEmpty())syncMessage("Keine lokale Kopie registriert.");
            if(sync.copies!=null){
                for(JSONObject copy:records(sync.copies.optJSONArray("entries"))){
                    String os=IntentFlow.field(copy,"operating_system"), commit=IntentFlow.field(copy,"commit");
                    ProjectSync.Status status=sync.copyStatus(copy,online);
                    LinearLayout card=syncCard(copy.optString("name","Client")+" ("+(os.isEmpty()?"OS nicht gemeldet":os)+")",
                        IntentFlow.field(copy,"path"),status,commit,sync.distance(commit,IntentFlow.child(sync.copies,"comparison")),
                        ()->localCopyDetails(project,copy));
                    if(status==ProjectSync.Status.LOCAL_CHANGES)
                        card.addView(label(this,"Die zugehörige GUI reicht lokale Änderungen automatisch bei der Factory ein.",LIST_CARD_DETAIL_SIZE,MUTED));
                }
                String next=IntentFlow.field(sync.copies,"next");
                if(!syncStatus.targetCursor().isEmpty())syncActionLink(page,"Erste lokale Kopien",null,()->showSyncCopiesAfter(""));
                if(!next.isEmpty())syncActionLink(page,"Weitere lokale Kopien",null,()->showSyncCopiesAfter(next));
            }
        }
        syncHeading("Runner",true);
        if(sync.rows.isEmpty())syncMessage("Noch kein Runner für dieses Projekt bekannt.");
        for(ProjectSync.Row row:sync.rows){
            String ip=IntentFlow.field(row.runner(),"ip");
            LinearLayout card=syncCard(row.name(),ip.isEmpty()?"IP nicht gemeldet":ip,row.status(),row.applied(),
                sync.distance(row.applied(),sync.comparison),()->{
                    JSONObject runner=row.runner();
                    if(runner==null){runner=new JSONObject();try{runner.put("name",row.name()).put("connection","unreachable");}
                        catch(org.json.JSONException impossible){throw new IllegalStateException(impossible);}}
                    openInfrastructureNode(Infrastructure.runner(runner,online,System.currentTimeMillis()),this::projectSync);
                },row.status().runnerLabel());
            if(row.pending()&&!row.connected())card.addView(label(this,"Reparatur gespeichert. Sie startet nach Wiederverbindung des Runners.",LIST_CARD_DETAIL_SIZE,MUTED));
            String error=IntentFlow.field(IntentFlow.child(sync.state,"blocked"),row.id());
            if(!error.isEmpty())card.addView(label(this,error,LIST_CARD_DETAIL_SIZE,MUTED));
            else if(row.status()==ProjectSync.Status.RETRYING)
                card.addView(label(this,"Der Sync wird automatisch wiederholt. Details stehen im Log.",LIST_CARD_DETAIL_SIZE,MUTED));
            if(row.status()!=ProjectSync.Status.CURRENT){
                String repairBlocker=common!=null?common:!row.supported()?"Dieser Runner unterstützt keine bestätigte Sync-Reparatur. Bitte aktualisiere diesen Runner."
                    :row.pending()?"Für diesen Runner ist bereits eine Reparatur eingereiht.":null;
                syncActionLink(card,"Factory-Stand übernehmen",repairBlocker,
                    ()->confirmSyncRepair(project,sync,List.of(row),false));
            }
        }
    }

    private void syncActionLink(LinearLayout parent,String title,String blocked,Runnable action){
        if(!online||blocked!=null)return;
        TextView link=label(this,title,15,BLUE);
        link.setPaintFlags(link.getPaintFlags()|android.graphics.Paint.UNDERLINE_TEXT_FLAG);
        link.setPadding(0,dp(8),0,dp(8));
        link.setOnClickListener(view->action.run());
        parent.addView(link,new LinearLayout.LayoutParams(-2,-2));
    }

    private void showSyncCopiesAfter(String cursor){
        syncStatus.showTargetsAfter(cursor);
        refreshProjectSync();
        renderProjectSync();
    }

    private void localCopyDetails(String project,JSONObject copy){
        String desktop=IntentFlow.field(copy,"desktop"),os=IntentFlow.field(copy,"operating_system");
        boolean supported=new IntentFlow(snapshot).supports(ProjectSync.REMOVE_TARGET_CAPABILITY);
        String message=copy.optString("name","Client")+" ("+(os.isEmpty()?"OS nicht gemeldet":os)+")\n"+
            IntentFlow.field(copy,"path")+"\n\nEntfernt nur die Registrierung dieser lokalen Kopie aus diesem Projekt. Dateien bleiben erhalten. Eine aktive GUI kann die Kopie erneut registrieren.";
        if(!supported)message+="\n\nFactory für das Entfernen lokaler Kopien aktualisieren.";
        if(!online)message+="\n\nKeine Verbindung zur Factory.";
        AlertDialog dialog=compactConfirmation("Lokale Kopie",message,"Entfernen",()->{
            if(!online||!new IntentFlow(snapshot).supports(ProjectSync.REMOVE_TARGET_CAPABILITY))return;
            try{write("DELETE",ProjectSync.targetRemovalPath(project,desktop),newRequest());}
            catch(Exception failure){android.util.Log.w("YoloForge","Local copy registration removal failed",failure);
                toast("Registrierung konnte nicht entfernt werden.");}
        });
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setEnabled(online&&supported);
    }

    private void addSyncItem(View item){
        LinearLayout.LayoutParams bounds=new LinearLayout.LayoutParams(-1,-2);
        bounds.bottomMargin=dp(8);
        page.addView(item,bounds);
    }

    private void syncHeading(String title,boolean separated){
        TextView heading=label(this,title,14,TEXT);
        heading.setTypeface(android.graphics.Typeface.DEFAULT_BOLD);
        if(android.os.Build.VERSION.SDK_INT>=28)heading.setAccessibilityHeading(true);
        LinearLayout.LayoutParams bounds=new LinearLayout.LayoutParams(-1,-2);
        bounds.topMargin=dp(separated?16:0);
        bounds.bottomMargin=dp(8);
        page.addView(heading,bounds);
    }

    private void syncMessage(String message){
        TextView view=label(this,message,15,TEXT);
        view.setTextIsSelectable(true);
        addSyncItem(view);
    }

    private LinearLayout syncCard(String title,String subtitle,ProjectSync.Status status,String commit,String distance,Runnable open){
        return syncCard(title,subtitle,status,commit,distance,open,null);
    }

    private LinearLayout syncCard(String title,String subtitle,ProjectSync.Status status,String commit,String distance,Runnable open,String runnerStatus){
        LinearLayout card=column();
        boolean syncing=status==ProjectSync.Status.RUNNING;
        card.setBackground(syncCardBackground(this,status.color(),syncing));
        card.setPadding(dp(12),dp(10),dp(12),dp(10));
        addSyncItem(card);
        LinearLayout header=new LinearLayout(this);
        card.addView(header,new LinearLayout.LayoutParams(-1,-2));
        ImageView glyph=icon(status.icon(),status.color());
        glyph.setContentDescription(runnerStatus==null?status.label:runnerStatus);
        glyph.setTooltipText(runnerStatus==null?status.label:runnerStatus);
        LinearLayout.LayoutParams iconSize=new LinearLayout.LayoutParams(dp(18),dp(18));iconSize.setMarginEnd(dp(6));
        header.addView(glyph,iconSize);
        if(syncing){
            var rotation=android.animation.ObjectAnimator.ofFloat(glyph,"rotation",0f,360f);
            rotation.setDuration(2400);rotation.setRepeatCount(android.animation.ValueAnimator.INFINITE);
            rotation.setInterpolator(new android.view.animation.LinearInterpolator());
            glyph.addOnAttachStateChangeListener(new View.OnAttachStateChangeListener(){
                public void onViewAttachedToWindow(View view){rotation.start();}
                public void onViewDetachedFromWindow(View view){rotation.cancel();}
            });
            if(glyph.isAttachedToWindow())rotation.start();
        }
        LinearLayout identity=column(), stand=column();
        header.addView(identity,new LinearLayout.LayoutParams(0,-2,1));
        LinearLayout.LayoutParams right=new LinearLayout.LayoutParams(0,-2,1);right.setMarginStart(dp(10));
        header.addView(stand,right);
        TextView name=label(this,title,LIST_CARD_TITLE_SIZE,TEXT);name.setTypeface(android.graphics.Typeface.DEFAULT_BOLD);
        name.setSingleLine(true);name.setEllipsize(android.text.TextUtils.TruncateAt.END);name.setTooltipText(title);
        identity.addView(name);
        if(runnerStatus!=null)identity.addView(label(this,runnerStatus,LIST_CARD_DETAIL_SIZE,status.color()));
        if(!subtitle.isEmpty()){
            TextView detail=label(this,subtitle,LIST_CARD_DETAIL_SIZE,MUTED);
            detail.setMaxLines(2);detail.setEllipsize(android.text.TextUtils.TruncateAt.END);detail.setTooltipText(subtitle);
            identity.addView(detail);
        }
        TextView oid=label(this,commit.isEmpty()?"Kein Commit gemeldet":commit.length()>8?commit.substring(0,8)+"…":commit,LIST_CARD_DETAIL_SIZE,TEXT);
        if(!commit.isEmpty()){oid.setTypeface(android.graphics.Typeface.MONOSPACE);oid.setTooltipText(commit);oid.setContentDescription(commit);}
        TextView distanceLabel=label(this,distance,LIST_CARD_DETAIL_SIZE,MUTED);
        oid.setGravity(Gravity.END);distanceLabel.setGravity(Gravity.END);
        stand.addView(oid,new LinearLayout.LayoutParams(-1,-2));
        stand.addView(distanceLabel,new LinearLayout.LayoutParams(-1,-2));
        if(open!=null){card.setFocusable(true);card.setOnClickListener(v->open.run());}
        return card;
    }
    private void confirmSyncRepair(String project,ProjectSync sync,List<ProjectSync.Row> targets,boolean all){
        List<String> ids=targets.stream().map(ProjectSync.Row::id).collect(java.util.stream.Collectors.toList());
        String names=android.text.TextUtils.join(", ",targets.stream().map(ProjectSync.Row::name).collect(java.util.stream.Collectors.toList()));
        compactConfirmation(all?"Alle Syncprobleme beheben":"Factory-Stand übernehmen",
            (names.isEmpty()?"Projektkonflikt beheben.":"Betroffene Runner: "+names+".")+
            " Lokale Abweichungen können überschrieben werden. Die Runner sichern sie vorher zur Wiederherstellung.","Reparatur einreihen",()->{
                 ProjectSync latest=projectSyncStatus(project);
                String blocker=syncBlocker(latest);
                if(blocker!=null){toast(blocker);return;}
                if(!project.equals(projectId)||sync.revision()!=latest.revision()||!latest.targets().stream().map(ProjectSync.Row::id)
                    .collect(java.util.stream.Collectors.toList()).containsAll(ids)){
                    toast("Der Sync-Status hat sich geändert. Prüfe ihn vor einer neuen Bestätigung.");return;
                }
                try{write(syncPath(project),newRequest().put("revision",sync.revision()).put("runners",new JSONArray(ids)));}
                catch(Exception failure){android.util.Log.w("YoloForge","Sync repair could not be saved",failure);toast("Sync-Reparatur konnte nicht gespeichert werden.");}
            });
    }
    private void connectionDetails(){
        String endpoint;
        try{endpoint=api().base;}catch(Exception failure){onboarding("");return;}
        screen("Factory-Verbindung",()->{if(snapshot==null)screen("Verbinden");else showSection();},null);
        connectionView=new ConnectionDetailsView(page,endpoint);
        button("Trennen",()->disconnect(endpoint));
        renderConnectionState();
        if(online)loadConnectionAccess();
    }
    private void loadConnectionAccess(){
        ConnectionDetailsView view=connectionView;
        Api client;
        try{client=api();}catch(Exception failure){return;}
        worker.execute(()->{
            try{
                String role=IntentFlow.field(client.request("GET","/v1/me",null),"role");
                ui(()->{
                    if(connectionView==view&&!role.isEmpty())view.showRole(role);
                });
            }catch(Exception failure){android.util.Log.d("YoloForge","Factory access details unavailable",failure);}
        });
    }
    private void disconnect(String endpoint){
        try{vault.put("credentials",null);stopService(new Intent(this,EventService.class));}
        catch(Exception failure){
            android.util.Log.w("YoloForge","Could not disconnect Factory",failure);
            toast("Factory konnte nicht getrennt werden. Bitte versuche es erneut.");return;
        }
        setSnapshot(null);selectProject(null);section=Section.OVERVIEW;
        restoreBase=null;restoreCompose=false;restoreEdit=null;
        internetRoute=false;online=false;connecting=false;
        overviewText.clear();releaseCache.clear();
        sentSessionPrompts.clear();preparingDirectPrompts.clear();
        deliveryAuthNotice=null;nextDeliveryAttempt=0;
        onboarding(endpoint);
        toast("Von der Factory getrennt.");
    }
    private void appSettings(){
        screen("App-Einstellungen",this::showSection);
        navigationRow(page,R.drawable.ic_bell,"Android-Benachrichtigungen",false,0,this::notificationSettings);
        navigationRow(page,R.drawable.ic_download_simple,"App-Updates",false,0,this::updates);
        navigationRow(page,R.drawable.ic_sign_out,"Anmeldung wechseln",false,0,this::login);
        text("Installierte Version: "+BuildConfig.VERSION_NAME);
    }
    private void notificationSettings(){
        screen("Android-Benachrichtigungen",this::appSettings);
        try{text("Factory: "+android.net.Uri.parse(api().base).getAuthority());}catch(Exception ignored){}
        button("Agentenstatus anzeigen",this::requestNotifications);
        button("Agentenstatus ausblenden",()->stopService(new Intent(this,EventService.class)));
        button("Hintergrund-Push (ntfy)",this::pushSettings);
    }
    private void requestNotifications(){
        if(android.os.Build.VERSION.SDK_INT>=33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)!=android.content.pm.PackageManager.PERMISSION_GRANTED)
            notificationPermission.launch(Manifest.permission.POST_NOTIFICATIONS);
        else startNotifications();
    }
    private void startNotifications(){
        startForegroundService(new Intent(this,EventService.class));
    }
    private void pushSettings(){
        screen("Hintergrund-Push",this::notificationSettings);
        text("ntfy empfaengt Hinweise auch bei geschlossener YoloForge-App. Factory benoetigt --push-config mit derselben Topic-Adresse. Die Nachricht enthaelt nur einen allgemeinen Hinweis; Antworten werden erst nach Anmeldung direkt aus Factory geladen.");
        String saved="";try{JSONObject setting=vault.get("ntfy:"+api().base);if(setting!=null)saved=setting.optString("endpoint");}catch(Exception ignored){}
        EditText endpoint=input("ntfy-Topic-Adresse (HTTPS)",saved,InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_VARIATION_URI);
        button("Topic in ntfy abonnieren",()->{try{
            String normalized=Api.normalize(endpoint.getText().toString());java.net.URI uri=new java.net.URI(normalized);
            if(!"https".equals(uri.getScheme()) || uri.getPath()==null || uri.getPath().length()<2)throw new Exception("HTTPS-Adresse mit Topic angeben");
            vault.put("ntfy:"+api().base,new JSONObject().put("endpoint",normalized));
            startActivity(new Intent(Intent.ACTION_VIEW,android.net.Uri.parse("ntfy"+normalized.substring(5))));
        }catch(android.content.ActivityNotFoundException e){message("Bitte zuerst die ntfy-App installieren und den Topic dort abonnieren.");}catch(Exception e){message(e.getMessage());}});
        text("Zum Abschalten das Topic in ntfy abbestellen. Zustellung bei Doze und ohne Netz haengt von ntfy, dessen Cache und den Android-Energieeinstellungen ab.");
    }
    private void updates(){
        screen("App-Updates",this::appSettings);loading("Es wird nach App-Updates gesucht.");int started=generation;
        background(()->{JSONObject release=Updates.latest();ui(()->{if(generation!=started)return;loading(false);text("Release "+release.optString("tag"));
            button("Update herunterladen und installieren",()->{
                if(!getPackageManager().canRequestPackageInstalls()){startActivity(new Intent(android.provider.Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,android.net.Uri.parse("package:"+getPackageName())));message("Installation erlauben und danach erneut waehlen");return;}
                loading("Das App-Update wird gerade heruntergeladen.");background(()->{java.io.File file=Updates.fetch(this,release);ui(()->{if(generation!=started)return;loading(false);try{
                    Updates.verify(this,file);android.net.Uri uri=android.net.Uri.parse("content://"+BuildConfig.APPLICATION_ID+".updates/release-update.apk");startActivity(new Intent(Intent.ACTION_VIEW).setDataAndType(uri,"application/vnd.android.package-archive").addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION));
                }catch(Exception e){message(e.getMessage());}});});
            });
        });});
    }
    private void project() {
        if(showEmptyProjectPage())return;
        section=Section.INTENTS;
        if(!scopedView("tasks",intentQuery,"",false,new String[]{"active","draft","archive"}[intentBucket],this::project))return;
        section=Section.INTENTS;sectionScreen("Intents");
        JSONObject p=find("projects",projectId); if(p==null){text("Wähle im Menü ein Projekt aus.");return;}
        EditText search=input("Intents durchsuchen …",intentQuery,InputType.TYPE_CLASS_TEXT);
        LinearLayout tabs=new LinearLayout(this);addTabs(tabs,0);
        LinearLayout list=new LinearLayout(this);list.setOrientation(LinearLayout.VERTICAL);page.addView(list);
        String[] titles={"Queue","Entwurf","Archiv"};
        IntentFlow flow=new IntentFlow(snapshot);
        List<List<JSONObject>> buckets=Arrays.asList(new ArrayList<>(),new ArrayList<>(),new ArrayList<>());
        for(JSONObject ticket:records(array("tickets"))){
            if(projectId.equals(ticket.optString("project_id")))buckets.get(flow.bucket(ticket)).add(ticket);
        }
        Runnable render=()->{
            list.removeAllViews();
            String query=search.getText().toString().trim().toLowerCase(Locale.ROOT);
            for(JSONObject ticket:buckets.get(intentBucket)){
                intentCard(list,flow,ticket,false);
            }
            if(list.getChildCount()==0)emptyList(list,query.isEmpty()?"Keine Intents in dieser Ansicht.":"Keine passenden Intents.");
        };
        for(int i=0;i<titles.length;i++){
            int index=i;
            addFilterTab(tabs,titles[i],intentCount(new String[]{"active","draft","archive"}[i]),i==intentBucket,()->{
                FactoryStyle.selectFilterTab((Button)tabs.getChildAt(intentBucket),false);
                intentBucket=index;
                FactoryStyle.selectFilterTab((Button)tabs.getChildAt(intentBucket),true);
                project();
            });
        }
        search.setOnEditorActionListener((v,action,event)->{intentQuery=search.getText().toString();project();return true;});
        render.run();pageNavigation(this::project);
    }
    private int intentBucket;
    private int intentCount(String bucket){
        JSONArray counts=snapshot==null?null:snapshot.optJSONArray("_counts");
        if(counts!=null)for(int i=0;i<counts.length();i++){
            JSONObject count=counts.optJSONObject(i);
            if(count!=null&&Objects.equals(projectId,count.optString("project_id")))return count.optInt(bucket,-1);
        }
        return -1;
    }
    private void onSearchChanged(EditText search,Runnable render){
        search.addTextChangedListener(new android.text.TextWatcher(){
            @Override public void beforeTextChanged(CharSequence s,int start,int count,int after){}
            @Override public void onTextChanged(CharSequence s,int start,int before,int count){render.run();}
            @Override public void afterTextChanged(android.text.Editable s){}
        });
    }
    private void intentDetails(JSONObject ticket){
        if(ticket==null){showSection();return;}
        if(finishedIntent(ticket)){session(new IntentFlow(snapshot).currentRun(ticket),ticket,this::showSection);return;}
        String selected=ticket.optString("id");
        if(!selectedContext(selected,null,()->intentDetails(find("tickets",selected))))return;
        IntentFlow flow=new IntentFlow(snapshot);
        JSONObject command=flow.command(ticket),run=flow.currentRun(ticket);
        LinearLayout header=intentScreen("Intent",this::showSection,find("projects",ticket.optString("project_id")));
        bindIntentTitle(screenHeading,ticket,true);
        openTicket=ticket.optString("id");
        intentDetailActions(header,flow,ticket,command,run);
        View intentStatus=statusPill(this,flow.status(ticket),IntentFlow.intentColor(ticket));
        FactoryStyle.statusTooltip(intentStatus,flow.statusDescription(ticket),IntentFlow.intentColor(ticket));
        page.addView(intentStatus,new LinearLayout.LayoutParams(-2,-2));
        if(IntentFlow.state(ticket).allowsRunnerReassignment(!IntentFlow.field(ticket,"execution_command").isEmpty(),
                !IntentFlow.field(ticket,"requested_session").isEmpty())&&flow.editable(ticket)){
            button("Runner wechseln",()->beginDraftEdit(ticket,true));
        }
        sectionLabel(page,"Prompt");
        String original=intentPrompt(ticket);
        View promptView;
        if(OpenCodeTranscript.isPromptMarkdown(original)){
            LinearLayout content=new LinearLayout(this);content.setOrientation(LinearLayout.VERTICAL);
            new OpenCodeTranscript(content).markdown(content,original);
            promptView=content;
        }else{
            TextView literal=label(this,original.trim().isEmpty()?"Kein Prompt hinterlegt.":original,15,original.trim().isEmpty()?MUTED:TEXT);
            literal.setTypeface(android.graphics.Typeface.MONOSPACE);literal.setTextIsSelectable(true);
            promptView=literal;
        }
        promptView.setPadding(dp(12),dp(10),dp(12),dp(10));
        promptView.setBackground(fill(this,CELL,4));addControl(page,promptView,true);
        JSONObject assigned=command==null?find("commands",ticket.optString("requested_session","")):command;
        JSONObject spec=assigned==null?null:assigned.optJSONObject("agent_spec");
        String model=intentModel(spec==null?null:spec.optJSONObject("profile"),"provider_id");
        TextView modelLabel=intentMetadata("Modell: "+(model.isEmpty()?"Default":model));
        intentMetadata("Runner: "+intentRunnerLabel(assigned==null?IntentFlow.field(ticket,"requested_runner"):IntentFlow.field(assigned,"runner_id")));
        String routingNote=IntentFlow.visibleRoutingNote(ticket);
        if(!routingNote.isEmpty())text(routingNote);
        for(JSONObject question:flow.intentClarifications(ticket))inlineQuestion(question,page);
        IntentRecovery recovery=IntentRecovery.resolve(flow,ticket,online,flow::problemOpen);
        if(recovery!=null)renderIntentRecovery(page,recovery,ticket);
        Set<String> linked=new HashSet<>();
        if(run!=null)linked.add(run.optString("id"));
        if(IntentFlow.state(ticket)!=IntentState.Draft){
            button("Orchestrator",()->openOrchestrator(ticket,()->intentDetails(ticket)));
            if(flow.hasIntegration(ticket))button("Integrator",()->openIntentIntegration(ticket,()->intentDetails(ticket)));
            sectionLabel(page,"Verlauf");
            LinearLayout timeline=new LinearLayout(this);timeline.setOrientation(LinearLayout.VERTICAL);page.addView(timeline);
            loadIntentHistory(ticket,0,timeline,()->intentDetails(ticket),linked);
        }
        String id=ticket.optString("id");
        if(online&&command==null){
            int started=generation;
            worker.execute(()->{
                try{
                    JSONObject models=api().optionalObject("/v1/tasks/"+id+"/models");
                    String selection=intentModel(models==null?null:models.optJSONObject("implementer"),"access_id");
                    if(!selection.isEmpty())ui(()->{if(generation==started)modelLabel.setText(getString(R.string.model_selection,selection));});
                }catch(Exception failure){
                    android.util.Log.w("YoloForge","Intent model read failed",failure);
                }
            });
        }
    }
    private TextView intentMetadata(String value){
        TextView label=label(this,value,15,MUTED);
        label.setTypeface(label.getTypeface(),android.graphics.Typeface.ITALIC);
        page.addView(label);
        return label;
    }
    private void intentDetailActions(LinearLayout header,IntentFlow flow,JSONObject ticket,JSONObject command,JSONObject run){
        statisticsButton(header,"intent",IntentFlow.field(ticket,"id"));
        Map<String,Runnable> actions=new java.util.LinkedHashMap<>();
        boolean draft=IntentFlow.state(ticket)==IntentState.Draft;
        if(draft){
            if(online&&flow.editable(ticket)){
                iconButton(header,R.drawable.ic_pencil_simple,"Entwurf bearbeiten",()->beginDraftEdit(ticket));
            }
            addDraftDeleteButton(header,flow,ticket);
            return;
        }
        if(online){
            if(flow.editable(ticket)){
                iconButton(header,R.drawable.ic_pencil_simple,"Bearbeiten",()->beginDraftEdit(ticket));
                actions.put("Aus der Queue nehmen",()->beginDraftEdit(ticket,false));
            }
            if(IntentFlow.retryable(ticket,command))actions.put("Erneut ausführen",()->retryIntent(ticket,command));
            if(flow.supports("cancel-intent-v1")&&IntentFlow.permits(ticket,"cancel"))
                actions.put("Intent abbrechen",()->showIntentStateConfirmation(ticket,false));
        }
        if(run!=null||IntentFlow.permits(ticket,"reopen"))
            actions.put("OpenCode anzeigen",()->session(run,ticket,()->intentDetails(ticket)));
        ImageButton more=iconButton(header,R.drawable.ic_dots_three,"Weitere Intent-Aktionen",null);
        OverflowMenu.bind(more,menu->{
            actions.forEach(menu::action);
            intentActionMenu(menu,flow,ticket,true);
        });
    }
    private void addDraftDeleteButton(LinearLayout row,IntentFlow flow,JSONObject ticket){
        boolean fullDelete=flow.supports("delete-intent-v2");
        if(!fullDelete&&!(flow.supports("delete-inactive-intent-v1")&&IntentFlow.field(ticket,"execution_command").isEmpty()))return;
        String id=ticket.optString("id");
        ImageButton delete=iconButton(row,R.drawable.ic_trash,"Intent löschen",()->{
            String blocked=online?pendingIntentWriteBlocker():"Keine Verbindung zur Factory.";
            if(blocked!=null){toast(blocked);return;}
            compactConfirmation("Intent löschen","Diesen Entwurf endgültig löschen?","Löschen",()->{
                if(!online){toast("Keine Verbindung zur Factory.");return;}
                JSONObject current=find("tickets",id);
                if(current==null||IntentFlow.state(current)!=IntentState.Draft){
                    toast("Diese Aktion ist im aktuellen Intent-Zustand nicht verfügbar.");return;
                }
                try{
                    saveDraft();
                    JSONObject body=newRequest();
                    if(!fullDelete)body.put("expected_revision",ticket.getLong("revision")).put("execution_command",JSONObject.NULL);
                    write("DELETE","/v1/tasks/"+id+(fullDelete?"/intent":"/inactive"),body,editDraftKey(api().base,id));
                }catch(Exception failure){toast("Entwurf konnte nicht gelöscht werden.");}
            });
        });
        actionAvailability(delete,online?null:"Keine Verbindung zur Factory.","Intent löschen");
    }
    private void intentActionMenu(OverflowMenu menu,IntentFlow flow,JSONObject ticket,boolean includeAccept){
        menu.action("Intent löschen",R.drawable.ic_trash,intentDeleteBlocker(flow,ticket),
            ()->compactConfirmation("Intent löschen",
                "Der Intent wird entfernt. OpenCode-Verlauf und Dateien bleiben erhalten.","Löschen",()->{
                    String blocked=intentDeleteBlocker(new IntentFlow(snapshot),ticket);
                    if(blocked!=null){toast(blocked);return;}
                    intentAction("DELETE","/v1/tasks/"+ticket.optString("id")+"/intent",null);
                }));
        if(offlineRestartAvailable(ticket))menu.action("Auf anderem Runner neu starten …",()->confirmOfflineRestart(ticket));
        for(IntentAction action:IntentAction.values()){
            if(action==IntentAction.Accept){
                if(includeAccept&&IntentFlow.permits(ticket,"accept"))menu.action(action.label,R.drawable.ic_check_circle,
                    intentActionBlocker(flow,ticket,action),()->sendIntentAction(ticket,action));
                continue;
            }
            if(action==IntentAction.Implement&&IntentFlow.discussionIntent(ticket)&&flow.supports("intent-discussion-v1"))continue;
            menu.action(action.label+" …",0,intentActionBlocker(flow,ticket,action),
                ()->compactConfirmation(action.label,action.help,action.label,()->sendIntentAction(ticket,action)));
        }
    }
    private String intentDeleteBlocker(IntentFlow flow,JSONObject ticket){
        if(intentStateIncompatible)return new IntentFlow.IncompatibleServer().getMessage();
        return flow.deleteBlocker(ticket,online,pendingIntentWriteBlocker());
    }
    private String intentActionBlocker(IntentFlow flow,JSONObject ticket,IntentAction action){
        String blocked=intentStateIncompatible?new IntentFlow.IncompatibleServer().getMessage():!online?"Keine Verbindung zur Factory.":!flow.supports("intent-actions-v1")?
            "Die Factory-Version unterstützt diese Aktion noch nicht.":pendingIntentWriteBlocker();
        return blocked==null?flow.actionBlocker(ticket,action):blocked;
    }
    private void sendIntentAction(JSONObject ticket,IntentAction action){
        if(intentActionBlocker(new IntentFlow(snapshot),ticket,action)!=null||!compatibleIntentSnapshot(false))return;
        String key=overviewCloseKey(ticket.optString("id"));
        try{
            JSONObject body=newRequest().put("expected_revision",ticket.getLong("revision")).put("action",action.code);
            if(action==IntentAction.Accept){
                overviewDismissals.begin(key);
                animateOverviewUpdate();
            }
            write("POST","/v1/tasks/"+ticket.getString("id")+"/action",body);
        }catch(Exception failure){
            if(action==IntentAction.Accept){
                overviewDismissals.failed(key,failure.getMessage()==null?"Intent-Aktion konnte nicht ausgeführt werden.":failure.getMessage());
                animateOverviewUpdate();
            }
            toast("Intent-Aktion konnte nicht ausgeführt werden.");
        }
    }
    private ImageButton intentAcceptButton(){
        ImageButton button=iconButton(R.drawable.ic_check_circle,IntentAction.Accept.label,null);
        button.setPadding(dp(10),dp(10),dp(10),dp(10));
        button.setLayoutParams(new LinearLayout.LayoutParams(dp(44),dp(44)));
        return button;
    }
    private void bindIntentAcceptButton(ImageButton button,IntentFlow flow,JSONObject ticket){
        boolean visible=IntentFlow.permits(ticket,"accept");
        button.setVisibility(visible?View.VISIBLE:View.GONE);
        if(!visible){button.setOnClickListener(null);return;}
        IntentAction action=IntentAction.Accept;
        String blocked=intentActionBlocker(flow,ticket,action);
        button.setOnClickListener(v->{
            if(intentActionBlocker(flow,ticket,action)==null)sendIntentAction(ticket,action);
        });
        button.setEnabled(blocked==null);
        button.setAlpha(blocked==null?1f:0.5f);
        button.setTooltipText(blocked==null?action.label:action.label+" · "+blocked);
    }
    private String pendingIntentWriteBlocker(){
        try{return vault.get("pending")==null?null:"Der vorherige Auftrag wird gerade abgeglichen.";}
        catch(Exception failure){return "Der lokale Auftragsstatus ist nicht verfügbar.";}
    }
    private void retryIntent(JSONObject ticket,JSONObject command){try{
        write("/v1/tasks/"+ticket.getString("id")+"/retry",newRequest().put("expected_revision",ticket.getLong("revision"))
            .put("previous_command",command.getString("id")));
    }catch(Exception e){toast("Intent konnte nicht erneut eingereiht werden.");}}
    private static JSONObject newRequest()throws JSONException{return new JSONObject().put("request_id",UUID.randomUUID().toString());}
    private void intentAction(String method,String path,JSONObject data){try{
        write(method,path,data==null?newRequest():data.put("request_id",UUID.randomUUID().toString()));
    }catch(Exception e){toast("Intent-Aktion konnte nicht ausgeführt werden.");}}
    private void showIntentStateConfirmation(JSONObject ticket,boolean done){
        String title=done?"Als umgesetzt bestätigen":"Intent abbrechen";
        String hint=done?"Bestätige nur, wenn die Änderungen bereits übernommen wurden. Der fehlgeschlagene Integrator-Lauf bleibt im Verlauf.":
            "Der Intent bleibt im Archiv. Ein laufender Auftrag wird zum Stopp aufgefordert.";
        compactConfirmation(title,hint,done?"Bestätigen":"Intent abbrechen",()->{
            try{intentAction("PATCH","/v1/tickets/"+ticket.getString("id"),new JSONObject().put("expected_revision",ticket.getLong("revision"))
                .put("status",done?"done":"cancelled"));}catch(Exception e){toast("Intent-Status konnte nicht geändert werden.");}
        });
    }
    private void discussion(JSONObject ticket,String action){try{
        if(!IntentFlow.permits(ticket,action)||!online){toast("Diese Aktion ist im aktuellen Intent-Zustand nicht verfügbar.");return;}
        write("/v1/tasks/"+ticket.getString("id")+"/discussion",newRequest().put("action",action));
    }catch(Exception e){toast("Diskussion konnte nicht geändert werden.");}}
    private void beginDraftEdit(JSONObject ticket){
        beginDraftEdit(ticket,IntentFlow.state(ticket)!=IntentState.Draft);
    }
    private void beginDraftEdit(JSONObject ticket,boolean keepQueued){
        try{
            if(vault.get("pending")!=null){deliveryNotice();return;}
            String id=ticket.getString("id");
            JSONObject saved=vault.get(editDraftKey(api().base,id));
            JSONObject previous=IntentFlow.child(saved,"ticket");
            if(previous!=null&&previous.optLong("revision")!=ticket.optLong("revision")){
                draftConflict(ticket,previous,saved);return;
            }
            JSONObject request=new JSONObject().put("request_id",UUID.randomUUID().toString()).put("expected_revision",ticket.getLong("revision"));
            if(keepQueued)request.put("keep_queued",true);
            else if(saved!=null&&!IntentFlow.field(saved,"edit_token").isEmpty())request.put("edit_token",saved.getString("edit_token"));
            write("/v1/tasks/"+id+"/edit",request);
        }catch(Exception e){android.util.Log.w("YoloForge","Draft could not be opened",e);toast("Entwurf konnte nicht geöffnet werden.");}
    }
    private void draftConflict(JSONObject ticket,JSONObject previous,JSONObject saved){
        int started=generation;loading("Der Serverstand des Entwurfs wird gerade geladen.");
        background(()->{
            JSONObject server=api().request("GET","/v1/tasks/"+ticket.getString("id"),null);
            ui(()->{
                if(generation!=started)return;loading(false);
                screen("Serverstand vergleichen",()->intentDetails(ticket),find("projects",ticket.optString("project_id")));
                sectionLabel(page,"Lokaler Entwurf");text(saved.optString("prompt"));
                sectionLabel(page,"Serverstand");text(intentPrompt(server));
                button("Serverstand übernehmen",()->{
                    try{vault.put(editDraftKey(api().base,previous.getString("id")),null);beginDraftEdit(server);}
                    catch(Exception e){toast("Serverstand konnte nicht übernommen werden.");}
                });
                if(new IntentFlow(snapshot).editable(server)){
                    button("Lokalen Entwurf weiterbearbeiten",()->{
                        try{
                            vault.put(editDraftKey(api().base,server.getString("id")),new JSONObject(saved.toString()).put("ticket",server));
                            beginDraftEdit(server);
                        }catch(Exception e){toast("Lokaler Entwurf konnte nicht wieder geöffnet werden.");}
                    });
                }
            });
        });
    }
    static String intentPrompt(JSONObject ticket){
        String prompt=ticket.isNull("prompt")?"":ticket.optString("prompt","");
        if(!prompt.trim().isEmpty())return prompt;
        String description=ticket.optString("description","");
        return description.trim().isEmpty()?ticket.optString("title",""):description;
    }
    private String intentModel(JSONObject selection,String providerKey){
        return ModelLabels.label(selection,providerKey,snapshot==null?null:snapshot.optJSONArray("_model_accesses"));
    }
    private static boolean isAgentRun(JSONObject command){
        return command!=null&&"run_agent".equals(command.optString("kind"));
    }
    private void loadIntentHistory(JSONObject ticket,long before,LinearLayout timeline,Runnable back,Set<String> linked){
        String id=ticket.optString("id");
        Button more=FactoryStyle.button(this,before==0?"Verlauf laden":"Ältere Einträge laden",false);
        addControl(timeline,more,false);
        more.setOnClickListener(v->{
            actionAvailability(more,"Der Intent-Verlauf wird gerade geladen.",null);
            int started=generation;
            worker.execute(()->{
                try{
                    JSONObject result=api().request("GET","/v1/tasks/"+id+"/history"+(before==0?"":"?before="+before),null);
                    List<JSONObject> entries=records(result.getJSONArray("entries"));
                    entries.removeIf(entry->IntentFlow.DISCUSSION_OPEN_NOTE.equals(entry.optString("message")));
                    long next=result.optLong("next_before");
                    ui(()->{
                        if(generation!=started)return;
                        timeline.removeView(more);
                        if(before==0&&entries.isEmpty())emptyList(timeline,"Noch keine Einträge.");
                        for(JSONObject entry:entries){
                            int orderLabel=switch(entry.optString("factory_order")){
                                case "prompt" -> R.string.factory_order_prompt;
                                case "deterministic" -> R.string.factory_order_deterministic;
                                default -> 0;
                            };
                            LinearLayout row=orderLabel==0?timeline:factoryOrderRow(timeline);
                            if(orderLabel!=0)row.addView(label(this,getString(orderLabel),14,PURPLE));
                            row.addView(label(this,date(entry.optLong("created_unix_ms")),12,MUTED));
                            int color=switch(entry.optString("level")){
                                case "error" -> RED;
                                case "warning" -> AMBER;
                                case "success" -> GREEN;
                                default -> TEXT;
                            };
                            TextView message=label(this,entry.optString("message"),15,color);
                            message.setTextIsSelectable(true);message.setPadding(0,0,0,dp(8));row.addView(message);
                            JSONObject run=find("commands",entry.optString("command_id",""));
                            if(isAgentRun(run)&&linked.add(run.optString("id"))){
                                Button open=FactoryStyle.button(this,"OpenCode anzeigen",false);
                                addControl(row,open,false);open.setOnClickListener(link->session(run,ticket,back));
                            }
                        }
                        if(next>0&&(before==0||next<before))loadIntentHistory(ticket,next,timeline,back,linked);
                    });
                }catch(Exception failure){
                    android.util.Log.w("YoloForge","Intent history read failed",failure);
                    ui(()->{if(generation==started){actionAvailability(more,null,null);toast("Verlauf konnte nicht geladen werden.");}});
                }
            });
        });
        if(before==0&&online)more.performClick();
    }
    private static String role(JSONObject command){
        JSONObject spec=command==null?null:command.optJSONObject("agent_spec");
        return spec==null?"":spec.optString("role");
    }

    private record ProjectAgent(String key,String name,int icon,String description) {}
    private record ProjectAgentStatus(String label,int color) {}
    private static final ProjectAgent[] PROJECT_AGENTS={
        new ProjectAgent("orchestrator","Orchestrator",R.drawable.ic_funnel_simple,"Ordnet Intents ein und wählt den nächsten Schritt."),
        new ProjectAgent("implementer","Implementer",R.drawable.ic_pencil_simple,"Setzt die Änderungen eines Intents um."),
        new ProjectAgent("reviewer","Reviewer",R.drawable.ic_shield_check,"Prüft das Ergebnis eines Intents."),
        new ProjectAgent("merger","Integrator",R.drawable.ic_plugs_connected,"Integriert geprüfte Änderungen."),
        new ProjectAgent("memorizer","Memorizer",R.drawable.ic_tray,"Speichert wiederverwendbare Erkenntnisse."),
        new ProjectAgent("supervisor","Supervisor",R.drawable.ic_pulse,"Prüft laufende Arbeit auf Blockaden."),
        new ProjectAgent("engineer","Engineer",R.drawable.ic_hard_hat,"Betreut Projektprüfungen und Releases.")
    };
    private void projectAgents(){
        if(showEmptyProjectPage())return;
        if(projectId==null){projectPage(null);return;}
        section=Section.ACTIVITY;
        sectionScreen("Agenten");
        LinearLayout cards=column();page.addView(cards);
        LinearLayout directCard=column();page.addView(directCard);
        String project=projectId;
        int started=generation;
        renderDirectAgent(directCard,project,null,R.string.project_agent_loading);
        if(online)renderProjectAgents(project,started,cards,directCard,null);
    }
    private void openNavigationAgent(String project,ProjectAgent role){
        closeFlyout();
        int started=generation;
        readProjectAgents(project,started,data->{
            List<JSONObject> sessions=new ArrayList<>(records(data.optJSONArray("sessions")));
            sessions.removeIf(s->!role.key().equals(s.optString("role")));
            if(!sessions.isEmpty())openAgentSession(project,role.key(),role.name(),sessions.get(0),sessions);
            else new AlertDialog.Builder(this).setTitle(role.name()).setMessage("Noch keine Session")
                .setPositiveButton("Schließen",null).show();
        },()->toast(getString(R.string.project_agent_load_failed)));
    }
    private void renderProjectAgents(String project,int started,LinearLayout cards,LinearLayout directCard,String previous){
        if(previous==null)contentLoading("Die Agenten werden gerade geladen.");
        readProjectAgents(previous==null,project,started,data->{
            String current=online+":"+data;
            connectionHandler.postDelayed(()->{
                if(generation==started&&!isDestroyed())renderProjectAgents(project,started,cards,directCard,current);
            },5000);
            if(current.equals(previous))return;
            renderDirectAgent(directCard,project,data.optJSONArray("working_directs"),R.string.project_agent_direct_unavailable);
            cards.removeAllViews();
            List<JSONObject> all=records(data.optJSONArray("sessions"));
            for(ProjectAgent role:PROJECT_AGENTS){
                List<JSONObject> assignments=records(data.optJSONArray(role.key()));
                List<JSONObject> sessions=new ArrayList<>(all);sessions.removeIf(s->!role.key().equals(s.optString("role")));
                JSONObject latest=sessions.isEmpty()?null:sessions.get(0);
                boolean scoped=role.key().equals("implementer")||role.key().equals("reviewer");
                ProjectAgentStatus status=projectAgentStatus(scoped,assignments.size(),latest);
                int border=scoped&&assignments.isEmpty()?IDLE_AGENT_BORDER:status.color()==MUTED?LINE:status.color();
                boolean working=scoped?assignments.stream().anyMatch(a->a.optBoolean("working",true))
                    :sessions.stream().anyMatch(s->switch(s.optString("state")){
                        case "accepted", "finalizing" -> true;
                        default -> false;
                    });
                JSONObject cleanup=IntentFlow.child(data.optJSONObject("cleanup"),role.key());
                addAgentCard(cards,role,status,border,online&&working,cleanup,()->{
                    if(scoped)agentAssignments(role.name(),assignments);
                    else if(ProjectEngineer.isEngineer(role.key()))openProjectEngineer(project);
                    else if(latest!=null)openAgentSession(project,role.key(),role.name(),latest,sessions);
                    else if("merger".equals(role.key()))projectMerger(project);
                    else new AlertDialog.Builder(this).setTitle(role.name()).setMessage(status.label()).setPositiveButton("Schließen",null).show();
                });
            }
        },()->renderDirectAgent(directCard,project,null,R.string.project_agent_load_failed));
    }
    private void renderDirectAgent(LinearLayout card,String project,JSONArray assignments,int missingStatus){
        card.removeAllViews();
        var role=new ProjectAgent("direct","Chats",R.drawable.ic_terminal_window,getString(R.string.project_agent_direct_description));
        List<JSONObject> directs=records(assignments);
        boolean available=online&&assignments!=null, working=available&&!directs.isEmpty();
        String label=available?getResources().getQuantityString(R.plurals.project_agent_direct_working,directs.size(),directs.size())
            :getString(online?missingStatus:R.string.project_agent_offline);
        int color=working?BLUE:online&&missingStatus==R.string.project_agent_load_failed?RED:MUTED;
        addAgentCard(card,role,new ProjectAgentStatus(label,color),available&&!working?IDLE_AGENT_BORDER:color==MUTED?LINE:color,
            working,null,()->{
                var dialog=new AlertDialog.Builder(this).setTitle(role.name()).setNegativeButton(android.R.string.cancel,null);
                if(!available)dialog.setMessage(label);
                else if(directs.isEmpty())dialog.setMessage(R.string.project_agent_direct_empty);
                else dialog.setItems(directs.stream().map(direct->{
                    String title=IntentFlow.field(direct,"title"),reference=IntentFlow.field(direct,"reference");
                    if(title.isEmpty())title=getString(R.string.project_agent_direct_fallback_title);
                    return reference.isEmpty()?title:reference+" · "+title;
                }).toArray(String[]::new),(d,index)->loadDirectSession(directs.get(index).optString("id"),project,null));
                dialog.show();
            });
    }
    private static ProjectAgentStatus projectAgentStatus(boolean scoped,int count,JSONObject latest){
        if(scoped)return new ProjectAgentStatus(count+" aktiv · im Rahmen eines Intents",count==0?MUTED:BLUE);
        if(latest==null)return new ProjectAgentStatus("Noch keine Session",MUTED);
        return switch(latest.optString("state")){
            case "accepted" -> new ProjectAgentStatus("In Arbeit",BLUE);
            case "waiting_input" -> new ProjectAgentStatus("Wartet auf Eingabe",PURPLE);
            case "finalizing" -> new ProjectAgentStatus("Wird abgeschlossen",BLUE);
            case "pending" -> new ProjectAgentStatus("Wartet auf Start",AMBER);
            case "failed" -> new ProjectAgentStatus("Letzter Lauf fehlgeschlagen",RED);
            default -> new ProjectAgentStatus("Bereit",GREEN);
        };
    }
    private void addAgentCard(LinearLayout list,ProjectAgent role,ProjectAgentStatus status,int border,boolean working,JSONObject cleanup,Runnable open){
        LinearLayout card=newIntentCard(border);
        LinearLayout header=new LinearLayout(this);
        header.setGravity(Gravity.CENTER_VERTICAL);
        header.setBaselineAligned(false);
        ImageView icon=icon(role.icon(),TEXT);
        var iconParams=new LinearLayout.LayoutParams(dp(18),dp(18));
        iconParams.setMarginEnd(dp(8));header.addView(icon,iconParams);
        FactoryStyle.updateAgentNavigationIcon(icon,working);
        TextView title=label(this,role.name(),LIST_CARD_TITLE_SIZE+2,TEXT);
        title.setIncludeFontPadding(false);
        title.setTypeface(android.graphics.Typeface.DEFAULT,android.graphics.Typeface.BOLD);
        truncate(title);title.setTooltipText(role.name());
        title.setOnClickListener(v->card.performClick());title.setFocusable(false);
        header.addView(title,new LinearLayout.LayoutParams(0,-2,1));
        boolean steerable=IntentFlow.factoryAgentName(role.key()).isEmpty();
        if(steerable){
            ImageView keyboard=icon(R.drawable.ic_keyboard,TEXT);
            keyboard.setTooltipText(getString(R.string.project_agent_steerable));
            keyboard.setOnClickListener(v->card.performClick());keyboard.setFocusable(false);
            var keyboardParams=new LinearLayout.LayoutParams(dp(18),dp(18));
            keyboardParams.setMarginStart(dp(8));header.addView(keyboard,keyboardParams);
        }
        card.addView(header,new LinearLayout.LayoutParams(-1,-2));
        TextView badge=intentCardStatusPill(this,"",status.label(),status.color());
        var badgeParams=new LinearLayout.LayoutParams(-2,-2);
        badgeParams.gravity=Gravity.START;
        badgeParams.topMargin=dp(4);card.addView(badge,badgeParams);
        badge.setOnClickListener(v->card.performClick());badge.setFocusable(false);
        TextView description=label(this,role.description(),LIST_CARD_DETAIL_SIZE,MUTED);
        var descriptionParams=new LinearLayout.LayoutParams(-1,-2);
        descriptionParams.topMargin=dp(4);card.addView(description,descriptionParams);
        String cleanupError=IntentFlow.field(cleanup,"error");
        if(!cleanupError.isEmpty())card.addView(label(this,cleanupError,LIST_CARD_DETAIL_SIZE,RED));

        String accessibility=role.name()+". "+(steerable?getString(R.string.project_agent_steerable)+". ":"")+status.label()+". "+role.description()+". "+cleanupError;
        card.setContentDescription(accessibility);
        for(int i=0;i<card.getChildCount();i++)card.getChildAt(i).setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        addClickableIntentCard(list,card,open);
    }
    private final Map<String,String> agentCleanupErrors=new HashMap<>();
    private void reportAgentCleanupErrors(String project,JSONObject data){
        JSONObject cleanup=data.optJSONObject("cleanup");
        for(String role:List.of("merger","engineer","orchestrator","memorizer","supervisor")){
            String key=project+"/"+role;
            String error=IntentFlow.field(IntentFlow.child(cleanup,role),"error");
            String previous=agentCleanupErrors.put(key,error);
            if(ProjectAutomation.newCleanupError(previous,error))toast(error);
        }
    }
    private void readProjectAgents(String project,int started,java.util.function.Consumer<JSONObject> render,Runnable onFailure){
        readProjectAgents(false,project,started,render,onFailure);
    }
    private void readProjectAgents(boolean navigation,String project,int started,java.util.function.Consumer<JSONObject> render,Runnable onFailure){
        Work read=()->{
            try{
                JSONObject data=api().request("GET","/v1/projects/"+project+"/agents",null);
                ui(()->{if(generation==started){if(navigation)loading(false);reportAgentCleanupErrors(project,data);render.accept(data);}});
            }catch(Exception failure){ui(()->{if(generation==started){
                if(navigation)loading(false);
                onFailure.run();
                reportReadFailure(failure,"Agenten konnten nicht geladen werden.");
                button("Erneut versuchen",this::projectAgents);
            }});}
        };
        if(navigation)navigationRead(read);else background(read);
    }
    private void agentAssignments(String title,List<JSONObject> assignments){
        AlertDialog.Builder dialog=new AlertDialog.Builder(this).setTitle(title).setNegativeButton("Schließen",null);
        if(assignments.isEmpty())dialog.setMessage("Keine aktiven Intents.");
        else dialog.setItems(assignments.stream().map(a->{
            String key=a.optString("key",""), name=a.optString("title");
            return key.isEmpty()?name:key+": "+name;
        }).toArray(String[]::new),(d,index)->{
            String id=assignments.get(index).optString("id");
            Runnable open=()->{JSONObject ticket=find("tickets",id);if(ticket!=null)openIntentCard(ticket);};
            if(selectedContext(id,null,open))open.run();
        });
        dialog.show();
    }
    private void openAgentSession(String project,String role,String name,JSONObject row,List<JSONObject> sessions){
        JSONObject currentEngineer=ProjectEngineer.direct(array("directs"),project);
        if(ProjectEngineer.isEngineer(role)&&row.optString("root").equals(IntentFlow.field(currentEngineer,"root_command_id"))){
            openProjectEngineer(project);return;
        }
        String root=row.optString("root"), id=row.optString("latest");
        Runnable open=()->openAgentSession(project,role,name,row,sessions);
        if(!selectedContext(null,root,"OpenCode",this::projectAgents,open))return;
        JSONObject command=find("commands",id);
        if(command==null){projectAgents();toast("Session ist nicht mehr verfügbar.");return;}
        if("merger".equals(role)&&sessions.get(0)==row)projectMerger(project);
        else session(command,null,this::projectAgents);
        addAgentSessionActions(screenHeader,project,role,name,row,sessions);
    }
    private void addAgentSessionActions(LinearLayout header,String project,String role,String name,JSONObject row,List<JSONObject> sessions){
        if("engineer".equals(role)){
            loadEngineerSessionActions(header,project,row.optString("root"));
            return;
        }
        HeaderNavigation.addAction(header,agentSessionPicker(project,role,name,row,sessions),false);
        addAgentSessionCleanup(header,project,role);
    }
    private ImageButton agentSessionPicker(String project,String role,String name,JSONObject row,List<JSONObject> sessions){
        return iconButton(R.drawable.ic_list_checks,"Sessions auswählen",()->showAgentSessionPicker(project,role,name,row,sessions));
    }
    private void showAgentSessionPicker(String project,String role,String name,JSONObject row,List<JSONObject> sessions){
        new AlertDialog.Builder(this).setTitle(name)
            .setSingleChoiceItems(sessions.stream().map(s->date(s.optLong("created_unix_ms"))).toArray(String[]::new),sessions.indexOf(row),
                (dialog,index)->{dialog.dismiss();openAgentSession(project,role,name,sessions.get(index),sessions);})
            .setNegativeButton("Schließen",null).show();
    }
    private ImageButton addAgentSessionCleanup(LinearLayout header,String project,String role){
        if(!"engineer".equals(role))showAgentCleanupNotice(project,role);
        String title="engineer".equals(role)?getString(R.string.engineer_clear_title)
            :"merger".equals(role)?"Integrator-Verlauf leeren":"Alte Sessions löschen";
        ImageButton delete=iconButton(header,"engineer".equals(role)?R.drawable.ic_plus:R.drawable.ic_trash,title,()->compactConfirmation(title,
            ("engineer".equals(role)
                ?getString(R.string.engineer_clear_confirmation)
                :"merger".equals(role)?"Beendete Integrator-Sessions und der Projektverlauf werden geleert. Laufende Arbeit ist geschützt. Intent-, Prüf- und Git-Protokolle bleiben erhalten."
                :"Ältere beendete OpenCode-Sessions dieser Rolle werden dauerhaft gelöscht. Die aktuelle Session, laufende Arbeit und Intent-Logs bleiben erhalten."),
                "engineer".equals(role)?getString(R.string.engineer_clear_action):"Löschen",()->{
                try{write("/v1/projects/"+project+"/agents/"+role+("engineer".equals(role)?"/reset":"/cleanup"),newRequest());}
                catch(Exception failure){toast("Löschauftrag konnte nicht gespeichert werden.");}
            }));
        delete.setEnabled(online);
        delete.setAlpha(online?1f:.5f);
        return delete;
    }
    private void showAgentCleanupNotice(String project,String role){
        String key=project+"/"+role;
        if(page.findViewWithTag("agent-cleanup/"+key)!=null)return;
        TextView notice=label(this,"",LIST_CARD_DETAIL_SIZE,RED);
        notice.setTag("agent-cleanup/"+key);
        String cached=agentCleanupErrors.getOrDefault(key,"");
        notice.setText(cached);notice.setVisibility(cached.isEmpty()?View.GONE:View.VISIBLE);
        page.addView(notice,0);
        int started=generation;
        Runnable poll=new Runnable(){
            @Override public void run(){
                if(generation!=started||isDestroyed())return;
                if(!foreground||!online){connectionHandler.postDelayed(this,5000);return;}
                background(()->{
                    JSONObject data=null;
                    try{data=api().request("GET","/v1/projects/"+project+"/agents",null);}
                    catch(Exception failure){android.util.Log.w("YoloForge","Cleanup status read failed",failure);}
                    JSONObject loaded=data;
                    ui(()->{
                        if(generation!=started||isDestroyed())return;
                        if(loaded!=null){
                            reportAgentCleanupErrors(project,loaded);
                            String error=IntentFlow.field(IntentFlow.child(loaded.optJSONObject("cleanup"),role),"error");
                            notice.setText(error);notice.setVisibility(error.isEmpty()?View.GONE:View.VISIBLE);
                        }
                        connectionHandler.postDelayed(this,5000);
                    });
                });
            }
        };
        poll.run();
    }
    private void loadEngineerSessionActions(LinearLayout header,String project,String root){
        addAgentSessionCleanup(header,project,"engineer");
        iconButton(header,R.drawable.ic_list_checks,"Sessions auswählen",()->{
            int started=generation;
            readProjectAgents(project,started,data->{
                List<JSONObject> sessions=new ArrayList<>(records(data.optJSONArray("sessions")));
                sessions.removeIf(s->!"engineer".equals(s.optString("role")));
                JSONObject selected=sessions.stream().filter(s->root.equals(s.optString("root"))).findFirst().orElse(null);
                showAgentSessionPicker(project,"engineer","Engineer",selected,sessions);
            },()->toast(getString(R.string.project_agent_load_failed)));
        });
    }
    private void openIntentIntegration(JSONObject ticket,Runnable back){
        IntentFlow.PhaseTab phase=new IntentFlow(snapshot).integrationTab(ticket);
        session(phase==null?null:phase.shown(null).run(),ticket,back,-1,true);
    }
    private void openOrchestrator(JSONObject ticket,Runnable back){
        session(null,ticket,back,-1,false,IntentPane.ORCHESTRATOR);
    }
    private JSONObject intentIntegrationData(JSONObject owner){
        JSONObject context=IntentFlow.child(snapshot,"_intent_context");
        return owner!=null&&IntentFlow.field(owner,"id").equals(IntentFlow.field(IntentFlow.child(context,"intent"),"id"))
            ?IntentFlow.child(context,"integration"):null;
    }
    private void intentIntegrationLabel(LinearLayout target,String text,int color){
        TextView row=OpenCodeTranscript.mono(this,text,color);
        OpenCodeTranscript.insetLog(row);
        addControl(target,row,true);
    }
    private void intentDetailBlankLine(LinearLayout target){
        int height=OpenCodeTranscript.mono(this," ",TEXT).getLineHeight();
        target.addView(new android.widget.Space(this),new LinearLayout.LayoutParams(-1,height));
    }
    private void intentDetailToggle(LinearLayout target,String name,boolean enabled){
        TextView row=OpenCodeTranscript.mono(this,name+": \ufffc",MUTED);
        var symbol=getDrawable(enabled?R.drawable.ic_check_circle:R.drawable.ic_x).mutate();
        symbol.setTint(enabled?GREEN:MUTED);
        symbol.setBounds(0,0,row.getLineHeight(),row.getLineHeight());
        var caption=new android.text.SpannableString(row.getText());
        caption.setSpan(new android.text.style.ImageSpan(symbol,android.text.style.ImageSpan.ALIGN_BOTTOM),
            caption.length()-1,caption.length(),android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        row.setText(caption);
        row.setTextIsSelectable(false);
        row.setContentDescription(name+": "+(enabled?"Aktiviert":"Deaktiviert"));
        OpenCodeTranscript.insetLog(row);
        addControl(target,row,true);
    }
    private void promptImageThumbnails(LinearLayout target,List<JSONObject> images,boolean inset){
        promptImageThumbnails(target,images,inset,null);
    }
    private void promptImageThumbnails(LinearLayout target,List<JSONObject> images,boolean inset,Runnable changed){
        if(images.isEmpty())return;
        var strip=new HorizontalScrollView(this);
        if(inset)OpenCodeTranscript.insetLog(strip);
        var tiles=new LinearLayout(this);
        strip.addView(tiles);
        int size=dp(80);
        for(JSONObject image:images){
            ImageView tile=ImageAttachments.thumbnail(this,image,()->promptImageBytes(image),
                ()->previewImage(image,true,changed==null?null:()->{images.remove(image);changed.run();}));
            var params=new LinearLayout.LayoutParams(size,size);
            params.setMarginEnd(dp(8));
            tiles.addView(tile,params);
        }
        if(inset)addControl(target,strip,true);
        else target.addView(strip,new LinearLayout.LayoutParams(-1,-2));
    }
    private static String sessionRoot(JSONObject command){
        JSONObject spec=command.optJSONObject("agent_spec");
        JSONObject continuation=spec==null?null:spec.optJSONObject("continuation");
        return continuation==null?command.optString("id"):continuation.optString("root_command_id",command.optString("id"));
    }
    private String sessionTitle(JSONObject command){
        if("release-agent".equals(IntentFlow.role(command)))return IntentFlow.runRole(command);
        JSONObject progress=command.optJSONObject("agent_progress"), titles=snapshot.optJSONObject("session_titles");
        if(titles!=null){
            String id=progress==null?"":progress.optString("session_id");
            if(id.isEmpty())id="ses_factory_"+sessionRoot(command).replace("-","");
            String title=titles.optString(id);
            if(!title.isEmpty())return title;
        }
        JSONObject stream=find("streams",command.optString("stream_id"));
        return stream==null?"OpenCode":stream.optString("goal","OpenCode");
    }
    private boolean sessionClosed(JSONObject command){
        for(JSONObject closure:records(array("session_closures")))
            if(sessionRoot(command).equals(closure.optString("root_command_id")))return true;
        for(JSONObject direct:records(array("directs")))
            if(command.optString("id").equals(direct.optString("current_command_id")))return "archived".equals(direct.optString("state"));
        return false;
    }
    private static List<JSONObject> records(JSONArray input){
        List<JSONObject> list=new ArrayList<>();
        if(input!=null)for(int i=0;i<input.length();i++){JSONObject obj=input.optJSONObject(i);if(obj!=null)list.add(obj);}
        return list;
    }
    private void createDirect(){
        if(!online||projectId==null)return;
        try{write("/v1/directs",new JSONObject().put("request_id",UUID.randomUUID().toString()).put("project_id",projectId));}
        catch(Exception e){toast("Chat konnte nicht angelegt werden.");}
    }
    private void sessionList(){
        if(showEmptyProjectPage())return;
        section=Section.SESSIONS;
        if(!scopedView("sessions","","directs",sessionArchive,"active",this::sessionList))return;
        sectionScreen("Chats");
        JSONObject project=find("projects",projectId);
        if(project==null){text("Wähle im Menü ein Projekt aus.");return;}
        List<JSONObject> directs=records(array("directs")).stream()
            .filter(d->projectId.equals(d.optString("project_id"))&&!d.optBoolean("release_agent")).collect(java.util.stream.Collectors.toList());
        IntentFlow flow=new IntentFlow(snapshot);
        JSONObject counts=snapshot.optJSONObject("_direct_counts");
        LinearLayout tabs=new LinearLayout(this);addTabs(tabs,0);
        for(int i=0;i<2;i++){
            boolean archive=i==1;
            int count=counts==null?-1:counts.optInt(archive?"archive":"active",-1);
            addFilterTab(tabs,archive?"Archiviert":"Offen",count,
                sessionArchive==archive,()->{sessionArchive=archive;sessionList();});
        }
        LinearLayout list=new LinearLayout(this);list.setOrientation(LinearLayout.VERTICAL);page.addView(list);
        boolean empty=true;
        for(JSONObject direct:directs){
            if(sessionArchive!="archived".equals(direct.optString("state")))continue;
            JSONObject run=find("commands",IntentFlow.field(direct,"current_command_id"));
            var status=flow.directActivity(direct,run,online,false,false);
            JSONObject spec=IntentFlow.spec(run);
            String prompt=spec!=null&&spec.has("user_prompt")?IntentFlow.field(spec,"user_prompt"):IntentFlow.field(spec,"prompt");
            sessionListCard(list,IntentFlow.field(direct,"reference"),flow.directTitle(direct),
                prompt,"Chat",status.label(),status.color(),IntentFlow.field(direct,"root_command_id"),run,
                direct.optLong("created_unix_ms"),()->directSession(direct));
            empty=false;
        }
        if(empty)emptyList(list,"Keine Chats in dieser Ansicht.");
        pageNavigation(this::sessionList);
    }
    private void sessionListCard(LinearLayout list,String reference,String title,String preview,String role,
                                 String status,int color,String root,JSONObject run,long created,Runnable open){
        LinearLayout card=newIntentCard(color);
        String tokens=TokenTotals.label(snapshot,"by_session",root);
        addIntentCardHeader(card,reference,status,color,null,tokens);
        TextView body=addIntentCardTitle(card,title,false);
        body.setTooltipText(title);
        addIntentListPreview(card,preview);
        long activity=created;
        if(run!=null){
            activity=Math.max(activity,run.optLong("created_unix_ms"));
            JSONObject changes=snapshot.optJSONObject("session_activity_unix_ms");
            String nativeId=IntentFlow.field(run.optJSONObject("agent_progress"),"session_id");
            if(nativeId.isEmpty())nativeId="ses_factory_"+root.replace("-","");
            if(changes!=null)activity=Math.max(activity,changes.optLong(nativeId));
        }
        List<String> metadata=new ArrayList<>();
        if(!role.isEmpty())metadata.add(role);
        if(activity>0)metadata.add("Zuletzt aktiv "+date(activity));
        if(!metadata.isEmpty())card.addView(label(this,String.join(" · ",metadata),FLOW_META_SIZE,MUTED));
        card.setContentDescription(title);
        finishIntentCard(list,card,body,false,open);
    }
    private void rememberOverviewScroll(){
        if(overviewScrolls!=null)for(int i=0;i<overviewScrolls.length;i++){
            ScrollView scroll=overviewScrolls[i];
            if(scroll.isLaidOut())overviewScrollY[i]=scroll.getScrollY();
        }
    }
    private void overview(){overview(false);}
    private void overview(boolean reopenMenu){
        overview(reopenMenu,null);
    }
    private void overview(boolean reopenMenu,OverviewMotion.Snapshot previous){
        if(showEmptyProjectPage())return;
        section=Section.OVERVIEW;
        if(projectId==null){
            viewQuery=new JSONObject();viewKey="";
            sectionScreen("Overview");
            text("Wähle im Menü ein Projekt aus.");
            return;
        }
        if(!scopedView("overview","","",false,"active",()->overview(reopenMenu)))return;
        LinearLayout header=sectionScreen("Overview",false,find("projects",projectId));
        projectEngineerHeader(header);
        if(reopenMenu)frame.post(()->{if("Overview".equals(screenTitle))openFlyout();});
        JSONObject projectMetadata=IntentFlow.child(IntentFlow.child(snapshot,"_project_picker"),projectId);
        if(projectMetadata!=null&&!projectMetadata.isNull("validation_script")
            &&!projectMetadata.optBoolean("validation_script",true)){
            LinearLayout notice=new LinearLayout(this);
            notice.setOrientation(LinearLayout.VERTICAL);
            notice.setPadding(dp(12),dp(10),dp(12),dp(10));
            notice.setBackground(FactoryStyle.fill(this,(AMBER&0x00ffffff)|0x20000000,8));
            notice.addView(label(this,getString(R.string.overview_missing_validation),14,AMBER));
            TextView engineerLink=label(this,getString(R.string.overview_create_validation),14,BLUE);
            engineerLink.setPaintFlags(engineerLink.getPaintFlags()|android.graphics.Paint.UNDERLINE_TEXT_FLAG);
            engineerLink.setPadding(0,dp(8),0,0);
            engineerLink.setOnClickListener(view->openProjectEngineer(projectId));
            notice.addView(engineerLink);
            page.addView(notice);
        }
        int count=OVERVIEW_STAGES.length;
        OverviewLane[] lanes=new OverviewLane[count];
        overviewScrolls=new ScrollView[count];
        FrameLayout board=new FrameLayout(this);
        OverviewMotion motion=new OverviewMotion(board,count);
        overviewMotion=motion;
        ViewPager pager=new ViewPager(this){
            @Override public void requestDisallowInterceptTouchEvent(boolean disallow){
                // A lane may still be flinging when the next gesture starts. Let the pager
                // classify the new gesture: ViewPager already leaves vertical drags to the lane.
                super.requestDisallowInterceptTouchEvent(false);
            }
        };
        pager.setId(View.generateViewId());pager.setOffscreenPageLimit(count-1);
        pager.setOverScrollMode(View.OVER_SCROLL_NEVER);
        pager.setPadding(dp(OverviewLane.PAGE_PEEK),0,dp(OverviewLane.PAGE_PEEK),0);
        pager.setClipToPadding(false);
        for(int i=0;i<count;i++){
            OverviewLane lane=new OverviewLane(this,OVERVIEW_STAGES[i],OVERVIEW_ICONS[i],i>0,i<count-1);
            ScrollView scroll=lane.scroll;
            int offset=overviewScrollY[i];
            if(offset>0)scroll.addOnLayoutChangeListener(new View.OnLayoutChangeListener(){
                @Override public void onLayoutChange(View view,int l,int t,int r,int b,int ol,int ot,int or,int ob){
                    scroll.removeOnLayoutChangeListener(this);scroll.scrollTo(0,offset);
                }
            });
            scroll.setOnScrollChangeListener((view,x,y,oldX,oldY)->{
                if(motion.isRunning())motion.finish();
            });
            lanes[i]=lane;overviewScrolls[i]=scroll;
        }
        pager.setAdapter(new PagerAdapter(){
            @Override public int getCount(){return count;}
            @Override public boolean isViewFromObject(View view,Object item){return view==item;}
            @Override public Object instantiateItem(ViewGroup parent,int position){parent.addView(lanes[position]);return lanes[position];}
            @Override public void destroyItem(ViewGroup parent,int position,Object item){parent.removeView((View)item);}
        });
        pager.setCurrentItem(overviewStage,false);
        pager.addOnPageChangeListener(new ViewPager.SimpleOnPageChangeListener(){
            @Override public void onPageSelected(int position){overviewStage=position;}
            @Override public void onPageScrollStateChanged(int state){
                if(state==ViewPager.SCROLL_STATE_DRAGGING)motion.finish();
            }
        });
        board.addView(pager,new FrameLayout.LayoutParams(-1,-1));
        page.addView(board,new LinearLayout.LayoutParams(-1,-1));
        Runnable render=()->renderStages(lanes,motion);
        ImageButton menu=iconButton(header,R.drawable.ic_dots_three,"Overview-Optionen",null);
        menu.setOnClickListener(v->showOverviewOptions(menu,render));
        String project=projectId;
        ImageButton integrator=iconButton(header,R.drawable.ic_terminal_window,"Integrator öffnen",()->projectMerger(project));
        actionAvailability(integrator,!online?"Keine Verbindung zur Factory."
            :!new IntentFlow(snapshot).supports(ProjectAutomation.MERGER_CAPABILITY)?"Diese Factory-Version unterstützt den Integrator noch nicht.":null,
            "Integrator öffnen");
        render.run();
        if(previous!=null&&!previous.positions().isEmpty())motion.playFrom(previous,lanes[0].scroll);
    }
    private void showOverviewOptions(View anchor,Runnable render){
        OverflowMenu.open(anchor,menu->{
            menu.toggle("Aktuellen Session-Text in den Kacheln anzeigen",overviewPreview,null,
                checked->{overviewPreview=checked;render.run();});
        });
    }
    private void renderStages(OverviewLane[] columns,OverviewMotion motion){
        motion.clear();
        overviewTargets.clear();
        IntentFlow flow=new IntentFlow(snapshot);
        List<List<JSONObject>> lanes=new ArrayList<>();
        for(String title:OVERVIEW_STAGES)lanes.add(new ArrayList<>());
        for(JSONObject t:records(array("tickets"))){
            if(!Objects.equals(projectId,t.optString("project_id")))continue;
            if(overviewDismissals.hidden(overviewCloseKey(t.optString("id"))))continue;
            int stage=flow.stage(t);
            if(stage>=0)lanes.get(stage).add(t);
        }
        JSONObject project=find("projects",projectId);
        int implementationLimit=project==null?0:project.optInt("max_sessions");
        for(int i=0;i<OVERVIEW_STAGES.length;i++){
            int stage=i;
            List<JSONObject> lane=lanes.get(i);
            flow.sortOverviewLane(i,lane);
            OverviewLane column=columns[i];
            column.setCount(lane.size(),
                i==IntentFlow.EXECUTION?implementationLimit:0);
            for(JSONObject ticket:lane)motion.track(ticket.optString("id"),stage);
            column.setCards(lane.size(),overviewExpanded[i],
                index->{
                    JSONObject ticket=lane.get(index);
                     motion.add(ticket.optString("id"),stage,intentCard(column.cards,flow,ticket,overviewPreview));
                    if(overviewDismissals.takeReturn(overviewCloseKey(ticket.optString("id"))))motion.enter(ticket.optString("id"));
                },()->{
                    overviewExpanded[stage]=!overviewExpanded[stage];
                    renderStages(columns,motion);
                });
        }
    }
    private void overviewIndicator(IntentFlow flow,LinearLayout row){
        if(!online||projectId==null)return;
        addOverviewIndicator(row,flow.overviewAttention(projectId),"Overview");
    }
    private void addOverviewIndicator(LinearLayout row,IntentFlow.OverviewAttention attention,String label){
        if(attention==null)return;
        ImageView status=icon(attention.icon(),attention.color);
        status.setTooltipText(attention.hint);row.setContentDescription(label+" · "+attention.hint);
        row.addView(status,new LinearLayout.LayoutParams(dp(18),dp(18)));
        animateNavigationGear(status,attention==IntentFlow.OverviewAttention.WORKING
            ||attention==IntentFlow.OverviewAttention.WAITING);
    }
    private static void animateNavigationGear(ImageView icon,boolean working){
        icon.clearAnimation();
        if(!working||!android.animation.ValueAnimator.areAnimatorsEnabled())return;
        var spin=new android.view.animation.RotateAnimation(0,360,
            android.view.animation.Animation.RELATIVE_TO_SELF,0.5f,
            android.view.animation.Animation.RELATIVE_TO_SELF,0.5f);
        spin.setDuration(2400);
        spin.setRepeatCount(android.view.animation.Animation.INFINITE);
        spin.setInterpolator(new android.view.animation.LinearInterpolator());
        icon.startAnimation(spin);
    }
    private static String ticketReference(JSONObject ticket){
        return IntentFlow.field(ticket,"key");
    }
    private LinearLayout intentCard(LinearLayout list,IntentFlow flow,JSONObject ticket,boolean preview){
        int statusColor=IntentFlow.intentColor(ticket);
        boolean overview=section==Section.OVERVIEW;
        JSONObject run=flow.currentRun(ticket), command=flow.command(ticket);
        JSONObject assigned=run!=null?run:command;
        String runnerId=flow.cardRunnerId(ticket,assigned);
        String actor=intentRunnerLabel(runnerId);
        JSONObject profile=IntentFlow.child(IntentFlow.spec(assigned),"profile");
        if(profile==null)profile=IntentFlow.child(flow.find("projects",ticket.optString("project_id")),"profile");
        String model=intentModel(profile,"provider_id");
        LinearLayout card=newIntentCard(statusColor);
        ImageButton action=null;
        if(IntentFlow.permits(ticket,"accept")){
            action=FactoryStyle.intentCardAcceptAction(this,R.drawable.ic_check_circle,IntentAction.Accept.label);
            bindIntentAcceptButton(action,flow,ticket);
        }
        addIntentCardHeader(card,ticketReference(ticket),flow.status(ticket),statusColor,null,
            overview?"":TokenTotals.intent(snapshot,ticket));
        String closeError=overviewDismissals.error(overviewCloseKey(ticket.optString("id")));
        if(overview&&closeError!=null)card.addView(label(this,closeError,12,RED));
        TextView body=addIntentCardTitle(card,"",overview);
        bindIntentTitle(body,ticket,false,card);
        TextView meta=label(this,actor+(model.isEmpty()?"":" · "+model),FLOW_META_SIZE,MUTED);truncate(meta);
        JSONObject activityRun=flow.overviewActivityRun(ticket);
        List<String> gitCommands=flow.overviewGitCommands(ticket);
        boolean inlinePreview=preview&&(activityRun!=null||!gitCommands.isEmpty());
        if(!overview||inlinePreview){meta.setPadding(0,dp(4),0,0);card.addView(meta);}
        if(!overview)addIntentListPreview(card,intentPrompt(ticket));
        TextView footerText=overview?(inlinePreview?null:meta):intentListFooterText(ticket);
        if(inlinePreview){
            LinearLayout previewPanel=new LinearLayout(this);previewPanel.setOrientation(LinearLayout.VERTICAL);
            previewPanel.setVisibility(View.GONE);
            LinearLayout.LayoutParams previewParams=new LinearLayout.LayoutParams(-1,-2);
            previewParams.topMargin=dp(8);card.addView(previewPanel,previewParams);
            TextView agent=label(this,activityRun==null?"Git Merge":IntentFlow.runRole(activityRun),12,MUTED);
            previewPanel.addView(agent,new LinearLayout.LayoutParams(-1,-2));
            LinearLayout trail=new LinearLayout(this);trail.setOrientation(LinearLayout.VERTICAL);
            trail.setPadding(dp(6),dp(6),dp(6),dp(6));trail.setBackground(fill(this,android.graphics.Color.BLACK,5));
            previewPanel.addView(trail,new LinearLayout.LayoutParams(-1,-2));
            List<TextView> lines=new ArrayList<>();
            for(int i=0;i<3;i++){
                TextView line=label(this,"",12,TEXT);
                line.setTypeface(android.graphics.Typeface.MONOSPACE);line.setIncludeFontPadding(false);
                line.setLines(1);line.setHorizontallyScrolling(true);line.setEllipsize(null);
                trail.addView(line,new LinearLayout.LayoutParams(-1,-2));lines.add(line);
            }
            OverviewTarget target=new OverviewTarget(previewPanel,lines);
            if(activityRun!=null)loadOverviewText(flow,activityRun,target);
            else target.show(gitCommands.stream().map(line->new OpenCodeTranscript.PreviewLine(line,MUTED,false)).toList());
        }
        String milestones=addIntentMilestones(card,footerText,IntentFlow.state(ticket),flow.milestoneWorking(ticket));
        String promptPreview=detailPreview(intentPrompt(ticket));
        String tooltip=TokenTotals.intentTooltip(snapshot,ticket,flow.statusDescription(ticket));
        FactoryStyle.statusTooltip(card,tooltip,statusColor);
        FactoryStyle.statusTooltip(body,tooltip,statusColor);
        finishIntentCard(list,card,body,overview,()->{
            if(!overview){openIntentCard(ticket);return;}
            overviewSession=true;session(run,ticket,this::overview);
        });
        if(action!=null)return FactoryStyle.attachIntentCardAction(list,card,action);
        return card;
    }
    private String addIntentMilestones(LinearLayout card,TextView metadata,IntentState status,boolean working){
        int[] icons={R.drawable.ic_clock,R.drawable.ic_gear_six,R.drawable.ic_shield_check,
            R.drawable.ic_plugs_connected,R.drawable.ic_check_circle};
        int[] names={R.string.milestone_queued,R.string.milestone_implemented,R.string.milestone_reviewed,
            R.string.milestone_integrated,R.string.milestone_accepted};
        LinearLayout row=new LinearLayout(this);
        row.setGravity(Gravity.END|Gravity.CENTER_VERTICAL);
        row.setBaselineAligned(false);
        if(metadata!=null){
            truncate(metadata);
            row.addView(metadata,new LinearLayout.LayoutParams(0,-2,1));
        }
        LinearLayout milestones=new LinearLayout(this);
        milestones.setLayoutDirection(View.LAYOUT_DIRECTION_LTR);
        StringJoiner summary=new StringJoiner(" · ");
        for(int i=0;i<icons.length;i++){
            IntentFlow.MilestoneStatus state=IntentFlow.milestoneStatus(status,working,i);
            summary.add(getString(R.string.milestone_summary,getString(names[i]),getString(state.label)));
            ImageView image=icon(icons[i],state.color);
            var params=new LinearLayout.LayoutParams(dp(14),dp(14));
            params.setMarginStart(dp(i==0?0:4));
            milestones.addView(image,params);
            if(state==IntentFlow.MilestoneStatus.WORKING&&online)pulseWorkIcon(image);
        }
        milestones.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_YES);
        milestones.setContentDescription(summary.toString());
        var params=new LinearLayout.LayoutParams(-2,-2);
        params.setMarginStart(dp(metadata==null?0:8));
        row.addView(milestones,params);
        var footer=new LinearLayout.LayoutParams(-1,-2);
        footer.topMargin=dp(4);
        card.addView(row,footer);
        return summary.toString();
    }
    private LinearLayout newIntentCard(int statusColor){
        LinearLayout card=new LinearLayout(this);card.setOrientation(LinearLayout.VERTICAL);
        card.setBackground(intentCardBackground(this,statusColor));
        card.setPadding(dp(12),dp(12),dp(12),dp(12));
        return card;
    }
    private void addIntentCardHeader(LinearLayout card,String reference,String status,int color,ImageButton action){
        addIntentCardHeader(card,reference,status,color,action,"");
    }
    private void addIntentCardHeader(LinearLayout card,String reference,String status,int color,ImageButton action,String tokens){
        LinearLayout row=new LinearLayout(this);
        row.setGravity(Gravity.CENTER_VERTICAL);
        card.addView(row,new LinearLayout.LayoutParams(-1,-2));
        FrameLayout header=new FrameLayout(this);
        row.addView(header,new LinearLayout.LayoutParams(0,-2,1));
        if(!tokens.isEmpty()){
            TextView pill=intentCardStatusPill(this,"",tokens,MUTED);
            var params=new LinearLayout.LayoutParams(-2,-2);
            params.setMarginStart(dp(8));
            row.addView(pill,params);
        }
        TextView badge=intentCardStatusPill(this,reference,status,color);
        var badgeParams=new FrameLayout.LayoutParams(-2,-2,Gravity.START|Gravity.CENTER_VERTICAL);
        if(action!=null){
            var size=action.getLayoutParams();
            badgeParams.setMarginEnd(size.width+dp(4));
            header.addView(action,new FrameLayout.LayoutParams(size.width,size.height,Gravity.END|Gravity.CENTER_VERTICAL));
        }
        header.addView(badge,badgeParams);
        badge.setOnClickListener(v->card.performClick());
        badge.setFocusable(false);
    }
    private TextView addIntentCardTitle(LinearLayout card,String title,boolean overview){
        TextView body=label(this,title,overview?FLOW_TITLE_SIZE:LIST_CARD_TITLE_SIZE,TEXT);truncate(body);
        var bodyParams=new LinearLayout.LayoutParams(-1,-2);
        bodyParams.topMargin=dp(4);
        card.addView(body,bodyParams);
        return body;
    }
    private void finishIntentCard(LinearLayout list,LinearLayout card,TextView body,boolean overview,Runnable open){
        if(!overview){
            // The title's tooltip makes it handle touch events itself.
            body.setOnClickListener(v->card.performClick());
            body.setFocusable(false);
            body.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        }
        addClickableIntentCard(list,card,open);
    }
    private void addClickableIntentCard(LinearLayout list,LinearLayout card,Runnable open){
        card.setFocusable(true);card.setOnClickListener(v->open.run());
        LinearLayout.LayoutParams params=new LinearLayout.LayoutParams(-1,-2);
        params.bottomMargin=dp(10);list.addView(card,params);
    }
    private void openIntentCard(JSONObject ticket){
        if(IntentFlow.state(ticket)==IntentState.Draft){
            if(online)beginDraftEdit(ticket);else intentDetails(ticket);
            return;
        }
        String id=ticket.optString("id");
        JSONObject run=new IntentFlow(snapshot).currentRun(ticket);
        if(run!=null||finishedIntent(ticket)){session(run,ticket,this::project);return;}
        // Archived pages only carry the Intent row, not its execution context.
        if(!IntentFlow.field(ticket,"execution_command").isEmpty()&&
            !selectedContext(id,null,"OpenCode",this::project,()->{JSONObject loaded=find("tickets",id);if(loaded!=null)openIntentCard(loaded);}))return;
        session(null,ticket,this::project);
    }
    private static boolean finishedIntent(JSONObject ticket){
        return ticket!=null&&List.of("done","cancelled").contains(IntentFlow.state(ticket).lifecycle);
    }
    private void addIntentListPreview(LinearLayout card,String text){
        String prompt=IntentFlow.listPreview(text);
        if(!prompt.isEmpty()){
            TextView preview=label(this,prompt,LIST_CARD_DETAIL_SIZE,TEXT);
            preview.setMaxLines(3);preview.setEllipsize(android.text.TextUtils.TruncateAt.END);
            card.addView(preview);
        }
    }
    private TextView intentListFooterText(JSONObject ticket){
        int attachments=ticket.optInt("attachment_count",records(ticket.optJSONArray("files")).size()+records(ticket.optJSONArray("images")).size());
        String date=ticket.optLong("created_unix_ms")==0?"":" · "+date(ticket.optLong("created_unix_ms"));
        return label(this,attachments+(attachments==1?" Anhang":" Anhänge")+date,FLOW_META_SIZE,MUTED);
    }
    private record OverviewTarget(View panel,List<TextView> rows){
        void show(List<OpenCodeTranscript.PreviewLine> lines){
            panel.setVisibility(lines.isEmpty()?View.GONE:View.VISIBLE);
            for(int i=0;i<rows.size();i++){
                TextView row=rows.get(i);
                var line=i<lines.size()?lines.get(i):null;
                row.setText(line==null?"":line.text());
                if(line!=null)row.setTextColor(line.color());
                OpenCodeRowActivity.set(row,line!=null&&line.active());
            }
        }
    }
    private void loadOverviewText(IntentFlow flow,JSONObject run,OverviewTarget target){
        String id=run.optString("id");
        List<OpenCodeTranscript.PreviewLine> cached=overviewText.get(id);
        if(cached!=null)target.show(cached);
        if(overviewText.isFresh(id))return;
        if(!online)return;
        overviewTargets.computeIfAbsent(id,key->new ArrayList<>()).add(target);
        if(!overviewReading.add(id))return;
        JSONObject source=snapshot;
        List<String> sources=ConversationHistory.sources(flow,run);
        previewWorker.execute(()->{
            ConversationHistory.Page page=null;
            try{
                page=new ConversationHistory.Reader().read(api(),sources,false,IntentFlow.live(run)?id:"");
            }catch(Exception e){android.util.Log.w("YoloForge","Overview preview read failed",e);}
            ConversationHistory.Page result=page;
            ui(()->{
                overviewReading.remove(id);List<OverviewTarget> targets=overviewTargets.remove(id);
                if(targets==null)return;
                if(source!=snapshot){
                    IntentFlow current=new IntentFlow(snapshot);JSONObject currentRun=current.find("commands",id);
                    if(currentRun!=null)for(OverviewTarget waiting:targets)loadOverviewText(current,currentRun,waiting);
                    return;
                }
                if(result==null)return;
                LinearLayout transcript=new LinearLayout(this);
                OpenCodeTranscript renderer=null;String execution=null;
                for(var row:result.messages()){
                    if(!row.source().equals(execution)){
                        if(renderer!=null)renderer.finish(false);execution=row.source();
                        renderer=new OpenCodeTranscript(transcript,IntentFlow.spec(flow.find("commands",execution)),new HashSet<>(),file->{})
                            .execution(flow.find("commands",execution));
                    }
                    renderer.append(row.value(),row.value().optString("id",execution+"/"+row.sequence()));
                }
                if(renderer!=null)renderer.finish();
                List<OpenCodeTranscript.PreviewLine> lines=OpenCodeTranscript.previewLines(transcript);
                overviewText.put(id,lines);for(OverviewTarget waiting:targets)waiting.show(lines);
            });
        });
    }
    private void openProjectEngineer(String project){
        JSONObject existing=ProjectEngineer.direct(array("directs"),project);
        if(existing!=null&&!IntentFlow.field(existing,"root_command_id").isEmpty()){directSession(existing);return;}
        releaseWrite("POST","/v1/projects/"+project+"/project-engineer",null);
    }
    private void projectMerger(String project){projectMerger(project,-1);}
    private TextView factoryAgentNotice(String agent){
        TextView notice=label(this,"Der "+agent+" ist ein Factory-Agent und kann nicht direkt gesteuert werden.",14,MUTED);
        notice.setPadding(dp(13),dp(11),dp(13),dp(11));
        notice.setBackgroundColor(PANEL);
        return notice;
    }
    private void projectMerger(String project,long validationIntegration){
        LinearLayout header=conversationScreen("Integrator",this::showSection,find("projects",project));
        LinearLayout timeline=conversationTranscript();
        if(!new IntentFlow(snapshot).supports(ProjectAutomation.MERGER_CAPABILITY)){
            addControl(timeline,label(this,"Diese Factory-Version unterstützt den Integrator noch nicht.",14,TEXT),true);return;
        }
        TextView status=label(this,"Integrator-Daten werden geladen …",14,MUTED);
        LinearLayout loading=column();timeline.addView(loading);
        loading.addView(label(this,"Integrator-Verlauf laden",14,TEXT));loading.addView(status);
        Button retryMerger=FactoryStyle.button(this,"Integrator-Vorbereitung erneut starten",false);
        retryMerger.setVisibility(View.GONE);
        retryMerger.setOnClickListener(v->{try{write("/v1/projects/"+project+"/merger/retry",newRequest());}
            catch(Exception failure){toast("Integrator-Wiederholung konnte nicht vorbereitet werden.");}});
        mergerTimeline=new MergerTimeline(project,validationIntegration,timeline,status,retryMerger);
        MergerTimeline active=mergerTimeline;
        ImageButton actions=iconButton(header,R.drawable.ic_dots_three,"OpenCode-Aktionen",null);
        OverflowMenu.bind(actions,menu->{
            String blocked=!online?"Keine Verbindung zur Factory.":!new IntentFlow(snapshot).supports("session-options-v1")?
                "Factory aktualisieren.":active.root.isEmpty()?"Die OpenCode-Session wurde noch nicht gestartet.":null;
            menu.action("Modell ändern",0,blocked,()->loadSessionOptions(null,true,project,active.root,()->mergerTimeline==active));
            menu.action("MCPs ändern",0,blocked,()->loadSessionOptions(null,false,project,active.root,()->mergerTimeline==active));
        });
        mergerTimeline.schedule(0);
    }
    private final class MergerTimeline implements Runnable {
        final String project;
        final LinearLayout timeline;
        final TextView status;
        final Button retryMerger;
        final Set<String> expanded=new HashSet<>();
        final ProjectAutomation.TaskList tasks=new ProjectAutomation.TaskList();
        final Map<Long,Long> taskGitNext=new HashMap<>();
        final Set<Long> taskGitLoading=new HashSet<>();
        final Map<Long,String> taskGitErrors=new HashMap<>();
        JSONObject lastView;
        final ConversationHistory.Reader history=new ConversationHistory.Reader(true);
        final Map<String,JSONObject> specs=new HashMap<>();
        ConversationHistory.Page nativePage=new ConversationHistory.Page(List.of(),false,false);
        String nativeRoot="";
        boolean older;
        long before,tasksBefore,focusIntegration,clearedThrough;
        boolean reading;
        boolean intentScoped;
        String renderedPage,root="";
        MergerTimeline(String project,long focusIntegration,LinearLayout timeline,TextView status,Button retryMerger){
            this.project=project;this.focusIntegration=focusIntegration;this.timeline=timeline;this.status=status;this.retryMerger=retryMerger;
        }
        MergerTimeline(String project,LinearLayout timeline){
            this(project,-1,timeline,null,null);
            intentScoped=true;
        }
        boolean current(){return mergerTimeline==this||liveConversation!=null&&liveConversation.intentMerger==this;}
        void redraw(){if(lastView!=null){if(intentScoped)renderIntent(lastView,nativePage);else render(lastView);}}
        void renderIntent(JSONObject view,ConversationHistory.Page page){
            intentScoped=true;lastView=view;nativePage=page;
            Set<String> owned=new HashSet<>();
            for(JSONObject task:records(view.optJSONArray("tasks")))owned.add("integration/"+task.optLong("integration"));
            tasks.tasks.keySet().retainAll(owned);
            tasks.commands.values().removeIf(owner->!owned.contains(owner));
            nativePage=new ConversationHistory.Page(ProjectAutomation.ownedMessages(view,page.messages()),
                page.hasOlder(),page.confirmedEmpty(),page.prompts());
            invalidateTaskGit(view);
            for(JSONObject command:records(array("commands")))specs.put(command.optString("id"),IntentFlow.spec(command));
            timeline.removeAllViews();
            showTasks(view,ProjectAutomation.timeline(view));
        }
        void invalidateTaskGit(JSONObject view){
            for(JSONObject metadata:records(view.optJSONArray("tasks"))){
                long id=metadata.optLong("integration");
                ProjectAutomation.Task previous=tasks.tasks.get("integration/"+id);
                if(previous==null||previous.metadata==null)continue;
                JSONObject old=IntentFlow.child(previous.metadata,"progress"),next=IntentFlow.child(metadata,"progress");
                if(!old.optString("status").equals(next.optString("status"))
                    ||!old.optString("commit").equals(next.optString("commit"))
                    ||old.optBoolean("working")!=next.optBoolean("working")){
                    taskGitNext.remove(id);taskGitErrors.remove(id);
                }
            }
        }
        void schedule(long delay){if(foreground&&!reading&&mergerTimeline==this){connectionHandler.removeCallbacks(this);connectionHandler.postDelayed(this,delay);}}
        void page(long cursor){before=cursor;schedule(0);}
        void taskGit(long integration,long cursor){
            if(!taskGitLoading.add(integration))return;
            taskGitErrors.remove(integration);
            background(()->{
                try{
                    JSONObject body=new JSONObject().put("timeline",true).put("git_integration",integration);
                    if(cursor>0)body.put("git_before",cursor);
                    JSONObject view=api().request("POST","/v1/projects/"+project+"/merger/open",body);
                    ui(()->{
                        taskGitLoading.remove(integration);
                        if(!current())return;
                        taskGitNext.put(integration,view.optLong("git_next_before"));
                        // Journal pages carry the project's cleanup cursor;
                        // Intent history keeps its own durable task scope.
                        tasks.update(intentScoped?lastView:view,ProjectAutomation.timeline(view),List.of());
                        renderedPage=null;
                        redraw();
                    });
                }catch(Exception failure){
                    ui(()->{
                        taskGitLoading.remove(integration);
                        taskGitErrors.put(integration,"Git-Aufrufe konnten nicht geladen werden: "+failure.getClass().getSimpleName());
                        if(current()){renderedPage=null;redraw();}
                    });
                }
            });
        }
        @Override public void run(){
            if(mergerTimeline!=this||!foreground||reading)return;
            if(!online){retryMerger.setEnabled(false);notice("Keine Verbindung zur Factory. Der Abruf wird nach der Wiederverbindung fortgesetzt.");schedule(3000);return;}
            long cursor=before;
            long taskCursor=tasksBefore;
            boolean readOlder=older;older=false;
            reading=true;
            background(()->{try{
                    JSONObject body=new JSONObject().put("timeline",true);
                    if(cursor>0)body.put("git_before",cursor);
                    if(taskCursor>0)body.put("tasks_before",taskCursor);
                    Api client=api();
                    JSONObject view=client.request("POST","/v1/projects/"+project+"/merger/open",body);
                    JSONObject agents=null;
                    try{agents=client.request("GET","/v1/projects/"+project+"/agents",null);}
                    catch(Exception failure){android.util.Log.w("YoloForge","Cleanup status read failed",failure);}
                    JSONObject cleanupStatus=agents;
                    String root=IntentFlow.field(view,"root");
                    ConversationHistory.Page messages=null;String archiveError=null;
                    Map<String,JSONObject> promptSpecs=new HashMap<>();
                    if(!root.isEmpty())try{
                        JSONObject context=client.optionalObject("/v1/desktop/sessions/"+root+"/context");
                        List<String> sources=new ArrayList<>();String active="";
                        for(JSONObject command:records(context==null?null:context.optJSONArray("commands"))){
                            if(!IntentFlow.agent(command)||"pending".equals(command.optString("state")))continue;
                            String id=command.getString("id");sources.add(id);promptSpecs.put(id,IntentFlow.spec(command));
                            if("accepted".equals(command.optString("state")))active=id;
                        }
                        if(sources.isEmpty())sources.add(root);
                        messages=readOlder?history.older(client):history.read(client,sources,false,active);
                    }catch(Exception failure){archiveError="OpenCode-Verlauf konnte nicht geladen werden. Der Abruf wird wiederholt.";}
                    ConversationHistory.Page loaded=messages;String error=archiveError;
                    ui(()->{
                         if(mergerTimeline!=this)return;
                         if(cleanupStatus!=null)reportAgentCleanupErrors(project,cleanupStatus);
                        if(!root.equals(nativeRoot)){nativeRoot=root;nativePage=new ConversationHistory.Page(List.of(),false,false);specs.clear();}
                        if(loaded!=null)nativePage=loaded;
                        specs.putAll(promptSpecs);
                         if(taskCursor!=tasksBefore){reading=false;schedule(0);return;}
                         complete(cursor,view,null);
                        if(error!=null)notice(status.getVisibility()==View.VISIBLE?status.getText()+"\n"+error:error);
                    });
                }catch(Exception failure){
                    String reason=failure instanceof Api.HttpFailure http?"HTTP "+http.status:failure.getClass().getSimpleName();
                    ui(()->complete(cursor,null,reason));
                }});
        }
        void notice(String text){
            status.setText(text);status.setVisibility(text.isEmpty()?View.GONE:View.VISIBLE);
            if(!text.isEmpty()&&status.getParent()==null){
                LinearLayout item=column();timeline.addView(item);
                item.addView(label(MainActivity.this,"Sync durchführen",14,TEXT));item.addView(status);
            }
        }
        void complete(long cursor,JSONObject view,String error){
            reading=false;
            if(mergerTimeline!=this)return;
            if(cursor!=before){schedule(0);return;}
            if(error!=null){notice("Integrator-Daten konnten nicht geladen werden ("+error+"). Der Abruf wird wiederholt.");schedule(10000);return;}
            render(view);schedule(3000);
        }
        void render(JSONObject view){
            long cleared=view.optLong("cleared_through_ms");
            if(cleared<clearedThrough)return;
            if(cleared>clearedThrough){
                clearedThrough=cleared;
                expanded.clear();taskGitNext.clear();taskGitErrors.clear();taskGitLoading.clear();
                renderedPage=null;
            }
            lastView=view;
            root=IntentFlow.field(view,"root");
            JSONObject focus=focusIntegration<0?null:ProjectAutomation.validationToOpen(view,focusIntegration);
            if(focus!=null){focusIntegration=-1;openValidation(focus);}
            if(validationOutput!=null)validationOutput.refresh(view);
            String pageKey=before+":"+view;
            String blocker=IntentFlow.field(view,"blocker");
            List<ProjectAutomation.TimelineEntry> entries=ProjectAutomation.timeline(view);
            invalidateTaskGit(view);
            if(nativeScriptOutput!=null)nativeScriptOutput.refresh(entries);
            if(toolOutput!=null)toolOutput.refresh(nativePage.messages());
            JSONObject progress=ProjectAutomation.integrationProgress(view);
            boolean retry=List.of("workspace_failed","prompt_unconfirmed").contains(blocker);
            retryMerger.setVisibility(retry?View.VISIBLE:View.GONE);retryMerger.setEnabled(online);
            retryMerger.setText("prompt_unconfirmed".equals(blocker)?"Auftragszustellung erneut prüfen":"Integrator-Vorbereitung erneut starten");
            notice(!blocker.isEmpty()?ProjectAutomation.blocker(blocker)
                :focusIntegration>=0?"Für diese Integration liegt noch kein Prüfprotokoll vor."
                :view.optBoolean("preparing")?"Der Integrator bereitet seinen Arbeitsbereich vor."
                :entries.isEmpty()&&progress==null&&root.isEmpty()?"Noch keine Integrator-Schritte vorhanden.":"");
            if(pageKey.equals(renderedPage)&&nativePage.messages().equals(renderedMessages)&&nativePage.prompts().equals(renderedPrompts)
                &&nativePage.hasOlder()==renderedOlder)return;
            renderedPage=pageKey;
            renderedMessages=nativePage.messages();renderedPrompts=nativePage.prompts();renderedOlder=nativePage.hasOlder();
            Map<String,Integer> logOffsets=new HashMap<>();
            for(int i=0;i<timeline.getChildCount();i++){
                View item=timeline.getChildAt(i);
                if(item.getTag() instanceof String key&&item instanceof LinearLayout block
                    &&block.getChildAt(1) instanceof ScrollView log&&log.getVisibility()==View.VISIBLE)logOffsets.put(key,log.getScrollY());
            }
            timeline.removeAllViews();
            if(before>0)button(timeline,"Neueste Factory-Schritte",()->page(0));
            long next=view.optLong("git_next_before");
            if(next>0)button(timeline,"Ältere Factory-Schritte",()->page(next));
            if(tasksBefore>0)button(timeline,"Neueste Integrationen",()->{tasksBefore=0;schedule(0);});
            long taskNext=view.optLong("tasks_next_before");
            if(taskNext>0)button(timeline,"Ältere Integrationen",()->{tasksBefore=taskNext;schedule(0);});
            if(nativePage.hasOlder())button(timeline,"Ältere OpenCode-Einträge laden …",()->{older=true;schedule(0);});
            if(!status.getText().toString().isEmpty()){
                LinearLayout item=column();timeline.addView(item);
                item.addView(label(MainActivity.this,"Sync durchführen",14,TEXT));
                if(status.getParent() instanceof ViewGroup parent)parent.removeView(status);
                if(retryMerger.getParent() instanceof ViewGroup parent)parent.removeView(retryMerger);
                item.addView(status);item.addView(retryMerger);
            }
            showTasks(view,entries);
            for(Map.Entry<String,Integer> saved:logOffsets.entrySet()){
                View item=timeline.findViewWithTag(saved.getKey());
                if(item instanceof LinearLayout block&&block.getChildAt(1) instanceof ScrollView log)
                    log.post(()->log.scrollTo(0,saved.getValue()));
            }
        }
        void showTasks(JSONObject view,List<ProjectAutomation.TimelineEntry> entries){
            for(ProjectAutomation.Task task:tasks.update(view,entries,nativePage.messages())){
                boolean complete=task.complete();
                boolean commandFailed=false;
                String current=task.current();
                if(task.metadata==null){
                    List<ConversationHistory.Message> messages=new ArrayList<>(task.messages.values());
                    JSONObject command=messages.isEmpty()?null:find("commands",messages.get(0).source());
                    if(command!=null){
                        String state=command.optString("state");
                        commandFailed="failed".equals(state);
                        complete=List.of("succeeded","failed").contains(state);
                        current=switch(state){case "pending"->"Integrator-Agent eingereiht";case "accepted"->"Integrator-Agent läuft";
                            case "succeeded"->"Integrator-Agent hat seinen Lauf abgeschlossen";case "failed"->"Integrator-Agent fehlgeschlagen";default->state;};
                    }else if(!task.steps.isEmpty()){
                        complete=task.steps.values().stream().allMatch(ProjectAutomation::stepDone);
                        var last=new ArrayList<>(task.steps.values()).get(task.steps.size()-1);
                        current=task.key.startsWith("git-batch/")?(last.value.optBoolean("batch_failed")?
                            "Git-Aufrufe beendet · nicht alle mit Exit 0":"Git-Aufrufe mit Exit 0 abgeschlossen"):
                            "git_operations".equals(last.kind)?ProjectAutomation.gitStatus(last.value):"Schritte abgeschlossen";
                    }else current="Wartet auf den Integrator";
                }
                OpenCodeTranscript taskRenderer=new OpenCodeTranscript(timeline,null,expanded,
                    MainActivity.this::previewArchiveImage,false,null,null);
                String title=task.title();
                if(complete&&task.metadata==null)current="";
                android.text.SpannableString caption=new android.text.SpannableString(title+(current.isEmpty()?"":" · "+current));
                boolean failed=commandFailed||task.metadata!=null&&!IntentFlow.field(IntentFlow.child(task.metadata,"progress"),"blocker").isEmpty()
                    ||(task.metadata==null&&task.steps.values().stream().anyMatch(entry->
                        ProjectAutomation.stepFailed(entry)||entry.value.optBoolean("batch_failed")));
                if(!current.isEmpty())caption.setSpan(new android.text.style.ForegroundColorSpan(failed?RED:complete?GREEN:task.waiting()?AMBER:BLUE),
                    title.length()+3,caption.length(),android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
                LinearLayout item=taskRenderer.taskGroup(caption,"task/"+task.key,failed?-1:complete?1:task.waiting()?OpenCodeTranscript.TASK_WAITING:0,body->{
                if(task.metadata!=null){
                    long integration=task.metadata.optLong("integration");
                    String gitError=taskGitErrors.get(integration);
                    if(gitError!=null){
                        body.addView(label(MainActivity.this,gitError,14,RED));
                        button(body,"Erneut versuchen",()->taskGit(integration,taskGitNext.getOrDefault(integration,0L)));
                    }else if(!taskGitNext.containsKey(integration)){
                        body.addView(label(MainActivity.this,"Git-Aufrufe werden geladen …",14,MUTED));
                        taskGit(integration,0);
                    }else if(taskGitNext.get(integration)>0)
                        button(body,"Ältere Git-Aufrufe laden",()->taskGit(integration,taskGitNext.get(integration)));
                }
                List<ProjectAutomation.TimelineEntry> steps=new ArrayList<>(task.steps.values());
                steps.sort(java.util.Comparator.comparingLong(entry->entry.time));
                AutomationRows factoryRows=new AutomationRows(steps,body,expanded,project);
                Map<String,List<ConversationHistory.Message>> jobs=task.agentMessages();
                for(var job:jobs.entrySet()){
                    factoryRows.before(job.getValue().get(0),null);
                    LinearLayout transcript=column();String source=job.getKey();
                    JSONObject command=find("commands",source);
                    String state=command==null?"":command.optString("state");
                    String stepCaption=state.isEmpty()?"Integrator-Agent · OpenCode":
                        ProjectAutomation.intentIntegrationCommand(state,false);
                    String stepKey="task-agent/"+source;
                    body.addView(taskRenderer.taskGroup(stepCaption,stepKey,details->{
                    details.addView(transcript,new LinearLayout.LayoutParams(-1,-2));
                    OpenCodeTranscript renderer=new OpenCodeTranscript(transcript,specs.get(source),expanded,
                        MainActivity.this::previewArchiveImage,false,toolLinks(source),fileLinks(source)).execution(command);
                    for(var row:job.getValue()){
                        String id=row.value().optString("id",source+"/"+row.sequence());
                        renderer.append(row.value(),id,List.of(),nativePage.prompts().get(id));
                    }
                    renderer.finish();
                    }),new LinearLayout.LayoutParams(-1,-2));
                }
                factoryRows.rest();
                if(task.metadata!=null&&!task.complete()){
                    String state=IntentFlow.child(task.metadata,"progress").optString("status");
                    if(task.repairing())body.addView(label(MainActivity.this,"Validierung wiederholen",14,MUTED));
                    else if("queued".equals(state))body.addView(label(MainActivity.this,"Validierung ausführen",14,MUTED));
                    body.addView(label(MainActivity.this,"In Factory-Stand übernehmen",14,MUTED));
                }
                });
                timeline.addView(item,new LinearLayout.LayoutParams(-1,-2));
            }
        }
        List<ConversationHistory.Message> renderedMessages=List.of();
        Map<String,TranscriptPrompt.Metadata> renderedPrompts=Map.of();
        boolean renderedOlder;
    }
    private final class AutomationRows {
        final List<ProjectAutomation.TimelineEntry> entries;
        final LinearLayout target;
        final Set<String> expanded;
        final String project;
        int next;
        AutomationRows(List<ProjectAutomation.TimelineEntry> entries,LinearLayout target,Set<String> expanded,String project){
            this.entries=entries;this.target=target;this.expanded=expanded;this.project=project;
        }
        boolean remaining(){return next<entries.size();}
        OpenCodeTranscript before(ConversationHistory.Message message,OpenCodeTranscript previous){
            while(remaining()&&entries.get(next).time<ProjectAutomation.messageTime(message)){
                if(previous!=null){previous.finish(false);previous=null;}
                append(entries.get(next++));
            }
            return previous;
        }
        void rest(){while(remaining())append(entries.get(next++));}
        void append(ProjectAutomation.TimelineEntry entry){
            JSONObject row=entry.value;
            switch(entry.kind){
                case "git_operations" -> {
                    String title="Factory · Git · "+ProjectAutomation.gitStatus(row);
                    automationBlock(target,"git/"+row.optLong("sequence"),title,ProjectAutomation.gitDetails(row),
                        row.optInt("exit_code",-1)==0&&!row.optBoolean("spawn_failed")?GREEN:RED,expanded,true,
                        ()->loadGitLog(project,row.optLong("sequence"),title));
                }
                case "validations" -> button(factoryOrderRow(target),"Factory · Integrationsvalidierung #"+row.optLong("integration")+" · "+
                    ProjectAutomation.status(row.optString("state")),()->openValidation(row),"running".equals(row.optString("state")));
                case "history" -> button(factoryOrderRow(target),"Factory · "+ProjectRelease.title(row)+" · "+ProjectRelease.status(row),
                    ()->showReleaseOutput(project,row.optString("id"),row),"running".equals(row.optString("status")));
                case "native_script" -> button(target,"OpenCode · $ "+ProjectAutomation.scriptCaption(row)+" · "+
                    ProjectAutomation.nativeScriptStatus(row),()->openNativeScript(entry),ProjectAutomation.toolRunning(row));
                case "validation_handoff" -> button(factoryHandoffRow(target),"#"+row.optLong("integration")+" · "+
                    ProjectAutomation.handoff("validation_failed"),()->openValidation(row));
                case "handoffs" -> {
                    String text=ProjectAutomation.handoff(row.optString("reason"));
                    String release=IntentFlow.field(row,"release");
                    LinearLayout block=factoryHandoffRow(target);
                    addControl(block,label(MainActivity.this,row.isNull("integration")?text:"#"+row.optLong("integration")+" · "+text,14,TEXT),true);
                    if("release_failed".equals(row.optString("reason"))&&!release.isEmpty())
                        button(block,"Zugehöriges Release-Log öffnen",()->showReleaseOutput(project,release,null));
                }
                case "integration_events" -> {
                    String step=row.optString("step");
                    List<String> details=new ArrayList<>(List.of("#"+row.optLong("integration")+" · "+row.optString("commit")));
                    for(String key:List.of("branch","directory","blocker")){
                        String value=IntentFlow.field(row,key);if(!value.isEmpty())details.add(value);
                    }
                    String title=switch(step){
                         case "handoff" -> "Integrator → Factory · Merge-Kandidat zur Validierung übergeben";
                         case "conflict" -> "Factory → Integrator · Git-Konflikt auflösen";
                        case "factory_merged" -> "Factory · Geprüften Commit übernommen";
                        case "target_confirmed" -> "Factory · Im Zielbranch bestätigt";
                        case "target_blocked" -> "Factory · Übernahme in den Zielbranch blockiert";
                        default -> step;
                    };
                    automationBlock(target,"integration/"+row.optLong("sequence"),title,String.join("\n",details),PURPLE,expanded);
                }
                case "intent_step" -> {
                    String message=ProjectAutomation.intentIntegrationStep(row);
                    String run=IntentFlow.field(row,"validation_log_run");
                    long git=row.optLong("git_log_sequence",0);
                    String title=date(entry.time)+" · "+message;
                    String preview=git==0?ProjectAutomation.intentLog(row,message):row.isNull("log")
                        ?getString(R.string.git_output_not_recorded):row.optString("log").isEmpty()
                            ?getString(R.string.git_output_empty):row.optString("log");
                    automationBlock(target,"intent-integration/"+entry.key,title,preview,PURPLE,expanded,false,
                        git!=0?()->loadGitLog(project,git,title):run.isEmpty()?null:()->loadValidationLog(project,run));
                }
                case "intent_log" -> intentLogRow(target,row,expanded);
            }
        }
    }
    private ValidationOutput validationOutput;
    private NativeScriptOutput nativeScriptOutput;
    private ToolOutput toolOutput;

    private java.util.function.BiConsumer<OpenCodeTranscript.ToolKey,OpenCodeTranscript.Activity> toolLinks(String source){
        return (key,activity)->{
            if(toolOutput!=null)toolOutput.dialog.dismiss();
            toolOutput=new ToolOutput(source,key,activity);
            toolOutput.dialog.show();
        };
    }

    private java.util.function.Consumer<String> fileLinks(String source){
        return target->{
            Dialog dialog=new Dialog(this);
            dialog.requestWindowFeature(android.view.Window.FEATURE_NO_TITLE);
            dialog.getWindow().setBackgroundDrawableResource(android.R.color.transparent);
            LinearLayout body=column();body.setBackground(fill(this,PANEL,8));body.setClipToOutline(true);
            LinearLayout header=new LinearLayout(this);
            header.setGravity(Gravity.CENTER_VERTICAL);header.setPadding(dp(24),dp(12),dp(8),0);
            header.addView(label(this,getString(R.string.open_code_file_preview),20,TEXT),new LinearLayout.LayoutParams(0,-2,1));
            iconButton(header,R.drawable.ic_x,getString(android.R.string.cancel),dialog::dismiss);
            body.addView(header,new LinearLayout.LayoutParams(-1,-2));
            ScrollView scroll=new ScrollView(this);
            scroll.setBackgroundColor(android.graphics.Color.BLACK);
            LinearLayout log=column();log.setPadding(dp(24),dp(8),dp(24),dp(24));scroll.addView(log);
            TextView path=label(this,target,14,MUTED);path.setTextIsSelectable(true);log.addView(path);
            TextView content=label(this,getString(R.string.open_code_file_loading),14,TEXT);
            content.setPadding(0,dp(12),0,0);
            content.setTypeface(android.graphics.Typeface.MONOSPACE);content.setTextIsSelectable(true);log.addView(content);
            body.addView(scroll,new LinearLayout.LayoutParams(-1,0,1));
            dialog.setContentView(body);
            dialog.setOnShowListener(d->sizeOutputDialog(dialog,Integer.MAX_VALUE));
            dialog.show();
            Runnable previewFailed=()->{
                if(!dialog.isShowing()||isFinishing()||isDestroyed())return;
                content.setVisibility(View.GONE);
                toast(getString(R.string.open_code_file_failed));
            };
            final Api client;
            try{client=api();}
            catch(Exception unavailable){previewFailed.run();return;}
            var task=previewWorker.submit(()->{
                String text;
                try{
                    JSONObject result=client.request("POST","/v1/commands/"+source+"/file-preview",new JSONObject().put("target",target));
                    text=switch(result.getString("status")){
                        case "text" -> result.getString("content").isEmpty()?getString(R.string.open_code_file_empty):result.getString("content");
                        case "runner_unavailable" -> getString(R.string.open_code_file_runner_unavailable);
                        case "workspace_unavailable" -> getString(R.string.open_code_file_workspace_unavailable);
                        case "file_unavailable" -> getString(R.string.open_code_file_unavailable);
                        case "too_large" -> getString(R.string.open_code_file_too_large);
                        case "not_text" -> getString(R.string.open_code_file_not_text);
                        default -> throw new org.json.JSONException("Unknown file preview status");
                    };
                }catch(Exception unavailable){ui(previewFailed);return;}
                String ready=text;
                ui(()->{if(dialog.isShowing()&&!isFinishing()&&!isDestroyed())content.setText(ready);});
            });
            dialog.setOnDismissListener(d->task.cancel(true));
        };
    }

    private final class ToolOutput {
        final String source;
        final OpenCodeTranscript.ToolKey key;
        final Dialog dialog;
        final ScrollView scroll;
        final LinearLayout log;
        OpenCodeTranscript.Activity rendered;

        ToolOutput(String source,OpenCodeTranscript.ToolKey key,OpenCodeTranscript.Activity activity){
            this.source=source;this.key=key;
            dialog=new Dialog(MainActivity.this);
            dialog.requestWindowFeature(android.view.Window.FEATURE_NO_TITLE);
            dialog.getWindow().setBackgroundDrawableResource(android.R.color.transparent);
            dialog.setCanceledOnTouchOutside(true);
            LinearLayout body=column();body.setBackground(fill(MainActivity.this,PANEL,8));body.setClipToOutline(true);
            LinearLayout header=new LinearLayout(MainActivity.this);
            header.setGravity(Gravity.CENTER_VERTICAL);header.setPadding(dp(24),dp(12),dp(8),0);
            header.addView(label(MainActivity.this,getString(R.string.open_code_tool_title),20,TEXT),new LinearLayout.LayoutParams(0,-2,1));
            iconButton(header,R.drawable.ic_x,getString(R.string.open_code_close_tool),dialog::dismiss);
            body.addView(header,new LinearLayout.LayoutParams(-1,-2));
            scroll=new ScrollView(MainActivity.this);
            scroll.setBackgroundColor(android.graphics.Color.BLACK);
            log=column();log.setPadding(dp(24),dp(8),dp(24),dp(24));scroll.addView(log);
            body.addView(scroll,new LinearLayout.LayoutParams(-1,0,1));
            dialog.setContentView(body);
            dialog.setOnShowListener(d->sizeOutputDialog(dialog,Integer.MAX_VALUE));
            dialog.setOnDismissListener(d->{if(toolOutput==this)toolOutput=null;});
            update(activity);
        }

        void refresh(List<ConversationHistory.Message> rows){
            for(var row:rows){
                if(!source.equals(row.source())||!key.message().equals(row.value().optString("id",source+"/"+row.sequence())))continue;
                if(rendered.value()==row.value()&&key.index()<0)return;
                var activity=key.resolve(row.value());
                if(activity!=null)update(activity);
                return;
            }
        }

        private void update(OpenCodeTranscript.Activity activity){
            if(rendered!=null&&rendered.value()==activity.value())return;
            boolean initial=rendered==null;
            int position=scroll.getScrollY();
            boolean follow=!initial&&!scroll.canScrollVertically(1);
            rendered=activity;
            log.removeAllViews();
            new OpenCodeTranscript(log).renderActivity(log,activity,android.graphics.Color.TRANSPARENT);
            if(!initial&&scroll.isAttachedToWindow()){
                scroll.getViewTreeObserver().addOnPreDrawListener(new android.view.ViewTreeObserver.OnPreDrawListener(){
                    @Override public boolean onPreDraw(){
                        scroll.getViewTreeObserver().removeOnPreDrawListener(this);
                        if(rendered==activity)scroll.scrollTo(0,follow?log.getHeight():position);
                        return true;
                    }
                });
            }
        }
    }

    private void openNativeScript(ProjectAutomation.TimelineEntry entry){
        if(nativeScriptOutput!=null)nativeScriptOutput.dialog.dismiss();
        nativeScriptOutput=new NativeScriptOutput(entry);
        nativeScriptOutput.dialog.show();
    }
    private final class NativeScriptOutput {
        final String key;
        final AlertDialog dialog;
        final ScrollView scroll;
        final LinearLayout log;
        String rendered="";
        NativeScriptOutput(ProjectAutomation.TimelineEntry entry){
            key=entry.key;
            LinearLayout header=new LinearLayout(MainActivity.this);header.setGravity(Gravity.CENTER_VERTICAL);header.setPadding(dp(24),dp(12),dp(8),0);
            header.addView(label(MainActivity.this,"OpenCode-Skriptlog",20,TEXT),new LinearLayout.LayoutParams(0,-2,1));
            scroll=new ScrollView(MainActivity.this);scroll.setBackgroundColor(android.graphics.Color.BLACK);
            log=column();scroll.addView(log);
            dialog=new AlertDialog.Builder(MainActivity.this).setCustomTitle(header).setView(scroll).create();
            dialog.setOnShowListener(d->sizeOutputDialog(dialog));
            dialog.setOnDismissListener(d->{if(nativeScriptOutput==this)nativeScriptOutput=null;});
            iconButton(header,R.drawable.ic_x,"Skriptlog schließen",dialog::dismiss);
            update(entry.value);
        }
        void refresh(List<ProjectAutomation.TimelineEntry> entries){
            for(var entry:entries)if("native_script".equals(entry.kind)&&key.equals(entry.key)){update(entry.value);return;}
        }
        void update(JSONObject part){
            String next=part.toString();if(rendered.equals(next))return;
            int position=scroll.getScrollY();
            String status=ProjectAutomation.nativeScriptStatus(part);
            boolean follow=!scroll.canScrollVertically(1)&&ProjectAutomation.toolRunning(part);
            rendered=next;log.removeAllViews();
            addControl(log,label(MainActivity.this,status,14,TEXT),true);
            new OpenCodeTranscript(log).scriptOutput(part);
            scroll.post(()->{if(follow)scroll.fullScroll(View.FOCUS_DOWN);else scroll.scrollTo(0,position);});
        }
    }
    private void openValidation(JSONObject run){
        loadValidationLog(run.optString("project"),run.optString("id"));
    }
    private void showValidation(JSONObject run){
        if(validationOutput!=null)validationOutput.dialog.dismiss();
        validationOutput=new ValidationOutput(run);
        validationOutput.dialog.show();
    }
    private final class ValidationOutput {
        final AlertDialog dialog;
        final TextView state,log;
        final ScrollView scroll;
        final String id;
        final String project;
        String rendered="";
        String output="";
        boolean loading=false;
        long sampled=0;
        ValidationOutput(JSONObject run){
            id=run.optString("id");
            project=run.optString("project");
            sampled=android.os.SystemClock.elapsedRealtime();
            LinearLayout header=new LinearLayout(MainActivity.this);header.setGravity(Gravity.CENTER_VERTICAL);header.setPadding(dp(24),dp(12),dp(8),0);
            header.addView(label(MainActivity.this,"Integrationsvalidierung #"+run.optLong("integration"),20,TEXT),new LinearLayout.LayoutParams(0,-2,1));
            LinearLayout content=column();content.setPadding(dp(12),dp(8),dp(12),dp(12));
            state=label(MainActivity.this,"",14,TEXT);content.addView(state);
            scroll=new ScrollView(MainActivity.this);scroll.setBackgroundColor(android.graphics.Color.BLACK);
            log=label(MainActivity.this,"",14,TEXT);log.setPadding(dp(10),dp(10),dp(10),dp(10));
            log.setTypeface(android.graphics.Typeface.MONOSPACE);log.setTextIsSelectable(true);scroll.addView(log);
            content.addView(scroll,new LinearLayout.LayoutParams(-1,0,1));
            dialog=new AlertDialog.Builder(MainActivity.this).setCustomTitle(header).setView(content).create();
            dialog.setOnShowListener(d->sizeOutputDialog(dialog));
            dialog.setOnDismissListener(d->{if(validationOutput==this)validationOutput=null;});
            iconButton(header,R.drawable.ic_x,"Validierungslog schließen",dialog::dismiss);
            update(run);
        }
        void refresh(JSONObject data){
            for(JSONObject run:records(data.optJSONArray("validations")))if(id.equals(run.optString("id"))){update(run);return;}
        }
        void update(JSONObject run){
            String status=run.optString("state");
            if(!run.optString("log").isEmpty())output=run.optString("log");
            String text;
            try{text=ProjectAutomation.details(new JSONObject(run.toString()).put("log",output));}
            catch(Exception failure){text=ProjectAutomation.details(run);}
            if(!loading&&online&&android.os.SystemClock.elapsedRealtime()-sampled>=3000){
                loading=true;sampled=android.os.SystemClock.elapsedRealtime();
                try{
                    Api client=api();
                    background(()->{
                        try{
                            JSONArray rows=client.array("/v1/projects/"+project+"/validations?run="+id);
                            ui(()->{
                                loading=false;
                                if(validationOutput!=this)return;
                                for(JSONObject detail:records(rows))if(id.equals(detail.optString("id"))){update(detail);return;}
                            });
                        }catch(Exception failure){ui(()->loading=false);}
                    });
                }catch(Exception failure){loading=false;}
            }
            boolean follow=!scroll.canScrollVertically(1)&&("running".equals(status)||ProjectAutomation.status("running").contentEquals(state.getText()));
            state.setText(ProjectAutomation.status(status));
            OpenCodeRowActivity.set(log,"running".equals(status));
            if(rendered.equals(text))return;
            rendered=text;log.setText(text);if(follow)scroll.post(()->scroll.fullScroll(View.FOCUS_DOWN));
        }
    }
    private void sizeOutputDialog(AlertDialog dialog){
        sizeOutputDialog(dialog,dp(1100));
    }
    private void sizeOutputDialog(Dialog dialog,int maxWidth){
        View viewport=findViewById(android.R.id.content);
        int width=viewport.getWidth(),height=viewport.getHeight();
        if(width==0)width=getResources().getDisplayMetrics().widthPixels;
        if(height==0)height=getResources().getDisplayMetrics().heightPixels;
        dialog.getWindow().setLayout(Math.min(maxWidth,Math.max(1,width-dp(32))),Math.max(1,height-dp(32)));
    }
    private LinearLayout factoryOrderRow(LinearLayout target){
        LinearLayout row=new LinearLayout(this);row.setOrientation(LinearLayout.VERTICAL);
        markFactoryOrder(row);row.setPadding(dp(12),dp(4),dp(12),dp(4));
        target.addView(row,new LinearLayout.LayoutParams(-1,-2));
        return row;
    }
    private LinearLayout factoryHandoffRow(LinearLayout target){
        LinearLayout row=factoryOrderRow(target);
        markFactoryHandoff(row);
        return row;
    }
    private void intentLogRow(LinearLayout target,JSONObject row,Set<String> expanded){
        String message=row.optString("message");
        String key="intent-log/"+row.optLong("sequence");
        String title=date(row.optLong("created_unix_ms"))+" · "+message;
        String details=ProjectAutomation.intentLog(row,message);
        if(details.trim().isEmpty()||details.trim().equals(message.trim())){
            LinearLayout block=factoryOrderRow(target);
            block.setTag(key);
            TextView header=label(this,title,14,PETROL);
            header.setTypeface(android.graphics.Typeface.MONOSPACE);
            header.setTextIsSelectable(true);
            block.addView(header);
            return;
        }
        automationBlock(target,key,title,details,PETROL,expanded,false,null);
    }
    private View automationBlock(LinearLayout target,String key,String title,String details,int statusColor,Set<String> expanded){
        return automationBlock(target,key,title,details,statusColor,expanded,true,null);
    }
    private View automationBlock(LinearLayout target,String key,String title,String details,int statusColor,Set<String> expanded,
                                 boolean statusBadge,Runnable fetchFull){
        LinearLayout block=new LinearLayout(this);block.setOrientation(LinearLayout.VERTICAL);
        block.setTag(key);
        if(key.startsWith("git/"))block.setBackgroundColor(PANEL);else markFactoryOrder(block);
        block.setPadding(dp(12),dp(6),dp(12),dp(6));
        int separator=statusBadge?title.lastIndexOf(" · "):-1;
        String heading=separator>0?title.substring(0,separator):title;
        LinearLayout headingRow=new LinearLayout(this);headingRow.setGravity(Gravity.CENTER_VERTICAL);
        TextView header=label(this,heading,14,PETROL);header.setTypeface(android.graphics.Typeface.MONOSPACE);
        headingRow.addView(header,new LinearLayout.LayoutParams(0,-2,1));
        if(separator>0)headingRow.addView(statusPill(this,title.substring(separator+3),statusColor));
        block.addView(headingRow);
        LinearLayout output=column();
        output.setPaddingRelative(dp(22),0,0,0);
        ToolPreview preview=new ToolPreview(true);
        TextView log=OpenCodeTranscript.mono(this,preview.take(details),TEXT);log.setTextIsSelectable(true);
        output.addView(log);
        if(preview.cut||fetchFull!=null)button(output,getString(R.string.factory_full_log),
            fetchFull!=null?fetchFull:()->showAutomationLog(title,details));
        output.setVisibility(expanded.contains(key)?View.VISIBLE:View.GONE);block.addView(output);
        header.setContentDescription(title);
        Runnable sync=()->{
            boolean open=expanded.contains(key);
            var caret=getDrawable(open?R.drawable.ic_minus:R.drawable.ic_plus);
            if(caret!=null){caret=caret.mutate();caret.setTint(PETROL);caret.setBounds(0,0,dp(16),dp(16));}
            header.setCompoundDrawables(caret,null,null,null);header.setCompoundDrawablePadding(dp(6));
            output.setVisibility(open?View.VISIBLE:View.GONE);
        };
        sync.run();
        headingRow.setOnClickListener(v->{if(!expanded.remove(key))expanded.add(key);sync.run();});
        target.addView(block,new LinearLayout.LayoutParams(-1,-2));
        return block;
    }
    private void loadValidationLog(String project,String run){
        if(!online){toast(getString(R.string.validation_log_offline));return;}
        int started=generation;
        try{
            Api client=api();
            background(()->{
                try{
                    for(JSONObject result:records(client.array("/v1/projects/"+project+"/validations?run="+run))){
                        if(!run.equals(result.optString("id")))continue;
                        ui(()->{if(generation==started)showValidation(result);});return;
                    }
                    ui(()->{if(generation==started)toast(getString(R.string.validation_log_read_failed));});
                }catch(Exception failure){
                    android.util.Log.w("YoloForge","Validation log read failed",failure);
                    ui(()->{if(generation==started)toast(getString(R.string.validation_log_read_failed));});
                }
            });
        }catch(Exception failure){toast(getString(R.string.validation_log_read_failed));}
    }
    private void loadGitLog(String project,long sequence,String title){
        if(!online){toast(getString(R.string.validation_log_offline));return;}
        int started=generation;
        try{
            Api client=api();
            background(()->{
                try{
                    JSONObject result=client.request("GET","/v1/projects/"+project+"/merger/git/"+sequence,null);
                    String details=ProjectAutomation.gitLog(result,getString(R.string.git_output_not_recorded),
                        getString(R.string.git_output_empty),getString(R.string.git_output_truncated));
                    ui(()->{if(generation==started)showAutomationLog(title,details);});
                }catch(Exception failure){
                    android.util.Log.w("YoloForge","Git log read failed",failure);
                    ui(()->{if(generation==started)toast(getString(R.string.git_log_read_failed));});
                }
            });
        }catch(Exception failure){toast(getString(R.string.git_log_read_failed));}
    }
    private void showAutomationLog(String title,String details){
        LinearLayout header=new LinearLayout(this);header.setGravity(Gravity.CENTER_VERTICAL);header.setPadding(dp(24),dp(12),dp(8),0);
        header.addView(label(this,getString(R.string.factory_log_title),20,TEXT),new LinearLayout.LayoutParams(0,-2,1));
        ScrollView scroll=new ScrollView(this);scroll.setBackgroundColor(android.graphics.Color.BLACK);
        LinearLayout body=column();body.setPadding(dp(24),dp(8),dp(24),dp(24));scroll.addView(body);
        body.addView(OpenCodeTranscript.mono(this,title,PURPLE));
        TextView log=OpenCodeTranscript.mono(this,details,TEXT);log.setTextIsSelectable(true);body.addView(log);
        AlertDialog dialog=new AlertDialog.Builder(this).setCustomTitle(header).setView(scroll).create();
        iconButton(header,R.drawable.ic_x,getString(R.string.factory_close_log),dialog::dismiss);
        dialog.setOnShowListener(d->sizeOutputDialog(dialog));dialog.show();
    }
    private void projectEngineerHeader(LinearLayout header){
        String project=projectId;
        ImageButton engineer=iconButton(header,R.drawable.ic_hard_hat,"Project Engineer",
            ()->openProjectEngineer(project));
        actionAvailability(engineer,online?null:"Keine Verbindung zur Factory.","Project Engineer");
    }
    private String releaseHistoryBefore;
    private void releases(){
        releaseHistoryBefore=null;
        if(showEmptyProjectPage())return;
        section=Section.RELEASES;
        LinearLayout header=sectionScreen("Releases",true,find("projects",projectId));
        if(projectId==null){text("Projekt auswählen");return;}
        projectEngineerHeader(header);
        newReleaseButton=iconButton(header,R.drawable.ic_plus,"Neues Release",()->{});
        actionAvailability(newReleaseButton,"Die Release-Konfiguration liegt noch nicht vor.","Neues Release");
        releaseList=new LinearLayout(this);releaseList.setOrientation(LinearLayout.VERTICAL);
        addControl(page,releaseList,true);
        readRelease(releasesPath(projectId),data->renderReleases(data,false),data->renderReleases(data,true));
    }
    private void readRelease(String path,java.util.function.Consumer<JSONObject> render){
        readRelease(path,render,null);
    }
    private void readRelease(String path,java.util.function.Consumer<JSONObject> render,java.util.function.Consumer<JSONObject> renderFailure){
        int started=generation;
        try{
            Api client=api();String key=client.base+path;
            if(!online){JSONObject cached=releaseCache.get(key);if(cached!=null)render.accept(cached);return;}
            contentLoading("Die Release-Daten werden gerade geladen.");
            navigationRead(()->{
                try{
                    JSONObject data=client.request("GET",path,null);
                    ui(()->{if(generation==started){releaseCache.put(key,data);loading(false);render.accept(data);}});
                }catch(Exception failure){
                    android.util.Log.w("YoloForge","Release data read failed",failure);
                    ui(()->{if(generation==started){
                        loading(false);JSONObject cached=releaseCache.get(key);
                        if(renderFailure!=null)renderFailure.accept(cached);
                        else{if(cached!=null)render.accept(cached);toast("Release-Daten konnten nicht geladen werden.");}
                    }});
                }
            });
        }catch(Exception e){
            if(renderFailure!=null){android.util.Log.w("YoloForge","Release data read failed",e);renderFailure.accept(null);}
            else message("Release-Daten konnten nicht geladen werden.");
        }
    }
    private void renderReleases(JSONObject data,boolean failed){
        renderReleaseMenu(data);
        if(releaseList==null)return;
        releaseOverviewFailed=failed;
        LinearLayout list=releaseList;list.removeAllViews();
        if(failed)releaseText(list,"Release-Übersicht konnte nicht aktualisiert werden. Die App versucht es erneut.");
        if(data==null){
            if(newReleaseButton!=null)actionAvailability(newReleaseButton,
                failed?"Release-Übersicht konnte nicht aktualisiert werden. Die App versucht es erneut.":"Die Release-Konfiguration liegt noch nicht vor.","Neues Release");
            return;
        }
        String project=projectId;
        List<JSONObject> runners=records(data.optJSONArray("runners"));
        JSONObject definition=runners.stream().map(ProjectRelease::definition).filter(Objects::nonNull).findFirst().orElse(null);
        if(newReleaseButton!=null){
            String blocked=!online?"Keine Verbindung zur Factory."
                :failed?"Release-Übersicht konnte nicht aktualisiert werden. Die App versucht es erneut."
                :data.optBoolean("busy")?ProjectRelease.busyReason(data)
                :definition==null?"Der Projekt-Engineer richtet das Release-Skript automatisch ein oder wartet auf einen geeigneten Runner.":null;
            actionAvailability(newReleaseButton,blocked,"Neues Release");
            newReleaseButton.setOnClickListener(v->{
                if(blocked==null)releaseEditor(project,definition,runners);
            });
        }
        if(!failed){
            if(data.optBoolean("busy"))releaseText(list,ProjectRelease.busyReason(data));
            else if(online&&definition==null)releaseText(list,"Der Projekt-Engineer richtet das Release-Skript automatisch ein oder wartet auf einen geeigneten Runner.");
        }
        sectionLabel(list,"Release-Verlauf");
        List<JSONObject> history=records(data.optJSONArray("history"));
        if(history.isEmpty()){
            emptyList(list,"Noch keine Releases.");
            TextView hint=label(this,"Bitte den Project Engineer, einen Release-Ablauf zu erstellen.",14,TEXT);
            hint.setTypeface(android.graphics.Typeface.DEFAULT_BOLD);
            hint.setGravity(Gravity.CENTER);
            list.addView(hint);
        }
        for(JSONObject release:history){
            String status=ProjectRelease.status(release);
            int color=IntentFlow.pillColor(status);
            String title=ProjectRelease.title(release);
            LinearLayout card=newIntentCard(color);
            addIntentCardHeader(card,"",status,color,null);
            TextView body=addIntentCardTitle(card,title,false);
            body.setTooltipText(title);
            TextView metadata=label(this,date(release.optLong("started_unix_ms")),FLOW_META_SIZE,MUTED);
            truncate(metadata);
            card.addView(metadata);
            card.setContentDescription(title);
            finishIntentCard(list,card,body,false,()->openRelease(release.optString("id"),release));
        }
        if(releaseHistoryBefore!=null)button(list,"Neueste Releases",()->{
            releaseHistoryBefore=null;
            readRelease(releasesPath(project),page->{if(releaseHistoryBefore==null)renderReleaseHistory(page);});
        });
        String before=data.optString("next_before","");
        if(!before.isEmpty()&&!data.isNull("next_before"))button(list,"Ältere Releases",()->{
            releaseHistoryBefore=before;
            readRelease(releasesPath(project)+"?before="+before,page->{
                if(Objects.equals(releaseHistoryBefore,before))renderReleaseHistory(page);
            });
        });
    }
    private void renderReleaseHistory(JSONObject data){renderReleases(data,false);}
    private void releaseEditor(String project,JSONObject definition,List<JSONObject> runners){
        releaseEditor(project,definition,runners,this::releases);
    }
    private void releaseEditor(String project,JSONObject definition,List<JSONObject> runners,Runnable back){
        releaseEditor(project,definition,runners,back,null);
    }
    private void releaseEditor(String project,JSONObject definition,List<JSONObject> runners,Runnable back,String preferredRunner){
        screen("Neues Release",back);
        text("Das bestätigte Skript startet sofort auf dem Runner. Es gibt keine Warteschlange.");
        text("Skriptversion: "+IntentFlow.field(definition,"script"));
        JSONObject manifest=definition.optJSONObject("manifest");
        if(manifest==null||runners.isEmpty())return;
        Spinner runner=null;
        if(manifest.optBoolean("runner_selection")){
            sectionLabel(page,"Runner");runner=spinner("Release-Runner",runners.stream().map(r->r.optString("name")).collect(java.util.stream.Collectors.toList()));
            for(int i=0;i<runners.size();i++)if(runners.get(i).optString("id").equals(preferredRunner))runner.setSelection(i);
        }
        final Spinner selectedRunner=runner;
        List<JSONObject> attributes=records(manifest.optJSONArray("attributes"));
        Map<String,java.util.function.Supplier<Object>> fields=new LinkedHashMap<>();
        Map<String,EditText> inputs=new HashMap<>();
        for(JSONObject field:attributes){
            String key=field.optString("key"),title=field.optString("label",key);
            Object initial=field.opt("default");
            switch(field.optString("kind")){
                case "checkbox" -> {
                    if(field.optBoolean("required")||initial instanceof Boolean){
                        CheckBox checkbox=new CheckBox(this);checkbox.setText(title);checkbox.setChecked(Boolean.TRUE.equals(initial));addControl(page,checkbox,true);
                        fields.put(key,checkbox::isChecked);
                    }else{
                        sectionLabel(page,title);Spinner options=spinner(title,Arrays.asList("Nicht gesetzt","Ja","Nein"));
                        fields.put(key,()->options.getSelectedItemPosition()==0?JSONObject.NULL:options.getSelectedItemPosition()==1);
                    }
                }
                case "choice" -> {
                    sectionLabel(page,title);List<String> choices=new ArrayList<>(Collections.singletonList("Bitte auswählen"));
                    JSONArray options=field.optJSONArray("options");if(options!=null)for(int i=0;i<options.length();i++)choices.add(options.optString(i));
                    Spinner select=spinner(title,choices);select.setSelection(Math.max(0,choices.indexOf(initial)));
                    fields.put(key,()->select.getSelectedItemPosition()<=0?JSONObject.NULL:select.getSelectedItem());
                }
                default -> {
                    sectionLabel(page,title);EditText input=input(title,IntentFlow.field(field,"default"),"number".equals(field.optString("kind"))?
                        InputType.TYPE_CLASS_NUMBER|InputType.TYPE_NUMBER_FLAG_DECIMAL|InputType.TYPE_NUMBER_FLAG_SIGNED:InputType.TYPE_CLASS_TEXT);
                    inputs.put(key,input);fields.put(key,()->input.getText().toString());
                }
            }
        }
        Button start=FactoryStyle.button(this,"Release starten",true);
        LinearLayout actions=new LinearLayout(this);actions.setGravity(Gravity.END);actions.setPadding(dp(14),0,dp(14),0);actions.addView(start);
        surface.addView(actions,surface.getChildCount()-2,new LinearLayout.LayoutParams(-1,-2));
        start.setOnClickListener(v->{
            try{
                JSONObject values=new JSONObject();
                for(JSONObject field:attributes){
                    String key=field.getString("key");
                    try{values.put(key,ProjectRelease.value(field,fields.get(key).get()));}
                    catch(IllegalArgumentException invalid){if(inputs.containsKey(key))inputs.get(key).setError(invalid.getMessage());else toast(field.optString("label")+": "+invalid.getMessage());return;}
                }
                JSONObject body=newRequest().put("script",definition.getString("script"))
                    .put("manifest_blob",definition.opt("manifest_blob")==null?JSONObject.NULL:definition.opt("manifest_blob"))
                    .put("runner",selectedRunner==null?JSONObject.NULL:runners.get(selectedRunner.getSelectedItemPosition()).getString("id"))
                    .put("attributes",values);
                readRelease(releasesPath(project),fresh->{
                    List<JSONObject> current=records(fresh.optJSONArray("runners"));
                    if(!current.isEmpty()&&current.stream().map(ProjectRelease::definition)
                        .noneMatch(candidate->ProjectRelease.sameDefinition(definition,candidate))){
                        JSONObject updated=current.stream().map(ProjectRelease::definition).filter(Objects::nonNull).findFirst().orElse(null);
                        if(updated==null){toast("Das bestätigte Release-Skript oder Manifest fehlt oder ist ungültig.");return;}
                        try{
                            JSONObject form=ProjectRelease.refreshedForm(definition,updated,values);
                            releaseEditor(project,form,current,back,
                                selectedRunner==null?null:runners.get(selectedRunner.getSelectedItemPosition()).optString("id"));
                            toast("Release-Konfiguration aktualisiert. Bitte die erhaltenen Eingaben prüfen und erneut starten.");
                        }catch(Exception invalid){toast("Release-Manifest konnte nicht aktualisiert werden.");}
                        return;
                    }
                    compactConfirmation("Release starten","Das Skript wird sofort ausgeführt. Möchtest du das Release starten?","Starten",()->releaseWrite("POST","/v1/projects/"+project+"/releases",body));
                },cached->toast("Release-Konfiguration konnte nicht aktualisiert werden. Die Eingaben bleiben erhalten."));
            }catch(Exception failure){toast("Release konnte nicht vorbereitet werden.");}
        });
    }
    private Spinner spinner(String title,List<String> items){
        return spinner(page,title,items);
    }
    private Spinner spinner(LinearLayout target,String title,List<String> items){
        Spinner spinner=new Spinner(this);spinner.setContentDescription(title);
        ArrayAdapter<String> adapter=new ArrayAdapter<>(this,android.R.layout.simple_spinner_item,items);
        adapter.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);
        spinner.setAdapter(adapter);addControl(target,spinner,true);return spinner;
    }
    private TextView releaseText(LinearLayout target,String value){
        TextView row=label(this,value,15,TEXT);addControl(target,row,true);return row;
    }
    private void releaseButton(LinearLayout target,String title,Runnable action){
        Button button=FactoryStyle.button(this,title,false);addControl(target,button,true);
        button.setOnClickListener(v->action.run());
    }
    private void openRelease(String id,JSONObject summary){
        if(projectId==null||id.isEmpty())return;
        if(releaseList==null)releases();
        showReleaseOutput(projectId,id,summary);
    }
    private void showReleaseOutput(String project,String id,JSONObject summary){
        if(project==null||id.isEmpty())return;
        if(releaseOutput!=null)releaseOutput.dialog.dismiss();
        releaseDetail=id;
        ReleaseOutput output=new ReleaseOutput(project,id,summary);releaseOutput=output;
        output.dialog.show();output.load();
    }
    private final class ReleaseOutput {
        final String path;
        final JSONObject summary;
        final AlertDialog dialog;
        final LinearLayout content;
        final TextView title;
        final ScrollView scroll;
        JSONObject data;
        boolean loading,failed;
        ReleaseOutput(String project,String id,JSONObject summary){
            this.summary=summary;path="/v1/projects/"+project+"/releases/"+id;
            LinearLayout header=new LinearLayout(MainActivity.this);header.setGravity(Gravity.CENTER_VERTICAL);header.setPadding(dp(24),dp(12),dp(8),0);
            title=label(MainActivity.this,"Release",20,TEXT);
            header.addView(title,new LinearLayout.LayoutParams(0,-2,1));
            content=new LinearLayout(MainActivity.this);content.setOrientation(LinearLayout.VERTICAL);content.setPadding(dp(12),dp(8),dp(12),dp(12));
            scroll=new ScrollView(MainActivity.this);scroll.setBackgroundColor(android.graphics.Color.BLACK);
            scroll.addView(content);
            dialog=new AlertDialog.Builder(MainActivity.this).setCustomTitle(header).setView(scroll).create();
            dialog.setOnShowListener(d->{
                View viewport=MainActivity.this.findViewById(android.R.id.content);
                int height=viewport.getHeight();
                if(height==0)height=getResources().getDisplayMetrics().heightPixels;
                int dialogHeight=Math.max(1,height-dp(32));
                // AlertDialog measures the custom panel with the space left below its header.
                scroll.setMinimumHeight(dialogHeight);
                sizeOutputDialog(dialog);
            });
            iconButton(header,R.drawable.ic_arrow_clockwise,"Release aktualisieren",this::load);
            iconButton(header,R.drawable.ic_x,"Release-Log schließen",dialog::dismiss);
            dialog.setOnDismissListener(d->{if(releaseOutput==this){releaseOutput=null;releaseDetail=null;}});
        }
        boolean running(){return "running".equals(IntentFlow.field(IntentFlow.child(data,"release"),"status"));}
        void load(){
            if(loading)return;
            try{
                Api client=api();String key=client.base+path;
                loading=online;failed=false;render(releaseCache.get(key));
                if(!online)return;
                background(()->{
                    JSONObject fresh=null;
                    try{fresh=client.request("GET",path,null);}catch(Exception e){android.util.Log.d("YoloForge","Release log unavailable",e);}
                    JSONObject result=fresh;
                    ui(()->{
                        if(releaseOutput!=this)return;
                        loading=false;failed=result==null;
                        if(result!=null)releaseCache.put(key,result);
                        render(result==null?data:result);
                    });
                });
            }catch(Exception e){loading=false;failed=true;render(data);}
        }
        void render(JSONObject observed){
            int position=scroll.getScrollY();
            data=observed;content.removeAllViews();
            JSONObject run=data==null?summary:data.optJSONObject("release");
            title.setText(run==null?"Release":ProjectRelease.title(run));
            if(run!=null){
                String status=ProjectRelease.status(run);
                addControl(content,statusPill(MainActivity.this,status,IntentFlow.pillColor(status)),false);
                releaseText(content,date(run.optLong("started_unix_ms")));
                JSONObject runner=find("runners",run.optString("runner"));releaseText(content,"Runner: "+(runner==null?run.optString("runner"):runner.optString("name")));
                OpenCodeRowActivity.set(releaseText(content,"Skriptversion: "+run.optString("script")),"running".equals(run.optString("status")));
                if(!run.isNull("checkout_commit"))releaseText(content,"Ausgangscommit: "+run.optString("checkout_commit"));
                if(run.optBoolean("checkout_dirty"))releaseText(content,"Der Checkout enthielt lokale Änderungen.");
                JSONObject values=run.optJSONObject("attributes");if(values!=null)values.keys().forEachRemaining(key->releaseText(content,key+": "+values.optString(key)));
                if(online&&"running".equals(run.optString("status"))&&!run.optBoolean("cancel_requested"))releaseButton(content,"Release abbrechen",()->compactConfirmation("Release abbrechen",
                    "Bereits ausgeführte Schritte werden nicht rückgängig gemacht.","Abbrechen",()->releaseWrite("DELETE",path,null)));
                String log=IntentFlow.field(data,"log");
                if("failed".equals(run.optString("status"))&&log.contains("Runner connection lost."))
                    releaseText(content,"Runner nicht erreichbar. Das Skript kann noch laufen.");
            }
            sectionLabel(content,"Release-Log");
            if(!online)releaseText(content,"Keine Verbindung zur Factory.");
            else if(failed)releaseText(content,"Release-Log konnte nicht geladen werden.");
            else if(loading&&data==null)content.addView(new ContentSkeleton(MainActivity.this,ContentSkeleton.Kind.HISTORY),
                new LinearLayout.LayoutParams(-1,dp(144)));
            if(data!=null){
                TextView log=label(MainActivity.this,IntentFlow.field(data,"log"),14,TEXT);
                log.setTypeface(android.graphics.Typeface.MONOSPACE);log.setTextIsSelectable(true);addControl(content,log,true);
            }
            scroll.post(()->scroll.scrollTo(0,position));
        }
    }
    private AlertDialog compactConfirmation(String title,String message,String action,Runnable confirm){
        LinearLayout content=new LinearLayout(this);content.setOrientation(LinearLayout.VERTICAL);content.setPadding(dp(24),dp(8),dp(24),dp(8));
        content.addView(label(this,message,15,TEXT));ScrollView scroll=new ScrollView(this);scroll.addView(content);
        LinearLayout header=new LinearLayout(this);header.setGravity(Gravity.CENTER_VERTICAL);header.setPadding(dp(12),dp(12),dp(24),0);
        AlertDialog dialog=new AlertDialog.Builder(this).setCustomTitle(header).setView(scroll)
            .setNegativeButton("Abbrechen",null).setPositiveButton(action,(d,w)->confirm.run()).create();
        iconButton(header,R.drawable.ic_arrow_left,"Zurück",dialog::dismiss);
        header.addView(label(this,title,20,TEXT),new LinearLayout.LayoutParams(0,-2,1));dialog.show();
        if(dialog.getWindow()!=null)dialog.getWindow().setLayout(Math.min(dp(488),getResources().getDisplayMetrics().widthPixels-dp(32)),-2);
        return dialog;
    }
    private void releaseWrite(String method,String path,JSONObject body){
        try{write(method,path,body==null?newRequest():body);}catch(Exception e){toast("Release-Aktion konnte nicht ausgeführt werden.");}
    }
    private void directSession(JSONObject direct){directSession(direct,null);}
    private void directSession(JSONObject direct,java.util.function.Consumer<LinearLayout> agentActions){
        String id=direct.optString("id");boolean agent=direct.optBoolean("release_agent");
        JSONObject loaded=snapshot==null?null:snapshot.optJSONObject("_query");
        if(loaded==null||!id.equals(loaded.optString("direct"))){
            loadDirectSession(id,direct.optString("project_id"),agentActions);
            return;
        }
        IntentFlow flow=new IntentFlow(snapshot);
        LinearLayout header=conversationScreen(flow.directTitle(direct),this::showSection,find("projects",direct.optString("project_id")));openDirect=id;
        JSONObject run=directConversationRun(flow,direct);
        LinearLayout transcript=conversationTranscript();
        LiveConversation live=new LiveConversation(null,id,this::showSection,transcript,true);
        bindSessionMenu(header,live);
        if(agentActions!=null)agentActions.accept(header);
        else if(agent)loadEngineerSessionActions(header,direct.optString("project_id"),IntentFlow.field(direct,"root_command_id"));
        if(!agent)live.directTrash=iconButton(header,R.drawable.ic_trash,"Chat löschen",()->{
            if(live.direct!=null)compactConfirmation("Chat löschen",
                "Diesen Chat löschen? Der OpenCode-Verlauf und die Arbeitsdateien bleiben erhalten.","Löschen",()->{
                    try{write("DELETE","/v1/directs/"+id,newRequest());}catch(Exception e){toast("Chat konnte nicht gelöscht werden.");}
                });
        });
        if(!agent)live.directArchive=iconButton(header,R.drawable.ic_book,"Chat archivieren",()->{
            if(IntentFlow.directOpen(live.direct))compactConfirmation("Chat archivieren",
                "Diesen Chat archivieren? Verlauf und Arbeitsdateien bleiben erhalten. Die Session ist danach schreibgeschützt.",
                "Archivieren",()->{
                    try{write("/v1/directs/"+id+"/archive",newRequest().put("archived",true));}
                    catch(Exception e){toast("Chat konnte nicht archiviert werden.");}
                });
        });
        liveConversation=live;live.update(flow,run,null,direct);live.requestSnapshot();
        if(!online||!IntentFlow.directOpen(direct)||!direct.isNull("selection"))return;
        directRunnerPicker(live,direct);
    }
    private void loadDirectSession(String id,String project,java.util.function.Consumer<LinearLayout> agentActions){
        try{
            JSONObject query=new JSONObject().put("view","intent").put("direct",id).put("project",project);
            viewQuery=query;viewKey="";
            conversationScreen("OpenCode",this::showSection,find("projects",project));
            contentLoading("Der Chat wird gerade geladen.");int started=generation;
            navigationRead(()->{try{
                JSONObject fresh=api().view(query);
                ui(()->{if(generation!=started)return;JSONObject previous=snapshot;setSnapshot(fresh);
                    updateSnapshotEvents(fresh,previous);
                    JSONObject direct=find("directs",id);
                    if(direct!=null)directSession(direct,agentActions);
                    else {showSection();toast(getString(R.string.project_agent_direct_gone));}
                });
            }catch(Exception failure){ui(()->{if(generation==started){
                loading(false);toast("Chat konnte nicht geladen werden.");button("Erneut versuchen",()->loadDirectSession(id,project,agentActions));}});}});
        }catch(Exception failure){toast("Chat konnte nicht geladen werden.");}
    }
    private static JSONObject directConversationRun(IntentFlow flow,JSONObject direct){
        JSONObject current=flow.find("commands",IntentFlow.field(direct,"current_command_id"));
        if("merger".equals(IntentFlow.field(IntentFlow.spec(current),"role")))
            return flow.latestRun(IntentFlow.field(direct,"root_command_id"));
        return current;
    }
    private void directRunnerPicker(LiveConversation live,JSONObject direct){
        String project=direct.optString("project_id"),path="/v1/directs/"+live.directId+"/prompt";
        int started=generation;contentLoading("Die Optionen für die Session werden gerade geladen.");
        navigationRead(()->{
            try{
                Api client=api();
                JSONObject detail=client.request("GET","/v1/projects/"+project,null);
                 boolean factoryEngineer=DirectOptions.factoryEngineer(new IntentFlow(snapshot),direct.optBoolean("release_agent"));
                 JSONObject release=direct.optBoolean("release_agent")&&!factoryEngineer?client.request("GET","/v1/projects/"+project+"/releases",null):null;
                DirectOptions options=DirectOptions.load(client,project);
                ui(()->{
                    if(generation!=started||liveConversation!=live)return;
                    loading(false);
                     if(!IntentFlow.directOpen(live.direct)||!live.direct.isNull("selection"))return;
                     List<JSONObject> choices;
                     if(factoryEngineer)choices=DirectOptions.factoryEngineerRunners();
                     else choices=DirectOptions.runners(new IntentFlow(snapshot),detail,release);
                    if(choices.isEmpty()){
                        LinearLayout actions=live.startOptions();
                        addControl(actions,label(this,"Kein geeigneter Runner verfügbar. Projektbindung und OpenCode des Runners prüfen.",14,TEXT),true);
                        Button retry=FactoryStyle.button(this,"Runner erneut prüfen",false);addControl(actions,retry,false);
                        retry.setOnClickListener(v->{live.viewport.startPanel.removeView(actions);directRunnerPicker(live,direct);});
                    }else renderDirectOptions(live,path,choices,IntentFlow.field(IntentFlow.child(detail,"setup"),"runner_id"),options);
                });
            }catch(Exception e){
                android.util.Log.w("YoloForge","Direct options failed",e);
                ui(()->{if(generation==started){loading(false);toast("Session-Optionen konnten nicht geladen werden.");
                    LinearLayout actions=live.startOptions();
                    Button retry=FactoryStyle.button(this,"Optionen erneut laden",false);addControl(actions,retry,false);
                    retry.setOnClickListener(v->{live.viewport.startPanel.removeView(actions);directRunnerPicker(live,direct);});}});
            }
        });
    }
    private void renderDirectOptions(LiveConversation live,String path,List<JSONObject> choices,String preferred,DirectOptions options){
        LinearLayout optionsPanel=live.startOptions();
        ChatStartOptionsView fields=new ChatStartOptionsView(this);
        optionsPanel.addView(fields,new LinearLayout.LayoutParams(-1,-2));
        live.initialOptions=options;
         boolean factoryEngineer=choices.size()==1
             &&DirectOptions.FACTORY_EXECUTOR_ID.equals(choices.get(0).optString("id"));
         Spinner select=factoryEngineer?null:fields.picker("Runner",choices.stream().map(r->r.optString("name","Runner")).collect(java.util.stream.Collectors.toList()));
         if(factoryEngineer)fields.runner("Factory");
         for(int i=0;select!=null&&i<choices.size();i++)if(preferred.equals(choices.get(i).optString("id")))select.setSelection(i);
        for(DirectOptions.Mcp m:options.mcps)if(!m.required())live.initialMcps.add(m.id());
        watchMcps(live.direct.optString("project_id"),
            ()->liveConversation==live&&live.direct.isNull("selection"),
            fresh->{
                Set<String> old=new HashSet<>();
                for(DirectOptions.Mcp m:options.mcps)if(!m.required())old.add(m.id());
                boolean defaults=live.initialMcps.containsAll(old);
                options.mcps.clear();options.mcps.addAll(fresh.mcps);
                live.initialMcps.retainAll(fresh.mcps.stream().filter(m->!m.required())
                    .map(DirectOptions.Mcp::id).collect(java.util.stream.Collectors.toSet()));
                if(defaults)for(DirectOptions.Mcp m:fresh.mcps)if(!m.required()&&!old.contains(m.id()))live.initialMcps.add(m.id());
            });
        live.initialModelPicker=fields.picker("Modell",
            options.models.stream().map(DirectOptions.Model::label).collect(java.util.stream.Collectors.toList()));
        live.initialModelPicker.setSelection(live.initialModel);
        live.initialModelPicker.setOnItemSelectedListener(new AdapterView.OnItemSelectedListener(){
            public void onItemSelected(AdapterView<?> parent,View view,int position,long id){live.initialModel=position;}
            public void onNothingSelected(AdapterView<?> parent){}
        });
        fields.mcps(()->openSessionOptions(live,false));
        live.editor=sessionComposer(path,path,
             ()->options.selection(choices.get(select==null?0:select.getSelectedItemPosition()).getString("id"),live.initialModel,live.initialMcps),null);
        live.updateDirect(new IntentFlow(snapshot));
    }
    private void infrastructure(){
        section=Section.INFRASTRUCTURE;
        if(!scopedView("infrastructure","","",false,"active",this::infrastructure))return;
        section=Section.INFRASTRUCTURE;sectionScreen("Infrastructure");
        Api client;
        try{client=api();}catch(Exception e){client=null;}
        infrastructureObservations.open(client==null?"":client.base,snapshot);
        infrastructureView=new InfrastructureView(this);
        page.addView(infrastructureView,new LinearLayout.LayoutParams(-1,-2));
        renderInfrastructure();
        pageNavigation(this::infrastructure);
        if(online&&client!=null)loadInfrastructureClients(client);
    }
    private void renderInfrastructure(){
        renderRunnerWork();
        if(infrastructureView==null)return;
        infrastructureView.show(infrastructureObservations.nodes(nodeStatus(),connectionColor(),online,
            viaInternet(),System.currentTimeMillis()),this::openInfrastructureNode);
    }
    private void renderRunnerWork(){
        if(runnerWorkView==null)return;
        Infrastructure.Node node=infrastructureObservations.runnerNode(runnerDetailsId,online,System.currentTimeMillis());
        if(runnerDetailsStatus!=null&&node!=null){
            runnerDetailsStatus.setText(node.status());runnerDetailsStatus.setTextColor(node.color());
        }
        Infrastructure.RunnerWork work=infrastructureObservations.runnerWork(runnerDetailsId,online,System.currentTimeMillis());
        if(work.equals(displayedRunnerWork))return;
        displayedRunnerWork=work;
        runnerWorkView.removeAllViews();
        for(String line:work.lines()){
            boolean readFailure=line.equals(Infrastructure.OPENCODE_READ_NOTICE);
            boolean deliveryPending=line.startsWith(Infrastructure.RESULT_DELIVERY_PENDING+"\n");
            TextView view=label(this,line,15,deliveryPending||readFailure||line.startsWith("Automatischer Wiederholungsversuch folgt.")?AMBER:line.startsWith("Fehlerhaft · ")?RED:TEXT);
            view.setTextIsSelectable(true);view.setPadding(0,dp(5),0,dp(5));runnerWorkView.addView(view);
            if(readFailure||deliveryPending){
                Button toggle=FactoryStyle.button(this,"Technische Details",false);
                TextView details=label(this,String.join("\n",deliveryPending?work.deliveryFailures():work.readFailures()),15,MUTED);
                details.setTextIsSelectable(true);details.setVisibility(View.GONE);
                runnerWorkView.addView(toggle);runnerWorkView.addView(details);
                toggle.setOnClickListener(v->details.setVisibility(details.getVisibility()==View.GONE?View.VISIBLE:View.GONE));
            }
        }
    }
    private void loadInfrastructureClients(Api client){
        int started=generation;
        JSONObject cached=snapshot;
        String observedRunner=runnerDetailsId;
        worker.execute(()->{
            try{
                JSONObject presence=new IntentFlow(cached).supports("desktop-presence-v1")?
                    client.request("GET","/v1/desktop/presence",null):null;
                JSONObject state=Infrastructure.observePresence(client,cached,presence,observedRunner);
                List<JSONObject> clients=presence==null?Infrastructure.readClients(client):records(presence.getJSONArray("clients"));
                ui(()->{
                    if(generation!=started)return;
                    infrastructureObservations.update(client.base,state,clients);renderInfrastructure();
                    if(connectionHeader!=null&&state!=null){connectionHeaderSnapshot=state;renderConnectionHeader();}
                });
            }catch(Exception e){
                android.util.Log.w("YoloForge","Infrastructure client observations unavailable",e);
                ui(()->{if(generation==started&&online)toast("Client-Informationen konnten nicht aktualisiert werden.");});
            }
        });
    }
    private void openInfrastructureNode(Infrastructure.Node node){
        openInfrastructureNode(node,this::infrastructure);
    }
    private void openInfrastructureNode(Infrastructure.Node node,Runnable back){
        if(node.kind()==Infrastructure.Kind.SERVER){showLog();return;}
        if(node.kind()==Infrastructure.Kind.THIS_DEVICE){appSettings();return;}
        screen(node.kind()==Infrastructure.Kind.RUNNER?"Runner":"Client",back);
        sectionLabel(page,node.title());
        if(node.kind()==Infrastructure.Kind.RUNNER){
            runnerDetailsStatus=label(this,node.status(),15,node.color());page.addView(runnerDetailsStatus);
        }else text(node.status());
        List<String> facts=node.facts();
        int factCount=node.kind()==Infrastructure.Kind.RUNNER?facts.size()-1:facts.size(); // Activity is shown live below.
        for(int i=0;i<factCount;i++)text(facts.get(i));
        if(node.observed()>0)text("Letzter Kontakt: "+date(node.observed()));
        if(node.kind()==Infrastructure.Kind.RUNNER){
            runnerDetailsId=node.runnerId();
            sectionLabel(page,"Laufende Tätigkeiten");
            runnerWorkView=new LinearLayout(this);runnerWorkView.setOrientation(LinearLayout.VERTICAL);
            page.addView(runnerWorkView,new LinearLayout.LayoutParams(-1,-2));
            try{
                Api client=api();infrastructureObservations.open(client.base,snapshot);
                if(online)loadInfrastructureClients(client);
            }catch(Exception ignored){}
            renderRunnerWork();
        }
    }
    private void showLog(){
        section=Section.LOG;
        LinearLayout header=sectionScreen("Log",false,null);
        iconButton(header,R.drawable.ic_arrow_clockwise,"Aktualisieren",()->loadLog(0,true));
        logView=new ComponentLogView(this,componentLog,()->loadLog(componentLog.before(),true),this::chooseLogExport);
        page.addView(logView.root,new LinearLayout.LayoutParams(-1,-1));
        componentLog.observeRunners(snapshot);logView.show(componentLog,online,false);
        if(online)loadLog(0,true);
    }
    private void chooseLogExport(){
        if(logExportState.pending!=null)return;
        CheckBox anonymize=new CheckBox(this);
        anonymize.setText(R.string.component_log_export_anonymize);
        anonymize.setChecked(true);
        LinearLayout options=new LinearLayout(this);
        options.setOrientation(LinearLayout.VERTICAL);
        options.setPaddingRelative(dp(24),dp(8),dp(24),0);
        options.addView(anonymize,new LinearLayout.LayoutParams(-1,-2));
        TextView hint=new TextView(this);
        hint.setText(R.string.component_log_export_anonymized_hint);
        options.addView(hint,new LinearLayout.LayoutParams(-1,-2));
        anonymize.setOnCheckedChangeListener((box,checked)->hint.setText(checked
            ?R.string.component_log_export_anonymized_hint:R.string.component_log_export_raw_warning));
        new AlertDialog.Builder(this).setTitle(R.string.component_log_export)
            .setMessage(R.string.component_log_export_details).setView(options)
            .setNegativeButton(android.R.string.cancel,null)
            .setPositiveButton(R.string.component_log_export_save,(dialog,which)->{
                logExportState.pending=componentLog.export(anonymize.isChecked());
                try{
                    launchDocument(new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                        .setType("text/plain").putExtra(Intent.EXTRA_TITLE,logExportState.pending.fileName()),CREATE_LOG_DOCUMENT);
                }catch(android.content.ActivityNotFoundException failure){
                    logExportState.pending=null;
                    toast(getString(R.string.component_log_export_picker_missing));
                }
            }).show();
    }
    private void saveLogExport(ComponentLog.Export export,android.net.Uri uri){
        worker.execute(()->{
            try{
                var stream=getContentResolver().openOutputStream(uri,"wt");
                if(stream==null)throw new java.io.IOException("Missing output stream");
                try(var out=new java.io.BufferedWriter(new java.io.OutputStreamWriter(stream,java.nio.charset.StandardCharsets.UTF_8))){
                    export.writeTo(out);
                }
                ui(()->toast(getString(R.string.component_log_export_saved)));
            }catch(java.io.IOException|SecurityException failure){
                ui(()->toast(getString(R.string.component_log_export_failed)));
            }
        });
    }
    private void loadLog(long before,boolean feedback){
        if(logView==null||logLoading)return;
        if(!online){if(feedback)toast("Keine Verbindung zur Factory.");return;}
        ComponentLog log=componentLog;
        String path=before==0?log.latestPath():"/v1/events/history?before="+before;
        boolean history=path.startsWith("/v1/events/history");
        int started=generation;logLoading=true;logView.availability(log,online,true);
        worker.execute(()->{
            try{
                JSONObject result=api().request("GET",path,null);
                ui(()->{
                    if(generation!=started)return;
                    logLoading=false;
                    if(log.accept(result,history))logView.show(log,online,false);
                    else logView.availability(log,online,false);
                });
            }catch(Exception failure){
                ui(()->{
                    if(generation!=started)return;
                    logLoading=false;logView.availability(log,online,false);
                    if(feedback)toast("Logeinträge konnten nicht geladen werden.");
                });
            }
        });
    }
    private void older(long before,java.util.function.LongConsumer load){
        if(before==0)return;
        Button more=FactoryStyle.button(this,"Ältere Einträge laden",false);addControl(page,more,false);
        more.setOnClickListener(v->{page.removeView(more);load.accept(before);});
    }
    private void loadPage(String endpoint,String name,java.util.function.Consumer<JSONObject> ready){
        int started=generation;
        contentLoading("Daten für „"+name+"“ werden gerade geladen.");
        navigationRead(()->{
            try{JSONObject result=api().request("GET",endpoint,null);ui(()->{if(generation==started){loading(false);ready.accept(result);}});}
            catch(Exception failure){
                android.util.Log.w("YoloForge","Factory data read failed: "+failure.getClass().getSimpleName());
                ui(()->{if(generation==started){loading(false);toast(name+" konnten nicht geladen werden.");}});
            }
        });
    }
    private String date(long epoch){
        return epoch<=0?"":android.text.format.DateFormat.getDateFormat(this).format(new Date(epoch))+" "+
            android.text.format.DateFormat.getTimeFormat(this).format(new Date(epoch));
    }
    static String intentTitle(JSONObject ticket) {
        String title=IntentFlow.field(ticket,"intent_title");
        if(!title.isEmpty())return title;
        if(ticket.isNull("prompt")){
            String technicalTitle=IntentFlow.field(ticket,"title");
            if(!technicalTitle.isEmpty())return technicalTitle;
        }
        return "Intent wird bearbeitet...";
    }
    private void bindIntentTitle(TextView view,JSONObject ticket,boolean reference) {
        bindIntentTitle(view,ticket,reference,null);
    }
    private void bindIntentTitle(TextView view,JSONObject ticket,boolean reference,View accessibleCard) {
        String key=reference?ticketReference(ticket):"";
        String text=(key.isEmpty()?"":key+" · ")+intentTitle(ticket);
        view.setText(text);
        view.setTooltipText(text);
        if(accessibleCard!=null)accessibleCard.setContentDescription(text);
    }
    private void compose() {compose(null,null);}
    private enum IntentSubmitMode {
        QUEUE("Einreihen",false,false), QUEUE_NEXT("Einreihen & neu",false,true),
        DRAFT("Entwurf",true,false), DRAFT_NEXT("Entwurf & neu",true,true),
        SAVE("Speichern",false,false);
        final String label;
        final boolean draft,next;
        IntentSubmitMode(String label,boolean draft,boolean next){this.label=label;this.draft=draft;this.next=next;}
        static final List<IntentSubmitMode> OPTIONS=List.of(QUEUE,QUEUE_NEXT,DRAFT,DRAFT_NEXT);
    }
    private void compose(JSONObject ticket,String token) {
        compose(ticket,token,null,null,null);
    }
    private void compose(JSONObject ticket,String token,JSONObject direct,String source,String summary) {
        boolean queued=ticket!=null&&IntentFlow.state(ticket)!=IntentState.Draft;
        Runnable back=direct!=null?()->directSession(direct):queued?()->intentDetails(ticket):this::showSection;
        LinearLayout header=screen(ticket==null?"neuer Intent":queued?"Intent bearbeiten":"Entwurf bearbeiten",back,
            find("projects",ticket==null?projectId:ticket.optString("project_id")));images.clear();promptFiles.clear();
        convertingDirect=direct==null?null:direct.optString("id");convertingSource=source;
        composeDirectAction=null;
        if(ticket!=null)bindIntentTitle(screenHeading,ticket,true);
        editTicket=ticket;editToken=token;editFiles=ticket==null?null:ticket.optJSONArray("files");
        JSONObject draft=null;try{if(direct==null||summary==null)draft=vault.get(draftKey());}catch(Exception e){toast("Gespeicherter Entwurf nicht lesbar");}
        if(draft==null)draft=ticket;
        promptFiles.addAll(records(draft!=null&&draft.has("files")?draft.optJSONArray("files"):editFiles));
        if(draft!=null && draft.optJSONArray("images")!=null){JSONArray saved=draft.optJSONArray("images");for(int i=0;i<saved.length();i++)images.add(saved.optJSONObject(i));}
        composeProjectKnowledge=IntentFlow.composerProjectKnowledge(draft);
        composeGrillMe=draft!=null&&draft.has("grill_me")?Boolean.valueOf(draft.optBoolean("grill_me")):null;
        composeRunner=IntentFlow.field(draft!=null&&draft.has("requested_runner")?draft:ticket,"requested_runner");
        composeModel=draft==null?null:draft.optJSONObject("implementer");
        composeMcps=draft==null?null:draft.optJSONArray("local_mcps");
        composeOptionsChanged=draft!=null&&draft.has("implementer");
        page.setGravity(Gravity.BOTTOM);
        intentAttachments=column();page.addView(intentAttachments);
        updateIntentAttachments();
        prompt=openCodePrompt(this,"Was soll bearbeitet werden?",draft==null&&summary!=null?summary:IntentFlow.field(draft,"prompt"),5,Integer.MAX_VALUE);
        page.addView(prompt,new LinearLayout.LayoutParams(-1,-2));
        composing=true;
        if(pickedImage!=null){android.net.Uri uri=pickedImage;pickedImage=null;addImage(uri);}
        LinearLayout actions=new LinearLayout(this);actions.setGravity(Gravity.CENTER_VERTICAL);actions.setPadding(dp(10),0,dp(10),0);
        surface.addView(actions,surface.indexOfChild(pageBody)+1,new LinearLayout.LayoutParams(-1,-2));
        ImageButton advanced=iconButton(actions,R.drawable.ic_sliders_horizontal,"Erweiterte Optionen",null);
        advanced.setOnClickListener(v->showIntentComposerOptions(advanced));
        iconButton(actions,R.drawable.ic_paperclip,"Bilder und Dateien hinzufügen",()->pickAttachment(11));
        if(ticket!=null&&!queued)addDraftDeleteButton(actions,new IntentFlow(snapshot),ticket);
        var preferences=getPreferences(MODE_PRIVATE);
        IntentSubmitMode[] mode={queued?IntentSubmitMode.SAVE:IntentSubmitMode.QUEUE};
        if(!queued)for(IntentSubmitMode choice:IntentSubmitMode.OPTIONS)
            if(choice.name().equals(preferences.getString("intent-submit-mode","")))mode[0]=choice;
        Button submit=FactoryStyle.button(this,mode[0].label,true);
        if(!queued){
            Button modePicker=FactoryStyle.button(this,"Modus",false);
            modePicker.setId(R.id.intent_submit_mode);
            modePicker.setTooltipText("Einreichmodus wählen");
            modePicker.setCompoundDrawablesRelativeWithIntrinsicBounds(0,0,R.drawable.ic_caret_down,0);
            modePicker.setCompoundDrawablePadding(dp(6));
            FrameLayout modeSlot=new FrameLayout(this);
            LinearLayout.LayoutParams modeLayout=new LinearLayout.LayoutParams(0,-2,1);
            modeLayout.setMarginEnd(dp(8));
            actions.addView(modeSlot,modeLayout);
            modeSlot.addView(modePicker,new FrameLayout.LayoutParams(-2,-2,Gravity.END|Gravity.CENTER_VERTICAL));
            modePicker.setOnClickListener(v->{
                PopupMenu menu=new PopupMenu(this,modePicker,Gravity.START);
                for(IntentSubmitMode choice:IntentSubmitMode.OPTIONS)
                    menu.getMenu().add(1,choice.ordinal(),0,choice.label).setChecked(mode[0]==choice)
                        .setOnMenuItemClickListener(item->{
                            mode[0]=choice;submit.setText(choice.label);
                            preferences.edit().putString("intent-submit-mode",choice.name()).apply();return true;
                        });
                menu.getMenu().setGroupCheckable(1,true,true);
                menu.show();
            });
        }else actions.addView(new View(this),new LinearLayout.LayoutParams(0,0,1));
        actions.addView(submit,new LinearLayout.LayoutParams(-2,-2));
        submit.setOnClickListener(v->submitDraft(mode[0]));
    }
    private void persistIntentDraft(){
        try{saveDraft();}catch(Exception e){android.util.Log.w("YoloForge","Intent draft save failed",e);toast("Entwurf konnte nicht gespeichert werden.");}
    }
    private void submitDraft(IntentSubmitMode mode){try{
        if(mcpSubmitChecking)return;
        saveDraft();
        if(!compatibleIntentSnapshot(false)){toast(new IntentFlow.IncompatibleServer().getMessage());return;}
        boolean runnerSelection=new IntentFlow(snapshot).supports(INTENT_RUNNER_CAPABILITY);
        if(!runnerSelection&&!composeRunner.isEmpty()){
            toast("Diese Factory unterstützt keine Runner-Auswahl für Intents. Factory aktualisieren oder Auto Runner wählen.");return;
        }
        boolean interviewSelection=new IntentFlow(snapshot).supports(INTENT_GRILL_ME_CAPABILITY);
        if(!interviewSelection&&Boolean.TRUE.equals(composeGrillMe)){
            toast("Diese Factory unterstützt Grill me nicht. Factory aktualisieren oder Grill me deaktivieren.");return;
        }
        String value=prompt.getText().toString();
        if(value.trim().isEmpty()&&images.isEmpty()&&promptFiles.isEmpty()){prompt.setError("Text oder Anhang erforderlich");return;}
        if(vault.get("pending")!=null){deliveryNotice();return;}
        JSONObject task=new JSONObject().put("request_id",UUID.randomUUID().toString())
            .put("id",editTicket==null?JSONObject.NULL:editTicket.getString("id"))
            .put("expected_revision",editTicket==null?0:editTicket.getLong("revision"))
            .put("project_id",editTicket==null?projectId:editTicket.getString("project_id"))
            .put("prompt",value).put("images",new JSONArray(images));
        JSONObject body=new JSONObject().put("request_id",task.getString("request_id")).put("task",task).put("draft",mode.draft);
        if(runnerSelection&&(editTicket!=null||!composeRunner.isEmpty()))body.put("runner_selection",
            new JSONObject().put("runner_id",composeRunner.isEmpty()?JSONObject.NULL:composeRunner));
        body.put("include_project_knowledge",composeProjectKnowledge);
        if(interviewSelection&&composeGrillMe!=null)body.put("grill_me",composeGrillMe.booleanValue());
        if(!promptFiles.isEmpty())body.put("files",new JSONArray(promptFiles));
        if(editToken!=null&&!editToken.isEmpty())body.put("edit_token",editToken);
        saveDraft();
        String path="/v1/tasks/submit";
        if(convertingDirect!=null){
            path="/v1/directs/"+convertingDirect+"/finish/intent/"+convertingSource;
            body.remove("request_id");
            body=new JSONObject().put("request_id",task.getString("request_id"))
                .put("submission",body).put("implementer",composeModel==null?JSONObject.NULL:composeModel)
                .put("local_mcps",composeMcps==null?JSONObject.NULL:composeMcps);
        }else if(composeOptionsChanged){
            path="/v1/tasks/submit-with-model";
            body=new JSONObject().put("submission",body).put("implementer",composeModel==null?JSONObject.NULL:composeModel)
                .put("local_mcps",composeMcps==null?JSONObject.NULL:composeMcps);
        }
        body.put("request_id",task.getString("request_id"));
        String directAction=composeDirectAction;
        if(body.optJSONArray("local_mcps")!=null){
            JSONObject prepared=body;String target=path;Api client=api();int started=generation;
            mcpSubmitChecking=true;loading("MCPs werden geladen …");
            background(()->{
                try{
                    DirectOptions fresh=DirectOptions.loadMcps(client,task.getString("project_id"));
                    prepared.put("local_mcps",fresh.reconcile(prepared.getJSONArray("local_mcps")));
                    new Outbox(vault).prepare(client,"POST",target,prepared,null,mode.next,directAction);
                    ui(()->{mcpSubmitChecking=false;if(generation==started){loading(false);retry("Der Intent wird gerade übermittelt.");}});
                }catch(Exception failure){
                    android.util.Log.w("YoloForge","MCP submission refresh failed",failure);
                    ui(()->{mcpSubmitChecking=false;if(generation==started){loading(false);toast("MCP-Einstellungen konnten nicht geladen werden.");}});
                }
            });
            return;
        }
        new Outbox(vault).prepare(api(),"POST",path,body,null,mode.next,directAction);
        retry("Der Intent wird gerade übermittelt.");
    }catch(Exception e){android.util.Log.w("YoloForge","Intent submission failed",e);toast("Intent konnte nicht gespeichert werden.");}}
    private void launchDocument(Intent intent,int request){
        documentPickers.get(request).launch(intent);
    }

    private void documentResult(int request,int result,Intent data){
        if(request==16){
            var target=projectLogoPicker;projectLogoPicker=null;
            if(target!=null&&result==RESULT_OK&&data!=null&&data.getData()!=null)target.accept(data.getData());
            return;
        }
        if(request==CREATE_LOG_DOCUMENT){
            ComponentLog.Export export=logExportState.pending;logExportState.pending=null;
            if(result==RESULT_OK&&data!=null&&data.getData()!=null){
                if(export!=null)saveLogExport(export,data.getData());
                else toast(getString(R.string.component_log_export_retry));
            }
            return;
        }
        if(request==15){
            var target=questionImagePicker;questionImagePicker=null;
            if(target!=null&&result==RESULT_OK&&data!=null&&data.getData()!=null)target.accept(data.getData());
            return;
        }
        if(request==12){if(result==RESULT_OK && data!=null && data.getData()!=null)exportArchiveFile(data.getData());else try{vault.put("archive-export",null);}catch(Exception e){message(e.getMessage());}return;}
        if(request==14){
            SessionEditor target=attachmentPickerEditor;
            attachmentPickerEditor=null;
            if(result==RESULT_OK&&data!=null&&data.getData()!=null&&target!=null
                &&liveConversation!=null&&liveConversation.editor==target&&target.canAttach()){
                try{
                    appendAttachment(data.getData(),target.images,target.files);
                    target.update.run();target.persist.run();target.input.requestFocus();
                }catch(Exception e){toast("Datei konnte nicht angehängt werden.");}
            }
            return;
        }
        if(request!=11 || result!=RESULT_OK || data==null || data.getData()==null)return;
        if(!composing){pickedImage=data.getData();return;}addImage(data.getData());
    }
    private void addImage(android.net.Uri uri){
        try{
            appendAttachment(uri,images,promptFiles);
            updateIntentAttachments();
            saveDraft();prompt.requestFocus();
        }catch(Exception e){message(e.getMessage());}
    }
    private void pickAttachment(int request){
        launchDocument(new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*").addCategory(Intent.CATEGORY_OPENABLE),request);
    }
    private void pickQuestionImage(java.util.function.Consumer<android.net.Uri> target){
        questionImagePicker=target;
        launchDocument(new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("image/*").addCategory(Intent.CATEGORY_OPENABLE),15);
    }
    private boolean questionImagesSupported(JSONObject question){
        String id=IntentFlow.field(question.optJSONObject("external"),"external_id");
        return new IntentFlow(snapshot).supports("question-answer-images-v1")
            &&!id.startsWith("intent-clarification-")&&!id.startsWith("routing-clarification-");
    }
    private void renderQuestionImages(LinearLayout view,List<JSONObject> images,boolean locked,Runnable save){
        view.removeAllViews();
        promptImageThumbnails(view,images,false,locked?null:()->{
            save.run();renderQuestionImages(view,images,false,save);
        });
        view.setVisibility(images.isEmpty()?View.GONE:View.VISIBLE);
    }
    private void showIntentComposerOptions(View anchor){
        PopupMenu options=new PopupMenu(this,anchor);
        var advanced=options.getMenu();
        advanced.add("Modell").setOnMenuItemClickListener(item->{chooseIntentOptions(true);return true;});
        advanced.add("MCPs").setOnMenuItemClickListener(item->{chooseIntentOptions(false);return true;});
        advanced.add(R.string.grill_me).setCheckable(true).setChecked(Boolean.TRUE.equals(composeGrillMe))
            .setOnMenuItemClickListener(item->{
                composeGrillMe=!item.isChecked();item.setChecked(Boolean.TRUE.equals(composeGrillMe));
                persistIntentDraft();return true;
            });
        if(new IntentFlow(snapshot).supports(INTENT_RUNNER_CAPABILITY)||!composeRunner.isEmpty())
            advanced.add("Runner: "+intentRunnerLabel(composeRunner)).setOnMenuItemClickListener(item->{
                chooseIntentRunner(item);return true;
            });
        advanced.add("Projektwissen hinzufügen").setCheckable(true).setChecked(composeProjectKnowledge)
            .setOnMenuItemClickListener(item->{
                composeProjectKnowledge=!item.isChecked();item.setChecked(composeProjectKnowledge);
                persistIntentDraft();return true;
            });
        options.show();
    }
    private void chooseIntentOptions(boolean model){
        int started=generation;
        String project=editTicket==null?projectId:editTicket.optString("project_id");
        String ticketId=editTicket==null?null:editTicket.optString("id");
        background(()->{
            DirectOptions choices=DirectOptions.load(api(),project);
            JSONObject settings=ticketId==null||composeOptionsChanged?null:api().optionalObject("/v1/tasks/"+ticketId+"/settings");
            ui(()->{
                if(generation!=started||!composing)return;
                if(!composeOptionsChanged&&settings!=null){
                    composeModel=IntentFlow.child(settings,"models").optJSONObject("implementer_override");
                    composeMcps=settings.optJSONArray("local_mcps");
                }
                if(model){
                    List<DirectOptions.Model> models=new ArrayList<>(choices.models);
                    int selected=0;
                    if(composeModel!=null){
                        selected=-1;
                        for(int i=1;i<models.size();i++)
                            if(ModelLabels.sameSelection(composeModel,models.get(i).value()))selected=i;
                        if(selected<0){models.add(new DirectOptions.Model(intentModel(composeModel,"access_id"),composeModel));selected=models.size()-1;}
                    }
                    new AlertDialog.Builder(this).setTitle("Modell")
                        .setSingleChoiceItems(models.stream().map(DirectOptions.Model::label).toArray(String[]::new),selected,(dialog,which)->{
                            composeModel=models.get(which).value();composeOptionsChanged=true;persistIntentDraft();dialog.dismiss();
                        }).setNegativeButton("Abbrechen",null).show();
                }else{
                    Set<String> selected=new LinkedHashSet<>();
                    for(DirectOptions.Mcp m:choices.mcps)
                        if(m.required()||composeMcps==null||IntentFlow.contains(composeMcps,m.id()))selected.add(m.id());
                    LinearLayout fields=column();
                    renderMcpChecks(fields,choices,selected);
                    ScrollView scroll=new ScrollView(this);scroll.addView(fields);
                    AlertDialog picker=new AlertDialog.Builder(this).setTitle("MCPs").setView(scroll).setNegativeButton("Abbrechen",null)
                        .setPositiveButton("Speichern",(dialog,which)->{
                            composeMcps=new JSONArray();
                            for(DirectOptions.Mcp m:choices.mcps)if(!m.required()&&selected.contains(m.id()))composeMcps.put(m.id());
                            composeOptionsChanged=true;persistIntentDraft();
                        }).create();
                    picker.show();
                    watchMcps(project,picker::isShowing,fresh->{
                        Set<String> old=choices.mcps.stream().map(DirectOptions.Mcp::id).collect(java.util.stream.Collectors.toSet());
                        selected.retainAll(fresh.mcps.stream().map(DirectOptions.Mcp::id).collect(java.util.stream.Collectors.toSet()));
                        for(DirectOptions.Mcp m:fresh.mcps)
                            if(m.required()||composeMcps==null&&!old.contains(m.id()))selected.add(m.id());
                        choices.mcps.clear();choices.mcps.addAll(fresh.mcps);
                        fields.removeAllViews();renderMcpChecks(fields,choices,selected);
                    });
                }
            });
        });
    }
    private void renderMcpChecks(LinearLayout fields,DirectOptions choices,Set<String> selected){
        if(choices.mcps.isEmpty())fields.addView(label(this,"Für dieses Projekt sind keine MCPs freigegeben.",14,MUTED));
        for(DirectOptions.Mcp m:choices.mcps){
            CheckBox box=new CheckBox(this);box.setText(m.required()?getString(R.string.mcp_required_name,m.name()):m.name());
            box.setTextColor(TEXT);box.setChecked(m.required()||selected.contains(m.id()));
            box.setCompoundDrawablePadding(dp(12));
            actionAvailability(box,m.required()?"Dieses MCP ist für das Projekt erforderlich.":null,null);addControl(fields,box,true);
            box.setOnCheckedChangeListener((button,checked)->{if(checked)selected.add(m.id());else selected.remove(m.id());});
        }
    }
    /** One read at a time; stop when the owning screen/dialog closes. */
    private void watchMcps(String project,java.util.function.BooleanSupplier active,
            java.util.function.Consumer<DirectOptions> receive){
        int started=generation;
        Runnable poll=new Runnable(){
            public void run(){
                if(generation!=started||!active.getAsBoolean())return;
                if(!foreground||!online){connectionHandler.postDelayed(this,3000);return;}
                background(()->{
                    try{
                        DirectOptions fresh=DirectOptions.loadMcps(api(),project);
                        ui(()->{if(generation==started&&active.getAsBoolean())receive.accept(fresh);});
                    }catch(Exception failure){android.util.Log.w("YoloForge","MCP refresh failed",failure);}
                    finally{ui(()->{if(generation==started&&active.getAsBoolean())connectionHandler.postDelayed(this,3000);});}
                });
            }
        };
        connectionHandler.postDelayed(poll,3000);
    }
    private String intentRunnerLabel(String id){
        if(id.isEmpty())return "Auto Runner";
        JSONObject runner=find("runners",id);
        return runner==null?"Nicht verfügbar":runner.optString("name","Runner");
    }
    private void chooseIntentRunner(MenuItem item){
        List<JSONObject> runners=records(snapshot==null?null:snapshot.optJSONArray("runners"));
        runners.sort(Comparator.comparing(r->r.optString("name","Runner"),String.CASE_INSENSITIVE_ORDER));
        List<String> ids=new ArrayList<>(List.of("")), labels=new ArrayList<>(List.of("Auto Runner"));
        for(JSONObject runner:runners){
            String id=IntentFlow.field(runner,"id");
            if(id.isEmpty()||runner.optBoolean("removed")||IntentFlow.contains(runner.optJSONArray("capabilities"),"factory-merger-worker-v1"))continue;
            ids.add(id);labels.add(runner.optString("name","Runner"));
        }
        new AlertDialog.Builder(this).setTitle("Runner wählen")
            .setSingleChoiceItems(labels.toArray(new String[0]),ids.indexOf(composeRunner),(dialog,which)->{
                composeRunner=ids.get(which);item.setTitle("Runner: "+labels.get(which));persistIntentDraft();dialog.dismiss();
            }).setNegativeButton("Abbrechen",null).show();
    }
    private void updateIntentAttachments(){
        renderDraftAttachments(intentAttachments,images,promptFiles,this::persistIntentDraft);
    }
    private void renderDraftAttachments(LinearLayout target,List<JSONObject> pictures,List<JSONObject> files,Runnable save){
        target.removeAllViews();
        Runnable changed=()->{renderDraftAttachments(target,pictures,files,save);save.run();};
        promptImageThumbnails(target,pictures,false,changed);
        for(JSONObject file:files){
            LinearLayout row=new LinearLayout(this);row.setGravity(Gravity.CENTER_VERTICAL);
            row.addView(label(this,file.optString("name","Datei"),13,MUTED),new LinearLayout.LayoutParams(0,-2,1));
            iconButton(row,R.drawable.ic_trash,"Datei entfernen: "+file.optString("name"),()->{
                files.remove(file);changed.run();
            });
            target.addView(row);
        }
        target.setVisibility(pictures.isEmpty()&&files.isEmpty()?View.GONE:View.VISIBLE);
    }
    private void pickSessionAttachment(SessionEditor editor){
        if(!editor.canAttach())return;
        attachmentPickerEditor=editor;
        pickAttachment(14);
    }
    private void appendAttachment(android.net.Uri uri,List<JSONObject> pictures,List<JSONObject> files)throws Exception{
        String mime=getContentResolver().getType(uri);
        if(Arrays.asList("image/png","image/jpeg","image/gif","image/webp").contains(mime))appendImage(uri,pictures);
        else files.add(PromptFiles.read(getContentResolver(),uri,files));
    }
    private void appendImage(android.net.Uri uri,List<JSONObject> images)throws Exception{
            if(images.size()>=4)throw new Exception("Maximal vier Bilder");String mime=getContentResolver().getType(uri);
            if(!Arrays.asList("image/png","image/jpeg","image/gif","image/webp").contains(mime))throw new Exception("PNG, JPEG, GIF oder WebP verwenden");
            byte[] bytes;try(var in=getContentResolver().openInputStream(uri)){bytes=Api.read(in,4*1024*1024);}
            int total=bytes.length;for(JSONObject image:images)total+=Base64.decode(image.getString("data"),Base64.NO_WRAP).length;
            if(total>4*1024*1024)throw new Exception("Bilder zusammen maximal 4 MiB");
            images.add(new JSONObject().put("name","image-"+(images.size()+1)).put("mime",mime).put("data",Base64.encodeToString(bytes,Base64.NO_WRAP)));
    }
    private void session(JSONObject latest) {
        session(latest,this::showSection);
    }
    private void session(JSONObject latest,Runnable back) {session(latest,null,back);}
    private void session(JSONObject latest,JSONObject ticket,Runnable back) {
        session(latest,ticket,back,-1);
    }
    private void session(JSONObject latest,JSONObject ticket,Runnable back,long implementationRevision) {
        session(latest,ticket,back,implementationRevision,ticket!=null&&latest!=null&&IntentFlow.RunPhase.of(latest)==IntentFlow.RunPhase.MERGER);
    }
    private enum IntentPane { SESSION, INTENT, ORCHESTRATOR }
    private void session(JSONObject latest,JSONObject ticket,Runnable back,long implementationRevision,boolean integrator) {
        session(latest,ticket,back,implementationRevision,integrator,IntentPane.SESSION);
    }
    private void session(JSONObject latest,JSONObject ticket,Runnable back,long implementationRevision,boolean integrator,IntentPane pane) {
        String selectedTicket=ticket==null?null:ticket.optString("id");
        String selectedRun=latest==null?null:latest.optString("id");
        if(ticket==null&&selectedRun!=null&&!selectedContext(null,IntentFlow.root(latest),"OpenCode",back,
            ()->session(find("commands",selectedRun),selectedTicket==null?null:find("tickets",selectedTicket),back,implementationRevision)))return;
        if(ticket==null&&"release-agent".equals(IntentFlow.role(latest))){
            JSONObject engineerProject=commandProject(latest);
            boolean closed=records(array("session_closures")).stream()
                .anyMatch(c->IntentFlow.root(latest).equals(c.optString("root_command_id")));
            if(engineerProject!=null&&!closed){
                openProjectEngineer(engineerProject.optString("id"));return;
            }
        }
        if(ticket!=null)try{
            viewQuery=intentSessionQuery(selectedTicket,latest==null?null:IntentFlow.root(latest));viewKey="";
        }catch(JSONException failure){throw new IllegalStateException(failure);}
        JSONObject project=ticket==null?commandProject(latest):find("projects",ticket.optString("project_id"));
        conversationScreen("OpenCode",back,project);
        String id=IntentFlow.field(latest,"id");
        openRun=latest==null?null:id;openTicket=ticket==null?null:ticket.optString("id");
        IntentFlow flow=new IntentFlow(snapshot);
        LinearLayout header=(LinearLayout)surface.getChildAt(0);
        LinearLayout info=conversationControls(),transcript=conversationTranscript();
        info.setPadding(dp(14),dp(14),dp(14),dp(8));info.setBackgroundColor(PANEL);
        boolean routing=ticket!=null&&latest!=null&&IntentFlow.RunPhase.of(latest)==IntentFlow.RunPhase.ORCHESTRATOR;
        LiveConversation live=new LiveConversation(routing?"":id,null,back,transcript,followsRun(flow,latest,ticket));
        live.integrator=integrator;
        live.intentPane=pane;
        live.titleStatus=statusPill(this,"",MUTED);
        truncate(live.titleStatus);
        int statusIndex=header.indexOfChild(screenHeading)+1;
        live.titleAccept=intentAcceptButton();
        live.titleAccept.setVisibility(View.GONE);
        header.addView(live.titleAccept,statusIndex);
        live.implementationRevision=implementationRevision;
        live.loadingIntentContext=ticket!=null&&latest==null&&!integrator;
        live.phaseStrip=new PhaseSelectorView(this,live.titleStatus);
        surface.addView(live.phaseStrip,surface.indexOfChild(pageBody),new LinearLayout.LayoutParams(-1,-2));
        live.info=info;liveConversation=live;
        bindSessionMenu(header,live);
        live.update(flow,latest,ticket,null);
        if(ticket!=null&&latest!=null){
            live.request(false,true);
            live.snapshotNext=true;
        }else live.requestSnapshot();
    }
    private static boolean followsRun(IntentFlow flow,JSONObject run,JSONObject ticket){
        return run!=null&&(ticket==null||!List.of(IntentFlow.RunPhase.ORCHESTRATOR,IntentFlow.RunPhase.MERGER).contains(IntentFlow.RunPhase.of(run)))
            &&IntentFlow.field(run,"id").equals(IntentFlow.field(flow.latestRun(IntentFlow.root(run)),"id"));
    }
    private LinearLayout column(){LinearLayout view=new LinearLayout(this);view.setOrientation(LinearLayout.VERTICAL);return view;}
    private LinearLayout conversationControls(){
        LinearLayout controls=column();controls.setPadding(dp(14),0,dp(14),0);page.addView(controls);return controls;
    }
    private LinearLayout conversationTranscript(){
        ViewGroup.LayoutParams width=surface.getLayoutParams();width.width=ViewGroup.LayoutParams.MATCH_PARENT;
        surface.setLayoutParams(width);
        page.setPadding(0,0,0,0);page.setBackgroundColor(android.graphics.Color.BLACK);
        LinearLayout transcript=transcript();page.addView(transcript,new LinearLayout.LayoutParams(-1,-2));return transcript;
    }
    private LinearLayout transcript(){
        LinearLayout transcript=column();
        transcript.setBackgroundColor(android.graphics.Color.BLACK);transcript.setPadding(dp(10),dp(8),dp(10),dp(16));
        return transcript;
    }
    private record SessionControls(String path,String blocked,JSONObject discussion,String discussionBlocked,
                                    boolean takeOver,boolean handoff,String handoffBlocked){}
    private static String discussionPromptPath(JSONObject ticket){
        return "/v1/tasks/"+IntentFlow.field(ticket,"id")+DISCUSSION_PROMPT;
    }
    private static String implementationPromptPath(JSONObject ticket){
        return "/v1/tasks/"+IntentFlow.field(ticket,"id")+IMPLEMENTATION_PROMPT;
    }
    private String discussionPromptBlocker(IntentFlow flow){
        return completedPromptBlocker(flow,"intent-discussion-prompt-v1");
    }
    private String completedPromptBlocker(IntentFlow flow,String capability){
        if(intentStateIncompatible)return new IntentFlow.IncompatibleServer().getMessage();
        if(!online)return "Keine Verbindung zur Factory.";
        return flow.supports(capability)?null:"Die Factory-Version unterstützt diese Aktion noch nicht.";
    }
    private SessionControls sessionControls(IntentFlow flow,JSONObject shown,JSONObject ticket){
        String root=IntentFlow.root(shown);
        if(ticket==null)ticket=flow.sessionIntent(root);
         if(ticket!=null&&IntentFlow.state(ticket)==IntentState.DiscussionClosed&&IntentFlow.permits(ticket,"reopen")
             &&flow.supports("intent-discussion-prompt-v1")
             &&(shown==null||IntentFlow.discussion(shown)))
            return new SessionControls(discussionPromptPath(ticket),discussionPromptBlocker(flow),null,null,false,false,null);
         if(flow.supports("intent-implementation-prompt-v1")&&IntentFlow.canRestartImplementation(ticket,shown))
            return new SessionControls(implementationPromptPath(ticket),completedPromptBlocker(flow,"intent-implementation-prompt-v1"),null,null,false,false,null);
        if(finishedIntent(ticket)||IntentFlow.blocksImplementationPrompt(ticket))
            return new SessionControls(null,null,null,null,false,false,null);
        JSONObject latest=flow.latestRun(root);
        if(latest==null||!IntentFlow.field(shown,"id").equals(IntentFlow.field(latest,"id"))||sessionClosed(latest))
            return new SessionControls(null,null,null,null,false,false,null);
        if(ticket==null||!root.equals(IntentFlow.root(flow.command(ticket))))ticket=flow.sessionIntent(root);
        boolean manual=flow.manual(root),chat=flow.supports("session-chat-v1");
        JSONObject deferred=flow.deferredManualTurn(root);
        boolean waiting="pending".equals(IntentFlow.field(deferred,"state"));
        boolean discussionOpen=manual&&flow.supports("intent-discussion-v1")&&IntentFlow.discussionIntent(ticket);
        boolean canTakeOver=!manual&&flow.canTakeOver(ticket,latest);
        boolean queued=deferred==null&&flow.nativePromptQueue(latest);
        String offline=intentStateIncompatible?new IntentFlow.IncompatibleServer().getMessage():online?null:"Keine Verbindung zur Factory.";
        String questionBlocked=flow.promptQuestionBlocker(latest);
        String blocked=offline!=null?offline
            :questionBlocked!=null?questionBlocked
            :ticket!=null&&(!IntentFlow.field(latest,"id").equals(IntentFlow.field(ticket,"execution_command"))
                ||!IntentFlow.permits(ticket,"prompt")&&!IntentFlow.permits(ticket,"manual"))?"Der aktuelle Intent-Lauf erlaubt hier keinen Prompt."
            :waiting?"Warte, bis der vorherige Prompt an OpenCode übergeben wurde."
            :deferred!=null?"Diese Session kann nicht fortgesetzt werden. Starte den Intent über „Jetzt implementieren“ neu."
            :discussionOpen&&!queued&&IntentFlow.live(latest)?"In dieser Session läuft noch ein Auftrag.":null;
        String discussionBlocked=offline!=null?offline:!IntentFlow.permits(ticket,"implement")?"Der Intent-Zustand erlaubt derzeit keine Entscheidung.":questionBlocked!=null?questionBlocked:
            !"succeeded".equals(IntentFlow.field(latest,"state"))?"Warte, bis ein OpenCode-Prompt erfolgreich abgeschlossen ist.":null;
        String handoffBlocked=offline!=null?offline:ticket!=null&&!IntentFlow.permits(ticket,"handoff")?"Der Intent-Zustand erlaubt derzeit keine Übergabe.":waiting||!flow.idle(root)?"In dieser Session läuft noch ein Auftrag."
            :!IntentFlow.hasReviewSnapshot(latest)?"Für die Übergabe muss ein OpenCode-Prompt erfolgreich abgeschlossen sein.":null;
        return new SessionControls(manual||canTakeOver&&chat?(queued?queuedPromptPath(root):"/v1/commands/"+root+MANUAL_PROMPT):null,
            blocked,discussionOpen?ticket:null,discussionBlocked,
            canTakeOver&&!chat&&flow.supports("manual-session-v1"),manual&&!discussionOpen,handoffBlocked);
    }
    private void bindSessionMenu(LinearLayout header,LiveConversation live){
        String scope=live.directId==null?IntentFlow.field(live.ticket,"id"):live.directId;
        if(scope!=null&&!scope.isEmpty())statisticsButton(header,live.directId==null?"intent":"chat",scope);
        ImageButton actions=iconButton(header,R.drawable.ic_dots_three,"OpenCode-Aktionen",null);
        OverflowMenu.bind(actions,menu->{
            String optionsBlocked=!online?"Keine Verbindung zur Factory.":live.initialOptions!=null&&live.direct!=null&&live.direct.isNull("selection")?null:
                !new IntentFlow(snapshot).supports("session-options-v1")?"Factory aktualisieren.":
                live.run==null||live.showingOrchestrator()||live.intentPane==IntentPane.INTENT||live.direct!=null&&"archived".equals(live.direct.optString("state"))?
                    "Für diese Ansicht können keine Session-Einstellungen gespeichert werden.":null;
            menu.action("Modell ändern",0,optionsBlocked,()->openSessionOptions(live,true));
            menu.action("MCPs ändern",0,optionsBlocked,()->openSessionOptions(live,false));
            menu.action("Aktualisieren",()->live.request(true));
            SessionEditor editor=live.editor;
            if(editor!=null&&editor.canAttach()){
                menu.action("Anhang auswählen",()->pickSessionAttachment(editor));
                if(!editor.images.isEmpty()||!editor.files.isEmpty())menu.action("Anhänge entfernen",()->{
                    editor.images.clear();editor.files.clear();editor.update.run();editor.persist.run();
                });
            }
            if(live.ticket!=null&&!finishedIntent(live.ticket))
                menu.action("Intent-Verlauf und Aktionen",()->{
                    intentDetails(live.ticket);
                });
            if(live.directId==null&&live.run!=null)
                menu.action("Archiv und Anhänge",()->{
                    JSONObject run=live.run,ticket=live.ticket;
                    archive(run.optString("id"),0,null,()->session(run,ticket,live.back));
                });
            if(live.controls!=null&&live.controls.discussion()!=null
                &&IntentFlow.permits(live.controls.discussion(),"close")&&IntentFlow.permits(live.controls.discussion(),"implement")){
                menu.action("Ohne Umsetzung abschließen",0,live.controls.discussionBlocked(),()->discussion(live.controls.discussion(),"close"));
                menu.action("Umsetzung einreihen",0,live.controls.discussionBlocked(),()->discussion(live.controls.discussion(),"implement"));
            }
            if(live.ticket!=null)intentActionMenu(menu,new IntentFlow(snapshot),live.ticket,false);
            if(manualDirectActions(live.direct)){
                String brief=live.followUpBrief();
                if(brief!=null)menu.action("Folge-Intent erstellen …",0,!online?"Keine Verbindung zur Factory.":null,
                    ()->openDirectFollowUp(live.direct,"none",brief));
                menu.action("Release anlegen",0,directReleaseBlocked(),()->directRelease(live.direct));
            }
            if(live.direct!=null&&"archived".equals(live.direct.optString("state"))){
                JSONObject direct=live.direct;
                JSONObject merger=find("commands",IntentFlow.field(direct,"current_command_id"));
                if("merger".equals(IntentFlow.field(IntentFlow.spec(merger),"role")))
                    menu.action("Integrator-Verlauf",()->archive(merger.optString("id"),0,null,()->directSession(direct)));
                menu.action("Verknüpften Intent öffnen",()->readRelease("/v1/directs/"+direct.optString("id")+"/result-intent",reply->{
                    if(reply.isNull("ticket_id")){toast("Kein Intent aus diesem Chat erstellt.");return;}
                    readRelease("/v1/tasks/"+reply.optString("ticket_id"),this::intentDetails);
                }));
            }
        });
    }
    private void statisticsButton(LinearLayout header,String kind,String id){
        ImageButton button=iconButton(header,R.drawable.ic_chart_line,"Statistik",()->{
            try{statisticsDialog=new StatisticsDialog(this,kind,id,api(),navigationWorker,this::ui);}
            catch(Exception error){toast(error.getMessage());}
        });
        FactoryStyle.actionAvailability(button,online?null:"Keine Verbindung zur Factory.","Statistik");
    }

    private void openSessionOptions(LiveConversation live,boolean model){
        if(live.initialOptions!=null&&live.direct!=null&&live.direct.isNull("selection")){
            showSessionOptions(live,model,live.initialOptions,null,null,()->liveConversation==live);return;
        }
        String root=live.direct!=null?IntentFlow.field(live.direct,"root_command_id"):IntentFlow.root(live.run);
        if(root.isEmpty()){toast("Die OpenCode-Session wurde noch nicht gestartet.");return;}
        String project=live.direct!=null?live.direct.optString("project_id"):live.ticket!=null?live.ticket.optString("project_id"):projectId;
        loadSessionOptions(live,model,project,root,()->liveConversation==live);
    }

    private void loadSessionOptions(LiveConversation live,boolean model,String project,String root,java.util.function.BooleanSupplier active){
        String path="/v1/commands/"+root+"/session-options";
        contentLoading("Session-Einstellungen werden geladen …");
        background(()->{try{
            Api client=api();
            JSONObject current=client.request("GET",path,null);
            DirectOptions options=!model&&!current.optBoolean("mcp_editable")?null:DirectOptions.load(client,project);
            ui(()->{
                if(!active.getAsBoolean())return;
                loading(false);
                if(options!=null)showSessionOptions(live,model,options,path,current,active);
                else new AlertDialog.Builder(this).setTitle("MCPs ändern").setMessage("Diese Session erlaubt keine MCP-Tools.")
                    .setPositiveButton("OK",null).show();
            });
        }catch(Exception e){ui(()->{if(active.getAsBoolean()){loading(false);
            toast("Session-Einstellungen konnten nicht geladen werden: "+e.getMessage());}});}});
    }

    private void showSessionOptions(LiveConversation live,boolean model,DirectOptions options,String path,JSONObject current,
                                    java.util.function.BooleanSupplier stillActive){
        boolean initial=current==null;
        LinearLayout fields=column();fields.setPadding(dp(24),dp(8),dp(24),dp(8));
        ScrollView scroll=new ScrollView(this);scroll.addView(fields);
        if(!initial)fields.addView(label(this,"Gilt ab dem nächsten OpenCode-Turn.",14,MUTED));
        Selection value;
        Set<String> selectedMcps=new LinkedHashSet<>();
        if(model){
            List<DirectOptions.Model> models=new ArrayList<>(options.models);
            int active=initial?live.initialModel:-1;
            if(!initial){
                models.remove(0);
                JSONObject selected=current.optJSONObject("model");
                active=-1;
                for(int i=0;i<models.size();i++)if(Objects.equals(IntentFlow.field(models.get(i).value(),"access_id"),IntentFlow.field(selected,"access_id"))
                    &&Objects.equals(IntentFlow.field(models.get(i).value(),"model_id"),IntentFlow.field(selected,"model_id")))active=i;
                if(active<0){models.add(0,new DirectOptions.Model(intentModel(selected,"access_id"),selected));active=0;}
            }
            Spinner picker=spinner(fields,"Modell",models.stream().map(DirectOptions.Model::label).collect(java.util.stream.Collectors.toList()));
            picker.setSelection(active);
            value=()->{
                int chosen=picker.getSelectedItemPosition();
                if(initial){live.initialModel=chosen;live.initialModelPicker.setSelection(chosen);return null;}
                return newRequest().put("change",new JSONObject().put("model",models.get(chosen).value()));
            };
        }else{
            Set<String> selected=selectedMcps;
            if(initial)selected.addAll(live.initialMcps);
            else{
                JSONArray ids=current.optJSONArray("optional_mcps");
                if(ids!=null)for(int i=0;i<ids.length();i++)selected.add(ids.optString(i));
                selected.retainAll(options.mcps.stream().filter(m->!m.required()).map(DirectOptions.Mcp::id).collect(java.util.stream.Collectors.toSet()));
            }
            renderMcpChecks(fields,options,selected);
            value=()->{
                if(initial){live.initialMcps.clear();live.initialMcps.addAll(selected);return null;}
                return newRequest().put("change",new JSONObject().put("optional_mcps",new JSONArray(selected)));
            };
        }
        AlertDialog picker=new AlertDialog.Builder(this).setTitle(model?"Modell ändern":"MCPs ändern").setView(scroll)
            .setNegativeButton("Abbrechen",null).setPositiveButton("Speichern",(dialog,which)->{
                if(!stillActive.getAsBoolean()||initial&&!live.direct.isNull("selection"))return;
                try{
                    JSONObject body=value.get();
                    if(path!=null&&!model){
                        String project=live.direct!=null?live.direct.optString("project_id"):live.ticket!=null?live.ticket.optString("project_id"):projectId;
                        Api client=api();int started=generation;loading("MCPs werden geladen …");
                        background(()->{
                            try{
                                DirectOptions fresh=DirectOptions.loadMcps(client,project);
                                JSONObject change=body.getJSONObject("change");
                                change.put("optional_mcps",fresh.reconcile(change.getJSONArray("optional_mcps")));
                                ui(()->{if(generation==started&&stillActive.getAsBoolean()){
                                    loading(false);
                                    try{write("PUT",path,body);}catch(Exception failure){toast("Session-Einstellungen konnten nicht gespeichert werden.");}
                                }});
                            }catch(Exception failure){
                                android.util.Log.w("YoloForge","Session options MCP refresh failed",failure);
                                ui(()->{if(generation==started){loading(false);toast("MCP-Einstellungen konnten nicht geladen werden.");}});
                            }
                        });
                    }else if(path!=null)write("PUT",path,body);
                }
                catch(Exception e){toast("Session-Einstellungen konnten nicht gespeichert werden.");}
            }).create();
        picker.show();
        if(!model){
            String project=live.direct!=null?live.direct.optString("project_id"):live.ticket!=null?live.ticket.optString("project_id"):projectId;
            watchMcps(project,()->picker.isShowing()&&stillActive.getAsBoolean(),fresh->{
                selectedMcps.retainAll(fresh.mcps.stream().filter(m->!m.required())
                    .map(DirectOptions.Mcp::id).collect(java.util.stream.Collectors.toSet()));
                options.mcps.clear();options.mcps.addAll(fresh.mcps);
                fields.removeAllViews();
                if(!initial)fields.addView(label(this,"Gilt ab dem nächsten OpenCode-Turn.",14,MUTED));
                renderMcpChecks(fields,options,selectedMcps);
            });
        }
    }

    private boolean handleInterruptKey(android.view.KeyEvent event){
        if(liveConversation!=null&&liveConversation.editor!=null&&liveConversation.editor.input.isShown()){
            if(event.getKeyCode()==android.view.KeyEvent.KEYCODE_ESCAPE&&event.hasNoModifiers()){
                if(event.getAction()==android.view.KeyEvent.ACTION_DOWN&&event.getRepeatCount()==0)
                    liveConversation.interruptKey();
                return true;
            }
        }
        return false;
    }

    @Override public boolean onKeyDown(int keyCode,android.view.KeyEvent event){
        return handleInterruptKey(event)||super.onKeyDown(keyCode,event);
    }

    @Override public boolean onKeyUp(int keyCode,android.view.KeyEvent event){
        return handleInterruptKey(event)||super.onKeyUp(keyCode,event);
    }

    private final class LiveConversation {
        private final DoubleEscape interruptEscape=new DoubleEscape();
        private void interruptKey(){
            JSONObject spec=run==null?null:run.optJSONObject("agent_spec");
            JSONObject progress=run==null?null:run.optJSONObject("agent_progress");
            JSONObject runner=run==null?null:find("runners",IntentFlow.field(run,"runner_id"));
            JSONArray capabilities=runner==null?null:runner.optJSONArray("capabilities");
            boolean supported=false;
            if(capabilities!=null)for(int i=0;i<capabilities.length();i++)
                if("session-interrupt-v1".equals(capabilities.optString(i)))supported=true;
            if(run!=null&&"00000000-0000-4000-8000-000000000001".equals(IntentFlow.field(run,"runner_id"))
                &&new IntentFlow(snapshot).supports("session-interrupt-v1"))supported=true;
            if(!online||editor==null||!editor.input.isShown()||spec==null||progress==null||!supported
                ||!"accepted".equals(IntentFlow.field(run,"state"))
                ||!Set.of("running","waiting_input").contains(IntentFlow.field(progress,"phase"))
                ||!IntentFlow.factoryAgentName(IntentFlow.role(run)).isEmpty()){interruptEscape.reset();return;}
            if(!interruptEscape.press(IntentFlow.field(run,"id"),android.os.SystemClock.uptimeMillis())){
                renderMessages();
                connectionHandler.postDelayed(()->{
                    if(liveConversation==this)renderMessages();
                },2000);
                return;
            }
            renderMessages();
            try{
                if(vault.get("pending")!=null){deliveryNotice();return;}
                write("POST","/v1/commands/"+IntentFlow.root(run)+"/interrupt",
                    newRequest().put("command_id",IntentFlow.field(run,"id")));
            }catch(Exception failure){toast("Prompt konnte nicht abgebrochen werden.");}
        }
        private String selected;
        private final String directId;
        private final Runnable back;
        private boolean follow;
        private final LinearLayout transcript;
        private final LinearLayout messages=column(),questions,extra;
        private final TextView emptyArchive=label(MainActivity.this,"Für diesen Lauf ist kein OpenCode-Verlauf gespeichert.",14,MUTED);
        private boolean integrator;
        private MergerTimeline intentMerger;
        private IntentPane intentPane=IntentPane.SESSION;
        private JSONObject intentPayload,intentSettings;
        private JSONArray intentMcpChoices;
        private boolean intentSettingsUnavailable;
        private String intentReadError="",passiveRenderKey="";
        private final Map<Long,JSONObject> integrationLog=new HashMap<>();
        private long integrationBefore,integrationLogReadAt,integrationLogVersion;
        private final OpenCodeWorkingDots thinking=new OpenCodeWorkingDots(MainActivity.this);
        private final LinearLayout activityRow=new LinearLayout(MainActivity.this);
        private final TextView activityStatus=label(MainActivity.this,"",13,MUTED);
        private final TextView activityDetails=label(MainActivity.this,"",10,MUTED);
        private final LinearLayout subagents=column();
        private String subagentCommand="";
        private final ConversationViewport viewport=(ConversationViewport)pageBody;
        private final ConversationViewport.TranscriptScroll scroll=viewport.scroll;
        private final TextView olderLink=label(MainActivity.this,"",14,BLUE);
        private final ConversationHistory.Reader history=new ConversationHistory.Reader(true);
        private final ConversationQuestions questionDetails=new ConversationQuestions();
        private List<JSONObject> displayedQuestions=List.of();
        private boolean questionReadFailed;
        private final Runnable poll=()->request(false);
        private final Runnable animateOlder=new Runnable(){
            @Override public void run(){
                if(!foreground||liveConversation!=LiveConversation.this||!loadingOlder)return;
                String[] frames={"|","/","-","\\"};
                olderLink.setText(frames[(int)(android.os.SystemClock.uptimeMillis()/125%frames.length)]);
                connectionHandler.postDelayed(this,125);
            }
        };
        private final List<Runnable> questionDrafts=new ArrayList<>();
        private final List<Runnable> clarificationDrafts=new ArrayList<>();
        private LinearLayout info,directOptions;
        private PhaseSelectorView phaseStrip;
        private ImageButton directTrash,directArchive;
        private DirectOptions initialOptions;
        private Spinner initialModelPicker;
        private int initialModel;
        private final Set<String> initialMcps=new LinkedHashSet<>();
        private TextView titleStatus;
        private ImageButton titleAccept;
        private JSONObject run,ticket,direct;
        private SessionControls controls;
        private long reopeningRevision;
        private boolean reopeningImplementation;
        private JSONObject reopeningPrompt;
        private String reopeningBlocker(){
            return reopeningImplementation?IntentFlow.implementationFollowupStatus(ticket,reopeningRevision):"Warte, bis die Diskussion gestartet ist.";
        }
        private void followIntentScope(String id,JSONObject selectedRun){
            String root=IntentFlow.root(selectedRun);
            try{viewQuery=intentSessionQuery(id,root.isEmpty()?null:root);viewKey="";}
            catch(JSONException failure){throw new IllegalStateException(failure);}
        }
        private SessionEditor editor;
        private Button extraAction,decisionCloseAction;
        private String infoKey,phaseKey,questionKey,provisionalKey,renderedQuestions,replyControlsKey="";
        private final LinearLayout replyControls=conversationControls();
        private final List<Button> replyTabs=new ArrayList<>();
        private final Map<String,JSONObject> submittedAnswers=new HashMap<>();
        private List<OpenCodeQuestion> toolQuestions=List.of();
        private OpenCodeQuestion.Reply reply;
        private boolean showNormalEditor;
        private TextView factoryNotice;
        private String normalEditorBlocker;
        private boolean renderedEmpty;
        private List<ProjectAutomation.TimelineEntry> automation=List.of();
        private String automationKey="",renderedAutomation="";
        private List<ConversationHistory.Message> renderedMessages=List.of();
        private Map<String,TranscriptPrompt.Metadata> displayedPrompts=Map.of(),renderedPrompts=Map.of();
        private boolean inFlight,forceNext,snapshotNext,failed;
        private long implementationRevision=-1;
        private boolean loadingOlder,olderRequested,hasOlder,initialHistory=true;
        private boolean loadingIntentContext;
        private boolean confirmedEmpty;
        private boolean historyReady;
        private long snapshotReadAt;
        private java.util.concurrent.Future<?> pendingRead;
        private List<ConversationHistory.Message> lastMessages=List.of();
        private final Set<String> expandedTranscriptBlocks=new HashSet<>();

        LiveConversation(String selected,String directId,Runnable back,LinearLayout transcript,boolean follow){
            this.selected=selected;this.directId=directId;this.back=back;this.follow=follow;
            this.transcript=transcript;
            olderLink.setGravity(Gravity.CENTER_VERTICAL|Gravity.START);
            olderLink.setTypeface(android.graphics.Typeface.MONOSPACE);
            OpenCodeTranscript.insetLog(olderLink);
            olderLink.setMinHeight(dp(44));olderLink.setSingleLine(true);
            olderLink.setOnClickListener(v->loadOlder());updateOlderLink();
            transcript.addView(olderLink,new LinearLayout.LayoutParams(-1,-2));
            transcript.addView(messages);
            emptyArchive.setVisibility(View.GONE);transcript.addView(emptyArchive);
            questions=conversationControls();extra=conversationControls();
            // Read-only sessions can still show live activity without a composer.
            activityRow.setOrientation(LinearLayout.VERTICAL);
            LinearLayout statusRow=new LinearLayout(MainActivity.this);
            statusRow.setGravity(Gravity.CENTER_VERTICAL);
            statusRow.addView(thinking,new LinearLayout.LayoutParams(dp(64),dp(14)));
            statusRow.addView(activityStatus,new LinearLayout.LayoutParams(0,-2,1));
            activityRow.addView(statusRow,new LinearLayout.LayoutParams(-1,-2));
            activityRow.addView(activityDetails,new LinearLayout.LayoutParams(-1,-2));
            activityStatus.setIncludeFontPadding(false);
            activityDetails.setIncludeFontPadding(false);
            truncate(activityStatus);
            truncate(activityDetails);
            activityStatus.setVisibility(View.GONE);
            activityDetails.setVisibility(View.GONE);
            surface.addView(activityRow,surface.indexOfChild(pageBody)+1,new LinearLayout.LayoutParams(-1,-2));
            surface.addView(subagents,surface.indexOfChild(pageBody)+1,new LinearLayout.LayoutParams(-1,-2));
            subagents.setGravity(Gravity.END);
            subagents.setVisibility(View.GONE);
            thinking.setVisibility(View.GONE);
        }
        LinearLayout startOptions(){
            if(directOptions!=null)viewport.startPanel.removeView(directOptions);
            directOptions=column();directOptions.setPadding(dp(16),dp(8),dp(16),0);
            viewport.startPanel.addView(directOptions,new LinearLayout.LayoutParams(-1,-2));
            return directOptions;
        }
        void stop(){connectionHandler.removeCallbacks(poll);connectionHandler.removeCallbacks(animateOlder);}
        void close(){stop();if(pendingRead!=null)pendingRead.cancel(true);saveReplyDraft();}
        void requestSnapshot(){snapshotNext=true;request(false);}
        void request(boolean force){request(force,false);}
        void request(boolean force,boolean cachedFirst){
            if(liveConversation!=this)return;
            stop();forceNext|=force;
            if(!foreground||archiveImageDialog!=null)return;
            if(loadingOlder)animateOlder.run();
            if(inFlight)return;
            if(olderRequested){readOlder();return;}
            final boolean manual=forceNext;forceNext=false;
            boolean active=thinking.active()||IntentFlow.live(run)||reply!=null||reopeningRevision>0
                ||integrator||showingOrchestrator();
            // A known Overview run can load its first history page from cached metadata.
            final boolean readSnapshot=snapshotNext||manual||!cachedFirst&&(snapshotEvents==null||!snapshotEvents.connected()
                ||active&&android.os.SystemClock.elapsedRealtime()-snapshotReadAt>=5000);
            snapshotNext=false;
            JSONObject cached=snapshot;
            inFlight=true;
            String ticketId=openTicket,selectedId=selected;
            boolean showIntent=intentPane==IntentPane.INTENT;
            boolean showOrchestrator=intentPane==IntentPane.ORCHESTRATOR;
            if(showingOrchestrator()&&(manual||android.os.SystemClock.elapsedRealtime()>=integrationLogReadAt)){
                intentReadError="";
                renderPassive();
            }
            JSONObject priorPayload=intentPayload,priorSettings=intentSettings;
            JSONArray priorMcpChoices=intentMcpChoices;
            boolean priorSettingsUnavailable=intentSettingsUnavailable;
            String priorError=intentReadError;
            long logReadAt=integrationLogReadAt;
            boolean followSelected=follow;
            long restartRevision=reopeningRevision;
            boolean restartImplementation=reopeningImplementation;
            pendingRead=conversationWorker.submit(()->{
                try{
                    Api client=api();JSONObject refreshed=null;
                    if(readSnapshot||cached==null)try{refreshed=loadSnapshot(client);}
                    catch(Exception failure){
                        if(failure instanceof IntentFlow.IncompatibleServer||cached==null||manual)throw failure;
                        android.util.Log.w("YoloForge","OpenCode snapshot refresh failed; using cached state",failure);
                    }
                    JSONObject fresh=refreshed==null?cached:refreshed;
                    boolean snapshotLoaded=refreshed!=null;
                    IntentFlow flow=new IntentFlow(fresh);
                    JSONObject observedDirect=directId==null?null:flow.find("directs",directId);
                    JSONObject currentTicket=ticketId==null?null:flow.find("tickets",ticketId);
                    boolean waitingForRun=directId==null&&selectedId.isEmpty();
                    JSONObject observed=waitingForRun?(implementationRevision>=0?flow.implementationAfter(currentTicket,implementationRevision):
                        currentTicket==null?null:flow.currentRun(currentTicket)):
                        directId==null?flow.find("commands",selectedId):directConversationRun(flow,observedDirect);
                    if(followSelected&&directId==null&&observed!=null)observed=flow.latestRun(IntentFlow.root(observed));
                    JSONObject restartedRun=restartRevision>0&&currentTicket!=null&&currentTicket.optLong("revision")>=restartRevision
                        ?flow.find("commands",IntentFlow.field(currentTicket,"execution_command")):null;
                    boolean restartStarted=restartImplementation?IntentFlow.agent(restartedRun)&&!IntentFlow.discussion(restartedRun)
                        &&"Implementer".equals(IntentFlow.runRole(restartedRun)):IntentFlow.discussion(restartedRun);
                    if(restartStarted)observed=restartedRun;
                    IntentFlow.PhaseTab merger=integrator&&currentTicket!=null?flow.integrationTab(currentTicket):null;
                     JSONObject latest=integrator?(merger==null?null:merger.shown(null).run()):observed;
                     boolean orchestrator=showOrchestrator||!showIntent&&!integrator&&restartRevision==0&&currentTicket!=null
                         &&(latest==null||IntentFlow.RunPhase.of(latest)==IntentFlow.RunPhase.ORCHESTRATOR);
                     if(currentTicket!=null&&(showIntent||orchestrator)){
                         JSONObject payload=priorPayload,settings=priorSettings,log=null;
                         JSONArray mcpChoices=priorMcpChoices;
                         boolean settingsUnavailable=priorSettingsUnavailable;
                         String error=priorError;
                         long revision=currentTicket.optLong("revision");
                         boolean refreshLog=orchestrator&&(manual||android.os.SystemClock.elapsedRealtime()>=logReadAt);
                         try{
                             if(showIntent&&(manual||error.isEmpty())){
                                 error="";
                                 if(manual||payload==null||payload.optLong("revision")<revision)
                                     payload=client.request("GET","/v1/tasks/"+ticketId,null);
                                 if(manual||(!settingsUnavailable&&(settings==null||settings.optLong("revision")<revision))){
                                     settings=client.optionalObject("/v1/tasks/"+ticketId+"/settings");
                                     settingsUnavailable=settings==null;
                                 }
                                 if(settings!=null&&settings.optJSONArray("local_mcps")!=null
                                     &&settings.optJSONArray("local_mcps").length()>0&&(manual||mcpChoices==null))
                                     mcpChoices=client.array("/v1/mcp/local/choices");
                             }else if(refreshLog){log=readIntentLog(client,ticketId,"orchestrator",0);error="";}
                         }catch(InterruptedException cancelled){return;}
                         catch(Exception failure){error=showIntent?"Intent-Details konnten nicht vollständig geladen werden.":"Orchestrator-Verlauf konnte nicht geladen werden.";}
                         JSONObject loadedPayload=payload,loadedSettings=settings,loadedLog=log;
                         JSONArray loadedMcpChoices=mcpChoices;
                         boolean loadedSettingsUnavailable=settingsUnavailable;
                         String readError=error;
                         ui(()->{
                             if(liveConversation!=this||!foreground){finish();return;}
                             if(snapshotLoaded){
                                 loadingIntentContext=false;snapshotReadAt=android.os.SystemClock.elapsedRealtime();
                                 JSONObject previous=snapshot;setSnapshot(fresh);updateSnapshotEvents(fresh,previous);
                                 if(!online)setOnline(true);
                             }
                             intentPayload=loadedPayload;intentSettings=loadedSettings;intentReadError=readError;
                             intentMcpChoices=loadedMcpChoices;
                             intentSettingsUnavailable=loadedSettingsUnavailable;
                             if(refreshLog){
                                 integrationLogReadAt=android.os.SystemClock.elapsedRealtime()+5000;
                                 if(loadedLog!=null)mergeIntegrationLog(loadedLog,0);
                             }
                             update(flow,showOrchestrator?null:latest,currentTicket,null);
                             finish();
                         });
                         return;
                     }
                    List<String> archiveSources=ConversationHistory.sources(flow,latest,currentTicket,integrator);
                    Set<String> sources=new HashSet<>(archiveSources);
                    sources.add(IntentFlow.field(latest,"id"));
                    List<JSONObject> details=null;
                    try{details=questionDetails.read(client,flow.list("questions"),sources,
                        null,snapshotLoaded);}
                    catch(Exception failure){android.util.Log.w("YoloForge","OpenCode question details read failed",failure);}
                    List<JSONObject> loadedQuestions=details;
                    ui(()->{
                        if(liveConversation!=this||!foreground||archiveImageDialog!=null){
                            snapshotNext|=readSnapshot;return;
                        }
                        if(snapshotLoaded){
                            loadingIntentContext=false;
                            intentStateIncompatible=false;
                            snapshotReadAt=android.os.SystemClock.elapsedRealtime();
                             JSONObject previous=snapshot;setSnapshot(fresh);updateSnapshotEvents(fresh,previous);showReleaseFailures(client.base,fresh);
                            if(!online)setOnline(true);
                        }
                         if(direct!=null&&observedDirect!=null
                             &&direct.isNull("selection")!=observedDirect.isNull("selection")){
                            directSession(observedDirect);return;
                        }
                        if(restartRevision>0&&reopeningRevision==restartRevision
                            &&(restartStarted||currentTicket!=null&&IntentFlow.state(currentTicket)==IntentState.Cancelled)){
                             if(restartStarted){
                                 followIntentScope(ticketId,latest);
                                 if(reopeningPrompt!=null&&editor!=null)rememberSentPrompt(latest.optString("id"),editor.key,reopeningPrompt,false);
                             }
                            reopeningRevision=0;reopeningPrompt=null;
                        }
                         if((waitingForRun||restartStarted)&&latest!=null){
                             if(waitingForRun&&showingOrchestrator()){
                                 session(latest,currentTicket,back);return;
                             }
                            selected=latest.optString("id");
                             follow=followsRun(flow,latest,currentTicket);
                        }else if(followSelected&&directId==null&&latest!=null)selected=latest.optString("id");
                        if(loadedQuestions!=null){displayedQuestions=loadedQuestions;questionReadFailed=false;}
                        else if(manual||!questionReadFailed){questionReadFailed=true;toast("Rückfrage konnte nicht geladen werden. Aktualisiere die Session.");}
                        if(latest!=null||observedDirect!=null||(integrator||waitingForRun)&&currentTicket!=null)
                            update(flow,latest,currentTicket,observedDirect);
                    });
                    ConversationHistory.Page rows=null;
                    try{rows=history.read(client,archiveSources.stream()
                        .filter(id->!"pending".equals(IntentFlow.field(flow.find("commands",id),"state")))
                        .collect(java.util.stream.Collectors.toList()),manual,
                        "accepted".equals(IntentFlow.field(latest,"state"))?IntentFlow.field(latest,"id"):"",integrator);}
                    catch(InterruptedException cancelled){return;}
                    catch(Exception failure){android.util.Log.w("YoloForge","OpenCode history read failed",failure);}
                    ConversationHistory.Page loaded=rows;
                    String archiveCommand=IntentFlow.field(latest,"id");
                    JSONObject childPage=null;
                    if(!archiveCommand.isEmpty()&&flow.supports("subagent-archives-v1")){
                        try{childPage=client.optionalObject("/v1/commands/"+archiveCommand+"/subagents");}
                        catch(Exception failure){android.util.Log.w("YoloForge","Subagent list read failed",failure);}
                    }
                    JSONObject children=childPage;
                    JSONObject automationView=null;
                    if(observedDirect!=null&&observedDirect.optBoolean("release_agent"))try{
                        automationView=client.request("GET","/v1/projects/"+observedDirect.getString("project_id")+"/releases",null);
                    }catch(Exception failure){android.util.Log.w("YoloForge","Project Engineer timeline read failed",failure);}
                    JSONObject observedAutomation=automationView;
                    ui(()->{
                        if(liveConversation!=this||!foreground||archiveImageDialog!=null){finish();return;}
                        if(observedAutomation!=null){
                            automation=ProjectAutomation.engineerTimeline(observedAutomation);
                            automationKey=automation.stream().map(entry->entry.kind+":"+entry.value).collect(java.util.stream.Collectors.joining("\n"));
                            if(validationOutput!=null)validationOutput.refresh(observedAutomation);
                            if(releaseOutput!=null&&releaseOutput.running())releaseOutput.load();
                        }
                        boolean firstEntries=false;
                        if(loaded!=null){
                            applyHistory(loaded);failed=false;
                            firstEntries=initialHistory&&!lastMessages.isEmpty();
                            if(firstEntries)initialHistory=false;
                        }else{
                            failed=true;viewport.showLoading(false);
                            renderMessages();
                        }
                        if(!loadingOlder&&(manual||firstEntries))scrollToEnd();
                        if(children!=null||!archiveCommand.equals(subagentCommand))showSubagents(archiveCommand,children);
                        finish();
                    });
                }catch(Exception failure){
                    android.util.Log.w("YoloForge","OpenCode refresh failed",failure);
                    ui(()->{if(liveConversation==this&&foreground&&(manual||!failed)){
                        viewport.showLoading(false);
                        reportReadFailure(failure,"OpenCode konnte nicht aktualisiert werden.");failed=true;
                    }finish();});
                }
            });
        }
        private Runnable returnToMain(){
            JSONObject currentRun=run,currentTicket=ticket,currentDirect=direct;
            return ()->{if(currentDirect!=null)directSession(currentDirect);else session(currentRun,currentTicket,back,-1,integrator,intentPane);};
        }
        private void showSubagents(String command,JSONObject list){
            subagentCommand=command;subagents.removeAllViews();
            int count=list==null?0:list.optInt("count");
            subagents.setVisibility(count==0?View.GONE:View.VISIBLE);
            if(count==0)return;
            Button picker=FactoryStyle.button(MainActivity.this,"+ "+count+" Subagents",false);
            picker.setTextColor(MUTED);subagents.addView(picker);
            picker.setOnClickListener(v->chooseSubagent(command,list,returnToMain(),false));
        }
        private void finish(){
            inFlight=false;
            if(liveConversation!=this||!foreground)return;
            if(showingOrchestrator())renderPassive();
            if(olderRequested)readOlder();else if(forceNext||snapshotNext)request(false);else if(online)connectionHandler.postDelayed(poll,2000);
        }
        private void applyHistory(ConversationHistory.Page loaded){
            historyReady=true;
            lastMessages=loaded.messages();hasOlder=loaded.hasOlder();confirmedEmpty=loaded.confirmedEmpty();
            displayedPrompts=loaded.prompts();
            updateOlderLink();renderMessages();
        }
        private void updateOlderLink(){
            olderLink.setVisibility(loadingOlder||hasOlder||integrationBefore>0?View.VISIBLE:View.GONE);
            olderLink.setEnabled(online&&!loadingOlder);
            olderLink.setClickable(online&&!loadingOlder);
            olderLink.setFocusable(online&&!loadingOlder);
            olderLink.setTextColor(loadingOlder?MUTED:BLUE);
            olderLink.setPaintFlags(loadingOlder?olderLink.getPaintFlags()&~android.graphics.Paint.UNDERLINE_TEXT_FLAG:
                olderLink.getPaintFlags()|android.graphics.Paint.UNDERLINE_TEXT_FLAG);
            olderLink.setContentDescription(loadingOlder?"Ältere Einträge werden gerade geladen.":null);
            olderLink.setTooltipText(!online&&!loadingOlder?"Keine Verbindung zur Factory.":null);
            if(!loadingOlder)olderLink.setText(R.string.load_older_entries);
        }
        private void loadOlder(){
            if(!online||(!hasOlder&&integrationBefore==0)||loadingOlder)return;
            loadingOlder=true;olderRequested=true;updateOlderLink();animateOlder.run();
            if(!inFlight)readOlder();
        }
        private void readOlder(){
            connectionHandler.removeCallbacks(poll);inFlight=true;olderRequested=false;
            long before=integrationBefore;
            String ticketId=openTicket;
            boolean orchestrator=showingOrchestrator();
            pendingRead=conversationWorker.submit(()->{
                ConversationHistory.Page loaded=null;
                try{if(!orchestrator)loaded=history.older(api());}
                catch(InterruptedException cancelled){return;}
                catch(Exception failure){android.util.Log.w("YoloForge","Older OpenCode history read failed",failure);}
                ConversationHistory.Page result=loaded;
                JSONObject log=null;
                if(orchestrator&&before>0)try{log=readIntentLog(api(),ticketId,"orchestrator",before);}
                catch(Exception failure){android.util.Log.w("YoloForge","Older Integrator log read failed",failure);}
                JSONObject olderLog=log;
                ui(()->{
                    if(liveConversation!=this)return;
                    TranscriptAnchor anchor=transcriptAnchor();
                    loadingOlder=false;connectionHandler.removeCallbacks(animateOlder);
                    if(anchor!=null)scroll.pauseFollowing();
                    if(olderLog!=null)mergeIntegrationLog(olderLog,before);
                    if(orchestrator){updateOlderLink();renderPassive();}
                    else if(result!=null)applyHistory(result);else{updateOlderLink();renderMessages();}
                    restoreTranscriptAnchor(anchor);
                    if(foreground&&(!orchestrator&&result==null||before>0&&olderLog==null))toast("Ältere Einträge konnten nicht geladen werden. Bitte „Ältere Einträge laden“ erneut wählen. Der bisherige Verlauf bleibt erhalten.");
                    finish();
                });
            });
        }
        private JSONObject readIntentLog(Api client,String ticketId,String role,long before)throws Exception{
            return client.request("GET","/v1/tasks/"+ticketId+"/agent-log/"+role+(before==0?"":"?before="+before),null);
        }
        private void mergeIntegrationLog(JSONObject page,long before){
            if(before>0||integrationLog.isEmpty())integrationBefore=page.optLong("next_before");
            for(JSONObject entry:records(page.optJSONArray("entries"))){
                JSONObject previous=integrationLog.put(entry.optLong("sequence"),entry);
                if(previous==null||!previous.toString().equals(entry.toString()))integrationLogVersion++;
            }
            updateOlderLink();
        }
        private record TranscriptAnchor(Object key,int y){}
        private int viewportY(View view){
            int[] position=new int[2],viewport=new int[2];
            view.getLocationInWindow(position);scroll.getLocationInWindow(viewport);
            return position[1]-viewport[1];
        }
        private TranscriptAnchor transcriptAnchor(){
            for(int i=0;i<messages.getChildCount();i++){
                View child=messages.getChildAt(i);
                if(child.getTag()==null)continue;
                int y=viewportY(child);
                if(y+child.getHeight()>0&&y<scroll.getHeight())return new TranscriptAnchor(child.getTag(),y);
            }
            return null;
        }
        private void restoreTranscriptAnchor(TranscriptAnchor anchor){
            if(anchor==null)return;
            scroll.getViewTreeObserver().addOnPreDrawListener(new android.view.ViewTreeObserver.OnPreDrawListener(){
                @Override public boolean onPreDraw(){
                    scroll.getViewTreeObserver().removeOnPreDrawListener(this);
                    if(liveConversation==LiveConversation.this){
                        View child=messages.findViewWithTag(anchor.key());
                        if(child!=null)scroll.scrollBy(0,viewportY(child)-anchor.y());
                    }
                    return true;
                }
            });
            scroll.invalidate();
        }
        void scrollToEnd(){scroll.jumpToEnd();}
        void connectionChanged(){updateOlderLink();update(new IntentFlow(snapshot),run,ticket,direct);if(online)requestSnapshot();}
        void update(IntentFlow flow,JSONObject latest,JSONObject currentTicket,JSONObject currentDirect){
            if(!compatibleIntentSnapshot(true))return;
            if(!IntentFlow.field(run,"id").equals(IntentFlow.field(latest,"id"))){
                confirmedEmpty=false;historyReady=false;hasOlder=false;failed=false;
                lastMessages=List.of();displayedPrompts=Map.of();
                renderedMessages=List.of();renderedQuestions=null;
                messages.removeAllViews();updateOlderLink();viewport.showLoading(online);
            }
            run=latest;ticket=currentTicket;direct=currentDirect;
            if(decisionCloseAction!=null)decisionCloseAction.setVisibility(View.GONE);
            if(directId==null){
                boolean passive=showingOrchestrator()||intentPane==IntentPane.INTENT;
                transcript.setVisibility(!passive&&!integrator&&run==null&&reopeningPrompt==null&&!IntentFlow.permits(ticket,"reopen")?View.GONE:View.VISIBLE);
                String status=flow.conversationStatus(run,ticket);
                JSONObject namedIntent=ticket!=null?ticket:run==null?null:flow.sessionIntent(IntentFlow.root(run));
                String startup=online&&namedIntent!=null?flow.implementationStartupLabel(namedIntent):null;
                boolean starting=startup!=null&&startup.equals(status);
                IntentFlow.PhaseStatus headerActivity=starting?IntentFlow.PhaseStatus.WORKING:namedIntent!=null&&flow.conversationColor(run,ticket)==BLUE
                    ?flow.headerActivity(namedIntent,online,this::phaseTurnEnded):null;
                bindIntentAcceptButton(titleAccept,flow,namedIntent);
                String title=namedIntent==null?(run!=null?sessionTitle(run):"OpenCode"):IntentFlow.field(namedIntent,"intent_title");
                if(phaseStrip!=null)updatePhaseTabs(flow,namedIntent);
                List<JSONObject> clarifications=finishedIntent(namedIntent)||intentPane!=IntentPane.INTENT?List.of():flow.intentClarifications(namedIntent);
                String followupStatus=reopeningImplementation&&reopeningRevision>0
                    ?IntentFlow.implementationFollowupStatus(ticket,reopeningRevision):"";
                String key=online+"/"+loadingIntentContext+"/"+IntentFlow.field(ticket,"revision")+"/"+(run==null?"waiting":"session")+"\n"+title+"\n"+status+"/"+headerActivity+"\n"+followupStatus+"\n"+
                    IntentFlow.field(namedIntent,"id")+"\n"+IntentFlow.field(namedIntent,"intent_title_requested_unix_ms")+
                     clarifications;
                if(!key.equals(infoKey)){
                    infoKey=key;info.removeAllViews();
                    clarificationDrafts.forEach(Runnable::run);inlineDrafts.removeAll(clarificationDrafts);clarificationDrafts.clear();
                    titleStatus.setVisibility(namedIntent==null?View.GONE:View.VISIBLE);
                    if(namedIntent!=null){
                        bindIntentTitle(screenHeading,namedIntent,true);
                        if(headerActivity==null)updateStatusPill(titleStatus,status,flow.conversationColor(run,ticket));
                        else FactoryStyle.updatePhasePill(titleStatus,headerActivity==IntentFlow.PhaseStatus.WORKING
                            ?status:getString(headerActivity.label),headerActivity);
                    }else{
                        screenHeading.setTag(null);screenHeading.setText(R.string.opencode_name);screenHeading.setTooltipText(null);
                        TextView name=label(MainActivity.this,title,17,TEXT);truncate(name);info.addView(name);
                        TextView badge=statusPill(MainActivity.this,status,flow.conversationColor(run,ticket));
                        LinearLayout.LayoutParams badgeSpace=new LinearLayout.LayoutParams(-2,-2);
                        badgeSpace.setMargins(0,dp(8),0,dp(6));info.addView(badge,badgeSpace);
                    }
                     if(run==null&&!integrator&&!passive)addControl(info,label(MainActivity.this,implementationRevision>=0?
                        "Umsetzung eingereiht. Warte auf die Implementer-Session …":loadingIntentContext?
                        "OpenCode-Verlauf wird geladen …":"Für diesen Intent gibt es noch keine OpenCode-Session.",14,MUTED),true);
                    if(!followupStatus.isEmpty())addControl(info,label(MainActivity.this,followupStatus,14,MUTED),true);
                    int start=inlineDrafts.size();
                    for(JSONObject question:clarifications)inlineQuestion(question,info);
                    clarificationDrafts.addAll(inlineDrafts.subList(start,inlineDrafts.size()));
                    info.setVisibility(info.getChildCount()==0?View.GONE:View.VISIBLE);
                }
                if(passive){
                    controls=null;updateFactoryNotice("");updateEditor(null,null,null);
                    if(extraAction!=null)extraAction.setVisibility(View.GONE);
                    questions.setVisibility(View.GONE);updateQuestionTool(flow,List.of());
                    renderPassive();return;
                }
                 if(run==null){
                     controls=null;
                     updateFactoryNotice(integrator?"Integrator":"");
                     String path=integrator?null:reopeningRevision>0?(reopeningImplementation?implementationPromptPath(ticket):discussionPromptPath(ticket))
                        :ticket!=null&&IntentFlow.state(ticket)==IntentState.DiscussionClosed&&IntentFlow.permits(ticket,"reopen")
                            &&flow.supports("intent-discussion-prompt-v1")?discussionPromptPath(ticket):null;
                    updateEditor(path,path,reopeningRevision>0?reopeningBlocker():discussionPromptBlocker(flow));
                    if(extraAction!=null)extraAction.setVisibility(View.GONE);
                    questions.setVisibility(View.GONE);updateQuestionTool(flow,List.of());return;
                }
                questions.setVisibility(View.VISIBLE);
                openRun=run.optString("id");controls=sessionControls(flow,run,ticket);
                String root=IntentFlow.root(run), blocked=controls.blocked();
                String path=reopeningRevision>0&&editor!=null?editor.path:controls.path();
                String draftPath=path!=null&&(path.endsWith(DISCUSSION_PROMPT)||path.endsWith(IMPLEMENTATION_PROMPT))?path:"/v1/commands/"+root+MANUAL_PROMPT;
                 updateFactoryNotice(IntentFlow.factoryAgentName(IntentFlow.role(run)));
                 updateEditor(draftPath,factoryNotice==null?path:null,reopeningRevision>0?reopeningBlocker():blocked);
                if(controls.discussion()!=null&&IntentFlow.permits(controls.discussion(),"implement")){
                    extraAction("Umsetzung einreihen",controls.discussionBlocked(),()->discussion(controls.discussion(),"implement"));
                    if(decisionCloseAction==null){
                        decisionCloseAction=FactoryStyle.button(MainActivity.this,"Ohne Umsetzung abschließen",false);
                        addControl(extra,decisionCloseAction,false);
                    }
                    decisionCloseAction.setVisibility(View.VISIBLE);
                    decisionCloseAction.setOnClickListener(v->discussion(controls.discussion(),"close"));
                    actionAvailability(decisionCloseAction,controls.discussionBlocked(),null);
                }else if(controls.takeOver())extraAction("Session übernehmen",online?null:"Keine Verbindung zur Factory.",()->setManual(root,true));
                else if(controls.handoff())extraAction("An Factory übergeben",controls.handoffBlocked(),()->setManual(root,false));
                else if(extraAction!=null)extraAction.setVisibility(View.GONE);
            }else if(directId!=null&&direct!=null)updateDirect(flow);
            List<JSONObject> full=resolvedQuestions(flow);
            List<JSONObject> open=full.stream().filter(q->!finishedIntent(ticket)
                    &&(IntentFlow.RunPhase.of(run)==IntentFlow.RunPhase.ORCHESTRATOR&&ticket!=null
                        ||IntentFlow.field(flow.latestRun(IntentFlow.root(run)),"id").equals(IntentFlow.field(run,"id")))
                    &&IntentFlow.field(run,"id").equals(q.optString("command_id"))
                    &&!IntentFlow.intentClarification(q,ticket!=null?ticket:flow.sessionIntent(IntentFlow.root(run)))&&
                    (questionOpen(q)||IntentFlow.answerQueued(q)||"unknown".equals(q.optString("state"))))
                .collect(java.util.stream.Collectors.toList());
            updateQuestionTool(flow,open);
            open.removeIf(q->OpenCodeQuestion.from(q)!=null);
            Set<String> intentSources=new HashSet<>(ConversationHistory.sources(flow,run,ticket,integrator));
            intentSources.add(IntentFlow.field(run,"id"));
            for(JSONObject q:ChatIntent.savedResults(full,flow.list("questions"),intentSources)){
                open.removeIf(row->row.optString("id").equals(q.optString("id")));
                open.add(q);
            }
            String key=open.toString();
            if(!key.equals(questionKey)){
                questionKey=key;questionDrafts.forEach(Runnable::run);inlineDrafts.removeAll(questionDrafts);questionDrafts.clear();questions.removeAllViews();
                int start=inlineDrafts.size();for(JSONObject q:open)inlineQuestion(q,questions);
                questionDrafts.addAll(inlineDrafts.subList(start,inlineDrafts.size()));
            }
        }
        private boolean showingOrchestrator(){
            return intentPane==IntentPane.ORCHESTRATOR||intentPane==IntentPane.SESSION&&!integrator&&ticket!=null
                &&reopeningRevision==0&&(run==null||IntentFlow.RunPhase.of(run)==IntentFlow.RunPhase.ORCHESTRATOR);
        }
        private void renderPassive(){
            boolean details=intentPane==IntentPane.INTENT;
            viewport.showPromptHint(false);
            viewport.showLoading(!details&&online&&integrationLogReadAt==0&&intentReadError.isEmpty());
            IntentRecovery recovery=null;
            String blockerDetail="";
            if(details){
                IntentFlow flow=new IntentFlow(snapshot);
                recovery=IntentRecovery.resolve(flow,ticket,online,flow::problemOpen);
                if(IntentFlow.intentHasBlocker(ticket)&&(recovery==null||IntentFlow.field(recovery.problem(),"reason").isBlank())){
                    blockerDetail=flow.intentBlockerDetail(ticket);
                    if(blockerDetail.isEmpty()&&IntentFlow.state(ticket)!=IntentState.RecoveryQueued&&flow.intentClarifications(ticket).isEmpty()&&!loadingIntentContext)
                        blockerDetail=getString(R.string.intent_blocked_without_error_details);
                }
            }
            String key=details+"/"+online+"/"+IntentFlow.field(ticket,"revision")+"/"+intentReadError+"/"+
                (details?IntentFlow.field(intentPayload,"revision")+"/"+IntentFlow.field(intentSettings,"revision")+"/"+intentSettingsUnavailable
                    +"/"+intentMcpChoices
                    +"\n"+blockerDetail+"\n"+(recovery==null?"":recovery.renderKey())
                    :(integrationLogReadAt>0)+"/"+integrationLogVersion+"/"+(integrationLog.isEmpty()&&inFlight));
            if(key.equals(passiveRenderKey))return;
            passiveRenderKey=key;messages.removeAllViews();
            if(details){
                if(!blockerDetail.isEmpty())intentIntegrationLabel(messages,blockerDetail,RED);
                if(recovery!=null)renderIntentRecovery(messages,recovery,ticket);
                intentIntegrationLabel(messages,"Prompt",TEXT);
                intentDetailBlankLine(messages);
                if(intentPayload!=null&&intentPayload.optLong("revision")>=ticket.optLong("revision")){
                    promptImageThumbnails(messages,records(intentPayload.optJSONArray("images")),true);
                    List<String> names=new ArrayList<>();
                    for(JSONObject file:records(intentPayload.optJSONArray("files")))
                        names.add(file.optString("name"));
                    String prompt=intentPrompt(intentPayload);
                    String attachments=String.join("\n",names);
                    new OpenCodeTranscript(messages).submittedPrompt(prompt+(prompt.isEmpty()||attachments.isEmpty()?"":"\n")+attachments,BLUE);
                }else if(intentReadError.isEmpty())intentIntegrationLabel(messages,online?"Prompt wird geladen …":"Offline",MUTED);
                intentDetailBlankLine(messages);
                intentIntegrationLabel(messages,"Settings",TEXT);
                intentDetailBlankLine(messages);
                intentIntegrationLabel(messages,"Runner: "+intentRunnerLabel(IntentFlow.field(ticket,"requested_runner")),MUTED);
                if(intentSettings!=null&&intentSettings.optLong("revision")>=ticket.optLong("revision")){
                    JSONObject models=IntentFlow.child(intentSettings,"models");
                    String override=intentModel(IntentFlow.child(models,"implementer_override"),"access_id");
                    String resolved=intentModel(IntentFlow.child(models,"implementer"),"access_id");
                    intentIntegrationLabel(messages,"Modell: "+(!override.isEmpty()?override:resolved.isEmpty()?"Default":"Default ("+resolved+")"),MUTED);
                    intentDetailToggle(messages,"Grill me",intentSettings.optBoolean("grill_me"));
                    intentDetailToggle(messages,"Projektwissen",intentSettings.optBoolean("include_project_knowledge"));
                    List<String> mcps=DirectOptions.mcpNames(intentSettings.optJSONArray("local_mcps"),intentMcpChoices);
                    intentIntegrationLabel(messages,"MCPs: "+(mcps.isEmpty()?"Keine":String.join(", ",mcps)),MUTED);
                }else if(intentReadError.isEmpty()){
                    intentIntegrationLabel(messages,intentSettingsUnavailable?getString(R.string.intent_settings_update_factory):
                        online?"Settings werden geladen …":"Offline",MUTED);
                }
            }else{
                integrationLog.entrySet().stream().sorted(Map.Entry.comparingByKey())
                    .forEach(entry->intentLogRow(messages,entry.getValue(),expandedTranscriptBlocks));
                if(integrationLog.isEmpty()&&intentReadError.isEmpty()&&(!online||integrationLogReadAt>0))
                    intentIntegrationLabel(messages,!online?"Offline":"Noch keine Einträge.",MUTED);
            }
            if(!intentReadError.isEmpty()){
                intentIntegrationLabel(messages,intentReadError,RED);
            }
            if(!intentReadError.isEmpty()||(details&&intentSettingsUnavailable)){
                Button retry=FactoryStyle.button(MainActivity.this,"Erneut versuchen",false);
                retry.setEnabled(online);retry.setOnClickListener(v->request(true));messages.addView(retry);
            }
        }
        private boolean phaseTurnEnded(JSONObject command){
            String id=IntentFlow.field(command,"id");
            return history.finalScanComplete(id)||ConversationHistory.currentTurnEnded(lastMessages,id);
        }
        private void updatePhaseTabs(IntentFlow flow,JSONObject owner){
            boolean showTabs=owner!=null,showLogs=showTabs&&!owner.optBoolean("draft");
            boolean showIntegration=showLogs&&(integrator||flow.hasIntegration(owner));
            List<IntentFlow.PhaseTab> allPhases=showTabs?flow.phaseTabs(owner):List.of();
            List<IntentFlow.PhaseTab> phases=allPhases.stream()
                .filter(p->p.phase()!=IntentFlow.RunPhase.ORCHESTRATOR)
                .collect(java.util.stream.Collectors.toList());
            java.util.function.Function<IntentFlow.PhaseTab,IntentFlow.PhaseStatus> status=phase->{
                IntentFlow.RunChoice shown=phase.shown(phase.phase()==IntentFlow.RunPhase.MERGER?null:run);
                return flow.phaseStatus(owner,phase,shown==null?null:shown.run(),online,this::phaseTurnEnded);
            };
            List<IntentFlow.PhaseStatus> statuses=phases.stream().map(status).collect(java.util.stream.Collectors.toList());
            IntentFlow.PhaseStatus orchestratorStatus=allPhases.stream().filter(p->p.phase()==IntentFlow.RunPhase.ORCHESTRATOR)
                .findFirst().map(status).orElse(IntentFlow.PhaseStatus.IDLE);
            IntentFlow.PhaseStatus integrationStatus=allPhases.stream().filter(p->p.phase()==IntentFlow.RunPhase.MERGER)
                .findFirst().map(status).orElseGet(()->flow.phaseStatus(owner,
                    new IntentFlow.PhaseTab(IntentFlow.RunPhase.MERGER,List.of()),null,online,c->false));
            boolean orchestratorSelected=showingOrchestrator(),intentSelected=intentPane==IntentPane.INTENT;
            String key=IntentFlow.field(owner,"id")+"/"+showLogs+"/"+showIntegration+"/"+integrator+"/"+orchestratorSelected+"/"+intentSelected+"/"+IntentFlow.field(run,"id")+"/"+phases.stream()
                .map(phase->phase.phase()+":"+phase.attempts().stream().map(choice->choice.run().optString("id"))
                    .collect(java.util.stream.Collectors.joining(",")))
                .collect(java.util.stream.Collectors.joining("/"))+statuses+orchestratorStatus+integrationStatus;
            if(key.equals(phaseKey))return;
            phaseKey=key;
            phaseStrip.setVisibility(showTabs?View.VISIBLE:View.GONE);
            List<PhaseSelectorView.Entry> entries=new ArrayList<>();
            if(showTabs)entries.add(new PhaseSelectorView.Entry("Intent",R.drawable.ic_lightbulb,BLUE,intentSelected,
                ()->{if(!intentSelected)session(null,owner,back,-1,false,IntentPane.INTENT);},List.of()));
            if(showTabs)entries.add(new PhaseSelectorView.Entry("Orchestrator",orchestratorStatus.icon,orchestratorStatus.color,orchestratorSelected,
                showLogs?()->{if(!orchestratorSelected)openOrchestrator(owner,back);}:null,List.of()));
            for(int i=0;showTabs&&i<phases.size();i++){
                IntentFlow.PhaseTab phase=phases.get(i);
                if(phase.phase()==IntentFlow.RunPhase.MERGER)continue;
                IntentFlow.RunChoice shown=phase.shown(run);
                boolean selected=shown!=null&&!integrator&&!orchestratorSelected&&!intentSelected&&shown.matches(run);
                String phaseLabel=phase.phase().label;
                List<PhaseSelectorView.Entry> attempts=new ArrayList<>();
                if(phase.attempts().size()>1){
                    for(IntentFlow.RunChoice attempt:phase.attempts()){
                        String when=date(attempt.run().optLong("created_unix_ms"));
                        String label=attempt.label()+(when.isEmpty()?"":" · "+when);
                        attempts.add(new PhaseSelectorView.Entry(label,statuses.get(i).icon,statuses.get(i).color,attempt.matches(run),
                            ()->session(attempt.run(),owner,back),List.of()));
                    }
                }
                entries.add(new PhaseSelectorView.Entry(phaseLabel,statuses.get(i).icon,statuses.get(i).color,selected,
                    showLogs&&shown!=null?()->{if(!selected)session(shown.run(),owner,back);}:null,attempts));
            }
            if(showTabs)entries.add(new PhaseSelectorView.Entry("Integrator",integrationStatus.icon,integrationStatus.color,integrator,
                showIntegration?()->{if(!integrator)openIntentIntegration(owner,back);}:null,List.of()));
            phaseStrip.render(entries);
        }
        private List<JSONObject> resolvedQuestions(IntentFlow flow){
            Map<String,JSONObject> rows=new LinkedHashMap<>();
            for(JSONObject q:displayedQuestions)rows.put(q.optString("id"),q);
            for(JSONObject header:flow.list("questions")){
                String id=header.optString("id");JSONObject row=rows.get(id);
                if(row!=null&&row.optLong("revision")>header.optLong("revision"))continue;
                if(!ConversationQuestions.metadata(header)){
                    // Live updates need not repeat the original receipt time.
                    if(row!=null&&!row.isNull("observed_unix_ms")&&header.isNull("observed_unix_ms")){
                        try{ header=new JSONObject(header.toString()).put("observed_unix_ms",row.getLong("observed_unix_ms")); }
                        catch(JSONException e){throw new IllegalStateException(e);}
                    }
                    rows.put(id,header);
                }
                else if(row!=null&&row.optLong("revision")<header.optLong("revision"))rows.remove(id);
            }
            return new ArrayList<>(rows.values());
        }
        private String answerPath(OpenCodeQuestion question){return "/v1/questions/"+question.id()+"/answer";}
        private void updateQuestionTool(IntentFlow flow,List<JSONObject> open){
            Set<String> sources=new HashSet<>(ConversationHistory.sources(flow,run,ticket,integrator));
            sources.add(IntentFlow.field(run,"id"));
            toolQuestions=resolvedQuestions(flow).stream().filter(q->sources.contains(q.optString("command_id")))
                .map(OpenCodeQuestion::from).filter(Objects::nonNull).collect(java.util.stream.Collectors.toList());
            JSONObject pending=null;
            try{pending=vault.get("pending");if(pending!=null&&!api().base.equals(pending.optString("base")))pending=null;}
            catch(Exception e){android.util.Log.w("YoloForge","Could not read pending answer",e);}
            for(OpenCodeQuestion q:toolQuestions){
                submittedAnswers.keySet().removeIf(version->version.startsWith(q.id()+":")&&
                    (!version.equals(q.version())||!questionOpen(q.row())));
                if(questionOpen(q.row())&&pending!=null&&answerPath(q).equals(pending.optString("path"))){
                    JSONObject body=pending.optJSONObject("body");
                    if(body!=null&&body.optLong("expected_revision")==q.row().optLong("revision"))
                        submittedAnswers.put(q.version(),body.optJSONObject("answer"));
                }
            }
            List<OpenCodeQuestion> available=open.stream().map(OpenCodeQuestion::from).filter(Objects::nonNull)
                .filter(q->!IntentFlow.factoryHandoff(q.row())&&(questionOpen(q.row())||IntentFlow.answerQueued(q.row())
                    ||"unknown".equals(q.row().optString("state"))&&q.row().optJSONObject("answer")!=null))
                .sorted(java.util.Comparator.comparing((OpenCodeQuestion q)->!questionOpen(q.row())||submittedAnswers.containsKey(q.version()))
                    .thenComparing(OpenCodeQuestion::id)).collect(java.util.stream.Collectors.toList());
            OpenCodeQuestion next=available.isEmpty()?null:available.get(0);
            boolean changed=reply==null?next!=null:next==null||!next.version().equals(reply.question.version());
            if(changed){
                OpenCodeQuestion.Reply previous=reply;
                saveReplyDraft();reply=null;directPromptInsteadOfAnswer=false;
                if(next!=null){
                    JSONObject draft=null;
                    try{if(questionOpen(next.row()))draft=vault.get(replyDraftKey(next));}catch(Exception e){android.util.Log.w("YoloForge","Could not read question draft",e);}
                    reply=new OpenCodeQuestion.Reply(next,draft);
                    if(previous!=null&&previous.question.id().equals(next.id()))reply.index=Math.min(previous.index,reply.choices.size());
                    if(reply.multi()&&!questionOpen(next.row()))reply.index=reply.choices.size();
                }else if(previous!=null&&toolQuestions.stream().anyMatch(q->q.id().equals(previous.question.id())&&"answered".equals(q.row().optString("state")))){
                    try{vault.put(replyDraftKey(previous.question),null);}catch(Exception e){android.util.Log.w("YoloForge","Could not clear question draft",e);}
                }
            }
            renderReplyControls();
            updateReplyComposer();
            renderMessages();
        }
        private String replyDraftKey(OpenCodeQuestion question)throws Exception{
            return "opencode-reply:"+api().base+":"+question.id();
        }
        private void saveReplyDraft(){
            if(reply==null||!questionOpen(reply.question.row()))return;
            try{vault.put(replyDraftKey(reply.question),reply.draft());}catch(Exception e){android.util.Log.w("YoloForge","Could not save question draft",e);}
        }
        private boolean replyLocked(){return reply!=null&&(!questionOpen(reply.question.row())||submittedAnswers.containsKey(reply.question.version()));}
        private void selectReplyTab(int index){
            if(reply==null||reply.index==index)return;
            saveReplyDraft();reply.index=index;renderReplyControls();updateReplyComposer();
        }
        private void updateReplyTabs(){
            if(reply==null)return;
            for(int i=0;i<replyTabs.size();i++){
                OpenCodeQuestion.Choice c=reply.choices.get(i);
                int status=c.valid()?R.string.question_reply_ready
                    :c.required()||c.started()?R.string.question_reply_open:R.string.question_reply_optional;
                replyTabs.get(i).setText(getString(R.string.question_reply_title,getString(status),c.title()));
            }
        }
        private boolean directPromptInsteadOfAnswer;
        private void renderReplyControls(){
            boolean directQueue=new IntentFlow(snapshot).directPromptQueue(direct);
            String key=reply==null?"":reply.question.version()+":"+reply.index+":"+replyLocked()+":"+directQueue+":"+directPromptInsteadOfAnswer;
            if(key.equals(replyControlsKey))return;
            replyControlsKey=key;replyControls.removeAllViews();replyTabs.clear();
            if(reply==null)return;
            if(directQueue){
                Button toggle=FactoryStyle.button(MainActivity.this,directPromptInsteadOfAnswer?"Zur Frage":"Prompt schreiben",false);
                toggle.setOnClickListener(v->{
                    saveReplyDraft();directPromptInsteadOfAnswer=!directPromptInsteadOfAnswer;
                    renderReplyControls();updateReplyComposer();
                });
                replyControls.addView(toggle);
                if(directPromptInsteadOfAnswer)return;
            }
            OpenCodeQuestion.Reply current=reply;
            if(current.multi()){
                var scrollTabs=new android.widget.HorizontalScrollView(MainActivity.this);
                LinearLayout tabs=new LinearLayout(MainActivity.this);scrollTabs.addView(tabs);replyControls.addView(scrollTabs);
                for(int i=0;i<current.choices.size();i++){
                    int index=i;
                    Button tab=FactoryStyle.sessionTab(MainActivity.this,"",current.index==index);
                    tab.setOnClickListener(v->selectReplyTab(index));tabs.addView(tab);replyTabs.add(tab);
                    if(current.index==index)tab.post(()->scrollTabs.scrollTo(tab.getLeft(),0));
                }
                Button review=FactoryStyle.sessionTab(MainActivity.this,"Übersicht",current.review());
                review.setOnClickListener(v->selectReplyTab(current.choices.size()));tabs.addView(review);
                if(current.review())review.post(()->scrollTabs.scrollTo(review.getLeft(),0));
                updateReplyTabs();
            }
            if(current.review()){
                for(OpenCodeQuestion.Choice c:current.choices){
                    String preview=c.preview();
                    replyControls.addView(label(MainActivity.this,c.title()+": "+(preview.isBlank()?(c.required()?"Antwort fehlt":"Keine Antwort"):preview),14,TEXT));
                }
                return;
            }
            OpenCodeQuestion.Choice c=current.active();
            TextView heading=label(MainActivity.this,OpenCodeQuestion.questionText(c.schema),14,TEXT);
            heading.setTypeface(android.graphics.Typeface.DEFAULT,android.graphics.Typeface.BOLD);
            heading.setPadding(0,dp(8),0,dp(8));
            replyControls.addView(heading);
            List<android.widget.CompoundButton> options=new ArrayList<>();
            Runnable sync=()->{
                boolean multi=OpenCodeQuestion.multiple(c.schema);
                for(int i=0;i<options.size();i++)options.get(i).setChecked(i==c.options.size()?c.own:
                    (multi||!c.own)&&c.selected.contains(c.options.get(i).optString("value")));
                updateReplyTabs();updateReplyComposer();
            };
            for(JSONObject option:c.options){
                String value=option.optString("value");
                var view=replyOption(OpenCodeQuestion.optionText(option),OpenCodeQuestion.multiple(c.schema));
                view.setOnClickListener(v->{c.select(value);sync.run();saveReplyDraft();});options.add(view);
            }
            if(c.schema.optBoolean("custom")&&(!c.options.isEmpty()||OpenCodeQuestion.multiple(c.schema))){
                var own=replyOption("Eigene Antwort",OpenCodeQuestion.multiple(c.schema));options.add(own);
                own.setOnClickListener(v->{c.own=!OpenCodeQuestion.multiple(c.schema)||!c.own;sync.run();saveReplyDraft();});
            }
            sync.run();
        }
        private android.widget.CompoundButton replyOption(String text,boolean multiple){
            android.widget.CompoundButton option=multiple?new android.widget.CheckBox(MainActivity.this):new android.widget.RadioButton(MainActivity.this);
            var title=new android.text.SpannableString(text);
            int newline=text.indexOf('\n');
            int titleEnd=newline<0?text.length():newline;
            if(titleEnd>0)title.setSpan(new android.text.style.StyleSpan(android.graphics.Typeface.BOLD),0,titleEnd,
                android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            if(newline>=0&&newline+1<text.length())title.setSpan(new android.text.style.ForegroundColorSpan(MUTED),newline+1,text.length(),
                android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            option.setText(title);option.setTextColor(TEXT);option.setMinHeight(dp(44));option.setEnabled(!replyLocked());
            option.setCompoundDrawablePadding(dp(12));
            replyControls.addView(option,new LinearLayout.LayoutParams(-1,-2));return option;
        }
        private String questionBlocked(){
            if(intentStateIncompatible)return new IntentFlow.IncompatibleServer().getMessage();
            if(!online)return "Keine Verbindung zur Factory.";
            String delivery=sessionWriteBlocker();if(delivery!=null)return delivery;
            if(ticket!=null&&!IntentFlow.permits(ticket,"answer"))return "Der Intent-Zustand erlaubt derzeit keine Antwort.";
            return null;
        }
        private void updateReplyComposer(){
            if(reply==null||directPromptInsteadOfAnswer&&new IntentFlow(snapshot).directPromptQueue(direct)){
                if(editor!=null){editor.leaveAnswerMode();showNormalPrompt();}
                return;
            }
            if(editor==null){
                String root=IntentFlow.root(run),path=directId==null?"/v1/commands/"+root+MANUAL_PROMPT:"/v1/directs/"+directId+"/prompt";
                editor=sessionComposer(path,path,null,normalEditorBlocker);if(editor==null)return;
            }
            OpenCodeQuestion.Choice choice=reply.active();
            boolean locked=replyLocked();
            editor.answerMode(choice==null?"":choice.editorText(),choice!=null&&choice.editable()&&!locked,
                ()->{if(replyLocked())return;if(reply.multi()&&!reply.review())selectReplyTab(reply.choices.size());else submitReply();},
                choice==null?null:text->{choice.text=text;updateReplyTabs();updateReplyAction();});
            updateReplyAction();
        }
        private void updateReplyAction(){
            boolean navigation=reply.multi()&&!reply.review();
            String label=navigation?"Prüfen & absenden":reply.multi()?"Antworten absenden":"Antwort abgeben";
            String blocked=replyLocked()?"Antwort wartet auf OpenCode.":navigation?null:questionBlocked();
            if(!navigation&&blocked==null&&!reply.ready())blocked="Ergänze die fehlenden oder ungültigen Antworten.";
            editor.action(label,blocked,true);
            OpenCodeQuestion.Reply current=reply;
            SessionEditor target=editor;
            boolean locked=replyLocked();
            renderQuestionImages(target.answerAttachments,current.images,locked,this::saveReplyDraft);
            target.pasteAnswerImage=null;
            if(questionImagesSupported(current.question.row())){
                OpenCodeQuestion.Choice choice=current.active();
                if(!locked&&questionBlocked()==null&&choice!=null&&choice.editable()){
                    target.pasteAnswerImage=uri->{
                        if(liveConversation!=this||reply!=current||editor!=target||replyLocked()||questionBlocked()!=null)return;
                        try{appendImage(uri,current.images);saveReplyDraft();updateReplyAction();}
                        catch(Exception failure){toast(failure.getMessage());}
                    };
                }
                target.attach.setVisibility(View.VISIBLE);
                target.attach.setContentDescription("Bilder hinzufügen");
                actionAvailability(target.attach,locked?"Antwort wartet auf OpenCode.":questionBlocked(),"Bilder hinzufügen");
                target.attach.setOnClickListener(v->pickQuestionImage(uri->{
                    if(liveConversation!=this||reply!=current||editor!=target||replyLocked())return;
                    try{appendImage(uri,current.images);saveReplyDraft();updateReplyAction();}
                    catch(Exception failure){toast(failure.getMessage());}
                }));
            }
        }
        private void submitReply(){
            OpenCodeQuestion.Reply current=reply;
            if(current==null||replyLocked()||questionBlocked()!=null||!current.ready()||current.multi()&&!current.review())return;
            try{
                if(vault.get("pending")!=null){deliveryNotice();return;}
                JSONObject answer=current.answer();
                if(!compatibleIntentSnapshot(true))return;
                JSONObject body=answerRequest(current.question.row(),answer);
                if(!current.images.isEmpty())body.put("images",new JSONArray(current.images));
                saveReplyDraft();
                new Outbox(vault).prepare(api(),"POST",answerPath(current.question),body);
                submittedAnswers.put(current.question.version(),answer);
                retry(null);
                update(new IntentFlow(snapshot),run,ticket,direct);scrollToEnd();
            }catch(Exception e){android.util.Log.w("YoloForge","Could not prepare question reply",e);toast("Antwort konnte nicht gesendet werden.");}
        }
        private void answerRejected(String path){
            for(OpenCodeQuestion q:toolQuestions)if(path.equals(answerPath(q)))submittedAnswers.remove(q.version());
            renderReplyControls();updateReplyComposer();request(true);
        }
        private void updateDirect(IntentFlow flow){
            String title=flow.directTitle(direct);
            screenHeading.setText(title);
            screenHeading.setTooltipText(title);
            boolean open=IntentFlow.directOpen(direct);
            boolean preparationFailed=open&&direct.optBoolean("preparation_failed");
            if(preparationFailed&&(info==null||info.getVisibility()!=View.VISIBLE)){
                if(info==null){info=column();info.setPadding(dp(14),dp(14),dp(14),dp(8));page.addView(info,0);info.addView(label(MainActivity.this,
                     flow.directPromptQueue(direct)?"Die Vorbereitung ist fehlgeschlagen. Ein neuer Prompt stößt die Vorbereitung erneut an. Eingereihte Prompts bleiben erhalten."
                         :"Die Vorbereitung ist fehlgeschlagen. Sende den Prompt erneut, um sie zu wiederholen.",14,MUTED));}
                info.setVisibility(View.VISIBLE);
            }else if(!preparationFailed&&info!=null)info.setVisibility(View.GONE);
            String path="/v1/directs/"+directId+"/prompt",root=IntentFlow.root(run);
            boolean directQueue=flow.directPromptQueue(direct);
            boolean queued=(!directQueue||flow.supports("session-prompt-delivery-v1"))&&flow.nativePromptQueue(run);
            boolean pinned=!direct.isNull("selection");
            if(directTrash!=null)actionAvailability(directTrash,directActionBlocker(flow,"direct-delete-v1"),"Chat löschen");
            if(directArchive!=null){
                directArchive.setVisibility(open?View.VISIBLE:View.GONE);
                actionAvailability(directArchive,directActionBlocker(flow,"direct-archive-v1"),"Chat archivieren");
            }
            if(directOptions!=null)directOptions.setVisibility(open&&!pinned?View.VISIBLE:View.GONE);
            if(pinned&&editor!=null)editor.selection=null;
            if(pinned||editor!=null)updateEditor(path,open?(queued?queuedPromptPath(root):path):null,
                !online?"Keine Verbindung zur Factory."
                 :!directQueue&&flow.promptQuestionBlocker(run)!=null?flow.promptQuestionBlocker(run)
                 :!directQueue&&!queued&&IntentFlow.live(run)?"In dieser Session läuft noch ein Auftrag.":null);
        }
        private String directActionBlocker(IntentFlow flow,String capability){
            if(!online)return "Keine Verbindung zur Factory.";
            if(!flow.supports(capability))return "Factory aktualisieren.";
            String pending=sessionWriteBlocker();
            if(pending!=null)return pending;
            // The server checks live work transactionally. A scoped response
            // can omit the command; that must not permanently disable deletion.
            return null;
        }
        private void updateFactoryNotice(String agent){
            if(factoryNotice!=null&&!agent.equals(factoryNotice.getTag())){
                extra.removeView(factoryNotice);factoryNotice=null;
            }
            if(factoryNotice==null&&!agent.isEmpty()){
                factoryNotice=factoryAgentNotice(agent);factoryNotice.setTag(agent);
                addControl(extra,factoryNotice,true);
            }
        }
        private void updateEditor(String draftPath,String path,String blocked){
            showNormalEditor=path!=null;
            normalEditorBlocker=blocked;
            if(showNormalEditor&&editor!=null&&!editor.draftPath.equals(draftPath)){
                editor.persist.run();inlineDrafts.remove(editor.persist);surface.removeView(editor.container);editor=null;
            }
            if(showNormalEditor&&editor==null)editor=sessionComposer(draftPath,path,null,blocked);
            if(editor==null)return;
            editor.path=path;
            if(editor.answerAction==null)showNormalPrompt();
        }
        private void showNormalPrompt(){
            editor.container.setVisibility(showNormalEditor?View.VISIBLE:View.GONE);
            editor.action("Prompt senden",normalEditorBlocker==null?sessionWriteBlocker():normalEditorBlocker,false);
        }
        private boolean updateActivityFooter(){
            boolean composing=editor!=null&&editor.container.getVisibility()==View.VISIBLE;
            LinearLayout parent=composing?editor.footer:surface;
            if(activityRow.getParent()!=parent){
                ((ViewGroup)activityRow.getParent()).removeView(activityRow);
                if(composing)parent.addView(activityRow,0,new LinearLayout.LayoutParams(0,-2,1));
                else surface.addView(activityRow,surface.indexOfChild(pageBody)+1,new LinearLayout.LayoutParams(-1,-2));
            }
            return composing;
        }
        private void extraAction(String title,String blocked,Runnable action){
            if(extraAction==null){extraAction=FactoryStyle.button(MainActivity.this,title,false);addControl(extra,extraAction,false);}
            extraAction.setVisibility(View.VISIBLE);extraAction.setText(title);
            extraAction.setOnClickListener(v->action.run());actionAvailability(extraAction,blocked,null);
        }
        private String followUpBrief(){
            return lastMessages.stream().filter(row->{
                DirectAction action=DirectAction.fromMessage(row.value());
                return action!=null&&action.kind()==DirectAction.Kind.FOLLOW_UP;
            }).max(Comparator.comparingLong(ConversationHistory.Message::capturedMs).thenComparingLong(ConversationHistory.Message::sequence))
                .map(row->DirectAction.fromMessage(row.value()).brief()).orElse(null);
        }
        void renderMessages(){
            List<JSONObject> provisional=new ArrayList<>();
            Map<JSONObject,Integer> promptMarkers=new java.util.IdentityHashMap<>();
            Map<JSONObject,String> bluePromptCommands=new java.util.IdentityHashMap<>();
            Set<String> archived=new HashSet<>();
            for(var row:lastMessages){String id=row.value().optString("id");if(!id.isEmpty())archived.add(id);}
            sentSessionPrompts.keySet().removeAll(archived);
            sentSessionPrompts.entrySet().removeIf(entry->{
                JSONObject state=promptDelivery(entry.getValue().body().optString("request_id"));
                return state!=null&&PromptDelivery.isTerminal(state.optString("actual"));
            });
            IntentFlow flow=new IntentFlow(snapshot);
            if(phaseStrip!=null)updatePhaseTabs(flow,ticket!=null?ticket:run==null?null:flow.sessionIntent(IntentFlow.root(run)));
            JSONObject pending=null;
            try{pending=vault.get("pending");}catch(Exception e){android.util.Log.w("YoloForge","Could not read pending prompt",e);}
            Set<String> sources=new HashSet<>(ConversationHistory.sources(flow,run,ticket,integrator));
            JSONObject deferred=flow.deferredManualTurn(IntentFlow.root(run));
            for(JSONObject state:records(array("prompt_deliveries"))){
                if(!sources.contains(state.optString("command_id"))||PromptDelivery.isTerminal(state.optString("actual")))continue;
                String id="msg_factory_queue_"+state.optString("prompt_request_id").replace("-","");
                if(archived.contains(id)||sentSessionPrompts.containsKey(id))continue;
                try{
                    JSONArray names=new JSONArray();
                    JSONArray attachments=state.optJSONArray("attachments");
                    if(attachments!=null)for(int i=0;i<attachments.length();i++)names.put(new JSONObject().put("name",attachments.optString(i)));
                    JSONObject body=new JSONObject().put("request_id",state.optString("prompt_request_id"))
                        .put("prompt",state.optString("prompt")).put("files",names);
                    JSONObject transmitting=pending==null?null:pending.optJSONObject("body");
                    if(transmitting!=null&&state.optString("prompt_request_id").equals(transmitting.optString("request_id")))body=transmitting;
                    sentSessionPrompts.put(id,new SentSessionPrompt(state.optString("command_id"),null,body));
                }catch(Exception failure){android.util.Log.w("YoloForge","Could not render queued prompt",failure);}
            }
            boolean awaitingRun=false;
            for(var entry:sentSessionPrompts.entrySet()){
                SentSessionPrompt sent=entry.getValue();
                boolean awaitingSnapshot=editor!=null&&editor.key.equals(sent.draftKey())
                    &&flow.find("commands",sent.command())==null&&!sent.command().equals(IntentFlow.field(deferred,"id"));
                awaitingRun|=awaitingSnapshot;
                if(sources.contains(sent.command())||awaitingSnapshot){
                    provisional.add(sent.body());
                    JSONObject command=flow.find("commands",sent.command());
                    if(direct!=null){
                        int marker="failed".equals(IntentFlow.field(command,"state"))?RED:
                            !entry.getKey().startsWith("msg_factory_queue_")&&IntentFlow.directPromptReceived(command)?BLUE:MUTED;
                        promptMarkers.put(sent.body(),marker);
                        if(marker==BLUE)bluePromptCommands.put(sent.body(),sent.command());
                    }
                }
            }
            if(follow&&"pending".equals(IntentFlow.field(deferred,"state"))){
                String id="msg_factory_"+deferred.optString("id").replace("-","");
                JSONObject input=sentSessionPrompts.containsKey(id)?sentSessionPrompts.get(id).body():IntentFlow.spec(deferred);
                if(input!=null&&!archived.contains(id))provisional.add(input);
            }
            JSONObject preparing=preparingDirectPrompts.get(directId);
            if(reopeningPrompt!=null)provisional.add(reopeningPrompt);
            if(preparing!=null){
                String root=IntentFlow.field(direct,"root_command_id");
                if(root.isEmpty()){
                    provisional.add(preparing);
                    promptMarkers.put(preparing,direct.optBoolean("preparation_failed")?RED:MUTED);
                }
                else{
                    preparingDirectPrompts.remove(directId);
                    if(!archived.contains(TranscriptPrompt.messageId(root))){
                        rememberSentPrompt(root,null,preparing,false);provisional.add(preparing);
                        int marker=IntentFlow.directPromptReceived(flow.find("commands",root))?BLUE:MUTED;
                        promptMarkers.put(preparing,marker);
                        if(marker==BLUE)bluePromptCommands.put(preparing,root);
                    }
                }
            }
            if(preparing!=null&&direct!=null&&direct.optBoolean("preparation_failed"))preparing=null;
            boolean sending=pending!=null&&editor!=null&&editor.key.equals(sessionDraftKey(pending.optString("base"),pending.optString("draft_path")));
            if(sending){
                JSONObject body=pending.optJSONObject("body");
                JSONObject delivery=body==null?null:promptDelivery(body.optString("request_id"));
                if(body!=null&&(delivery==null||!PromptDelivery.isTerminal(delivery.optString("actual")))
                    &&!archived.contains("msg_factory_queue_"+body.optString("request_id").replace("-",""))
                    &&provisional.stream().noneMatch(existing->!body.optString("request_id").isEmpty()
                        &&body.optString("request_id").equals(existing.optString("request_id"))))provisional.add(body);
            }
            boolean composerVisible=updateActivityFooter();
            JSONObject profile=IntentFlow.child(IntentFlow.spec(run),"profile");
            if(profile==null&&direct!=null)profile=IntentFlow.child(direct,"selection");
            String model=intentModel(profile,"provider_id");
            String runner=IntentFlow.field(flow.runner(run),"name");
            activityDetails.setText(model.isEmpty()?runner:runner.isEmpty()?model:model+" · "+runner);
            activityDetails.setVisibility((direct!=null||composerVisible)&&activityDetails.length()>0?View.VISIBLE:View.GONE);
            if(direct!=null){
                String command=IntentFlow.field(run,"id");
                boolean queuedFollowup=sentSessionPrompts.entrySet().stream().anyMatch(e->e.getKey().startsWith("msg_factory_queue_")
                    &&command.equals(e.getValue().command()));
                boolean ended=history.finalScanComplete(command)||!queuedFollowup&&ConversationHistory.currentTurnEnded(lastMessages,command);
                // Archived IDs have already been removed from sentSessionPrompts.
                var status=flow.directActivity(direct,run,online,sending,ended,
                    queuedFollowup?null:ConversationHistory.currentTurnOutcome(lastMessages,command));
                if(online&&!sending&&IntentFlow.directOpen(direct))
                    status=IntentFlow.acceptedPromptActivity(status,awaitingRun||queuedFollowup
                        ||preparing!=null&&direct.isNull("current_command_id"));
                activityStatus.setText(status.label());
                activityStatus.setTextColor(status.color());
                activityStatus.setVisibility(View.VISIBLE);
                thinking.display(online&&(sending||!submittedAnswers.isEmpty()||status.working()),true);
            }else{
                String startup=online&&ticket!=null&&IntentFlow.field(ticket,"execution_command").equals(IntentFlow.field(run,"id"))
                    ?flow.implementationStartupLabel(ticket):null;
                activityStatus.setText(startup!=null?startup:flow.conversationStatus(run,ticket));
                activityStatus.setTextColor(flow.conversationColor(run,ticket));
                activityStatus.setVisibility(composerVisible?View.VISIBLE:View.GONE);
                thinking.display(online&&OpenCodeWorkingDots.isWorking(flow,run,follow,pending,submittedAnswers.keySet(),
                    sending||awaitingRun||reopeningPrompt!=null||follow&&"pending".equals(IntentFlow.field(deferred,"state"))),composerVisible);
            }
            if(interruptEscape.armed(IntentFlow.field(run,"id"),android.os.SystemClock.uptimeMillis())){
                thinking.setVisibility(View.GONE);
                activityStatus.setText(R.string.open_code_interrupt_confirm);
                activityStatus.setTextColor(PURPLE);
                activityStatus.setVisibility(View.VISIBLE);
            }
            String key=provisional+"\n"+provisional.stream().map(promptMarkers::get).collect(java.util.stream.Collectors.toList())+"\n"+array("prompt_deliveries")
                    +"\n"+records(array("commands")).stream().map(c->IntentFlow.field(c,"id")+":"+OpenCodeTranscript.executionFinished(c))
                        .collect(java.util.stream.Collectors.joining(",")),
                questionState=toolQuestions+"\n"+submittedAnswers+"\n"+manualDirectActions(direct)
                    +"\n"+toolQuestions.stream().filter(q->IntentFlow.factoryHandoff(q.row())).map(q->{
                        JSONObject command=find("commands",q.command());
                        return IntentFlow.factoryHandoffReceipt(MainActivity.this,q.row(),command,
                            IntentFlow.factoryHandoffTransferred(command,records(array("commands"))));
                    }).collect(java.util.stream.Collectors.joining("\n"))
                    +"/"+online+"/"+sending+"/"+awaitingRun+"/"+IntentFlow.field(direct,"queue_wait")
                    +"/"+OpenCodeWorkingDots.isWorking(flow,run,follow,pending,submittedAnswers.keySet(),sending||awaitingRun);
            boolean newDirect=IntentFlow.directOpen(direct)&&direct.isNull("selection");
            boolean writable=IntentFlow.factoryAgentName(IntentFlow.role(run)).isEmpty()
                &&(direct==null||!direct.optBoolean("release_agent"));
            boolean showEmpty=writable&&!hasOlder&&!finishedIntent(ticket)&&(newDirect||confirmedEmpty&&IntentFlow.agent(run)&&!IntentFlow.live(run)
                &&(direct==null||IntentFlow.directOpen(direct)));
            viewport.showLoading(online&&!historyReady&&!newDirect&&!failed
                &&lastMessages.isEmpty()&&provisional.isEmpty());
            emptyArchive.setVisibility(!integrator&&finishedIntent(ticket)&&confirmedEmpty&&!hasOlder&&lastMessages.isEmpty()
                &&toolQuestions.isEmpty()&&provisional.isEmpty()?View.VISIBLE:View.GONE);
            JSONObject integration=integrator?intentIntegrationData(ticket):null;
            if(integrator){
                automation=List.of();
                automationKey=automation.stream().map(entry->entry.kind+":"+entry.value).collect(java.util.stream.Collectors.joining("\n"))
                    +"\n"+integration+"/"+IntentFlow.field(run,"state")+"/"+IntentFlow.field(ticket,"status");
                showEmpty=false;
            }
            if(toolOutput!=null)toolOutput.refresh(lastMessages);
            if(lastMessages.equals(renderedMessages)&&key.equals(provisionalKey)&&questionState.equals(renderedQuestions)&&showEmpty==renderedEmpty
                &&automationKey.equals(renderedAutomation)&&displayedPrompts.equals(renderedPrompts))return;
            renderedMessages=lastMessages;provisionalKey=key;renderedQuestions=questionState;renderedEmpty=showEmpty;
            renderedAutomation=automationKey;renderedPrompts=displayedPrompts;messages.removeAllViews();
            if(integrator){
                JSONObject view=integration==null?null:integration.optJSONObject("timeline");
                if(view!=null){
                    if(intentMerger==null)intentMerger=new MergerTimeline(IntentFlow.field(ticket,"project_id"),messages);
                    intentMerger.renderIntent(view,new ConversationHistory.Page(lastMessages,hasOlder,confirmedEmpty,displayedPrompts));
                }else if(integration==null||integration.length()==0){
                    intentIntegrationLabel(messages,"Noch keine Integrator-Schritte vorhanden.",MUTED);
                }else{
                    intentIntegrationLabel(messages,"Factory aktualisieren, um Integrationsschritte im Verlauf zu sehen.",MUTED);
                }
                return;
            }
            boolean engineer=direct!=null&&direct.optBoolean("release_agent");
            // Preserve native archive order; clocks only place separate Factory events.
            var nativeRows=engineer||integrator?lastMessages
                :direct!=null?ConversationHistory.placeDirectPrompts(lastMessages):lastMessages;
            List<ProjectAutomation.TimelineEntry> timeline=engineer?ProjectAutomation.withNativeScripts(automation,nativeRows):automation;
            if(nativeScriptOutput!=null)nativeScriptOutput.refresh(timeline);
            AutomationRows factoryRows=new AutomationRows(timeline,messages,expandedTranscriptBlocks,
                IntentFlow.field(integrator?ticket:direct,"project_id"));
            Map<Integer,List<OpenCodeQuestion>> questionsBefore=new HashMap<>(), questionsAfter=new HashMap<>();
            List<OpenCodeQuestion> orderedQuestions=new ArrayList<>(toolQuestions);
            orderedQuestions.sort(Comparator.comparingLong(q->q.row().optLong("observed_unix_ms",Long.MAX_VALUE)));
            for(OpenCodeQuestion q:orderedQuestions){
                var placement=q.placement(nativeRows);
                (placement.before()?questionsBefore:questionsAfter).computeIfAbsent(placement.index(),i->new ArrayList<>()).add(q);
            }
            OpenCodeTranscript renderer=null;String source=null;
            int latestAction=online&&provisional.isEmpty()&&!sending&&!awaitingRun&&direct!=null&&direct.isNull("queue_wait")
                ?DirectAction.latestMessage(nativeRows.stream().map(row->row.value()).collect(java.util.stream.Collectors.toList())):-1;
            for(int i=0;i<nativeRows.size();i++){
                var row=nativeRows.get(i);
                renderer=factoryRows.before(row,renderer);
                if(renderer==null||!row.source().equals(source)){
                    if(renderer!=null)renderer.finish(false);source=row.source();
                    renderer=new OpenCodeTranscript(messages,IntentFlow.spec(find("commands",source)),expandedTranscriptBlocks,
                           MainActivity.this::previewArchiveImage,engineer,toolLinks(source),fileLinks(source)).execution(find("commands",source));
                }
                List<OpenCodeQuestion> anchored=questionsAfter.getOrDefault(i,List.of());
                renderQuestions(renderer,questionsBefore.get(i));
                String messageId=row.value().optString("id");
                String promptCommand=direct!=null&&messageId.equals(TranscriptPrompt.messageId(row.source()))?row.source():null;
                renderer.onBluePromptRendered(bluePromptLog(promptCommand));
                DirectAction action=i==latestAction&&manualDirectActions(direct)?DirectAction.fromMessage(row.value()):null;
                String actionKey="direct-action/"+activeApiBase+"/"+IntentFlow.field(direct,"id")+"/"
                    +row.value().optString("id",source+"/"+row.sequence());
                renderer.append(row.value(),row.value().optString("id",source+"/"+row.sequence()),anchored,displayedPrompts.get(messageId),action,
                    getPreferences(MODE_PRIVATE).getBoolean(actionKey,false)?null:()->{
                    if(!manualDirectActions(direct)||action==null)return;
                    if(action.kind()==DirectAction.Kind.RELEASE){
                        getPreferences(MODE_PRIVATE).edit().putBoolean(actionKey,true).apply();
                        directRelease(direct);
                    }
                    else if(online){
                        openDirectFollowUp(direct,"none",action.brief());
                        composeDirectAction=actionKey;
                    }
                    else toast("Keine Verbindung zur Factory.");
                });
                renderQuestions(renderer,anchored);
            }
            if(renderer!=null)renderer.finish(provisional.isEmpty()&&!questionsAfter.containsKey(-1)&&!factoryRows.remaining());
            factoryRows.rest();
            renderQuestions(new OpenCodeTranscript(messages),questionsAfter.get(-1));
            for(JSONObject body:provisional){
                showSentPrompt(messages,body,direct==null?BLUE:promptMarkers.getOrDefault(body,MUTED),
                    bluePromptLog(bluePromptCommands.get(body)));
            }
            viewport.showPromptHint(messages.getChildCount()==0&&showEmpty);
        }
        private void renderQuestions(OpenCodeTranscript renderer,List<OpenCodeQuestion> rows){
            if(rows==null)return;
            for(OpenCodeQuestion q:rows){
                if(IntentFlow.factoryHandoff(q.row())){
                    JSONObject command=find("commands",q.command());
                    renderer.factoryControl(q.id(),q.row(),command,
                        IntentFlow.factoryHandoffTransferred(command,records(array("commands"))));
                    continue;
                }
                JSONObject saved=q.row().optJSONObject("answer"),pending=submittedAnswers.get(q.version());
                String state=q.row().optString("state");
                String status=pending!=null?"Antwort wird übermittelt …":switch(state){
                    case "answered" -> "Beantwortet";
                    case "answer_queued" -> "Antwort gespeichert – wartet auf OpenCode";
                    case "unknown" -> "Wartet auf OpenCode-Rückmeldung zur Antwort";
                    case "rejected" -> "Antwort nicht angenommen – beantworte die Frage erneut.";
                    default -> "";
                };
                renderer.question(q.id(),q.text(),q.answerText(pending==null?saved:pending),status);
            }
        }
    }

    private void chooseSubagent(String command,JSONObject list,Runnable main,boolean childSelected){
        List<JSONObject> children=records(list.optJSONArray("entries"));
        List<String> options=new ArrayList<>();options.add("main");
        for(JSONObject child:children)options.add(child.optString("title",child.optString("session_id")));
        String next=list.optString("next_after","");
        if(!next.isEmpty()&&!"null".equals(next))options.add("Weitere laden");
        new AlertDialog.Builder(this).setTitle("Subagents").setItems(options.toArray(new String[0]),(dialog,which)->{
            if(which==0){if(childSelected)main.run();return;}
            if(which<=children.size()){
                JSONObject child=children.get(which-1);
                subagentHistory(command,child.optString("session_id"),child.optString("title"),list,main);
            }else readSubagentData("/v1/commands/"+command+"/subagents?after="+next, page->chooseSubagent(command,page,main,childSelected),true);
        }).setOnCancelListener(dialog->{if(childSelected)main.run();}).show();
    }

    private static boolean manualDirectActions(JSONObject direct){
        return IntentFlow.directOpen(direct)&&!direct.optBoolean("release_agent");
    }

    private String directReleaseBlocked(){
        return !online?"Keine Verbindung zur Factory.":!new IntentFlow(snapshot).supports("project-releases-v1")?"Factory aktualisieren.":null;
    }

    private void directRelease(JSONObject direct){
        String blocked=directReleaseBlocked();
        if(blocked!=null){toast(blocked);return;}
        String project=direct.optString("project_id");
        readRelease(releasesPath(project),data->{
            if(data.optBoolean("busy")){toast(ProjectRelease.busyReason(data));return;}
            List<JSONObject> runners=records(data.optJSONArray("runners"));
            JSONObject definition=runners.stream().map(ProjectRelease::definition).filter(Objects::nonNull).findFirst().orElse(null);
            if(definition==null){toast("Kein erreichbarer Runner meldet eine gültige Release-Konfiguration.");return;}
            releaseEditor(project,definition,runners,()->directSession(direct));
        },ignored->message("Release-Daten konnten nicht geladen werden."));
    }

    private void openDirectFollowUp(JSONObject direct,String command,String brief){
        selectProject(direct.optString("project_id"));
        compose(null,null,direct,command+"/without-changes",brief);
    }

    private void subagentHistory(String command,String child,String title,JSONObject list,Runnable main){
        conversationScreen(title,main,null);
        LinearLayout messages=conversationTranscript();
        readSubagentPage(command,child,messages,0);
        LinearLayout footer=column();footer.setGravity(Gravity.END);surface.addView(footer);
        Button picker=FactoryStyle.button(this,"+ "+list.optInt("count")+" Subagents",false);
        picker.setTextColor(MUTED);footer.addView(picker);
        picker.setOnClickListener(v->readSubagentData("/v1/commands/"+command+"/subagents",page->chooseSubagent(command,page,main,true),true));
    }

    private void readSubagentPage(String command,String child,LinearLayout target,long before){
        String path="/v1/commands/"+command+"/subagents/"+child+(before>0?"?before="+before:"");
        readSubagentData(path,reply->{
            target.removeAllViews();
            long next=reply.optLong("next_before");
            if(next>0&&(before==0||next<before))button(target,"Ältere Einträge laden …",()->readSubagentPage(command,child,target,next));
            if(before>0){
                button(target,"Neueste Einträge anzeigen",()->readSubagentPage(command,child,target,0));
            }
            OpenCodeTranscript renderer=new OpenCodeTranscript(target,null,new HashSet<>(),this::previewArchiveImage,false,toolLinks(command),fileLinks(command))
                .execution(find("commands",command));
            for(JSONObject entry:records(reply.optJSONArray("entries"))){
                JSONObject value=entry.optJSONObject("message");
                if(value!=null)renderer.append(value,value.optString("id",command+"/"+entry.optLong("sequence")),List.of());
            }
            renderer.finish();
            for(JSONObject asset:records(reply.optJSONArray("files"))){
                JSONObject file=asset.optJSONObject("file");if(file==null)continue;
                try{
                    JSONObject descriptor=new JSONObject().put("status","stored_blob").put("subagent_asset",true)
                        .put("command_id",asset.getString("root_command_id")).put("name",file.optString("name")).put("blob",file);
                    button(target,"Anhang speichern: "+file.optString("name"),()->chooseArchiveFile(descriptor));
                    if(previewableImage(file))archiveThumbnail(target,descriptor);
                }catch(JSONException invalid){android.util.Log.w("YoloForge","Invalid subagent attachment metadata",invalid);}
            }
        },true);
    }
    private void readSubagentData(String path,java.util.function.Consumer<JSONObject> render,boolean showLoading){
        int started=generation;
        Runnable retry=()->{
            if(generation==started&&!isDestroyed())readSubagentData(path,render,false);
        };
        if(!online){
            connectionHandler.postDelayed(retry,8000);return;
        }
        if(showLoading)contentLoading("Subagent-Verlauf wird geladen.");
        worker.execute(()->{
            try{
                JSONObject data=api().request("GET",path,null);
                ui(()->{if(generation==started){loading(false);render.accept(data);}});
            }catch(Exception failure){
                android.util.Log.w("YoloForge","Subagent history read failed",failure);
                ui(()->{if(generation==started){
                    loading(false);
                    connectionHandler.postDelayed(retry,8000);
                }});
            }
        });
    }
    private void setManual(String root,boolean manual){try{
        write("/v1/commands/"+root+"/manual",newRequest().put("manual",manual));
    }catch(Exception e){toast("Übergabe konnte nicht angefordert werden.");}}
    private static String sessionDraftKey(String base,String path){return "session-prompt:"+base+":"+path;}
    private static String queuedPromptPath(String root){return "/v1/commands/"+root+QUEUED_PROMPT;}
    private interface Selection {JSONObject get()throws JSONException;}
    private void saveSessionDraft(String key,String text,List<JSONObject> images,List<JSONObject> files){
        try{
            vault.put(key,text.isEmpty()&&images.isEmpty()&&files.isEmpty()?null:
                new JSONObject().put("prompt",text).put("images",new JSONArray(images)).put("files",new JSONArray(files)));
        }catch(Exception e){android.util.Log.w("YoloForge","Session draft save failed",e);}
    }
    private final class SessionEditor {
        final LinearLayout container,footer,answerAttachments;
        final EditText input;
        final Button send;
        final ImageButton attach;
        final LinearLayout attachmentsLabel;
        final CharSequence normalHint,answerHint;
        final String key,draftPath;
        final List<JSONObject> images,files;
        final Runnable update,persist;
        String path;
        Selection selection;
        boolean mcpChecking;
        String suspendedPrompt;
        int suspendedStart,suspendedEnd;
        Runnable answerAction;
        java.util.function.Consumer<String> sendDelivery;
        ImageButton deliveryMenu;
        java.util.function.Consumer<String> editAnswer;
        SessionEditor(LinearLayout container,LinearLayout footer,LinearLayout answerAttachments,EditText input,Button send,ImageButton attach,LinearLayout attachmentsLabel,String key,String draftPath,String path,List<JSONObject> images,List<JSONObject> files,Runnable update){
            this.container=container;this.footer=footer;this.input=input;this.send=send;this.attach=attach;this.attachmentsLabel=attachmentsLabel;
            this.answerAttachments=answerAttachments;
            normalHint=input.getHint();
            var hint=new android.text.SpannableString("Antwort eingeben …");
            hint.setSpan(new android.text.style.StyleSpan(android.graphics.Typeface.ITALIC),0,hint.length(),android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            answerHint=hint;
            this.key=key;this.draftPath=draftPath;this.path=path;this.images=images;this.files=files;this.update=update;
            this.persist=()->saveSessionDraft(key,normalText(),images,files);
        }
        boolean canAttach(){return path!=null&&answerAction==null&&input.isEnabled()&&container.getVisibility()==View.VISIBLE;}
        java.util.function.Consumer<android.net.Uri> pasteAnswerImage;
        String normalText(){return suspendedPrompt!=null?suspendedPrompt:input.getText().toString();}
        void answerMode(String text,boolean editable,Runnable action,java.util.function.Consumer<String> change){
            if(answerAction==null){
                suspendedPrompt=input.getText().toString();suspendedStart=input.getSelectionStart();suspendedEnd=input.getSelectionEnd();
                attachmentsLabel.setVisibility(View.GONE);input.setError(null);
                actionAvailability(input,null,null);input.setAlpha(1f);
            }
            answerAction=action;editAnswer=null;
            input.setMinLines(3);
            input.setHint(editable?answerHint:"");
            if(!text.contentEquals(input.getText())){input.setText(text);input.setSelection(input.length());}
            input.setEnabled(editable);
            if(!editable&&input.hasFocus()){
                input.clearFocus();getSystemService(android.view.inputmethod.InputMethodManager.class).hideSoftInputFromWindow(input.getWindowToken(),0);
            }
            editAnswer=editable?change:null;
            container.setVisibility(View.VISIBLE);
        }
        void leaveAnswerMode(){
            if(answerAction==null)return;
            answerAction=null;editAnswer=null;pasteAnswerImage=null;input.setEnabled(true);input.setMinLines(1);input.setHint(normalHint);input.setText(suspendedPrompt);suspendedPrompt=null;
            if(suspendedStart>=0&&suspendedEnd>=0)input.setSelection(Math.min(suspendedStart,input.length()),Math.min(suspendedEnd,input.length()));
            update.run();
        }
        void action(String label,String blocked,boolean answering){
            send.setText(answering?label:"Senden");send.setContentDescription(label);
            attach.setVisibility(answering?View.GONE:View.VISIBLE);
            actionAvailability(attach,blocked,"Bilder und Dateien hinzufügen");
            if(!answering){
                answerAttachments.setVisibility(View.GONE);
                attach.setContentDescription("Bilder und Dateien hinzufügen");
                attach.setOnClickListener(v->pickSessionAttachment(this));
                actionAvailability(input,blocked,null);
                input.setAlpha(blocked==null?1f:0.6f);
                if(blocked!=null)input.clearFocus();
            }
            actionAvailability(send,blocked,label);
            if(deliveryMenu!=null){
                deliveryMenu.setVisibility(!answering&&PromptDelivery.target(path,"steer")!=null
                    &&new IntentFlow(snapshot).supports("session-prompt-delivery-v1")?View.VISIBLE:View.GONE);
                actionAvailability(deliveryMenu,blocked,getString(R.string.prompt_delivery_action));
            }
        }
        void delivered(String draftKey,JSONObject sent){
            if(!key.equals(draftKey))return;
            if(sent.optString("prompt").equals(normalText())&&new JSONArray(images).toString().equals(String.valueOf(sent.optJSONArray("images")))
                    &&new JSONArray(files).toString().equals(String.valueOf(sent.optJSONArray("files")))){
                if(suspendedPrompt==null)input.setText("");else suspendedPrompt="";
                images.clear();files.clear();if(answerAction==null)update.run();
            }
            persist.run();
        }
    }
    private SessionEditor sessionComposer(String draftPath,String path,Selection selection,String blocked){
        try{
            String key=sessionDraftKey(api().base,draftPath);
            JSONObject saved=vault.get(key);
            List<JSONObject> attachments=records(saved==null?null:saved.optJSONArray("images"));
            List<JSONObject> files=records(saved==null?null:saved.optJSONArray("files"));
            LinearLayout editor=new LinearLayout(this);editor.setOrientation(LinearLayout.VERTICAL);
            editor.setBackgroundColor(android.graphics.Color.BLACK);editor.setPadding(dp(10),dp(8),dp(10),dp(8));
            surface.addView(editor,surface.indexOfChild(pageBody)+1,new LinearLayout.LayoutParams(-1,-2));
            LinearLayout count=column();count.setPadding(0,0,0,dp(6));editor.addView(count);
            LinearLayout answerAttachments=column();answerAttachments.setVisibility(View.GONE);editor.addView(answerAttachments);
            EditText input=openCodePrompt(this,"OpenCode-Prompt",IntentFlow.field(saved,"prompt"),1,5);
            input.setGravity(Gravity.CENTER_VERTICAL|Gravity.START);
            input.setMinimumHeight(dp(46));
            editor.addView(input,new LinearLayout.LayoutParams(-1,-2));
            Runnable[] saveAttachments={()->{}};
            Runnable update=()->renderDraftAttachments(count,attachments,files,()->saveAttachments[0].run());
            update.run();
            LinearLayout footer=new LinearLayout(this);footer.setGravity(Gravity.END|Gravity.CENTER_VERTICAL);
            editor.addView(footer,new LinearLayout.LayoutParams(-1,-2));
            ImageButton attach=iconButton(footer,R.drawable.ic_paperclip,"Bilder und Dateien hinzufügen",null);
            Button send=FactoryStyle.button(this,"Senden",true);
            footer.addView(send,new LinearLayout.LayoutParams(-2,-2));
            SessionEditor state=new SessionEditor(editor,footer,answerAttachments,input,send,attach,count,key,draftPath,path,attachments,files,update);
            state.deliveryMenu=iconButton(footer,R.drawable.ic_caret_down,getString(R.string.prompt_delivery_action),()->{
                android.widget.PopupMenu menu=new android.widget.PopupMenu(this,state.deliveryMenu);
                int[] labels={R.string.prompt_delivery_queue,R.string.prompt_delivery_steer,R.string.prompt_delivery_interrupt};
                String[] modes={"queue","steer","interrupt"};
                for(int i=0;i<labels.length;i++){final String mode=modes[i];menu.getMenu().add(labels[i]).setOnMenuItemClickListener(item->{state.sendDelivery.accept(mode);return true;});}
                menu.show();
            });
            ((ImagePasteEditText)input).pasteImage=uri->{
                if(state.answerAction!=null){
                    if(state.pasteAnswerImage!=null)state.pasteAnswerImage.accept(uri);
                }else if(state.canAttach()){
                    try{appendAttachment(uri,state.images,state.files);state.update.run();state.persist.run();}
                    catch(Exception failure){toast(failure.getMessage());}
                }
            };
            saveAttachments[0]=state.persist;
            state.selection=selection;
            state.action("Prompt senden",blocked==null?sessionWriteBlocker():blocked,false);
            inlineDrafts.add(state.persist);
            attach.setOnClickListener(v->pickSessionAttachment(state));
            input.addTextChangedListener(new android.text.TextWatcher(){
                @Override public void beforeTextChanged(CharSequence s,int start,int count,int after){}
                @Override public void onTextChanged(CharSequence s,int start,int before,int count){if(state.editAnswer!=null)state.editAnswer.accept(s.toString());}
                @Override public void afterTextChanged(android.text.Editable s){}
            });
            input.setOnKeyListener((v,keyCode,event)->{
                if(keyCode!=android.view.KeyEvent.KEYCODE_ENTER||event.isShiftPressed())return false;
                boolean deliveryShortcut=event.isCtrlPressed()&&!event.isMetaPressed()&&state.answerAction==null;
                if(!event.hasNoModifiers()&&!deliveryShortcut)return false;
                String mode=PromptDelivery.shortcut(event.isCtrlPressed(),event.isAltPressed(),event.isShiftPressed(),event.isMetaPressed(),
                    event.getAction()==android.view.KeyEvent.ACTION_DOWN,event.getRepeatCount());
                if(mode!=null&&send.isEnabled()){
                    if(deliveryShortcut)state.sendDelivery.accept(mode);
                    else send.performClick();
                }
                return true;
            });
            state.sendDelivery=delivery->{
                if(!send.isEnabled()||state.mcpChecking)return;
                if(state.answerAction!=null){state.answerAction.run();return;}
                if(state.path==null)return;
                if(!"queue".equals(delivery)&&!new IntentFlow(snapshot).supports("session-prompt-delivery-v1")){
                    toast(getString(R.string.prompt_delivery_unsupported));return;
                }
                String value=input.getText().toString();
                if(value.trim().isEmpty()&&attachments.isEmpty()&&files.isEmpty()){toast("Text oder Anhang erforderlich");return;}
                try{
                    if(vault.get("pending")!=null){deliveryNotice();return;}
                    state.persist.run();
                    JSONObject body=newRequest().put("prompt",value).put("images",new JSONArray(attachments)).put("files",new JSONArray(files));
                    if(state.path.endsWith(QUEUED_PROMPT)&&new IntentFlow(snapshot).supports("session-prompt-delivery-v1"))
                        body.put("delivery",delivery);
                     if(state.path.startsWith("/v1/directs/"))body.put("selection",state.selection==null?JSONObject.NULL:state.selection.get());
                     if(state.path.endsWith(QUEUED_PROMPT)&&!draftPath.startsWith("/v1/directs/")
                         &&new IntentFlow(snapshot).supports("session-prompt-continuation-v1"))body.put("allow_continuation",true);
                    String target=PromptDelivery.target(state.path,delivery);
                    if(target==null){toast(getString(R.string.prompt_delivery_unsupported));return;}
                    JSONObject mcpSelection=body.optJSONObject("selection");
                    if(mcpSelection!=null&&mcpSelection.optJSONArray("optional_mcps")!=null){
                        String project=liveConversation.direct.optString("project_id");int started=generation;Api client=api();
                        state.mcpChecking=true;loading("MCPs werden geladen …");
                        background(()->{
                            try{
                                DirectOptions fresh=DirectOptions.loadMcps(client,project);
                                mcpSelection.put("optional_mcps",fresh.reconcile(mcpSelection.getJSONArray("optional_mcps")));
                                ui(()->{
                                    state.mcpChecking=false;
                                    if(generation!=started)return;
                                    loading(false);
                                    try{write("POST",target,body,draftPath);}catch(Exception failure){toast("Prompt konnte nicht gesendet werden. Der Entwurf bleibt erhalten.");return;}
                                    if(liveConversation!=null){liveConversation.renderMessages();liveConversation.scrollToEnd();}
                                });
                            }catch(Exception failure){
                                android.util.Log.w("YoloForge","Session MCP refresh failed",failure);
                                ui(()->{state.mcpChecking=false;if(generation==started){loading(false);toast("MCP-Einstellungen konnten nicht geladen werden.");}});
                            }
                        });
                        return;
                    }
                    write("POST",target,body,draftPath);
                    if(liveConversation!=null){liveConversation.renderMessages();liveConversation.scrollToEnd();}
                }catch(Exception failure){toast("Prompt konnte nicht gesendet werden.");}
            };
            send.setOnClickListener(v->state.sendDelivery.accept("queue"));
            return state;
        }catch(Exception e){android.util.Log.w("YoloForge","Could not open session composer",e);toast("Prompt-Entwurf konnte nicht geöffnet werden.");return null;}
    }
    private Runnable bluePromptLog(String command){
        if(command==null||command.isEmpty())return null;
        return ()->{
            if(LOGGED_BLUE_PROMPT_COMMANDS.add(command))
                android.util.Log.i("YoloForge","direct_start event=marker_blue client=android command="+command+" at_ms="+System.currentTimeMillis());
        };
    }
    private void showSentPrompt(LinearLayout transcript,JSONObject body,int marker,Runnable onBlue){
        JSONObject delivery=promptDelivery(body.optString("request_id"));
        if(delivery!=null&&"cancelled".equals(delivery.optString("actual")))return;
        OpenCodeTranscript renderer=new OpenCodeTranscript(transcript);
        renderer.onBluePromptRendered(onBlue);
        List<JSONObject> images=new ArrayList<>();
        List<String> names=new ArrayList<>();
        for(JSONObject image:records(body.optJSONArray("images"))){
            if(previewableImage(image)&&!IntentFlow.field(image,"data").isEmpty())images.add(image);
            else names.add(image.optString("name"));
        }
        for(JSONObject file:records(body.optJSONArray("files")))names.add(file.optString("name"));
        renderer.submittedPrompt(body.optString("prompt"),marker,content->{
            promptImageThumbnails(content,images,false);
            for(String name:names)content.addView(label(this,name,13,MUTED));
            if(delivery!=null)promptDeliveryActions(content,delivery);
        });
        renderer.finish();
    }
    private JSONObject promptDelivery(String request){
        if(request.isEmpty())return null;
        for(JSONObject state:records(array("prompt_deliveries")))if(request.equals(state.optString("prompt_request_id")))return state;
        return null;
    }
    private void promptDeliveryActions(LinearLayout content,JSONObject state){
        String actual=state.optString("actual");
        if(!PromptDelivery.actions(actual).isEmpty()){
            LinearLayout row=new LinearLayout(this);row.setGravity(Gravity.END|Gravity.CENTER_VERTICAL);
            content.addView(row,new LinearLayout.LayoutParams(-1,-2));
            TextView mode=label(this,getString("queue".equals(actual)||"preparing".equals(actual)?R.string.prompt_mode_queue:
                "interrupting".equals(actual)?R.string.prompt_mode_interrupting:R.string.prompt_mode_steer),11,MUTED);
            row.addView(mode);
            String[] modes={"queue","steer","interrupt","cancel"};
            int[] labels={R.string.prompt_delivery_queue,R.string.prompt_delivery_steer,R.string.prompt_delivery_interrupt,R.string.prompt_delivery_cancel};
            int[] icons={R.drawable.ic_clock,R.drawable.ic_caret_right,R.drawable.ic_pause,R.drawable.ic_trash};
            for(int i=0;i<modes.length;i++){
                String action=modes[i];
                if(!PromptDelivery.actions(actual).contains(action))continue;
                ImageButton button=iconButton(row,icons[i],getString(labels[i]),()->{
                    JSONObject command=find("commands",state.optString("command_id"));
                    if(command==null)return;
                    try{write("POST","/v1/commands/"+IntentFlow.root(command)+"/prompt-delivery",
                        newRequest().put("command_id",state.optString("command_id"))
                            .put("prompt_request_id",state.optString("prompt_request_id")).put("delivery",action));}
                    catch(Exception failure){toast(failure.getMessage());}
                });
                actionAvailability(button,!PromptDelivery.canChange(actual,state.optBoolean("pending"),
                    state.optString("operation_id"),state.optString("prompt_request_id"))?getString(R.string.prompt_delivery_pending):sessionWriteBlocker(),getString(labels[i]));
            }
        }
        if(!state.isNull("error")&&!state.optString("error").isEmpty())content.addView(label(this,state.optString("error"),13,RED));
    }
    private String sessionWriteBlocker(){
        if(deliveryInFlight)return "Der vorherige Auftrag wird gerade übermittelt.";
        try{if(vault.get("pending")!=null)return "Der vorherige Auftrag wartet auf Bestätigung der Factory.";}
        catch(Exception failure){return "Der gespeicherte Auftrag kann nicht gelesen werden.";}
        return null;
    }
    private void rememberSentPrompt(String command,String draftKey,JSONObject sent,boolean queued){
        String message=queued?"msg_factory_queue_"+sent.optString("request_id").replace("-",""):"msg_factory_"+command.replace("-","");
        sentSessionPrompts.put(message,new SentSessionPrompt(command,draftKey,sent));
    }
    private void inlineQuestion(JSONObject question,LinearLayout target){
        JSONObject external=question.optJSONObject("external"), payload=IntentFlow.child(external,"payload");
        if(payload==null)return;
        LinearLayout fields=new LinearLayout(this);fields.setOrientation(LinearLayout.VERTICAL);fields.setPadding(dp(12),dp(10),dp(12),dp(10));
        fields.setBackground(fill(this,CELL,6));addControl(target,fields,true);
        ChatIntent intent=ChatIntent.from(question);
        if(intent!=null){
            if(!intent.title().isEmpty())sectionLabel(fields,intent.title());
            if(!intent.prompt().isEmpty())fields.addView(label(this,intent.prompt(),14,TEXT));
            if(!intent.ticket().isEmpty()){
                Button saved=FactoryStyle.button(this,getString(intent.savedLabel()),false);
                fields.addView(saved);
                saved.setOnClickListener(v->{
                    JSONObject ticket=find("tickets",intent.ticket());
                    if(ticket!=null)openIntentCard(ticket);
                    else selectedContext(intent.ticket(),null,()->{
                        JSONObject loaded=find("tickets",intent.ticket());if(loaded!=null)openIntentCard(loaded);
                    });
                });
                return;
            }
        }
        sectionLabel(fields,payload.optString("title",payload.optString("action","Rückfrage")));
        String description=IntentFlow.field(payload,"description");if(!description.isEmpty())fields.addView(label(this,description,14,TEXT));
        String note=IntentFlow.field(question,"orchestration_note");if(!note.isEmpty())fields.addView(label(this,note,14,MUTED));
        if(!questionOpen(question)){
            boolean queued=IntentFlow.answerQueued(question);
            boolean unknown="unknown".equals(question.optString("state"));
            fields.addView(label(this,queued?"Antwort gespeichert – wartet auf OpenCode":unknown?"OpenCode hat den Empfang der gespeicherten Antwort nicht bestätigt.":
                "Diese Frage wurde bereits beantwortet oder geschlossen.",14,unknown?AMBER:MUTED));return;
        }
        if("permission".equals(external.optString("kind"))){
            JSONArray resources=payload.optJSONArray("resources");if(resources!=null)for(int i=0;i<resources.length();i++)fields.addView(label(this,resources.optString(i),14,TEXT));
            for(String decision:Arrays.asList("once","reject")){
                Button action=FactoryStyle.button(this,decision.equals("once")
                    ?intent==null?"Einmal erlauben":getString(intent.action()):"Ablehnen",false);
                fields.addView(action);action.setOnClickListener(v->permission(question,decision));
            }return;
        }
        JSONArray schema=payload.optJSONArray("fields");if(schema==null)return;
        try{
            String key=answerDraftKey(question);
            JSONObject stored=vault.get(key);
            boolean wrapped=stored!=null&&stored.optInt("version")==1&&stored.optJSONObject("fields")!=null;
            List<JSONObject> pictures=records(wrapped?stored.optJSONArray("images"):null);
            FormEditor editor=new FormEditor(this,fields,schema,wrapped?stored.optJSONObject("fields"):stored);
            Runnable persist=()->{try{vault.put(key,new JSONObject().put("version",1).put("fields",editor.draft())
                .put("images",new JSONArray(pictures)));}catch(Exception e){android.util.Log.w("YoloForge","Question draft save failed",e);}};
            inlineDrafts.add(persist);
            LinearLayout preview=column();fields.addView(preview);
            LinearLayout actions=new LinearLayout(this);actions.setGravity(Gravity.END|Gravity.CENTER_VERTICAL);fields.addView(actions);
            renderQuestionImages(preview,pictures,false,persist);
            if(questionImagesSupported(question))iconButton(actions,R.drawable.ic_paperclip,"Bilder hinzufügen",()->pickQuestionImage(uri->{
                if(!fields.isAttachedToWindow())return;
                try{appendImage(uri,pictures);persist.run();renderQuestionImages(preview,pictures,false,persist);}
                catch(Exception failure){toast(failure.getMessage());}
            }));
            Button submit=FactoryStyle.button(this,"Antwort senden",true);actions.addView(submit);
            submit.setOnClickListener(v->{try{persist.run();sendAnswer(question,editor.answer(),pictures);}catch(Exception e){toast(e.getMessage());}});
        }catch(Exception e){android.util.Log.w("YoloForge","Inline question could not be opened",e);toast("Rückfrage konnte nicht geöffnet werden.");}
    }
    private void archive(String id,long after,Long revision) {
        archive(id,after,revision,this::showSection);
    }
    private JSONObject commandProject(JSONObject command){
        JSONObject stream=find("streams",IntentFlow.field(command,"stream_id"));
        return find("projects",IntentFlow.field(stream,"project_id"));
    }
    private void archive(String id,long after,Long revision,Runnable back) {
        LinearLayout header=screen("Archiv",back,commandProject(find("commands",id)));
        archiveCommand=id;archiveAfter=after;archiveRevision=revision;
        ImageButton actions=iconButton(header,R.drawable.ic_dots_three,"OpenCode-Aktionen",null);
        OverflowMenu.bind(actions,menu->{
            String blocked="Der archivierte OpenCode-Verlauf ist schreibgeschützt.";
            menu.action("Modell ändern",0,blocked,()->{});
            menu.action("MCPs ändern",0,blocked,()->{});
        });
        loading(revision!=null?"Die Archivseite wird gerade geladen.":"Das Archiv wird gerade geladen.");
        int started=generation;
        background(()->{
            JSONObject result=api().request("GET","/v1/commands/"+id+"/archive?after="+after+(revision==null?"":"&through_revision="+revision),null);
            JSONObject state=result.optJSONObject("status");long frozen=revision==null?(state==null?0:state.optLong("revision")):revision;
            JSONArray entries=result.getJSONArray("entries");long next=result.getLong("next_after");
            if(entries.length()>0 && next<=after)throw new Exception("Archivcursor ist nicht fortgeschritten");
            JSONArray supplements;
            try{supplements=api().request("GET","/v1/commands/"+id+"/files?through_revision="+frozen,null).getJSONArray("files");}
            catch(Api.HttpFailure error){if(error.status!=404)throw error;supplements=new JSONArray();}
            if(supplements.length()>16)throw new Exception("Ungueltiger Archivdateiindex");
            final JSONArray blobs=supplements;
            ui(()->{if(generation!=started)return;archiveRevision=frozen;
                message("Archivstand "+frozen+(state!=null && state.optBoolean("final_scan_complete")?" · Scan abgeschlossen":" · noch unvollstaendig"));
                JSONObject termination=result.optJSONObject("termination");if(termination!=null && termination.optBoolean("archive_may_be_incomplete"))text("Die Runtime wurde mit moeglicherweise unvollstaendigem Archiv beendet.");
                for(int i=0;i<entries.length();i++){JSONObject entry=entries.optJSONObject(i);if(entry==null)continue;JSONObject msg=entry.optJSONObject("message");if(msg==null)continue;
                    text("Nachricht "+msg.optString("id")+" · Revision "+entry.optLong("sample_revision"));
                    try{text(ArchiveContent.render(msg));for(JSONObject attachment:ArchiveContent.files(msg)){
                        String label=attachment.optString("name","Anhang");if(!"captured".equals(attachment.optString("status"))){text(label+" · nicht verfuegbar");continue;}
                        button("Anhang speichern: "+label,()->chooseArchiveFile(attachment));
                        if(previewableImage(attachment))archiveThumbnail(page,attachment);
                    }}catch(Exception e){text("Archivinhalt ungueltig: "+e.getMessage());}
                    for(int j=0;j<blobs.length();j++){JSONObject blob=blobs.optJSONObject(j);if(blob==null || !blob.optString("message_id").equals(msg.optString("id")))continue;
                        try{JSONObject descriptor=new JSONObject().put("status","stored_blob").put("command_id",id).put("name",blob.optString("name")).put("blob",blob);
                            button("Archivdatei speichern: "+blob.optString("name")+" ("+blob.optLong("bytes")+" Bytes)",()->chooseArchiveFile(descriptor));
                            if(previewableImage(blob))archiveThumbnail(page,descriptor);
                        }catch(Exception e){text("Ungueltiger Dateiindex");}
                    }
                }
                if(entries.length()==0)text("Ende des Archivs");else button("Naechste Seite",()->archive(id,next,frozen,back));
                if(after>0)button("Zum Anfang",()->archive(id,0,frozen,back));
                button("Neuen Archivstand laden",()->archive(id,0,null,back));
            });
        });
    }
    static boolean previewableImage(JSONObject file){
        return List.of("image/png","image/jpeg","image/gif","image/webp").contains(file.optString("mime"));
    }
    private void previewArchiveImage(JSONObject descriptor){
        previewImage(descriptor,false);
    }
    private void archiveThumbnail(LinearLayout target,JSONObject descriptor){
        ImageView image=ImageAttachments.thumbnail(this,descriptor,()->{
            if(!"stored_blob".equals(descriptor.optString("status")))return ArchiveContent.bytes(descriptor);
            if(descriptor.getJSONObject("blob").getLong("bytes")>16L*1024*1024)throw new java.io.IOException("Image exceeds preview limit");
            java.io.File file=ArchiveBlobs.download(api(),descriptor,getCacheDir());
            try(var in=new java.io.FileInputStream(file)){return Api.read(in,16*1024*1024);}
            finally{file.delete();}
        },()->previewArchiveImage(descriptor));
        target.addView(image,new LinearLayout.LayoutParams(dp(80),dp(80)));
    }
    private void previewImage(JSONObject descriptor,boolean promptAttachment){
        previewImage(descriptor,promptAttachment,null);
    }
    private void previewImage(JSONObject descriptor,boolean promptAttachment,Runnable remove){
        if(archiveImageDialog!=null)return;
        int started=generation;
        Dialog dialog=new Dialog(this);
        archiveImageDialog=dialog;
        dialog.requestWindowFeature(android.view.Window.FEATURE_NO_TITLE);
        dialog.setOnDismissListener(d->{
            archiveImageDialog=null;
            if(!foreground||isDestroyed())return;
            if(snapshotDirty)scheduleEventRefresh(250);
            if(liveConversation!=null)liveConversation.request(false);
        });
        LinearLayout content=column();content.setPadding(dp(16),dp(12),dp(16),dp(16));
        content.setBackground(fill(this,PANEL,8));
        LinearLayout heading=new LinearLayout(this);heading.setGravity(Gravity.CENTER_VERTICAL);
        String name=descriptor.optString("name","Bild");
        TextView title=label(this,name,17,TEXT);truncate(title);
        heading.addView(title,new LinearLayout.LayoutParams(0,-2,1));
        if(remove!=null)iconButton(heading,R.drawable.ic_trash,"Bild entfernen: "+name,()->{
            dialog.dismiss();remove.run();
        });
        iconButton(heading,R.drawable.ic_x,"Bildvorschau schließen",dialog::dismiss);
        content.addView(heading);
        ImageView image=new ImageView(this);
        image.setScaleType(ImageView.ScaleType.FIT_CENTER);image.setContentDescription("Bildvorschau: "+name);
        int height=(int)(getResources().getDisplayMetrics().heightPixels*.63f);
        content.addView(image,new LinearLayout.LayoutParams(-1,height));
        image.setVisibility(View.GONE);
        ProgressBar loading=new ProgressBar(this);
        LinearLayout.LayoutParams progressSize=new LinearLayout.LayoutParams(dp(32),dp(32));
        progressSize.gravity=Gravity.CENTER;content.addView(loading,progressSize);
        dialog.setContentView(content);dialog.show();
        if(dialog.getWindow()!=null){
            dialog.getWindow().setBackgroundDrawableResource(android.R.color.transparent);
            dialog.getWindow().setLayout(Math.min(getResources().getDisplayMetrics().widthPixels-dp(32),dp(860)),-2);
        }
        previewWorker.execute(()->{
            java.io.File file=null;
            try{
                byte[] inline=null;
                if(promptAttachment)inline=promptImageBytes(descriptor);
                else if("stored_blob".equals(descriptor.optString("status"))){
                    if(descriptor.getJSONObject("blob").getLong("bytes")>16L*1024*1024)throw new java.io.IOException("Image exceeds preview limit");
                    file=ArchiveBlobs.download(api(),descriptor,getCacheDir());
                }else inline=ArchiveContent.bytes(descriptor);
                var bitmap=decodePreviewBitmap(file,inline,2048);
                ui(()->{
                    if(archiveImageDialog!=dialog||generation!=started){bitmap.recycle();return;}
                    loading.setVisibility(View.GONE);image.setImageBitmap(bitmap);image.setVisibility(View.VISIBLE);
                });
            }catch(Exception e){
                ui(()->{if(archiveImageDialog==dialog){dialog.dismiss();toast(promptAttachment?"Bildvorschau nicht verfügbar.":
                    "Bildvorschau nicht verfügbar. Der Anhang kann im Archiv gespeichert werden.");}});
            }finally{if(file!=null)file.delete();}
        });
    }
    private static byte[] promptImageBytes(JSONObject image) throws Exception {
        String encoded=image.getString("data");
        int limit=4*1024*1024;
        if(encoded.length()>limit*4/3+4)throw new java.io.IOException("Image exceeds preview limit");
        byte[] bytes=Base64.decode(encoded,Base64.DEFAULT);
        if(bytes.length>limit)throw new java.io.IOException("Image exceeds preview limit");
        return bytes;
    }
    private static android.graphics.Bitmap decodePreviewBitmap(java.io.File file,byte[] inline,int maxSide) throws java.io.IOException {
        var options=new android.graphics.BitmapFactory.Options();options.inJustDecodeBounds=true;
        decodeBitmap(file,inline,options);
        if(options.outWidth<=0||options.outHeight<=0||options.outWidth>8192||options.outHeight>8192)
            throw new java.io.IOException("Invalid image dimensions");
        options.inJustDecodeBounds=false;options.inSampleSize=1;
        while(Math.max(options.outWidth,options.outHeight)/options.inSampleSize>maxSide)options.inSampleSize*=2;
        var bitmap=decodeBitmap(file,inline,options);
        if(bitmap==null)throw new java.io.IOException("Invalid image data");
        return bitmap;
    }
    private static android.graphics.Bitmap decodeBitmap(java.io.File file,byte[] inline,android.graphics.BitmapFactory.Options options){
        return file==null?android.graphics.BitmapFactory.decodeByteArray(inline,0,inline.length,options):
            android.graphics.BitmapFactory.decodeFile(file.getPath(),options);
    }
    private void chooseArchiveFile(JSONObject file){try{
        if("stored_blob".equals(file.optString("status")))ArchiveBlobs.validate(file);else ArchiveContent.bytes(file);
        vault.put("archive-export",new JSONObject().put("base",api().base).put("file",file));
        launchDocument(new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("application/octet-stream").putExtra(Intent.EXTRA_TITLE,ArchiveContent.safeName(file.optString("name"))),12);
    }catch(Exception e){message(e.getMessage());}}
    private void exportArchiveFile(android.net.Uri uri){background(()->{
        JSONObject pending=vault.get("archive-export");if(pending==null)throw new Exception("Kein Anhang zum Export gespeichert");
        if(!api().base.equals(pending.getString("base")))throw new Exception("Anhang gehoert zu einer anderen Factory");
        JSONObject file=pending.getJSONObject("file");
        if("stored_blob".equals(file.optString("status"))){
            java.io.File temporary=ArchiveBlobs.download(api(),file,getCacheDir());
            try(var in=new java.io.FileInputStream(temporary);var out=getContentResolver().openOutputStream(uri,"wt")){
                if(out==null)throw new Exception("Ausgabedatei nicht verfuegbar");byte[] buffer=new byte[65536];int n;while((n=in.read(buffer))!=-1)out.write(buffer,0,n);out.flush();
            }finally{temporary.delete();}
        }else{
            byte[] bytes=ArchiveContent.bytes(file);
            try(var out=getContentResolver().openOutputStream(uri,"wt")){if(out==null)throw new Exception("Ausgabedatei nicht verfuegbar");out.write(bytes);out.flush();}
        }
        vault.put("archive-export",null);ui(()->message("Anhang gespeichert und SHA256 geprueft"));
    });}
    private static final int TAB_LIST_GAP=12;
    private void addFilterTab(LinearLayout tabs,String title,int count,boolean active,Runnable action){
        Button tab=FactoryStyle.filterTab(this,title,count);
        if(count<0)tab.setText(title);
        FactoryStyle.selectFilterTab(tab,active);
        LinearLayout.LayoutParams params=new LinearLayout.LayoutParams(0,dp(44),1);
        if(tabs.getChildCount()>0)params.setMarginStart(dp(6));
        tabs.addView(tab,params);
        tab.setOnClickListener(v->action.run());
    }
    private void addTabs(LinearLayout tabs,int topMargin){
        LinearLayout.LayoutParams params=new LinearLayout.LayoutParams(-1,-2);
        params.topMargin=dp(topMargin);
        params.bottomMargin=dp(TAB_LIST_GAP);
        page.addView(tabs,params);
    }
    private void emptyList(LinearLayout list,String message){
        TextView empty=label(this,message,15,MUTED);
        empty.setGravity(Gravity.CENTER);
        empty.setPaddingRelative(dp(16),dp(32),dp(16),dp(20));
        list.addView(empty,new LinearLayout.LayoutParams(-1,-2));
    }
    private static String detailPreview(String text){
        // Ellipsizing a TextView does not bound the input passed to layout or accessibility.
        int end=512;
        if(text.length()<=end)return text;
        if(Character.isSurrogatePair(text.charAt(end-1),text.charAt(end)))end--;
        return text.substring(0,end)+"…";
    }
    static boolean questionOpen(JSONObject q){
        if(q==null||IntentFlow.factoryHandoff(q))return false;
        String state=q.optString("state");
        return "rejected".equals(state) || "pending".equals(state) && !"automation pending".equals(q.optString("orchestration_note"));
    }
    private boolean offlineRestartAvailable(JSONObject ticket){
        return online&&ticket!=null&&snapshot!=null&&snapshot.optBoolean("_runner_offline")
            &&ticket.optString("id").equals(IntentFlow.field(snapshot.optJSONObject("_query"),"intent"));
    }
    private void confirmOfflineRestart(JSONObject ticket){
        compactConfirmation("Neustart bestätigen",
            "Der ursprüngliche Runner ist offline. Der Neustart verwendet einen bestätigten Checkpoint oder den verfügbaren Projektstand. Nur auf dem Original-Runner vorhandene Änderungen und die native Session werden nicht übertragen.",
            "Neu starten",()->{try{intentAction("POST","/v1/tasks/"+ticket.getString("id")+"/restart-offline",
                new JSONObject().put("expected_revision",ticket.getLong("revision")));}
                catch(Exception failure){toast("Neustart konnte nicht angefordert werden.");}});
    }
    private void renderIntentRecovery(LinearLayout target,IntentRecovery recovery,JSONObject ticket){
        JSONObject p=recovery.problem();
        sectionLabel(target,"Problem");target.addView(label(this,p.optString("reason"),14,TEXT));
        if(!recovery.active())return;
        JSONObject mcp=p.optJSONObject("mcp");
        if(mcp!=null){
            target.addView(label(this,"MCP-Einstellungen lassen sich am Desktop öffnen.",14,MUTED));
            if(mcp.optBoolean("optional"))button(target,"Ohne dieses MCP starten",()->{
                try{intentAction("POST","/v1/tasks/"+ticket.getString("id")+"/skip-blocked-mcp",new JSONObject()
                    .put("expected_revision",ticket.getLong("revision")).put("previous_command",p.getString("command_id"))
                    .put("mcp_id",mcp.getString("id")));}
                catch(Exception e){toast("MCP konnte nicht abgewählt werden.");}
            });
        }
        String suggested=switch(p.optString("solution")){
            case "continue_session" -> "In derselben Session fortsetzen";
            case "retry_workspace" -> "Worktree erneut vorbereiten";
            case "reassign_session" -> "Andere Session wählen lassen";
            case "retry_integration" -> "Merge erneut starten";
            default -> "";
        };
        if(!suggested.isEmpty()){
            target.addView(label(this,"Vorschlag: "+suggested,14,MUTED));
            button(target,"Lösung annehmen",()->compactConfirmation("Lösung annehmen",suggested,"Annehmen",()->problemAction(ticket,p,"accept-solution")));
        }else if(recovery.retry())button(target,"Erneut einreihen",()->retryIntent(ticket,recovery.command()));
        if(recovery.done())button(target,"Als umgesetzt bestätigen",()->showIntentStateConfirmation(ticket,true));
        if(recovery.cancel())button(target,"Intent abbrechen",()->showIntentStateConfirmation(ticket,false));
        if(recovery.draft())button(target,"Zurück zum Entwurf",()->compactConfirmation("Zurück zum Entwurf",
            "Der Runner verwirft die alte Session und ihren Worktree. Prompt, Anhänge und bereits übernommene Änderungen bleiben erhalten.",
            "Zurücksetzen",()->problemAction(ticket,p,"return-to-draft")));
    }
    private void problemAction(JSONObject ticket,JSONObject problem,String action){
        try{intentAction("POST","/v1/tasks/"+ticket.getString("id")+"/"+action,new JSONObject()
            .put("expected_revision",ticket.getLong("revision")).put("previous_command",problem.getString("command_id")));}
        catch(Exception e){toast("Lösung konnte nicht angefordert werden.");}
    }
    private void permission(JSONObject q,String decision){try{sendAnswer(q,new JSONObject().put("decision",decision));}catch(Exception e){message(e.getMessage());}}
    private JSONObject answerRequest(JSONObject q,JSONObject answer)throws JSONException{
        return newRequest().put("expected_revision",q.getLong("revision")).put("answer",answer);
    }
    private void sendAnswer(JSONObject q,JSONObject answer)throws Exception{
        sendAnswer(q,answer,List.of());
    }
    private void sendAnswer(JSONObject q,JSONObject answer,List<JSONObject> pictures)throws Exception{
        IntentFlow flow=new IntentFlow(snapshot);
        JSONObject ticket=flow.sessionIntent(IntentFlow.root(flow.find("commands",q.optString("command_id"))));
        JSONObject clarification=flow.find("tickets",IntentFlow.field(IntentFlow.child(q.optJSONObject("external"),"payload"),"ticket_id"));
        if(IntentFlow.intentClarification(q,clarification))ticket=clarification;
        if(ticket!=null&&!IntentFlow.permits(ticket,"answer")){toast("Der Intent-Zustand erlaubt derzeit keine Antwort.");return;}
        JSONObject body=answerRequest(q,answer);
        if(!pictures.isEmpty())body.put("images",new JSONArray(pictures));
        write("/v1/questions/"+q.getString("id")+"/answer",body);
        if(liveConversation!=null)liveConversation.renderMessages();
    }
    private void write(String path,JSONObject body)throws Exception {
        write("POST",path,body);
    }
    private void write(String method,String path,JSONObject body)throws Exception {
        write(method,path,body,null);
    }
    private void write(String method,String path,JSONObject body,String draftPath)throws Exception {
        if(!compatibleIntentSnapshot(false)){toast(new IntentFlow.IncompatibleServer().getMessage());return;}
        if(vault.get("pending")!=null){deliveryNotice();return;}
        if("POST".equals(method)&&path.startsWith("/v1/directs/")&&path.endsWith("/prompt"))
            android.util.Log.i("YoloForge","direct_start event=sent client=android command="+body.getString("request_id")+" at_ms="+System.currentTimeMillis());
        new Outbox(vault).prepare(api(),method,path,body,draftPath);
        if(path.equals("/v1/projects")||path.startsWith("/v1/projects/")){
            String reason=path.equals("/v1/projects")?"Das Projekt wird gerade angelegt."
                :path.endsWith("/pause")?body.optBoolean("paused")?"Das Projekt wird gerade pausiert.":"Das Projekt wird gerade fortgesetzt."
                :releaseMutationPath(path)?"Der Release-Auftrag wird gerade übermittelt."
                 :ProjectAutomation.mergerPrompt(path)||ProjectAutomation.mergerRetry(path)?"Der Integrator-Auftrag wird gerade übermittelt."
                :ProjectSync.targetRemoval(method,path)?"Die Registrierung der lokalen Kopie wird gerade entfernt."
                :"DELETE".equals(method)?"Das Projekt wird gerade gelöscht.":"Die Projekteinstellungen werden gerade gespeichert.";
            retry(reason);
        }else retry("accept".equals(body.optString("action"))||sessionPromptPath(path)||liveConversation!=null&&path.startsWith("/v1/questions/")
            ?null:"Der gespeicherte Auftrag wird gerade übermittelt.");
    }
    private void deliveryNotice(){
        try{
            JSONObject pending=vault.get("pending");
            if(pending!=null&&!api().base.equals(pending.getString("base"))){
                toast("Verbinde dich mit der Factory der gespeicherten Anfrage: "+pending.getString("base"));return;
            }
        }catch(Exception ignored){}
        if(!online)toast("Der Auftrag bleibt gespeichert. Stelle die Verbindung zur Factory wieder her.");
    }
    private boolean clearSentDraft(String key,JSONObject content,JSONObject attachments,String... fields)throws Exception{
        synchronized(Vault.class){
            JSONObject draft=vault.get(key);
            if(!SentDraft.matches(draft,content,attachments,fields))return false;
            vault.put(key,null);return true;
        }
    }
    private boolean reconcileDelivery(String endpoint,boolean reconnected){
        if(!compatibleIntentSnapshot(false)||deliveryInFlight||!reconnected&&android.os.SystemClock.elapsedRealtime()<nextDeliveryAttempt)return false;
        try{
            JSONObject pending=vault.get("pending");
            if(pending==null||!endpoint.equals(pending.optString("base"))||!endpoint.equals(api().base))return false;
            deliver(null,true);return true;
        }catch(Exception failure){android.util.Log.w("YoloForge","Could not read saved request",failure);return false;}
    }
    private void retry(String reason){deliver(reason,false);}
    private void deliver(String reason,boolean reconcile){
        if(!compatibleIntentSnapshot(false)||deliveryInFlight)return;
        deliveryInFlight=true;
        nextDeliveryAttempt=android.os.SystemClock.elapsedRealtime()+15000;
        if(reason!=null)loading(reason);
        int started=generation;
        background(()->{try{
        JSONObject pending=vault.get("pending");if(pending==null){ui(()->message(""));return;}Api client=api();
        if(!client.base.equals(pending.getString("base")))return;
        String path=pending.getString("path"), method=pending.optString("method","POST");
        boolean create=path.equals("/v1/projects"), releaseMutation=releaseMutationPath(path);
        boolean directArchive="POST".equals(method)&&path.matches("/v1/directs/[^/]+/archive");
        boolean mergerPrompt=ProjectAutomation.mergerPrompt(path),mergerRetry=ProjectAutomation.mergerRetry(path);
        boolean agentCleanup=path.startsWith("/v1/projects/")&&path.contains("/agents/")
            &&(path.endsWith("/cleanup")||path.endsWith("/engineer/reset"));
        boolean projectMutation=create||path.startsWith("/v1/projects/")&&!releaseMutation&&!mergerPrompt&&!mergerRetry&&!agentCleanup&&!ProjectSync.targetRemoval(method,path);
        JSONObject result;
        try{result=new Outbox(vault).send(client,reconcile);}
        catch(Exception failure){
            android.util.Log.w("YoloForge","Request delivery failed",failure);
            boolean rejected=failure instanceof Api.HttpFailure e && Outbox.rejected(e.status);
            String requestId=pending.getJSONObject("body").getString("request_id");
            ui(()->{
                try{if(!client.base.equals(api().base))return;}catch(Exception ignored){return;}
                if(path.startsWith("/v1/tasks/")&&path.endsWith("/action")
                    &&"accept".equals(pending.optJSONObject("body").optString("action"))){
                    String key=client.base+":"+path.split("/")[3];
                    overviewDismissals.failed(key,failure.getMessage()==null?"Intent-Aktion konnte nicht ausgeführt werden.":failure.getMessage());
                    animateOverviewUpdate();
                }
                if(generation==started&&reason!=null)message("");
                if(failure instanceof IntentFlow.IncompatibleServer){
                    reportReadFailure(failure,"");
                }else if(failure instanceof Api.HttpFailure e && e.status==401){
                    if(!requestId.equals(deliveryAuthNotice)){
                        deliveryAuthNotice=requestId;
                        toast("Die Anfrage bleibt gespeichert. Melde dich erneut bei derselben Factory an.");
                    }
                }else if(rejected){
                     toast(mergerPrompt?"Die Factory hat den Integrator-Prompt abgelehnt ("+failure.getMessage()+"). Der Entwurf bleibt erhalten."
                         :mergerRetry?"Die Factory hat die Integrator-Wiederholung abgelehnt ("+failure.getMessage()+")."
                        :agentCleanup?(path.endsWith("/engineer/reset")?getString(R.string.engineer_reset_failed)
                            :"Alte Sessions konnten nicht zum Löschen eingereiht werden: ")+failure.getMessage()
                        :projectMutation?"Öffne die Projekteinstellungen und prüfe den aktuellen Projektstatus."
                         :path.equals("/v1/directs")?"Chat konnte nicht angelegt werden: "+failure.getMessage()
                         :releaseMutation?failure.getMessage()
                         :path.endsWith("/session-options")?"Session-Einstellungen wurden nicht gespeichert: "+failure.getMessage()
                         :directArchive?"Chat konnte nicht archiviert werden: "+failure.getMessage()
                        :"DELETE".equals(method)&&path.startsWith("/v1/directs/")?"Chat konnte nicht gelöscht werden: "+failure.getMessage()
                         :sessionPromptPath(path)?"Prompt nicht gesendet: "+failure.getMessage()+". Der Entwurf bleibt erhalten."
                        :path.startsWith("/v1/questions/")?"Öffne die Frage erneut und prüfe, ob sie noch offen ist."
                         :"Öffne den betroffenen Intent oder die Session erneut und prüfe den aktuellen Status. Entwürfe bleiben erhalten.");
                     if(generation==started&&sessionPromptPath(path)){
                         if(liveConversation!=null)liveConversation.renderMessages();
                         refresh();
                      }
                     if(liveConversation!=null&&path.startsWith("/v1/questions/"))liveConversation.answerRejected(path);
                }
            });
            return;
        }
        if(path.startsWith("/v1/tasks/")&&path.endsWith("/action")
            &&"accept".equals(pending.optJSONObject("body").optString("action"))){
            ui(()->{
                try{if(!client.base.equals(api().base))return;}catch(Exception ignored){return;}
                String key=client.base+":"+path.split("/")[3];
                overviewDismissals.succeeded(key);
                animateOverviewUpdate();markSnapshotDirty();
            });
        }
        if(agentCleanup){
            ui(()->{if(generation==started){
                loading(false);
                if(path.endsWith("/agents/engineer/cleanup")||path.endsWith("/agents/engineer/reset")){
                    if(liveConversation!=null)liveConversation.requestSnapshot();
                    toast(getString(R.string.engineer_reset_saved));
                }else if(path.endsWith("/agents/merger/cleanup")){
                    if(mergerTimeline!=null)mergerTimeline.page(0);
                }else{projectAgents();toast("Aufräumauftrag gespeichert.");}
            }});
            return;
        }
        if(mergerPrompt||mergerRetry){
            JSONObject submitted=pending.getJSONObject("body");
            ui(()->{
                if(generation==started&&reason!=null)loading(false);
                try{
                    if(!client.base.equals(api().base))return;
                    MergerTimeline active=mergerTimeline;
                     if(mergerPrompt)clearSentDraft(sessionDraftKey(client.base,path),submitted,submitted,"prompt");
                    if(active!=null&&path.startsWith("/v1/projects/"+active.project+"/merger/"))active.schedule(0);
                     toast(mergerPrompt?"Früherer Integrator-Prompt eingereiht.":"Integrator-Wiederholung angefordert.");
                 }catch(Exception failure){toast("Auftrag übermittelt. Der lokale Integrator-Entwurf konnte nicht abgeglichen werden.");}
            });return;
        }
        if(path.startsWith("/v1/questions/")){
            ui(()->{
                if(generation==started&&reason!=null)loading(false);
                if(liveConversation!=null)liveConversation.requestSnapshot();
                else if(generation==started)refresh();
            });return;
        }
        if(path.startsWith("/v1/tasks/")&&path.endsWith("/discussion")&&result!=null&&
            "implement".equals(pending.getJSONObject("body").optString("action"))){
            String id=result.optString("id");
            if(path.equals("/v1/tasks/"+id+"/discussion")) {
                ui(()->{
                    LiveConversation live=liveConversation;
                    boolean sameDiscussion=live!=null&&live.controls!=null&&
                        id.equals(IntentFlow.field(live.controls.discussion(),"id"));
                    if(generation!=started||(!id.equals(openTicket)&&!sameDiscussion)||live!=null&&live.reply!=null){
                        if(generation==started&&reason!=null)loading(false);
                        markSnapshotDirty();return;
                    }
                    session(null,result,live==null?()->intentDetails(result):live.back,result.optLong("revision"));
                });
                return;
            }
        }
        boolean converting=path.startsWith("/v1/directs/")&&path.contains("/finish/intent/");
        if("DELETE".equals(method)&&path.startsWith("/v1/tasks/")&&pending.has("draft_path")){
            String key=pending.getString("draft_path");
            ui(()->{try{
                if(!client.base.equals(api().base))return;
                if(composing&&key.equals(draftKey()))composing=false;
                vault.put(key,null);
                toast("Entwurf gelöscht.");
                if(!composing&&generation==started)refresh();else markSnapshotDirty();
            }catch(Exception failure){loading(false);toast("Entwurf gelöscht. Die lokale Kopie konnte nicht entfernt werden.");}});
            return;
        }
        if("/v1/tasks/submit".equals(path)||"/v1/tasks/submit-with-model".equals(path)||converting){
            String directAction=DirectAction.confirmedFollowUp(pending);
            if(!directAction.isEmpty())getPreferences(MODE_PRIVATE).edit().putBoolean(directAction,true).apply();
            JSONObject submitted=pending.getJSONObject("body");
            JSONObject submission=submitted.has("submission")?submitted.getJSONObject("submission"):submitted,task=submission.getJSONObject("task");
            JSONObject attachments=new JSONObject().put("images",task.optJSONArray("images")).put("files",submission.optJSONArray("files"));
            String targetProject=task.getString("project_id");
            String key=converting?"direct-intent-draft:"+client.base+":"+path.split("/")[3]:
                task.isNull("id")?"draft:"+client.base+":"+targetProject:editDraftKey(client.base,task.getString("id"));
            ui(()->{try{
                if(!client.base.equals(api().base))return;
                boolean active=composing&&key.equals(draftKey());
                if(active)saveDraft();
                JSONObject submittedDraft=new JSONObject().put("prompt",task.optString("prompt"))
                    .put("include_project_knowledge",submission.optBoolean("include_project_knowledge"))
                    .put("grill_me",submission.optBoolean("grill_me"))
                    .put("requested_runner",IntentFlow.field(submission.optJSONObject("runner_selection"),"runner_id"))
                    .put("implementer",submitted.opt("implementer"))
                    .put("local_mcps",submitted.opt("local_mcps"));
                boolean cleared=clearSentDraft(key,submittedDraft,attachments,"prompt","include_project_knowledge","grill_me",
                    "requested_runner","implementer","local_mcps");
                 toast(converting&&result!=null&&IntentFlow.state(result)==IntentState.Done?"Intent archiviert."
                     :submission.optBoolean("draft")?"Entwurf gespeichert."
                    :!task.isNull("id")&&submission.optString("edit_token").isEmpty()?"Intent gespeichert.":"Intent eingereiht.");
                if(active&&cleared){
                    composing=false;
                    convertingDirect=null;convertingSource=null;
                    if(pending.optBoolean("next_intent")){
                        // When submitting an existing draft, don't overwrite an independent new-intent draft.
                        String newKey="draft:"+client.base+":"+targetProject;
                        restoreCompose=true;
                        if(vault.get(newKey)!=null)toast("Der lokale Entwurf für dieses Projekt bleibt geöffnet.");
                    }else if(task.isNull("id")){
                        section=Section.INTENTS;
                    }
                    refresh();
                }else if(generation==started){
                    if(!composing&&inlineDrafts.isEmpty()){
                        refresh();
                    }else if(reason!=null){
                        loading(false);
                    }
                }
            }catch(Exception failure){
                if(generation==started)loading(false);
                android.util.Log.w("YoloForge","Could not clear submitted intent draft",failure);
                toast("Intent übermittelt, der lokale Entwurf konnte nicht abgeglichen werden.");
            }});return;
        }
        if(sessionPromptPath(path)&&result!=null){
            boolean queued=path.endsWith(QUEUED_PROMPT);
            boolean restartImplementation=path.endsWith(IMPLEMENTATION_PROMPT);
            boolean reopen=restartImplementation||path.endsWith(DISCUSSION_PROMPT);
            if(reopen&&!(restartImplementation
                ?path.equals(implementationPromptPath(result))&&IntentFlow.state(result)==IntentState.ImplementationQueued
                :path.equals(discussionPromptPath(result))&&IntentFlow.discussionIntent(result)))
                throw new IllegalStateException("Unexpected completed session prompt reply");
            JSONObject manualCommand=result.optJSONObject("command");
            String command=reopen?"":queued?result.getString("command_id"):path.endsWith(MANUAL_PROMPT)
                ?(manualCommand==null?result:manualCommand).getString("id"):IntentFlow.field(result,"current_command_id");
            JSONObject sent=pending.getJSONObject("body");
            String key=sessionDraftKey(client.base,pending.optString("draft_path",path));
            clearSentDraft(key,sent,sent,"prompt");
            ui(()->{
                if(reopen&&liveConversation!=null&&liveConversation.editor!=null&&key.equals(liveConversation.editor.key)){
                    LiveConversation live=liveConversation;
                    openTicket=result.optString("id");
                    // A standalone session query stops returning the Intent as
                    // soon as its current command is detached from the old root.
                    live.followIntentScope(openTicket,live.run);
                    live.reopeningRevision=result.optLong("revision");live.reopeningPrompt=sent;live.reopeningImplementation=restartImplementation;
                    live.editor.delivered(key,sent);
                    live.normalEditorBlocker=live.reopeningBlocker();
                    if(live.editor.answerAction==null)live.showNormalPrompt();
                    live.update(new IntentFlow(snapshot),live.run,live.ticket,live.direct);
                    live.renderMessages();live.request(true);return;
                }
                if(path.startsWith("/v1/directs/")&&new IntentFlow(snapshot).directPromptQueue(result))
                    rememberSentPrompt(sent.optString("request_id"),key,sent,false);
                else if(path.startsWith("/v1/directs/")&&result.isNull("root_command_id"))preparingDirectPrompts.put(result.optString("id"),sent);
                 else if(!command.isEmpty())rememberSentPrompt(command,key,sent,queued&&!result.optBoolean("continuation"));
                if(liveConversation!=null&&liveConversation.editor!=null){
                    liveConversation.editor.delivered(key,sent);
                    if(path.startsWith("/v1/directs/")&&result.optString("id").equals(liveConversation.directId)
                        &&liveConversation.direct!=null&&liveConversation.direct.isNull("selection")){
                        liveConversation.direct=result;
                        liveConversation.updateDirect(new IntentFlow(snapshot));
                    }
                    liveConversation.renderMessages();
                }
                if(generation==started){
                    if(liveConversation!=null)liveConversation.requestSnapshot();else refresh();
                }
            });return;
        }
        if(directArchive&&result!=null){
            ui(()->{
                try{if(!client.base.equals(api().base))return;}catch(Exception ignored){return;}
                if(generation==started&&reason!=null)loading(false);
                markSnapshotDirty();
                LiveConversation live=liveConversation;
                if(live!=null&&Objects.equals(live.directId,result.optString("id"))){
                    live.update(new IntentFlow(snapshot),live.run,null,result);
                    live.requestSnapshot();
                }
                toast("Chat archiviert.");
            });return;
        }
        if("DELETE".equals(method)&&path.matches("/v1/directs/[^/]+")&&result!=null){
            ui(()->{
                try{if(!client.base.equals(api().base))return;}catch(Exception ignored){return;}
                if(generation==started&&reason!=null)loading(false);
                markSnapshotDirty();
                if(generation==started&&Objects.equals(openDirect,result.optString("id"))){openDirect=null;showSection();}
                toast("Chat gelöscht.");
            });return;
        }
        if(ProjectSync.targetRemoval(method,path)){
            ui(()->{
                try{if(!client.base.equals(api().base))return;}catch(Exception ignored){return;}
                if(generation==started&&reason!=null)loading(false);
                String project=path.split("/")[3];
                if(project.equals(projectId)){
                    syncStatus.showTargetsAfter("");
                    refreshProjectSync();
                    if(section==Section.SYNC)renderProjectSync();
                }
                toast("Registrierung entfernt. Dateien bleiben erhalten.");
            });return;
        }
        if(path.endsWith("/session-options")&&result!=null){ui(()->{
            if(generation==started&&reason!=null)loading(false);
            toast("Session-Einstellungen gespeichert.");
        });return;}
        if((releaseMutation||path.equals("/v1/directs"))&&result!=null){
            ui(()->{
                if(reconcile&&generation!=started)return;
                if(path.endsWith("/release-agent")||path.endsWith("/project-engineer")||path.equals("/v1/directs")){
                    if(generation!=started||!Objects.equals(projectId,IntentFlow.field(result,"project_id"))){
                        if(generation==started)loading(false);
                        markSnapshotDirty();return;
                    }
                    openDirect=result.optString("id");
                    directSession(result);
                    return;
                }
                if("POST".equals(method)&&generation==started&&path.equals("/v1/projects/"+projectId+"/releases")){
                    loading(false);openRelease(result.optString("id"),result);
                }else if("DELETE".equals(method)&&releaseOutput!=null&&releaseOutput.path.equals(path)){
                    loading(false);releaseOutput.load();
                }else refresh();
                if(releaseMutation&&path.endsWith("/releases")&&"running".equals(result.optString("status")))toast("Release-Auftrag angenommen.");
            });return;
        }
        if(path.endsWith("/manual")||path.endsWith("/discussion")){
            ui(()->{
                if(reconcile&&generation!=started)return;
                IntentFlow flow=new IntentFlow(snapshot);
                JSONObject run=openRun==null?null:find("commands",openRun);
                if(run!=null){JSONObject latest=flow.latestRun(IntentFlow.root(run));if(latest!=null)openRun=latest.optString("id");}
                if(path.endsWith("/discussion"))switch(IntentFlow.field(pending.optJSONObject("body"),"action")){
                    case "close" -> toast("Diskussion abgeschlossen.");
                    case "resume" -> toast("Diskussion fortgesetzt.");
                    case "implement" -> toast("Umsetzung eingereiht.");
                }
                refresh();
            });return;
        }
        if(path.startsWith("/v1/tasks/")&&path.endsWith("/edit")&&result!=null){
            JSONObject ticket=result.getJSONObject("ticket");String token=result.getString("edit_token"),id=ticket.getString("id");
            boolean queued=pending.getJSONObject("body").optBoolean("keep_queued");
            if(!path.equals("/v1/tasks/"+id+"/edit")||(IntentFlow.state(ticket)==IntentState.Draft)==queued)throw new IllegalStateException("Unexpected draft edit reply");
            String key=editDraftKey(client.base,id);
            JSONObject saved=vault.get(key);
            if(saved==null)saved=new JSONObject().put("prompt",intentPrompt(ticket)).put("images",ticket.optJSONArray("images"))
                .put("include_project_knowledge",result.optBoolean("include_project_knowledge"));
            boolean restoreInterview=!saved.has("grill_me")&&result.optBoolean("grill_me");
            if(restoreInterview)saved.put("grill_me",true);
            if(queued)token="";
            String editToken=token;
            if(!queued||saved.optJSONObject("ticket")==null)
                vault.put(key,saved.put("ticket",ticket).put("edit_token",editToken));
            else if(restoreInterview)vault.put(key,saved);
            ui(()->{
                if(reconcile&&(generation!=started||composing))return;
                JSONArray tickets=array("tickets");
                for(int i=0;i<tickets.length();i++)if(id.equals(IntentFlow.field(tickets.optJSONObject(i),"id"))){
                    try{tickets.put(i,ticket);}catch(JSONException ignored){}break;
                }
                compose(ticket,editToken);
            });return;
        }
        ui(()->{
            if(reconcile&&(generation!=started||composing||!inlineDrafts.isEmpty()))return;
            if(create||"PATCH".equals(method)){
                saveProjectDraft=null;
                projectDrafts.remove(client.base+path);
            }
            if(create && result!=null){
                if(client.base.equals(projectCreateServer)&&projectCreateDraft!=null
                    &&IntentFlow.field(pending.optJSONObject("body"),"request_id").equals(projectCreateDraft.optString("_request_id"))){
                    projectCreateDraft=null;projectCreateServer=null;
                }
                selectProject(result.optString("id"));
                try{vault.put("project-choice:"+client.base,new JSONObject().put("id",projectId));}
                catch(Exception e){toast("Projektauswahl konnte nicht gespeichert werden.");}
            }
            refresh();
            if(projectMutation&&!path.endsWith("/pause"))toast(create?"Projekt hinzugefügt.":"DELETE".equals(method)?"Projekt gelöscht.":"Projekt gespeichert.");
        });
        }finally{ui(()->{deliveryInFlight=false;if(connectionView!=null)renderConnectionState();});}});
    }
    private static boolean releaseMutationPath(String path){return path.contains("/releases")||path.endsWith("/release-agent")||path.endsWith("/project-engineer");}
    private static boolean sessionPromptPath(String path){return path.endsWith(MANUAL_PROMPT)||path.endsWith(QUEUED_PROMPT)||path.endsWith(DISCUSSION_PROMPT)||path.endsWith(IMPLEMENTATION_PROMPT)||path.startsWith("/v1/directs/")&&path.endsWith("/prompt");}
}
