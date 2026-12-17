package dev.yoloforge.mobile;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.net.Uri;
import android.widget.EditText;
import java.util.function.Consumer;

/** Keep image clipboard content out of the text answer and route it as an attachment. */
final class ImagePasteEditText extends EditText {
    Consumer<Uri> pasteImage;

    ImagePasteEditText(Context context) { super(context); }

    @Override public boolean onTextContextMenuItem(int id) {
        if(id==android.R.id.paste&&isEnabled()&&pasteImage!=null){
            ClipboardManager clipboard=getContext().getSystemService(ClipboardManager.class);
            ClipData clip=clipboard.getPrimaryClip();
            if(clip!=null&&clip.getItemCount()>0&&clip.getDescription().hasMimeType("image/*")){
                // A mixed text/image clipboard must keep the standard text behavior.
                for(int i=0;i<clip.getItemCount();i++)if(clip.getItemAt(i).getUri()==null)return super.onTextContextMenuItem(id);
                for(int i=0;i<clip.getItemCount();i++)pasteImage.accept(clip.getItemAt(i).getUri());
                return true;
            }
        }
        return super.onTextContextMenuItem(id);
    }
}
