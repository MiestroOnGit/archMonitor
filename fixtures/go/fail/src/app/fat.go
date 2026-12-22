package app

type A struct{}
type B struct{}
type C struct{}
type D struct{}

type Fat struct{}

func NewFat(a *A, b *B, c *C, d *D) *Fat {
	return &Fat{}
}
