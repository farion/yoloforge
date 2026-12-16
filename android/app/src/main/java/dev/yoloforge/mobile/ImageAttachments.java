package dev.yoloforge.mobile;

import android.content.Context;
import android.graphics.BitmapFactory;
import android.widget.ImageView;
import org.json.JSONObject;
import java.util.concurrent.Callable;
import java.util.concurrent.Executors;

/** Shared compact image presentation for drafts, questions and transcripts. */
final class ImageAttachments {
    private static final java.util.concurrent.ExecutorService worker=Executors.newSingleThreadExecutor();

    static ImageView thumbnail(Context context,JSONObject descriptor,Callable<byte[]> bytes,Runnable open){
        ImageView image=new ImageView(context);
        image.setBackground(FactoryStyle.interactive(context,FactoryStyle.CELL,4));
        int padding=FactoryStyle.dp(context,4);
        image.setPadding(padding,padding,padding,padding);
        image.setScaleType(ImageView.ScaleType.FIT_CENTER);
        image.setImageResource(R.drawable.ic_paperclip);
        String name=descriptor.optString("name","Bild");
        image.setTooltipText(name);
        image.setContentDescription("Bild vergrößern: "+name);
        image.setFocusable(true);
        image.setOnClickListener(v->open.run());
        worker.execute(()->{
            try{
                byte[] data=bytes.call();
                BitmapFactory.Options options=new BitmapFactory.Options();
                options.inJustDecodeBounds=true;
                BitmapFactory.decodeByteArray(data,0,data.length,options);
                if(options.outWidth<=0||options.outHeight<=0||options.outWidth>8192||options.outHeight>8192)return;
                int size=FactoryStyle.dp(context,80);
                options.inJustDecodeBounds=false;
                options.inSampleSize=1;
                while(Math.max(options.outWidth,options.outHeight)/options.inSampleSize>size*2)options.inSampleSize*=2;
                var bitmap=BitmapFactory.decodeByteArray(data,0,data.length,options);
                if(bitmap!=null)image.post(()->{
                    if(image.isAttachedToWindow())image.setImageBitmap(bitmap);
                    else bitmap.recycle();
                });
            }catch(Exception ignored){/* Keep the named preview action available. */}
        });
        return image;
    }
}
