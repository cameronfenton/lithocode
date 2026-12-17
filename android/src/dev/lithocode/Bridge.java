package dev.lithocode;

import android.graphics.Bitmap;
import android.util.Base64;
import java.io.*;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.util.UUID;
import javax.net.ssl.HttpsURLConnection;
import org.json.JSONObject;
import org.json.JSONArray;

final class Bridge {
    private static volatile HttpsURLConnection active;
    private static volatile String session = UUID.randomUUID().toString();

    private static final JSONArray history = new JSONArray();
    private static String previousOrigin = "";

    static void cancel() {
        session = UUID.randomUUID().toString();
        HttpsURLConnection connection = active;
        if (connection != null) connection.disconnect();
    }

    static String send(String address, String token, String prompt, Bitmap image) throws Exception {
        URI uri = new URI(address);
        if (!"https".equals(uri.getScheme()) || uri.getHost() == null ||
            !uri.getHost().endsWith(".ts.net") || uri.getUserInfo() != null ||
            uri.getQuery() != null || uri.getFragment() != null ||
            !(uri.getPath().isEmpty() || "/".equals(uri.getPath()))) {
            throw new IOException("Enter your Tailscale HTTPS origin including the port.");
        }
        boolean direct=uri.getPort()==8443 && token.isEmpty();
        if (!direct && uri.getPort()==8443) throw new IOException("Clear the token for direct model access on 8443.");
        if (!direct && token.length() < 32) throw new IOException("Check the pairing token.");
        JSONObject data = new JSONObject().put("session",session).put("prompt",prompt);
        if (image != null) {
            ByteArrayOutputStream png = new ByteArrayOutputStream();
            if (!image.compress(Bitmap.CompressFormat.PNG,100,png) || png.size()>7*1024*1024)
                throw new IOException("Image too large. Crop the image and retry.");
            data.put("image",Base64.encodeToString(png.toByteArray(),Base64.NO_WRAP));
        }
        if (!direct) return exchange(uri.resolve("/turn"), token, data).getString("answer");
        if (!previousOrigin.equals(uri.toString())) {
            while (history.length()>0) history.remove(0);
            previousOrigin=uri.toString();
        }
        JSONObject health=exchange(uri.resolve("/health"),"",null);
        if (!health.optBoolean("loaded")) throw new IOException("Wait for the model to load.");
        JSONArray content=new JSONArray();
        if (image!=null) {
            JSONObject source=new JSONObject().put("type","base64").put("media_type","image/png").put("data",data.getString("image"));
            content.put(new JSONObject().put("type","image").put("source",source));
        }
        content.put(new JSONObject().put("type","text").put("text",prompt));
        JSONArray messages=new JSONArray();
        for(int i=0;i<history.length();i++) messages.put(history.get(i));
        messages.put(new JSONObject().put("role","user").put("content",content));
        JSONObject request=new JSONObject().put("model",health.getString("model")).put("messages",messages)
            .put("max_tokens",4096).put("stream",false).put("thinking",new JSONObject().put("type","disabled"));
        JSONArray blocks=exchange(uri.resolve("/v1/messages"),"",request).getJSONArray("content");
        StringBuilder answer=new StringBuilder();
        for(int i=0;i<blocks.length();i++){
            JSONObject block=blocks.getJSONObject(i);
            if("text".equals(block.optString("type"))) answer.append(block.optString("text"));
        }
        if (answer.length()==0) throw new IOException("No visible model reply.");
        if(Thread.interrupted()) throw new InterruptedException();
        history.put(new JSONObject().put("role","user").put("content",prompt));
        history.put(new JSONObject().put("role","assistant").put("content",answer.toString()));
        while(history.length()>16 || history.toString().length()>64000){history.remove(0);history.remove(0);}
        return answer.toString();
    }

    private static JSONObject exchange(URI target,String token,JSONObject data) throws Exception {
        HttpsURLConnection c=(HttpsURLConnection)target.toURL().openConnection();
        active = c;
        try {
            if (Thread.interrupted()) throw new InterruptedException();
            c.setInstanceFollowRedirects(false);
            c.setConnectTimeout(15000);
            c.setReadTimeout(310000);
            c.setUseCaches(false);
            if (!token.isEmpty()) c.setRequestProperty("Authorization","Bearer "+token);
            if (data!=null) {
                byte[] bytes=data.toString().getBytes(StandardCharsets.UTF_8);
                if (bytes.length > 10*1024*1024) throw new IOException("Message too large.");
                c.setRequestMethod("POST");
                c.setRequestProperty("anthropic-version","2023-06-01");
                c.setRequestProperty("Content-Type","application/json");
                c.setDoOutput(true);
                c.setFixedLengthStreamingMode(bytes.length);
                try(OutputStream output=c.getOutputStream()){output.write(bytes);}
            }
            int status = c.getResponseCode();
            if (status == 401) throw new IOException("Pairing token rejected.");
            if (status != 200) throw new IOException("Server returned HTTP "+status+". Check the model and input size.");
            try (InputStream in = c.getInputStream()) {
                ByteArrayOutputStream out = new ByteArrayOutputStream();
                byte[] buf = new byte[8192];
                int n;
                while ((n = in.read(buf)) != -1) {
                    if (out.size()+n > 2000000) throw new IOException("Reply too large.");
                    out.write(buf,0,n);
                }
                return new JSONObject(out.toString("UTF-8"));
            }
        } finally {
            active = null;
            c.disconnect();
        }
    }
}
