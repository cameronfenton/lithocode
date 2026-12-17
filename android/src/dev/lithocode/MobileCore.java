package dev.lithocode;

/** JSON boundary shared by Android and the desktop JNI integration test. */
final class MobileCore {
    static { System.loadLibrary("litho_mobile"); }
    static native String process(String input);
    private MobileCore() {}
}
