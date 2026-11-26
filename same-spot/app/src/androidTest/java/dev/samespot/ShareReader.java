package dev.samespot;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.os.Bundle;
import android.widget.TextView;
import java.io.IOException;
import java.io.InputStream;

/** The test APK runs this reader in a separate UID using only platform classes. */
public class ShareReader extends Activity {
    @Override
    @SuppressWarnings("deprecation")
    public void onCreate(Bundle state) {
        super.onCreate(state);
        Uri uri = getIntent().getParcelableExtra(Intent.EXTRA_STREAM);
        String label = "Unreadable share";
        if (uri != null) {
            try (InputStream input = getContentResolver().openInputStream(uri)) {
                Bitmap image = BitmapFactory.decodeStream(input);
                if (image != null) {
                    label = "Received JPEG " + image.getWidth() + " × " + image.getHeight();
                    image.recycle();
                }
            } catch (IOException error) {
                label = error.toString();
            }
        }
        TextView view = new TextView(this);
        view.setText(label);
        setContentView(view);
    }
}
