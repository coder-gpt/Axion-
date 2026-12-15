package com.codergpt.blendrust;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.DialogInterface;
import android.text.InputType;
import android.view.WindowManager;
import android.widget.EditText;

/** A system text box, so names are typed with the phone's own keyboard. Polled from Rust. */
public final class Keyboard {
    private static volatile boolean open;
    private static volatile String result;

    public static void show(final Activity activity, final String title, final String initial) {
        open = true;
        result = null;
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                // A title starting with "#" asks for a big, multi-line box (for scripts).
                final boolean multi = title.startsWith("#");
                final EditText box = new EditText(activity);
                if (multi) {
                    box.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE
                            | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
                    box.setMinLines(8);
                    box.setGravity(android.view.Gravity.TOP);
                } else {
                    box.setSingleLine();
                    box.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_CAP_WORDS);
                }
                box.setText(initial);
                box.setSelection(box.getText().length());

                AlertDialog dialog = new AlertDialog.Builder(activity)
                        .setTitle(multi ? title.substring(1) : title)
                        .setView(box)
                        .setPositiveButton("OK", new DialogInterface.OnClickListener() {
                            @Override
                            public void onClick(DialogInterface d, int which) {
                                result = box.getText().toString();
                            }
                        })
                        .setNegativeButton("Cancel", null)
                        .create();
                dialog.setOnDismissListener(new DialogInterface.OnDismissListener() {
                    @Override
                    public void onDismiss(DialogInterface d) {
                        open = false;
                    }
                });
                dialog.getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE);
                dialog.show();
                box.requestFocus();
            }
        });
    }

    /** null while the box is open, "" if cancelled, otherwise "+" followed by the text. */
    public static String poll() {
        if (open) {
            return null;
        }
        return result == null ? "" : "+" + result;
    }
}
