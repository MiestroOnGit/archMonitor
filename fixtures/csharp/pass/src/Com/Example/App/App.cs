using Com.Example.Api;

namespace Com.Example.App;

public class App
{
    private readonly Greeter greeter;

    public App(Greeter greeter)
    {
        this.greeter = greeter;
    }

    public static void Main(string[] args)
    {
        Greeter greeter = new HelloGreeter("hello ");
        new App(greeter).greeter.Greet();
    }
}
