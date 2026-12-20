package {{module}};

/** The logic, kept apart from the command line so the tests can call it directly. */
public final class Greeter {
    private Greeter() {}

    public static String greet(String who) {
        return "Hello, " + who.strip() + "!";
    }
}
