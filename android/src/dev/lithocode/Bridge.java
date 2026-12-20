package dev.lithocode;

import android.graphics.Bitmap;
import android.util.Base64;
import java.io.*;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.util.UUID;
import javax.net.ssl.HttpsURLConnection;
import org.json.JSONObject;


final class Bridge {
    private static volatile HttpsURLConnection active;
    private static volatile String session = UUID.randomUUID().toString();
    private static volatile String lastModel = "local";
    private static volatile long lastLatencyMs = 0;

    static String lastModel() { return lastModel; }
    static long lastLatencyMs() { return lastLatencyMs; }

    private static JSONObject state = new JSONObject();

    static synchronized void cancel() {
        session = UUID.randomUUID().toString();
        HttpsURLConnection connection = active;
        if (connection != null) connection.disconnect();
    }

    private static JSONObject process(JSONObject input) throws Exception {
        if (Thread.currentThread().isInterrupted()) throw new InterruptedException();
        JSONObject result = new JSONObject(MobileCore.process(input.toString()));
        if (result.has("error")) throw new IOException(result.getString("error"));
        return result;
    }

    static String send(String address, String token, String prompt, Bitmap image, String model, String checkpoint, String videoModel) throws Exception {
        long started = System.nanoTime();
        String current = session;
        JSONObject input = new JSONObject().put("session",current).put("address",address)
            .put("tokenLength",token.length()).put("prompt",prompt).put("state",state);
        if (model != null && !model.trim().isEmpty()) input.put("model",model.trim());
        if (checkpoint != null && !checkpoint.trim().isEmpty()) input.put("checkpoint",checkpoint.trim());
        if (videoModel != null && !videoModel.trim().isEmpty()) input.put("videoModel",videoModel.trim());
        if (image != null) {
            ByteArrayOutputStream png = new ByteArrayOutputStream();
            if (!image.compress(Bitmap.CompressFormat.PNG,100,png) || png.size()>7*1024*1024)
                throw new IOException("Image too large. Crop the image and retry.");
            input.put("image",Base64.encodeToString(png.toByteArray(),Base64.NO_WRAP));
        }
        JSONObject request = process(input);
        if (!request.has("body")) {
            input.put("health", exchange(new URI(request.getString("url")), "", null));
            request = process(input);
        }
        input.remove("image");
        JSONObject reply = exchange(new URI(request.getString("url")),token,request.getJSONObject("body"));
        JSONObject result = process(input.put("reply",reply));
        synchronized (Bridge.class) {
            if (!current.equals(session) || Thread.currentThread().isInterrupted()) throw new InterruptedException();
            state = result.getJSONObject("state");
            lastModel = result.optString("model", "local");
            lastLatencyMs = Math.max(0, (System.nanoTime() - started) / 1_000_000L);
        }
        return result.getString("answer");
    }

    private static JSONObject exchange(URI target,String token,JSONObject data) throws Exception {
        HttpsURLConnection c=(HttpsURLConnection)target.toURL().openConnection();
        active = c;
        try {
            if (Thread.interrupted()) throw new InterruptedException();
            c.setInstanceFollowRedirects(false);
            c.setConnectTimeout(15000);
            c.setReadTimeout(600000);
            c.setRequestProperty("Connection", "close");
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
