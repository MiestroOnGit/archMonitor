from shop.ports import Clock, OrderRepository


class MemoryOrders(OrderRepository):
    def __init__(self):
        self._orders = []

    def save(self, order):
        self._orders.append(order)
        return order


class SystemClock(Clock):
    def now(self):
        return 0
