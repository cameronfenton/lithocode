package dev.lithocode;

import android.content.Context;
import android.content.SharedPreferences;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;

import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.security.KeyStore;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/** Stores the pairing token encrypted with an Android Keystore AES key. */
final class TokenStore {
    private static final String PREFS = "secure_connection";
    private static final String VALUE = "token";
    private static final String KEY_ALIAS = "lithocode_pairing_token_v1";

    static String load(Context context) throws Exception {
        SharedPreferences secure = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        SharedPreferences legacy = context.getSharedPreferences("connection", Context.MODE_PRIVATE);
        if (secure.contains(VALUE)) {
            String saved = decrypt(secure.getString(VALUE, ""));
            if (legacy.contains(VALUE) && !legacy.edit().remove(VALUE).commit()) throw new Exception("Could not remove the legacy token.");
            return saved;
        }

        String old = legacy.getString(VALUE, "");
        if (old == null || old.isEmpty()) return "";
        save(context, old);
        return old;
    }

    static void save(Context context, String token) throws Exception {
        SharedPreferences legacy = context.getSharedPreferences("connection", Context.MODE_PRIVATE);
        if (token.isEmpty()) {
            if (legacy.contains(VALUE) && !legacy.edit().remove(VALUE).commit())
                throw new Exception("Could not clear the legacy token.");
            if (!context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().remove(VALUE).commit())
                throw new Exception("Could not clear the saved token.");
            return;
        }
        String encrypted = encrypt(token);
        if (!context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putString(VALUE, encrypted).commit())
            throw new Exception("Could not save the encrypted token.");
        if (legacy.contains(VALUE) && !legacy.edit().remove(VALUE).commit())
            throw new Exception("Could not remove the legacy token.");
    }

    private static SecretKey key() throws Exception {
        KeyStore store = KeyStore.getInstance("AndroidKeyStore");
        store.load(null);
        java.security.Key existing = store.getKey(KEY_ALIAS, null);
        if (existing instanceof SecretKey) return (SecretKey) existing;
        KeyGenerator generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        generator.init(new KeyGenParameterSpec.Builder(KEY_ALIAS, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setRandomizedEncryptionRequired(true).build());
        return generator.generateKey();
    }

    private static String encrypt(String text) throws Exception {
        Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
        cipher.init(Cipher.ENCRYPT_MODE, key());
        byte[] iv = cipher.getIV();
        byte[] encrypted = cipher.doFinal(text.getBytes(StandardCharsets.UTF_8));
        return Base64.encodeToString(ByteBuffer.allocate(1 + iv.length + encrypted.length)
                .put((byte) iv.length).put(iv).put(encrypted).array(), Base64.NO_WRAP);
    }

    private static String decrypt(String value) throws Exception {
        byte[] data = Base64.decode(value, Base64.NO_WRAP);
        ByteBuffer buffer = ByteBuffer.wrap(data);
        int ivLength = buffer.get() & 255;
        if (ivLength < 12 || ivLength > 16 || buffer.remaining() <= ivLength) throw new Exception("Invalid encrypted token.");
        byte[] iv = new byte[ivLength]; buffer.get(iv);
        byte[] encrypted = new byte[buffer.remaining()]; buffer.get(encrypted);
        Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
        cipher.init(Cipher.DECRYPT_MODE, key(), new GCMParameterSpec(128, iv));
        return new String(cipher.doFinal(encrypted), StandardCharsets.UTF_8);
    }
}
