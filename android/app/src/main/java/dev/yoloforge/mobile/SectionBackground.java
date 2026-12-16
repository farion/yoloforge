package dev.yoloforge.mobile;

import android.content.res.AssetManager;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.Paint;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.graphics.RectF;
import android.graphics.drawable.Drawable;
import android.util.Log;
import java.io.IOException;

/** Fixed viewport artwork. Keep only the last bitmap for re-renders of the same view. */
final class SectionBackground {
    private String cachedAsset;
    private Bitmap cachedBitmap;

    Drawable drawable(AssetManager assets,String asset){
        if(asset==null)return null;
        if(!asset.equals(cachedAsset)){
            try(var stream=assets.open(asset)){
                cachedBitmap=BitmapFactory.decodeStream(stream);
                if(cachedBitmap==null)throw new IOException("Invalid bitmap");
                cachedAsset=asset;
            }catch(IOException failure){
                cachedAsset=null;cachedBitmap=null;
                Log.w("YoloForge","Cannot load view artwork: "+asset,failure);
                return null;
            }
        }
        return new CoverDrawable(cachedBitmap);
    }

    private static final class CoverDrawable extends Drawable {
        private final Bitmap bitmap;
        private final Paint paint=new Paint(Paint.FILTER_BITMAP_FLAG);
        private final RectF target=new RectF();

        CoverDrawable(Bitmap bitmap){this.bitmap=bitmap;}

        @Override protected void onBoundsChange(Rect bounds){
            float scale=Math.max(bounds.width()/(float)bitmap.getWidth(),bounds.height()/(float)bitmap.getHeight());
            float halfWidth=bitmap.getWidth()*scale/2, halfHeight=bitmap.getHeight()*scale/2;
            target.set(bounds.exactCenterX()-halfWidth,bounds.exactCenterY()-halfHeight,
                bounds.exactCenterX()+halfWidth,bounds.exactCenterY()+halfHeight);
        }

        @Override public void draw(Canvas canvas){
            int saved=canvas.save();
            canvas.clipRect(getBounds());
            canvas.drawBitmap(bitmap,null,target,paint);
            canvas.restoreToCount(saved);
        }

        @Override public void setAlpha(int alpha){paint.setAlpha(alpha);invalidateSelf();}
        @Override public void setColorFilter(ColorFilter filter){paint.setColorFilter(filter);invalidateSelf();}
        // Still abstract on Drawable; required even though Android no longer uses it.
        @SuppressWarnings("deprecation")
        @Override public int getOpacity(){return PixelFormat.TRANSLUCENT;}
    }
}
