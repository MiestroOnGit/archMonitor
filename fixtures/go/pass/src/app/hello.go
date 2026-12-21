package app

import "example.com/fixture/src/api"

type HelloGreeter struct{}

func (HelloGreeter) Greet(name string) string {
	return "Hello " + name
}

type Service struct {
	greeter api.Greeter
}

func NewService(greeter api.Greeter) *Service {
	return &Service{greeter}
}
