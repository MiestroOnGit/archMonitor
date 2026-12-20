from shop.ports import Clock, OrderRepository


class OrderService:
    def __init__(self, repo: OrderRepository, clock: Clock):
        self.repo = repo
        self.clock = clock

    def place(self, order):
        self.repo.save(order)
        return self.clock.now()
