package dev.yoloforge.mobile;

import java.net.HttpURLConnection;
import java.util.concurrent.Executor;
import java.util.concurrent.FutureTask;

/** One cancellable navigation read; never cancels writes or other API clients. */
final class NavigationLoad {
    private static final ThreadLocal<NavigationLoad> CURRENT=new ThreadLocal<>();
    private boolean cancelled;
    private HttpURLConnection connection;
    private FutureTask<Void> task;

    void start(Executor executor,Runnable read){
        synchronized(this){
            if(cancelled)return;
            task=new FutureTask<>(()->{
                CURRENT.set(this);
                try{read.run();}finally{CURRENT.remove();}
                return null;
            });
        }
        executor.execute(task);
    }

    void cancel(Executor cleanup){
        HttpURLConnection active;
        synchronized(this){
            cancelled=true;
            if(task!=null)task.cancel(true);
            active=connection;connection=null;
        }
        // disconnect() can wait for an I/O lock. Never wait for it on the UI thread.
        if(active!=null)cleanup.execute(active::disconnect);
    }

    synchronized boolean cancelled(){return cancelled;}

    /** Capture on the read thread, check again when the UI actually consumes it. */
    static Runnable delivery(Runnable action){
        NavigationLoad owner=CURRENT.get();
        return ()->{if(owner==null||!owner.cancelled())action.run();};
    }

    static void opened(HttpURLConnection connection)throws InterruptedException{
        NavigationLoad load=CURRENT.get();
        if(load==null)return;
        synchronized(load){
            if(load.cancelled){connection.disconnect();throw new InterruptedException("Navigation cancelled");}
            load.connection=connection;
        }
    }

    static void closed(HttpURLConnection connection){
        NavigationLoad load=CURRENT.get();
        if(load!=null)synchronized(load){if(load.connection==connection)load.connection=null;}
    }
}
