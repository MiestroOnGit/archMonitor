from abc import ABC, abstractmethod
from typing import Protocol


class OrderRepository(ABC):
    @abstractmethod
    def save(self, order):
        raise NotImplementedError


class Clock(Protocol):
    def now(self):
        ...
