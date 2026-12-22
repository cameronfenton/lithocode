package dev.lithocode;

import android.app.Activity;
import android.app.AlertDialog;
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
import android.text.SpannableStringBuilder;
import android.text.Spanned;
import android.text.style.StyleSpan;
import android.text.style.TypefaceSpan;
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
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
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
    private LinearLayout thinkingBubble;
    private ScrollView scroll;
    private TextView imageLabel, sendButton, statusPill;
    private final List<String> sessionNames = new ArrayList<>(Arrays.asList("Current session"));
    private final Map<String, String> sessionDrafts = new HashMap<>();
    private final Map<String, List<String[]>> sessionMessages = new HashMap<>();
    private int activeSession = 0;
    private Uri imageUri;
    private boolean busy;
    private int generation;
    private Future<?> request;
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private android.os.PowerManager.WakeLock wakeLock;
    private android.widget.Spinner modelSpinner, imageModelSpinner, videoModelSpinner;
    private android.widget.ProgressBar loadingBar;
    private Button pickButton, pasteButton;
    private android.net.wifi.WifiManager.WifiLock wifiLock;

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
        LinearLayout statusRow=row();pad(statusRow,18,0,18,9);statusRow.setBackgroundColor(BG);
        statusPill=label("● Ready · local · -- ms",11,ACCENT);statusPill.setBackground(surface(PANEL,999));pad(statusPill,10,5,10,5);statusPill.setSingleLine(true);statusPill.setEllipsize(android.text.TextUtils.TruncateAt.END);statusRow.addView(statusPill,new LinearLayout.LayoutParams(0,-2,1));
        loadingBar=new android.widget.ProgressBar(this,null,android.R.attr.progressBarStyleSmall);loadingBar.setIndeterminate(true);loadingBar.setVisibility(View.GONE);LinearLayout.LayoutParams lbp=new LinearLayout.LayoutParams(dp(24),dp(24));lbp.leftMargin=dp(8);statusRow.addView(loadingBar,lbp);
        Button sessions=smallButton("SESSIONS");sessions.setTextSize(10);LinearLayout.LayoutParams sl=lp(94,34);sl.leftMargin=dp(8);sessions.setOnClickListener(v->showSessions());statusRow.addView(sessions,sl);root.addView(statusRow);

        LinearLayout setup=column();setup.setTag("setup");setup.setBackgroundColor(PANEL);pad(setup,16,8,16,14);
        setup.addView(label("Server address",12,MUTED));urlField=field("https://your-tailnet.example",false);setup.addView(urlField,lp(-1,50));
        setup.addView(label("Access token",12,MUTED));tokenField=field("Token",true);setup.addView(tokenField,lp(-1,50));
        setup.addView(label("Text model",12,MUTED));modelSpinner=new android.widget.Spinner(this);setup.addView(modelSpinner,lp(-1,46));
        setup.addView(label("Image model",12,MUTED));imageModelSpinner=new android.widget.Spinner(this);setup.addView(imageModelSpinner,lp(-1,46));
        setup.addView(label("Video model",12,MUTED));videoModelSpinner=new android.widget.Spinner(this);setup.addView(videoModelSpinner,lp(-1,46));
        Button refreshModels=smallButton("REFRESH MODELS");refreshModels.setTextSize(10);setup.addView(refreshModels,lp(-1,40));refreshModels.setOnClickListener(v->refreshModels());
        TextView note=label("Direct model on port 8443: leave token empty. Bridge on port 8446: enter the pairing token.",11,MUTED);pad(note,0,5,0,0);setup.addView(note);
        root.addView(setup);

        scroll=new ScrollView(this);scroll.setFillViewport(true);transcript=column();pad(transcript,15,16,15,16);scroll.addView(transcript);root.addView(scroll,new LinearLayout.LayoutParams(-1,0,1));
        addMessage("SYSTEM","Connect through your private network. Paste a prompt or attach an image to begin.",false);

        LinearLayout composer=column();composer.setBackgroundColor(PANEL);pad(composer,12,10,12,12);
        LinearLayout attach=row();pickButton=smallButton("＋ IMAGE");attach.addView(pickButton,lp(102,38));pickButton.setOnClickListener(v->pickImage());
        imageLabel=label("",12,ACCENT);pad(imageLabel,10,0,0,0);attach.addView(imageLabel,new LinearLayout.LayoutParams(0,-2,1));
        pasteButton=smallButton("PASTE");attach.addView(pasteButton,lp(78,38));pasteButton.setOnClickListener(v->pasteClipboard());composer.addView(attach);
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
        refreshModels();
    }
    private void refreshModels(){
        String url=urlField.getText().toString().trim();
        if(!url.startsWith("https://")) return;
        String token=tokenField.getText().toString();
        runOnUiThread(()->{ if(loadingBar!=null) loadingBar.setVisibility(View.VISIBLE); });
        worker.submit(()->{
            java.util.List<String> text=fetchModelList(url,token,"/models");
            java.util.List<String> imgs=fetchModelList(url,token,"/models/image");
            java.util.List<String> vids=fetchModelList(url,token,"/models/video");
            runOnUiThread(()->{
                if (text != null) populateSpinner(modelSpinner,text,getSharedPreferences("connection",MODE_PRIVATE).getString("model",""),"model");
                if (imgs != null) populateSpinner(imageModelSpinner,imgs,getSharedPreferences("connection",MODE_PRIVATE).getString("imageModel",""),"imageModel");
                if (vids != null) populateSpinner(videoModelSpinner,vids,getSharedPreferences("connection",MODE_PRIVATE).getString("videoModel",""),"videoModel");
                if (text == null && imgs == null && vids == null) setStatus("● Could not load models",MUTED);
                if(loadingBar!=null) loadingBar.setVisibility(View.GONE);
            });
        });
    }
    private java.util.List<String> fetchModelList(String url,String token,String path){
        java.util.List<String> out=new java.util.ArrayList<>();
        try {
            javax.net.ssl.HttpsURLConnection c=(javax.net.ssl.HttpsURLConnection)new java.net.URL(url+path).openConnection();
            c.setConnectTimeout(15000); c.setReadTimeout(30000); c.setUseCaches(false);
            if(!token.isEmpty()) c.setRequestProperty("Authorization","Bearer "+token);
            if(c.getResponseCode()!=200) return null;
            java.io.BufferedReader r=new java.io.BufferedReader(new java.io.InputStreamReader(c.getInputStream()));
            StringBuilder sb=new StringBuilder(); String line;
            while((line=r.readLine())!=null) sb.append(line);
            r.close();
            org.json.JSONObject o=new org.json.JSONObject(sb.toString());
            org.json.JSONArray a=o.optJSONArray("data");
            if(a==null) return out;
            for(int i=0;i<a.length();i++){
                Object v=a.get(i);
                if(v instanceof org.json.JSONObject) out.add(((org.json.JSONObject)v).optString("id",((org.json.JSONObject)v).toString()));
                else out.add(String.valueOf(v));
            }
        } catch(Exception e){ return null; }
        return out;
    }
    private void populateSpinner(android.widget.Spinner sp,java.util.List<String> items,String selected,String prefKey){
        android.widget.ArrayAdapter<String> ad=new android.widget.ArrayAdapter<>(this,android.R.layout.simple_spinner_item,new java.util.ArrayList<>(items));
        ad.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);
        sp.setAdapter(ad);
        if(selected!=null&&!selected.isEmpty()){
            int idx=items.indexOf(selected);
            if(idx>=0) sp.setSelection(idx);
        }
        sp.setOnItemSelectedListener(new android.widget.AdapterView.OnItemSelectedListener(){
            public void onItemSelected(android.widget.AdapterView<?> p,View v,int pos,long id){
                String val=items.get(pos);
                getSharedPreferences("connection",MODE_PRIVATE).edit().putString(prefKey,val).apply();
            }
            public void onNothingSelected(android.widget.AdapterView<?> p){}
        });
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
    private void toggleSetup(){View v=findViewById(android.R.id.content);View setup=findSetup((android.view.ViewGroup)v);if(setup!=null){setup.setVisibility(setup.getVisibility()==View.GONE?View.VISIBLE:View.GONE);refreshModels();}}
    private View findSetup(android.view.ViewGroup g){for(int i=0;i<g.getChildCount();i++){View v=g.getChildAt(i);if("setup".equals(v.getTag()))return v;if(v instanceof android.view.ViewGroup){View x=findSetup((android.view.ViewGroup)v);if(x!=null)return x;}}return null;}

    private LinearLayout.LayoutParams textLp(int top){LinearLayout.LayoutParams p=lp(-1,-2);p.topMargin=dp(top);return p;}
    private void addMessage(String who,String text,boolean user){recordMessage("msg",who,user?"1":"0",text);showMessage(who,text,user);}
    private void recordMessage(String kind,String who,String user,String text){sessionMessages.computeIfAbsent(sessionNames.get(activeSession),k->new ArrayList<>()).add(new String[]{kind,who,user,text});}
    private void showMessage(String who,String text,boolean user){LinearLayout bubble=column();bubble.setBackground(surface(user?USER_BUBBLE:PANEL,12));pad(bubble,14,12,14,12);TextView head=label(who,10,user?ACCENT:MUTED);head.setTypeface(Typeface.DEFAULT,Typeface.BOLD);bubble.addView(head);TextView body=label(text,15,FG);body.setTextIsSelectable(true);body.setLineSpacing(dp(2),1.08f);LinearLayout.LayoutParams bp=lp(-1,-2);bp.topMargin=dp(5);bubble.addView(body,bp);LinearLayout.LayoutParams item=lp(-1,-2);item.bottomMargin=dp(10);transcript.addView(bubble,item);scroll.post(()->scroll.fullScroll(View.FOCUS_DOWN));}
    private CharSequence inlineMarkdown(String line){
        SpannableStringBuilder out=new SpannableStringBuilder();
        int i=0;
        while(i<line.length()){
            int bold=line.indexOf("**",i),code=line.indexOf('`',i),next=-1;
            boolean isBold=false;
            if(bold>=0&&(code<0||bold<code)){next=bold;isBold=true;}else if(code>=0)next=code;
            if(next<0){out.append(line.substring(i));break;}
            if(next>i)out.append(line.substring(i,next));
            if(isBold){
                int end=line.indexOf("**",next+2);
                if(end<0){out.append(line.substring(next));break;}
                int start=out.length();out.append(line.substring(next+2,end));out.setSpan(new StyleSpan(Typeface.BOLD),start,out.length(),Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);i=end+2;
            }else{
                int end=line.indexOf('`',next+1);
                if(end<0){out.append(line.substring(next));break;}
                int start=out.length();out.append(line.substring(next+1,end));out.setSpan(new TypefaceSpan("monospace"),start,out.length(),Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);i=end+1;
            }
        }
        return out;
    }
    private void addCodeBlock(LinearLayout parent,String lang,String code){
        LinearLayout block=column();block.setBackground(surface(BG,8));pad(block,10,8,10,10);
        LinearLayout head=row();String tag=lang.isEmpty()?"CODE":lang.toUpperCase(java.util.Locale.ROOT);head.addView(label(tag,10,MUTED),new LinearLayout.LayoutParams(0,-2,1));
        Button copy=smallButton("COPY");copy.setTextSize(10);copy.setOnClickListener(v->{ClipboardManager cm=(ClipboardManager)getSystemService(CLIPBOARD_SERVICE);cm.setPrimaryClip(ClipData.newPlainText("Lithocode code",code));toast("Copied code");});head.addView(copy,lp(64,32));block.addView(head);
        HorizontalScrollView h=new HorizontalScrollView(this);h.setHorizontalScrollBarEnabled(true);
        TextView c=new TextView(this);c.setText(code);c.setTextSize(13);c.setTextColor(FG);c.setTypeface(Typeface.MONOSPACE);c.setTextIsSelectable(true);c.setHorizontallyScrolling(true);pad(c,2,6,2,2);h.addView(c);block.addView(h);
        parent.addView(block,textLp(5));
    }
    private void addToolCard(LinearLayout parent,String name,String body){
        LinearLayout card=column();card.setBackground(surface(PANEL,8));
        TextView header=label("▸ Tool: "+name,12,ACCENT);header.setTypeface(Typeface.DEFAULT,Typeface.BOLD);pad(header,10,8,10,8);
        TextView content=label(body,13,FG);content.setTextIsSelectable(true);content.setVisibility(View.GONE);pad(content,10,0,10,10);
        header.setOnClickListener(v->{boolean open=content.getVisibility()==View.VISIBLE;content.setVisibility(open?View.GONE:View.VISIBLE);header.setText((open?"▸ ":"▾ ")+"Tool: "+name);});
        card.addView(header);card.addView(content);
        if ("image_gen".equals(name)) {
            String path=parseImagePath(body);
            if (path != null) {
                android.widget.ImageView preview=new android.widget.ImageView(this);
                preview.setLayoutParams(new LinearLayout.LayoutParams(-1, dp(320)));
                preview.setScaleType(android.widget.ImageView.ScaleType.FIT_CENTER);
                preview.setBackgroundColor(0xFF222222);
                pad(preview,10,8,10,2);
                android.widget.ProgressBar imgProgress=new android.widget.ProgressBar(this,null,android.R.attr.progressBarStyleSmall);
                imgProgress.setIndeterminate(true);
                LinearLayout.LayoutParams ip=new LinearLayout.LayoutParams(dp(24),dp(24));
                ip.gravity=Gravity.CENTER_HORIZONTAL;
                pad(imgProgress,10,8,10,2);
                card.addView(imgProgress,ip);
                card.addView(preview);
                preview.setVisibility(View.GONE);
                Button save=smallButton("SAVE IMAGE");
                save.setEnabled(false);
                Button copyPath=smallButton("COPY PATH");
                copyPath.setEnabled(false);
                LinearLayout btnRow=row();
                btnRow.addView(save,lp(110,42));
                LinearLayout.LayoutParams cp=lp(110,42);cp.leftMargin=dp(8);btnRow.addView(copyPath,cp);
                card.addView(btnRow,textLp(4));
                final byte[][] holder=new byte[1][];
                worker.submit(()->{
                    byte[] data=fetchImage(path);
                    if (data == null) { runOnUiThread(()->{ imgProgress.setVisibility(View.GONE); TextView err=label("Could not load image: "+lastFetchError,12,MUTED); pad(err,10,4,10,4); card.addView(err); }); return; }
                    holder[0]=data;
                    Bitmap bmp=BitmapFactory.decodeByteArray(data,0,data.length);
                    runOnUiThread(()->{
                        imgProgress.setVisibility(View.GONE);
                        if (bmp != null) { preview.setImageBitmap(bmp); preview.setVisibility(View.VISIBLE); }
                        save.setEnabled(true);
                        save.setOnClickListener(v->{ if (holder[0] != null) saveImage(holder[0]); });
                        copyPath.setEnabled(true);
                        copyPath.setOnClickListener(v->{ ClipboardManager cm=(ClipboardManager)getSystemService(CLIPBOARD_SERVICE); cm.setPrimaryClip(ClipData.newPlainText("Lithocode path",path)); toast("Copied path"); });
                    });
                });
            }
        }
        parent.addView(card,textLp(5));
    }
    private String parseImagePath(String body){
        if (body == null) return null;
        java.util.regex.Matcher m=java.util.regex.Pattern.compile("Saved\\s+(.+?)\\s+\\(").matcher(body);
        if (m.find()) return m.group(1).trim();
        return null;
    }
    private String lastFetchError="";
    private byte[] fetchImage(String path){
        lastFetchError="";
        try {
            String url=urlField.getText().toString().trim();
            String token=tokenField.getText().toString();
            if (!url.startsWith("http://") && !url.startsWith("https://")) { lastFetchError="bad url"; return null; }
            String q=java.net.URLEncoder.encode(path,"UTF-8");
            java.net.HttpURLConnection c=(java.net.HttpURLConnection)new java.net.URL(url+"/image?path="+q).openConnection();
            c.setConnectTimeout(15000); c.setReadTimeout(60000);
            c.setUseCaches(false);
            if (!token.isEmpty()) c.setRequestProperty("Authorization","Bearer "+token);
            int code=c.getResponseCode();
            if (code != 200) { lastFetchError="HTTP "+code; return null; }
            java.io.InputStream in=c.getInputStream();
            java.io.ByteArrayOutputStream out=new java.io.ByteArrayOutputStream();
            byte[] buf=new byte[8192]; int n;
            while ((n=in.read(buf)) != -1) { out.write(buf,0,n); if (out.size() > 10*1024*1024) { lastFetchError="too big"; return null; } }
            in.close(); c.disconnect();
            byte[] data=out.toByteArray();
            android.graphics.Bitmap bmp=android.graphics.BitmapFactory.decodeByteArray(data,0,data.length);
            android.util.Log.d("Lithocode","decode bmp="+(bmp==null?"null":bmp.getWidth()+"x"+bmp.getHeight())+" bytes="+data.length);
            if (bmp == null) lastFetchError="decode failed ("+data.length+" bytes)";
            return data;
        } catch (Exception e) { lastFetchError=e.getClass().getSimpleName()+": "+e.getMessage(); return null; }
    }
    private void saveImage(byte[] data){
        try {
            String name="lithocode_"+System.currentTimeMillis()+".png";
            android.content.ContentValues values=new android.content.ContentValues();
            values.put(android.provider.MediaStore.Images.Media.DISPLAY_NAME,name);
            values.put(android.provider.MediaStore.Images.Media.MIME_TYPE,"image/png");
            values.put(android.provider.MediaStore.Images.Media.RELATIVE_PATH,android.os.Environment.DIRECTORY_PICTURES+"/Lithocode");
            android.net.Uri uri=getContentResolver().insert(android.provider.MediaStore.Images.Media.EXTERNAL_CONTENT_URI,values);
            if (uri == null) throw new Exception("no uri");
            java.io.OutputStream os=getContentResolver().openOutputStream(uri);
            os.write(data); os.close();
            toast("Saved to Pictures/Lithocode");
        } catch (Exception e) { toast("Could not save image"); }
    }
    private void renderMarkdown(LinearLayout bubble,String text){
        String[] lines=text.replace("\r\n","\n").split("\n",-1);
        int i=0;
        while(i<lines.length){
            String line=lines[i];
            if(line.startsWith("```")){
                String lang=line.substring(3).trim();StringBuilder code=new StringBuilder();i++;
                while(i<lines.length&&!lines[i].startsWith("```")){if(code.length()>0)code.append('\n');code.append(lines[i]);i++;}
                if(i<lines.length)i++;
                addCodeBlock(bubble,lang,code.toString());continue;
            }
            if(line.startsWith("Tool: ")){
                String name=line.substring(6).trim();StringBuilder body=new StringBuilder();i++;
                while(i<lines.length&&!lines[i].startsWith("Tool: ")&&!lines[i].startsWith("```")){if(body.length()>0)body.append('\n');body.append(lines[i]);i++;}
                addToolCard(bubble,name,body.toString().trim());continue;
            }
            String trimmed=line.trim();
            if(trimmed.isEmpty()){i++;continue;}
            if(trimmed.startsWith("#")){
                int level=0;while(level<trimmed.length()&&level<6&&trimmed.charAt(level)=='#')level++;
                TextView head=new TextView(this);head.setText(inlineMarkdown(trimmed.substring(level).trim()));head.setTextSize(level<=2?18:16);head.setTextColor(FG);head.setTypeface(Typeface.DEFAULT,Typeface.BOLD);bubble.addView(head,textLp(6));i++;continue;
            }
            if(trimmed.startsWith("- ")||trimmed.startsWith("* ")){
                TextView item=new TextView(this);item.setText(new SpannableStringBuilder("• ").append(inlineMarkdown(trimmed.substring(2))));item.setTextSize(15);item.setTextColor(FG);item.setTextIsSelectable(true);bubble.addView(item,textLp(2));i++;continue;
            }
            TextView p=new TextView(this);p.setText(inlineMarkdown(line));p.setTextSize(15);p.setTextColor(FG);p.setLineSpacing(dp(2),1.1f);p.setTextIsSelectable(true);bubble.addView(p,textLp(3));i++;
        }
    }
    private void addAssistantMessage(String raw){
        String text=raw==null?"":raw;
        recordMessage("assistant","LITHOCODE","0",text);
        showAssistantMessage(text);
    }
    private void showAssistantMessage(String text){
        LinearLayout bubble=column();bubble.setBackground(surface(PANEL,12));pad(bubble,14,12,14,12);
        TextView head=label("LITHOCODE",10,ACCENT);head.setTypeface(Typeface.DEFAULT,Typeface.BOLD);bubble.addView(head);
        renderMarkdown(bubble,text);
        LinearLayout.LayoutParams item=lp(-1,-2);item.bottomMargin=dp(10);transcript.addView(bubble,item);scroll.post(()->scroll.fullScroll(View.FOCUS_DOWN));
    }

    private void pickImage(){Intent i=new Intent(Intent.ACTION_OPEN_DOCUMENT);i.setType("image/*");i.addCategory(Intent.CATEGORY_OPENABLE);startActivityForResult(i,PICK_IMAGE);}
    @Override protected void onActivityResult(int request,int result,Intent data){super.onActivityResult(request,result,data);if(request==PICK_IMAGE&&result==RESULT_OK&&data!=null){imageUri=data.getData();if(imageUri!=null){try{getContentResolver().takePersistableUriPermission(imageUri,data.getFlags()&Intent.FLAG_GRANT_READ_URI_PERMISSION);}catch(Exception ignored){}imageLabel.setText("Image attached");}}}
    private void pasteClipboard(){try{ClipboardManager cm=(ClipboardManager)getSystemService(CLIPBOARD_SERVICE);ClipData clip=cm.getPrimaryClip();if(clip==null||clip.getItemCount()==0){toast("Clipboard is empty");return;}ClipData.Item item=clip.getItemAt(0);Uri uri=item.getUri();if(uri!=null&&"content".equals(uri.getScheme())){imageUri=uri;imageLabel.setText("Image attached");return;}CharSequence s=item.coerceToText(this);if(s!=null)promptField.getText().insert(promptField.getSelectionStart()<0?promptField.length():promptField.getSelectionStart(),s);}catch(Exception e){toast("Could not read clipboard");}}
    private Bitmap decodeImage(Uri uri)throws Exception{if(uri==null)return null;BitmapFactory.Options bounds=new BitmapFactory.Options();bounds.inJustDecodeBounds=true;try(InputStream in=getContentResolver().openInputStream(uri)){BitmapFactory.decodeStream(in,null,bounds);}if(bounds.outWidth<=0||bounds.outHeight<=0)throw new IllegalArgumentException("Unsupported image");long pixels=(long)bounds.outWidth*bounds.outHeight;if(pixels>48_000_000L)throw new IllegalArgumentException("Image is too large (maximum 48 megapixels)");int sample=1;while((long)(bounds.outWidth/sample)*(bounds.outHeight/sample)>4_000_000L)sample*=2;BitmapFactory.Options options=new BitmapFactory.Options();options.inSampleSize=sample;try(InputStream in=getContentResolver().openInputStream(uri)){Bitmap b=BitmapFactory.decodeStream(in,null,options);if(b==null)throw new IllegalArgumentException("Could not decode image");return b;}}

    private void send(){if(busy)return;String prompt=promptField.getText().toString().trim();if(prompt.isEmpty()&&imageUri==null){toast("Enter a prompt or attach an image");return;}String url=urlField.getText().toString().trim(),token=tokenField.getText().toString();if(!url.startsWith("https://")){toggleSetupVisible();toast("Enter your HTTPS server address and token");return;}saveSettings();View settings=findSetup((android.view.ViewGroup)findViewById(android.R.id.content));if(settings!=null)settings.setVisibility(View.GONE);final Uri attachedUri=imageUri;final String originalDraft=promptField.getText().toString();final String content=prompt.isEmpty()?"Describe this image and help with it.":prompt;inFlightDraft=originalDraft;promptField.setText("");imageUri=null;imageLabel.setText("");addMessage("YOU",content+(attachedUri==null?"":"\n[image attached]"),true);
        thinkingBubble=column();thinkingBubble.setBackground(surface(PANEL,12));pad(thinkingBubble,14,12,14,12);
        LinearLayout trow=row();
        android.widget.ProgressBar tp=new android.widget.ProgressBar(this,null,android.R.attr.progressBarStyleSmall);tp.setIndeterminate(true);trow.addView(tp,new LinearLayout.LayoutParams(dp(24),dp(24)));
        TextView tlabel=label("Thinking with "+Bridge.lastModel()+"…",14,MUTED);pad(tlabel,10,0,0,0);trow.addView(tlabel);
        thinkingBubble.addView(trow);
        LinearLayout.LayoutParams titem=lp(-1,-2);titem.bottomMargin=dp(10);
        transcript.addView(thinkingBubble,titem);
        scroll.post(()->scroll.fullScroll(View.FOCUS_DOWN));
        setBusy(true);
        acquireLocks();
        setStatus("● "+Bridge.lastModel()+" · asking…", MUTED);
        final int current=++generation;request=worker.submit(()->{Bitmap attached=null;try{attached=decodeImage(attachedUri);String model=getSharedPreferences("connection",MODE_PRIVATE).getString("model","");
String imageModel=getSharedPreferences("connection",MODE_PRIVATE).getString("imageModel","");
String videoModel=getSharedPreferences("connection",MODE_PRIVATE).getString("videoModel","");
String answer=Bridge.send(url,token,content,attached,model,imageModel,videoModel);runOnUiThread(()->{if(current!=generation)return;if(thinkingBubble!=null){transcript.removeView(thinkingBubble);thinkingBubble=null;}if(!isFinishing())addAssistantMessage(answer==null?"(empty response)":answer);inFlightDraft="";setStatus("● "+Bridge.lastModel()+" · "+Bridge.lastLatencyMs()+" ms",ACCENT);setBusy(false);});}catch(Exception e){String message=e.getMessage()==null?e.getClass().getSimpleName():e.getMessage();runOnUiThread(()->{if(current!=generation)return;if(thinkingBubble!=null){transcript.removeView(thinkingBubble);thinkingBubble=null;}if(!isFinishing()){addMessage("CONNECTION",message,false);restoreDraftIfUntouched(originalDraft);}setStatus("● "+Bridge.lastModel()+" · error",MUTED);setBusy(false);});        }finally{if(attached!=null&&!attached.isRecycled())attached.recycle();releaseLocks();}});
    }
    private void setStatus(String text,int color){if(statusPill==null)return;statusPill.setText(text);statusPill.setTextColor(color);}
    private void showSessions(){
        sessionDrafts.put(sessionNames.get(activeSession),promptField.getText().toString());
        new AlertDialog.Builder(this).setTitle("Sessions").setItems(sessionNames.toArray(new String[0]),(dialog,which)->switchSession(which))
            .setPositiveButton("NEW SESSION",(dialog,which)->{String name="Session "+(sessionNames.size()+1);sessionNames.add(name);sessionDrafts.put(name,"");switchSession(sessionNames.size()-1);})
            .setNegativeButton("CLOSE",null).show();
    }
    private void switchSession(int index){
        if(index<0||index>=sessionNames.size())return;
        sessionDrafts.put(sessionNames.get(activeSession),promptField.getText().toString());
        generation++;
        if(request!=null)request.cancel(true);
        Bridge.cancel();
        setBusy(false);
        activeSession=index;
        promptField.setText(sessionDrafts.getOrDefault(sessionNames.get(index),""));
        transcript.removeAllViews();
        String name=sessionNames.get(index);
        List<String[]> saved=sessionMessages.get(name);
        if(saved==null||saved.isEmpty()){
            addMessage("SYSTEM","Session: "+name,false);
        }else{
            for(String[] m:saved){
                if("assistant".equals(m[0]))showAssistantMessage(m[3]);else showMessage(m[1],m[3],"1".equals(m[2]));
            }
        }
        setStatus("● "+Bridge.lastModel()+" · -- ms",ACCENT);
    }
    private void toggleSetupVisible(){View v=findSetup((android.view.ViewGroup)findViewById(android.R.id.content));if(v!=null)v.setVisibility(View.VISIBLE);}
    private void acquireLocks(){
        try {
            if (wakeLock == null) {
                android.os.PowerManager pm = (android.os.PowerManager) getSystemService(android.content.Context.POWER_SERVICE);
                wakeLock = pm.newWakeLock(android.os.PowerManager.PARTIAL_WAKE_LOCK, "lithocode:turn");
                wakeLock.setReferenceCounted(false);
            }
            if (!wakeLock.isHeld()) wakeLock.acquire(600000);
        } catch (Exception ignored) {}
        try {
            if (wifiLock == null) {
                android.net.wifi.WifiManager wm = (android.net.wifi.WifiManager) getApplicationContext().getSystemService(android.content.Context.WIFI_SERVICE);
                wifiLock = wm.createWifiLock(android.net.wifi.WifiManager.WIFI_MODE_FULL_HIGH_PERF, "lithocode:turn");
                wifiLock.setReferenceCounted(false);
            }
            if (!wifiLock.isHeld()) wifiLock.acquire();
        } catch (Exception ignored) {}
    }
    private void releaseLocks(){
        try { if (wakeLock != null && wakeLock.isHeld()) wakeLock.release(); } catch (Exception ignored) {}
        try { if (wifiLock != null && wifiLock.isHeld()) wifiLock.release(); } catch (Exception ignored) {}
    }
    private void setBusy(boolean b){busy=b;sendButton.setText(b?"WORKING…":"SEND  ↑");sendButton.setEnabled(!b);if(loadingBar!=null)loadingBar.setVisibility(b?View.VISIBLE:View.GONE);if(promptField!=null)promptField.setEnabled(!b);if(pickButton!=null)pickButton.setEnabled(!b);if(pasteButton!=null)pasteButton.setEnabled(!b);if(b)setStatus("● "+Bridge.lastModel()+" · working…",MUTED);}
    private void restoreDraftIfUntouched(String draft){if(draft!=null&&!draft.isEmpty()&&promptField.getText().length()==0)promptField.setText(draft);}
    private void cancelRequest(){if(request!=null&&busy){String draft=inFlightDraft;generation++;request.cancel(true);Bridge.cancel();request=null;inFlightDraft="";if(thinkingBubble!=null){transcript.removeView(thinkingBubble);thinkingBubble=null;}restoreDraftIfUntouched(draft);        releaseLocks();setBusy(false);addMessage("SYSTEM","Request cancelled locally. The prompt was restored if the composer was still empty.",false);}}
    private void toast(String s){Toast.makeText(this,s,Toast.LENGTH_LONG).show();}
    @Override protected void onDestroy(){generation++;if(request!=null){request.cancel(true);Bridge.cancel();}releaseLocks();worker.shutdownNow();super.onDestroy();}
}
