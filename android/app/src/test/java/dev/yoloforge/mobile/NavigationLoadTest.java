package dev.yoloforge.mobile;

import java.net.HttpURLConnection;
import java.net.URL;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import org.junit.Test;
import static org.junit.Assert.*;

public class NavigationLoadTest {
    @Test public void delayedResponseCannotRenderAfterSelectionChanged(){
        NavigationLoad old=new NavigationLoad(),current=new NavigationLoad();
        List<Runnable> replies=new ArrayList<>();
        List<String> rendered=new ArrayList<>();
        old.start(Runnable::run,()->replies.add(NavigationLoad.delivery(()->rendered.add("old"))));
        old.cancel(Runnable::run);
        current.start(Runnable::run,()->replies.add(NavigationLoad.delivery(()->rendered.add("current"))));
        replies.get(1).run();replies.get(0).run();
        assertEquals(List.of("current"),rendered);
    }

    @Test public void navigationCancellationDoesNotDropActionDelivery(){
        List<String> rendered=new ArrayList<>();
        Runnable action=NavigationLoad.delivery(()->rendered.add("saved"));
        NavigationLoad read=new NavigationLoad();
        read.cancel(Runnable::run);action.run();
        assertEquals(List.of("saved"),rendered);
    }
    private static final class Connection extends HttpURLConnection {
        boolean disconnected;
        Connection()throws Exception{super(new URL("http://localhost/"));}
        @Override public void disconnect(){disconnected=true;}
        @Override public boolean usingProxy(){return false;}
        @Override public void connect(){}
    }

    @Test public void cancelledQueuedReadNeverStarts(){
        NavigationLoad load=new NavigationLoad();
        List<Runnable> queued=new ArrayList<>();
        AtomicBoolean ran=new AtomicBoolean();
        load.start(queued::add,()->ran.set(true));
        load.cancel(Runnable::run);
        queued.get(0).run();
        assertTrue(load.cancelled());assertFalse(ran.get());
    }

    @Test public void cancellationBeforeStartDoesNotQueueRead(){
        NavigationLoad load=new NavigationLoad();
        List<Runnable> queued=new ArrayList<>();
        load.cancel(Runnable::run);load.start(queued::add,()->fail("Cancelled read started"));
        assertTrue(queued.isEmpty());
    }

    @Test public void backInterruptsReadWithoutWaitingForDisconnect()throws Exception{
        NavigationLoad load=new NavigationLoad();
        Connection connection=new Connection();
        ExecutorService worker=Executors.newSingleThreadExecutor();
        CountDownLatch opened=new CountDownLatch(1),finished=new CountDownLatch(1);
        AtomicBoolean interrupted=new AtomicBoolean(),rejected=new AtomicBoolean();
        List<Runnable> cleanup=new ArrayList<>();
        try{
            load.start(worker,()->{
                try{
                    NavigationLoad.opened(connection);opened.countDown();
                    new CountDownLatch(1).await();
                }catch(InterruptedException expected){
                    interrupted.set(true);
                    try{NavigationLoad.opened(connection);}
                    catch(InterruptedException cancelled){rejected.set(true);}
                }finally{finished.countDown();}
            });
            assertTrue(opened.await(2,TimeUnit.SECONDS));
            load.cancel(cleanup::add);
            assertEquals(1,cleanup.size());
            assertTrue(finished.await(2,TimeUnit.SECONDS));
            assertTrue(interrupted.get());assertTrue(rejected.get());
            cleanup.get(0).run();assertTrue(connection.disconnected);
        }finally{worker.shutdownNow();}
    }

    @Test public void completedConnectionIsNotDisconnectedAgain()throws Exception{
        NavigationLoad load=new NavigationLoad();
        Connection connection=new Connection();
        load.start(Runnable::run,()->{
            try{NavigationLoad.opened(connection);NavigationLoad.closed(connection);}
            catch(InterruptedException failure){throw new AssertionError(failure);}
        });
        load.cancel(Runnable::run);
        assertFalse(connection.disconnected);
    }

    @Test public void cancellationScopeDoesNotLeakIntoOtherRequests()throws Exception{
        NavigationLoad load=new NavigationLoad();
        load.start(Runnable::run,()->{});
        load.cancel(Runnable::run);
        Connection unrelated=new Connection();
        NavigationLoad.opened(unrelated);NavigationLoad.closed(unrelated);
        assertFalse(unrelated.disconnected);
    }
}
