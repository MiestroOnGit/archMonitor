package com.example.app;

import com.example.api.Greeter;
import com.example.api.HelloGreeter;

public class App {
    private final Greeter greeter;

    public App(Greeter greeter) {
        this.greeter = greeter;
    }

    public static void main(String[] args) {
        Greeter greeter = new HelloGreeter("hello ");
        new App(greeter).greeter.greet();
    }
}
