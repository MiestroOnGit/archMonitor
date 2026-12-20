import os
from missing.project import Thing


class WideService:
    def __init__(self, a, b, c, d, e, f, g, h, i):
        self.a = a

    class Nested:
        pass


def factory():
    class Local:
        pass
    return Local
