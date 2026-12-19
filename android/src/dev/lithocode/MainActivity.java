package dev.lithocode;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Color;
import android.graphics.Typeface;
import android.net.Uri;
import android.os.Bundle;
import android.text.InputType;
import android.view.Gravity;
import android.view.View;
import android.view.inputmethod.InputMethodManager;
import android.widget.Button;
import android.widget.EditText;
import android.widget.HorizontalScrollView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;

import java.io.InputStream;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;

/** Native client for a local Basalt/Lithocode server reachable over a private HTTPS tunnel. */
public final class MainActivity extends Activity {
    private static final int PICK_IMAGE = 41;
    private static final int BG = Color.rgb(20, 16, 14), PANEL = Color.rgb(33, 25, 22);
    private static final int FG = Color.rgb(244, 231, 211), MUTED = Color.rgb(184, 160, 140), ACCENT = Color.rgb(217, 107, 43);
    private static final int BUTTON = Color.rgb(64, 45, 36), USER_BUBBLE = Color.rgb(74, 43, 25);
    private EditText urlField, tokenField, promptField;
    private LinearLayout transcript;
    private ScrollView scroll;
    private TextView imageLabel, sendButton;
    private Uri imageUri;
    private boolean busy;
    private int generation;
    private Future<?> request;
    private final ExecutorService worker = Executors.newSingleThreadExecutor();

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        getWindow().setStatusBarColor(BG); getWindow().setNavigationBarColor(BG);
        getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR ^ View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR);
        build(); loadSettings();
    }

    private int dp(float n) { return (int)(n * getResources().getDisplayMetrics().density + .5f); }
    private LinearLayout column() { LinearLayout v=new LinearLayout(this);v.setOrientation(LinearLayout.VERTICAL);return v; }
    private LinearLayout row() { LinearLayout v=new LinearLayout(this);v.setOrientation(LinearLayout.HORIZONTAL);v.setGravity(Gravity.CENTER_VERTICAL);return v; }
    private TextView label(String s,int size,int color) { TextView t=new TextView(this);t.setText(s);t.setTextSize(size);t.setTextColor(color);return t; }
    private void pad(View v,int a,int b,int c,int d){v.setPadding(dp(a),dp(b),dp(c),dp(d));}
    private LinearLayout.LayoutParams lp(int w,int h){return new LinearLayout.LayoutParams(w<0?w:dp(w),h<0?h:dp(h));}

    private android.graphics.drawable.GradientDrawable surface(int color,int radius) {
        android.graphics.drawable.GradientDrawable d=new android.graphics.drawable.GradientDrawable();
        d.setColor(color);
        d.setCornerRadius(dp(radius));
        return d;
    }

    private void build() {
        LinearLayout root=column();root.setFitsSystemWindows(true);root.setBackgroundColor(BG);setContentView(root);
        LinearLayout header=row();pad(header,18,14,18,13);header.setBackgroundColor(PANEL);
        android.widget.ImageView mark=new android.widget.ImageView(this);
        mark.setImageResource(getApplicationInfo().icon);
        mark.setBackground(surface(BG,10));
        mark.setClipToOutline(true);
        LinearLayout.LayoutParams icon=lp(40,40);
        icon.rightMargin=dp(11);
        header.addView(mark,icon);
        LinearLayout title=column();TextView name=label("LITHOCODE",16,FG);name.setLetterSpacing(.08f);name.setTypeface(Typeface.DEFAULT,Typeface.BOLD);title.addView(name);
        title.addView(label("Private model chat",10,MUTED));header.addView(title,new LinearLayout.LayoutParams(0,-2,1));
        android.content.res.Configuration config=getResources().getConfiguration();
        if (config.screenWidthDp >= 380 && config.fontScale <= 1.15f) {
            try (InputStream asset=getAssets().open("panda.png")) {
                Bitmap sprite=BitmapFactory.decodeStream(asset);
                if (sprite != null) {
                    android.widget.ImageView panda=new android.widget.ImageView(this);
                    android.graphics.drawable.BitmapDrawable art=new android.graphics.drawable.BitmapDrawable(getResources(),sprite);
                    art.setFilterBitmap(false);
                    panda.setImageDrawable(art);
                    panda.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
                    LinearLayout.LayoutParams size=lp(40,28);
                    size.rightMargin=dp(10);
                    header.addView(panda,size);
                }
            } catch (java.io.IOException ignored) {
                // The chat header is usable without its decorative image.
            }
        }
        Button settings=new Button(this);settings.setText("SETUP");settings.setTextColor(ACCENT);settings.setTextSize(11);settings.setBackgroundTintList(android.content.res.ColorStateList.valueOf(BG));header.addView(settings,lp(82,42));settings.setOnClickListener(v->toggleSetup());root.addView(header);

        LinearLayout setup=column();setup.setTag("setup");setup.setBackgroundColor(PANEL);pad(setup,16,8,16,14);
        setup.addView(label("Server address",12,MUTED));urlField=field("https://your-tailnet.example",false);setup.addView(urlField,lp(-1,50));
        setup.addView(label("Access token",12,MUTED));tokenField=field("Token",true);setup.addView(tokenField,lp(-1,50));
        TextView note=label("Direct model on port 8443: leave token empty. Bridge on port 8446: enter the pairing token.",11,MUTED);pad(note,0,5,0,0);setup.addView(note);
        root.addView(setup);

        scroll=new ScrollView(this);scroll.setFillViewport(true);transcript=column();pad(transcript,15,16,15,16);scroll.addView(transcript);root.addView(scroll,new LinearLayout.LayoutParams(-1,0,1));
        addMessage("SYSTEM","Connect through your private network. Paste a prompt or attach an image to begin.",false);

        LinearLayout composer=column();composer.setBackgroundColor(PANEL);pad(composer,12,10,12,12);
        LinearLayout attach=row();Button pick=smallButton("＋ IMAGE");attach.addView(pick,lp(102,38));pick.setOnClickListener(v->pickImage());
        imageLabel=label("",12,ACCENT);pad(imageLabel,10,0,0,0);attach.addView(imageLabel,new LinearLayout.LayoutParams(0,-2,1));
        Button paste=smallButton("PASTE");attach.addView(paste,lp(78,38));paste.setOnClickListener(v->pasteClipboard());composer.addView(attach);
        promptField=new EditText(this);promptField.setTextColor(FG);promptField.setHintTextColor(MUTED);promptField.setHint("Ask Lithocode…");promptField.setTextSize(16);promptField.setGravity(Gravity.TOP|Gravity.START);promptField.setMinLines(3);promptField.setMaxLines(8);promptField.setInputType(InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_FLAG_MULTI_LINE|InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);promptField.setBackground(surface(BG,9));pad(promptField,12,12,12,12);LinearLayout.LayoutParams ep=lp(-1,-2);ep.topMargin=dp(8);composer.addView(promptField,ep);
        LinearLayout actions=row();actions.setGravity(Gravity.RIGHT|Gravity.CENTER_VERTICAL);TextView cancel=smallButton("CANCEL");cancel.setOnClickListener(v->cancelRequest());actions.addView(cancel,lp(90,42));sendButton=smallButton("SEND  ↑");sendButton.setTextColor(BG);sendButton.setBackgroundTintList(android.content.res.ColorStateList.valueOf(ACCENT));LinearLayout.LayoutParams sp=lp(112,44);sp.leftMargin=dp(8);actions.addView(sendButton,sp);sendButton.setOnClickListener(v->send());composer.addView(actions);root.addView(composer);
    }

    private EditText field(String hint,boolean secret){EditText e=new EditText(this);e.setTextColor(FG);e.setHintTextColor(MUTED);e.setHint(hint);e.setSingleLine(true);e.setTextSize(15);e.setBackground(surface(BG,9));pad(e,12,0,12,0);e.setInputType(secret?InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_VARIATION_PASSWORD:InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_VARIATION_URI);e.addTextChangedListener(new android.text.TextWatcher(){public void beforeTextChanged(CharSequence s,int st,int c,int a){}public void onTextChanged(CharSequence s,int st,int before,int count){if(secret) tokenDirty=true; else if(urlField!=null) getSharedPreferences("connection",MODE_PRIVATE).edit().putString("url",s.toString().trim()).apply();}public void afterTextChanged(android.text.Editable x){}});return e;}
    private Button smallButton(String s){Button b=new Button(this);b.setText(s);b.setTextSize(11);b.setTextColor(FG);b.setAllCaps(false);b.setBackgroundTintList(android.content.res.ColorStateList.valueOf(BUTTON));return b;}
    private boolean tokenDirty;
    private String inFlightDraft = "";
    private void loadSettings(){
        SharedPreferences p=getSharedPreferences("connection",MODE_PRIVATE);
        urlField.setText(p.getString("url",""));
        boolean unlocked=false;
        try {
            tokenField.setText(TokenStore.load(this));
            unlocked=true;
        } catch(Exception e) {
            toast("Could not unlock the saved token. Re-enter it to reconnect.");
        }
        tokenDirty=false;
        if(unlocked && !urlField.getText().toString().isEmpty()) toggleSetup();
    }
    private void saveSettings(){
        if(!tokenDirty || tokenField==null) return;
        try {
            TokenStore.save(this,tokenField.getText().toString());
            tokenDirty=false;
        } catch(Exception e) {
            toast("Could not save the token securely. Check connection settings before reconnecting.");
        }
    }
    @Override protected void onPause(){saveSettings();super.onPause();}
    private void toggleSetup(){View v=findViewById(android.R.id.content);View setup=findSetup((android.view.ViewGroup)v);if(setup!=null)setup.setVisibility(setup.getVisibility()==View.GONE?View.VISIBLE:View.GONE);}
    private View findSetup(android.view.ViewGroup g){for(int i=0;i<g.getChildCount();i++){View v=g.getChildAt(i);if("setup".equals(v.getTag()))return v;if(v instanceof android.view.ViewGroup){View x=findSetup((android.view.ViewGroup)v);if(x!=null)return x;}}return null;}

    private void addMessage(String who,String text,boolean user){LinearLayout bubble=column();bubble.setBackground(surface(user?USER_BUBBLE:PANEL,12));pad(bubble,14,12,14,12);TextView head=label(who,10,user?ACCENT:MUTED);head.setTypeface(Typeface.DEFAULT,Typeface.BOLD);bubble.addView(head);TextView body=label(text,15,FG);body.setTextIsSelectable(true);body.setLineSpacing(dp(2),1.08f);LinearLayout.LayoutParams bp=lp(-1,-2);bp.topMargin=dp(5);bubble.addView(body,bp);LinearLayout.LayoutParams item=lp(-1,-2);item.bottomMargin=dp(10);transcript.addView(bubble,item);scroll.post(()->scroll.fullScroll(View.FOCUS_DOWN));}

    private void pickImage(){Intent i=new Intent(Intent.ACTION_OPEN_DOCUMENT);i.setType("image/*");i.addCategory(Intent.CATEGORY_OPENABLE);startActivityForResult(i,PICK_IMAGE);}
    @Override protected void onActivityResult(int request,int result,Intent data){super.onActivityResult(request,result,data);if(request==PICK_IMAGE&&result==RESULT_OK&&data!=null){imageUri=data.getData();if(imageUri!=null){try{getContentResolver().takePersistableUriPermission(imageUri,data.getFlags()&Intent.FLAG_GRANT_READ_URI_PERMISSION);}catch(Exception ignored){}imageLabel.setText("Image attached");}}}
    private void pasteClipboard(){try{ClipboardManager cm=(ClipboardManager)getSystemService(CLIPBOARD_SERVICE);ClipData clip=cm.getPrimaryClip();if(clip==null||clip.getItemCount()==0){toast("Clipboard is empty");return;}ClipData.Item item=clip.getItemAt(0);Uri uri=item.getUri();if(uri!=null&&"content".equals(uri.getScheme())){imageUri=uri;imageLabel.setText("Image attached");return;}CharSequence s=item.coerceToText(this);if(s!=null)promptField.getText().insert(promptField.getSelectionStart()<0?promptField.length():promptField.getSelectionStart(),s);}catch(Exception e){toast("Could not read clipboard");}}
    private Bitmap decodeImage(Uri uri)throws Exception{if(uri==null)return null;BitmapFactory.Options bounds=new BitmapFactory.Options();bounds.inJustDecodeBounds=true;try(InputStream in=getContentResolver().openInputStream(uri)){BitmapFactory.decodeStream(in,null,bounds);}if(bounds.outWidth<=0||bounds.outHeight<=0)throw new IllegalArgumentException("Unsupported image");long pixels=(long)bounds.outWidth*bounds.outHeight;if(pixels>48_000_000L)throw new IllegalArgumentException("Image is too large (maximum 48 megapixels)");int sample=1;while((long)(bounds.outWidth/sample)*(bounds.outHeight/sample)>4_000_000L)sample*=2;BitmapFactory.Options options=new BitmapFactory.Options();options.inSampleSize=sample;try(InputStream in=getContentResolver().openInputStream(uri)){Bitmap b=BitmapFactory.decodeStream(in,null,options);if(b==null)throw new IllegalArgumentException("Could not decode image");return b;}}

    private void send(){if(busy)return;String prompt=promptField.getText().toString().trim();if(prompt.isEmpty()&&imageUri==null){toast("Enter a prompt or attach an image");return;}String url=urlField.getText().toString().trim(),token=tokenField.getText().toString();if(!url.startsWith("https://")){toggleSetupVisible();toast("Enter your HTTPS server address and token");return;}saveSettings();View settings=findSetup((android.view.ViewGroup)findViewById(android.R.id.content));if(settings!=null)settings.setVisibility(View.GONE);Bitmap image=null;try{image=decodeImage(imageUri);}catch(Exception e){toast(e.getMessage());return;}final Bitmap attached=image;final String originalDraft=promptField.getText().toString();final String content=prompt.isEmpty()?"Describe this image and help with it.":prompt;inFlightDraft=originalDraft;promptField.setText("");imageUri=null;imageLabel.setText("");addMessage("YOU",content+(attached==null?"":"\n[image attached]"),true);setBusy(true);
        final int current=++generation;request=worker.submit(()->{try{String answer=Bridge.send(url,token,content,attached);runOnUiThread(()->{if(current!=generation)return;if(!isFinishing())addMessage("LITHOCODE",answer==null?"(empty response)":answer,false);inFlightDraft="";setBusy(false);});}catch(Exception e){String message=e.getMessage()==null?e.getClass().getSimpleName():e.getMessage();runOnUiThread(()->{if(current!=generation)return;if(!isFinishing()){addMessage("CONNECTION",message,false);restoreDraftIfUntouched(originalDraft);}setBusy(false);});}finally{if(attached!=null&&!attached.isRecycled())attached.recycle();}});
    }
    private void toggleSetupVisible(){View v=findSetup((android.view.ViewGroup)findViewById(android.R.id.content));if(v!=null)v.setVisibility(View.VISIBLE);}
    private void setBusy(boolean b){busy=b;sendButton.setText(b?"WORKING…":"SEND  ↑");sendButton.setEnabled(!b);}
    private void restoreDraftIfUntouched(String draft){if(draft!=null&&!draft.isEmpty()&&promptField.getText().length()==0)promptField.setText(draft);}
    private void cancelRequest(){if(request!=null&&busy){String draft=inFlightDraft;generation++;request.cancel(true);Bridge.cancel();request=null;inFlightDraft="";restoreDraftIfUntouched(draft);setBusy(false);addMessage("SYSTEM","Request cancelled locally. The prompt was restored if the composer was still empty.",false);}}
    private void toast(String s){Toast.makeText(this,s,Toast.LENGTH_LONG).show();}
    @Override protected void onDestroy(){generation++;if(request!=null){request.cancel(true);Bridge.cancel();}worker.shutdownNow();super.onDestroy();}
}
