#include "app/store.hpp"

class MemoryStore : public Store {
public:
    void save(int order) override { (void)order; }
};

class SystemClock : public Clock {
public:
    int now() override { return 0; }
};
