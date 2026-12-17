package dev.lithocode;

public final class MobileCoreTest {
    public static void main(String[] args) {
        String input = "{\"address\":\"https://pc.example.invalid:8443\",\"tokenLength\":0,\"prompt\":\"hello\"";
        input = input.replace(".invalid", ".ts.net");
        String route = MobileCore.process(input + "}");
        if (!route.contains("8443/health")) throw new AssertionError(route);
        String answer = MobileCore.process(input + ",\"reply\":{\"content\":[{\"type\":\"text\",\"text\":\"\u6771\ud83d\ude42\"}]}}");
        if (!answer.contains("\u6771\ud83d\ude42")) throw new AssertionError(answer);
        if (!MobileCore.process("{}").contains("error")) throw new AssertionError("Invalid input");
        System.out.println("JNI routing, Unicode and invalid requests passed");
    }
}
