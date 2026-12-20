namespace Com.Example.Api;

public class HelloGreeter : Greeter
{
    private readonly string prefix;

    public HelloGreeter(string prefix)
    {
        this.prefix = prefix;
    }

    public string Greet()
    {
        return prefix + "world";
    }
}
