package com.example.app

import com.example.api.Greeter

class HelloGreeter : Greeter {
    override fun greet(name: String) = "Hello $name"
}

class Service(private val greeter: Greeter)
