#include <vector>
#include "missing/header.hpp"

class WideService {
public:
    WideService(int a, int b, int c, int d, int e, int f, int g, int h, int i) {}

    class Nested {};
};

void factory() {
    class Local {};
}
