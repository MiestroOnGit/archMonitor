package com.example.api;

public class HelloGreeter implements Greeter {
    private final String prefix;

    public HelloGreeter(String prefix) {
        this.prefix = prefix;
    }

    @Override
    public String greet() {
        return prefix + "world";
    }
}
