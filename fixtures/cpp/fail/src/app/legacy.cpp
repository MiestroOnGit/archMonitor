#include <vector>
#include "missing/header.hpp"

class WideService {
public:
    WideService(A* a, B* b, C* c, D* d, E* e, F* f, G* g, H* h, I* i) {}

    class Nested {};
};

void factory() {
    class Local {};
}
