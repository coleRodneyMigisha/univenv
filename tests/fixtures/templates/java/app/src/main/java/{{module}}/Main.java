package {{module}};

/** {{name}}: the command line. It only reads the arguments; the work happens in Greeter. */
public final class Main {
    private Main() {}

    public static void main(String[] args) {
        String who = args.length > 0 ? String.join(" ", args) : "World";
        System.out.println(Greeter.greet(who));
    }
}
